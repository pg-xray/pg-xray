//! State shared by the collector task and the WebSocket connections.
//!
//! The collector owns the database connection and feeds the engine. Each WebSocket
//! connection keeps its own view (time window, traced session, expanded nodes) and
//! computes its own scores on every collector tick, so viewers never change each
//! other's screens. What the collector must fetch on behalf of viewers (traced sessions,
//! node drilldowns) is the union of all viewers' interests, reference-counted.

use crate::collector::sessions::{frames_from_segments, SegmentLog, SessionTracker};
use crate::engine::tensor::TensorEngine;
use crate::addon::Licence;
use crate::store::Store;
use crate::tf;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicI8, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, Notify};
use xray_protocol::{Edition, NodeScore, SessionFrame, SessionTrace, TopologyGraph, Verdict};

/// Events from the collector to the connections.
#[derive(Clone, Debug)]
pub enum Event {
    /// New frames were ingested (or a tick passed without any). Each connection scores its own window.
    Tick {
        now_ms: i64,
        dropped_frames: u64,
    },
    Trace(SessionTrace),
    Sessions(SessionFrame),
    Drilldown {
        node_id: String,
        ts_ms: i64,
        rows: serde_json::Value,
    },
    Topology(TopologyGraph),
    /// The engine map's catalog changed (server facts re-read, or an auto node added).
    Catalog(xray_protocol::Catalog),
    Flow(xray_protocol::NodeFlow),
    Incident(xray_protocol::Incident),
    Health(xray_protocol::Health),
    Host(xray_protocol::HostStats),
    /// The database connection went up (true) or down (false).
    Connection(bool),
    /// A message for every viewer.
    Notice {
        level: String,
        message: String,
    },
}

/// Recent history kept in memory per instance (XRAY_MEMORY_MINUTES, or XRAY_MEMORY_MB):
/// the engine's frame ring and the session frames for replay. Stored periods (Pro) read storage.
#[derive(Clone, Copy, Debug)]
pub struct Memory {
    /// Frames in the engine's ring.
    pub frames: usize,
    /// How far back that reaches.
    pub secs: u32,
}

static MEMORY: std::sync::OnceLock<Memory> = std::sync::OnceLock::new();

/// Bytes one engine frame takes, plus what the session frames of the same moment take on average.
const FRAME_BYTES: usize = xray_protocol::METRIC_DIM * 4 + 8 + 512;

impl Memory {
    pub fn new(poll_ms: u64, minutes: i64, mb: i64) -> Self {
        let poll = poll_ms.max(1) as usize;
        let frames = if mb > 0 { mb as usize * 1024 * 1024 / FRAME_BYTES } else { minutes.max(1) as usize * 60_000 / poll };
        let frames = frames.clamp(60, 2_000_000);
        Self { frames, secs: (frames * poll / 1000) as u32 }
    }
}

/// Sets the memory history from the settings; call once at start.
pub fn init_memory(poll_ms: u64) -> Memory {
    let m = Memory::new(poll_ms, crate::config::MEMORY_MINUTES.get(), crate::config::MEMORY_MB.get());
    *MEMORY.get_or_init(|| m)
}

/// The memory history (the default, 5 minutes at 250 ms, before `init_memory`).
pub fn memory() -> Memory {
    *MEMORY.get_or_init(|| Memory::new(250, 5, 0))
}

/// Milliseconds of history in memory.
pub fn memory_ms() -> i64 {
    memory().secs as i64 * 1000
}

pub struct Shared {
    /// The configured instance name ("" for the single PG_DSN target).
    pub name: String,
    /// The licence (an addon's); None: the plain edition.
    pub licence: Option<Arc<dyn Licence>>,
    pub engine: Mutex<TensorEngine>,
    pub store: Option<Mutex<Box<dyn Store>>>,
    pub topology: Mutex<TopologyGraph>,
    /// The engine map: regions, nodes, wait-event mapping, coverage on this server.
    pub catalog: Mutex<crate::engine::catalog::CatalogState>,
    pub events: broadcast::Sender<Event>,
    pub refresh_settings: Notify,
    /// Engine-map sessions, as far back as the memory history.
    pub sessions: Mutex<SessionTracker>,
    /// Per-node aggregates and session paths from the same samples.
    pub flow: Mutex<crate::engine::flow::FlowAgg>,
    pub incidents: Mutex<crate::engine::incidents::IncidentTracker>,
    /// The latest health snapshot (every 10 s), with its warnings.
    pub health: Mutex<Option<xray_protocol::Health>>,
    /// Every database's statistics, a ring of rounds (collector::dbstats).
    pub dbstats: Mutex<crate::collector::dbstats::DbStats>,
    /// The latest host reading (every 5 s).
    pub host: Mutex<Option<xray_protocol::HostStats>>,
    /// Pro: user rules, and the warnings of those that hold (joined to the health warnings).
    pub rules: Mutex<crate::engine::rules::RuleEngine>,
    pub rule_warnings: Mutex<Vec<xray_protocol::HealthWarning>>,
    /// Alerts on incidents (alerts.json); shared with the tasks that send them.
    pub alerts: Arc<Mutex<crate::alerts::AlertManager>>,
    /// Pro: session state segments waiting to be stored, and those still open.
    pub seglog: Mutex<SegmentLog>,
    /// No PG_DSN: the browser shows its own scenario simulation.
    pub demo: bool,
    /// Where to open short connections for admin actions (settings).
    pub pg_target: Mutex<Option<crate::collector::pgconn::PgTarget>>,
    interest: Mutex<Interest>,
    /// -1 unknown / demo mode, 0 down, 1 up.
    pg_up: AtomicI8,
    /// Pro: the latest scores of a long (stored) window, shared by every viewer of that window.
    long_scores: Mutex<Option<LongScores>>,
    /// The criteria this server judges by (criteria.json, scaled by the sensitivity).
    pub criteria: Mutex<crate::criteria::Eff>,
    baseline_saved_ms: AtomicI64,
    /// Pro: plans of long-running statements (plans.rs).
    pub plans: Mutex<crate::plans::PlanTracker>,
    /// Why frames do not arrive although the database answers (e.g. the extension is not in
    /// shared_preload_libraries); None while they do.
    pub collect_error: Mutex<Option<String>>,
}

pub type Scores = (f64, String, Vec<NodeScore>, Verdict);

/// DB time by class at one moment of a stored period.
pub struct TimelinePoint {
    pub ts_ms: i64,
    pub classes: Vec<(String, f32)>,
    pub cpu_cores: f32,
}

/// Scores of a stored window and when they were read (unix ms).
struct LongScores {
    window_secs: f64,
    at_ms: i64,
    scores: Scores,
}

/// How long the scores of a long window are reused: a tick comes every 250 ms, and a window of
/// hours or days hardly moves in a few seconds.
const LONG_SCORES_REUSE_MS: i64 = 5_000;

#[derive(Default)]
struct Interest {
    pids: HashMap<i32, usize>,
    nodes: HashMap<String, usize>,
}

fn inc<K: std::hash::Hash + Eq>(m: &mut HashMap<K, usize>, k: K) {
    *m.entry(k).or_insert(0) += 1;
}

fn dec<K: std::hash::Hash + Eq>(m: &mut HashMap<K, usize>, k: &K) {
    if let Some(n) = m.get_mut(k) {
        *n -= 1;
        if *n == 0 {
            m.remove(k);
        }
    }
}

impl Shared {
    pub fn new(
        name: String,
        licence: Option<Arc<dyn Licence>>,
        engine: TensorEngine,
        store: Option<Box<dyn Store>>,
        topology: TopologyGraph,
        demo: bool,
    ) -> Arc<Self> {
        let (events, _) = broadcast::channel(256);
        let pro = licence.as_ref().is_some_and(|l| l.edition().allows_storage());
        let eff = crate::criteria::load(&crate::server_settings::data_dir()).effective(&name, pro);
        let me = Arc::new(Self {
            name,
            licence,
            engine: Mutex::new(engine),
            store: store.map(Mutex::new),
            catalog: Mutex::new(crate::engine::catalog::CatalogState::new(
                &topology.caps,
                crate::engine::catalog::Features { poll_ms: crate::config::POLL_MS.get(), ..Default::default() },
            )),
            topology: Mutex::new(topology),
            events,
            refresh_settings: Notify::new(),
            sessions: Mutex::new(SessionTracker::new(memory_ms())),
            flow: Mutex::new(crate::engine::flow::FlowAgg::new()),
            incidents: Mutex::new(crate::engine::incidents::IncidentTracker::new()),
            health: Mutex::new(None),
            dbstats: Mutex::new(Default::default()),
            host: Mutex::new(None),
            rules: Mutex::new(crate::engine::rules::RuleEngine::new(crate::engine::rules::RuleEngine::path_from_env())),
            rule_warnings: Mutex::new(Vec::new()),
            alerts: Arc::new(Mutex::new(crate::alerts::AlertManager::new(crate::alerts::path_from_env()))),
            seglog: Mutex::new(SegmentLog::default()),
            demo,
            pg_target: Mutex::new(None),
            interest: Mutex::new(Interest::default()),
            pg_up: AtomicI8::new(-1),
            long_scores: Mutex::new(None),
            criteria: Mutex::new(eff.clone()),
            baseline_saved_ms: AtomicI64::new(0),
            plans: Mutex::new(crate::plans::PlanTracker::default()),
            collect_error: Mutex::new(None),
        });
        me.set_criteria(eff);
        if let Some(b) = me.load_baseline() {
            me.engine.lock().unwrap().restore_baseline(b);
        }
        me
    }

    /// One plan poll (Pro): keeps new plan texts and long runs, stores them. Returns whether to ask
    /// the extension to publish its plans again.
    pub fn ingest_plans(&self, now_ms: i64, cur: Vec<crate::plans::Cur>, texts: Vec<crate::plans::Text>) -> bool {
        let long_ms = self.criteria.lock().unwrap().ms("long_query");
        let ch = self.plans.lock().unwrap().ingest(now_ms, long_ms, cur, texts);
        if let Some(store) = self.pro_store() {
            let st = store.lock().unwrap();
            if let Err(e) = st.save_plans(&ch.plans).and_then(|_| st.save_runs(&ch.runs)) {
                tracing::warn!("storing plans failed: {e}");
            }
        }
        ch.forget
    }

    /// Applies new criteria to the judgments from now on (stored incidents stay as judged).
    pub fn set_criteria(&self, eff: crate::criteria::Eff) {
        self.incidents.lock().unwrap().set_times(eff.ms("incident_open"), eff.ms("incident_close"));
        self.engine.lock().unwrap().set_criteria(eff.clone());
        *self.criteria.lock().unwrap() = eff;
    }

    fn baseline_path(&self) -> std::path::PathBuf {
        let n: String = self.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        crate::server_settings::data_dir().join("baseline").join(format!("{}.json", if n.is_empty() { "_" } else { &n }))
    }

    /// The baseline saved before a restart, if it is less than a day old.
    fn load_baseline(&self) -> Option<crate::engine::judge::Baseline> {
        if self.demo {
            return None;
        }
        let text = std::fs::read_to_string(self.baseline_path()).ok()?;
        let b: crate::engine::judge::Baseline = serde_json::from_str(&text).ok()?;
        (crate::current_unix_ms() - b.last_ms() < 24 * 3_600_000).then_some(b)
    }

    /// Every 5 minutes: what is usual survives a restart.
    fn save_baseline(&self, now_ms: i64) {
        if self.demo || now_ms - self.baseline_saved_ms.load(Ordering::Relaxed) < 300_000 {
            return;
        }
        self.baseline_saved_ms.store(now_ms, Ordering::Relaxed);
        let b = self.engine.lock().unwrap().baseline().clone();
        if !b.ready() {
            return;
        }
        match serde_json::to_string(&b) {
            Ok(t) => {
                if let Err(e) = crate::server_settings::write_private(&self.baseline_path(), &t) {
                    tracing::warn!("saving the baseline failed: {e:#}");
                }
            }
            Err(e) => tracing::warn!("saving the baseline failed: {e}"),
        }
    }

    /// The name alerts and summaries use: the configured one, else the server's cluster_name.
    pub fn instance_label(&self) -> String {
        if self.name.is_empty() {
            self.topology.lock().unwrap().caps.instance_name.clone()
        } else {
            self.name.clone()
        }
    }

    /// The edition as the licence stands now (it can expire while the server runs).
    pub fn edition(&self) -> Edition {
        self.licence.as_ref().map(|l| l.edition()).unwrap_or(Edition::Free)
    }

    /// Storage, while the licence allows it.
    pub fn pro_store(&self) -> Option<&Mutex<Box<dyn Store>>> {
        self.store.as_ref().filter(|_| self.edition().allows_storage())
    }

    pub fn set_pg_up(&self, up: bool) {
        let v = up as i8;
        if self.pg_up.swap(v, Ordering::SeqCst) != v {
            let _ = self.events.send(Event::Connection(up));
        }
    }

    /// None in demo mode or before the first connection attempt.
    pub fn pg_up(&self) -> Option<bool> {
        match self.pg_up.load(Ordering::SeqCst) {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    pub fn traced_pids(&self) -> Vec<i32> {
        self.interest.lock().unwrap().pids.keys().copied().collect()
    }

    pub fn subscribed_nodes(&self) -> Vec<String> {
        self.interest.lock().unwrap().nodes.keys().cloned().collect()
    }

    /// Scores for one viewer's window: memory as far as it reaches, longer windows (Pro) read
    /// storage. Call `scores` off the async workers when this is true.
    pub fn scores_read_storage(&self, window_secs: f64) -> bool {
        window_secs > memory().secs as f64 && self.pro_store().is_some()
    }

    pub fn scores(&self, window_secs: f64, now_ms: i64) -> Scores {
        let mem = memory().secs as f64;
        let max = if self.pro_store().is_some() { 400.0 * 86_400.0 } else { mem };
        let win = window_secs.clamp(0.5, max.max(mem));
        if win <= mem || self.pro_store().is_none() {
            let (s, v) = self.engine.lock().unwrap().evaluate_ram_window((win * 1000.0) as i64);
            return (win, "ram_stream".into(), s, v);
        }
        // Every viewer of the same long window shares one read, renewed every few seconds.
        if let Some(c) = self.long_scores.lock().unwrap().as_ref() {
            if c.window_secs == win && (0..LONG_SCORES_REUSE_MS).contains(&(now_ms - c.at_ms)) {
                return c.scores.clone();
            }
        }
        let start = now_ms - (win * 1000.0) as i64;
        let res = self.pro_store().unwrap().lock().unwrap().query_range_vectors(start, now_ms);
        let scores = match res {
            Ok((tier, avg, max, n)) => {
                let (s, v) = self.engine.lock().unwrap().score_vectors(&avg, &max, n);
                (win, tier, s, v)
            }
            Err(_) => {
                let (s, v) = self.engine.lock().unwrap().evaluate_ram_window(memory_ms());
                return (win, "ram_fallback".into(), s, v);
            }
        };
        *self.long_scores.lock().unwrap() = Some(LongScores { window_secs: win, at_ms: now_ms, scores: scores.clone() });
        scores
    }

    /// The verdict over `window_ms` ending at `end_ms`: memory first, then storage (Pro).
    pub fn verdict_at(&self, end_ms: i64, window_ms: i64) -> (String, Option<Verdict>) {
        let window_ms = window_ms.clamp(1_000, memory_ms().max(300_000));
        if let Some((_, v)) = self.engine.lock().unwrap().evaluate_ram_at(end_ms, window_ms) {
            return ("ram_stream".into(), Some(v));
        }
        match self.range(end_ms - window_ms, end_ms) {
            // Storage holds 5 s rollups: a window with no row in it says nothing.
            Ok((tier, _, v)) if v.state != "no_data" => (tier, Some(v)),
            _ => ("none".into(), None),
        }
    }

    /// Pro: verdict and zone scores over a stored period.
    pub fn range(&self, start_ms: i64, end_ms: i64) -> anyhow::Result<(String, Vec<NodeScore>, Verdict)> {
        let store = self.pro_store().ok_or_else(|| anyhow::anyhow!("no storage in this edition"))?;
        let (tier, avg, max, n) = store.lock().unwrap().query_range_vectors(start_ms, end_ms)?;
        let (s, v) = self.engine.lock().unwrap().score_vectors(&avg, &max, n);
        Ok((tier, s, v))
    }

    /// The report's timeline: DB time by class over [start, end], at most about 300 points.
    pub fn report_timeline(&self, start_ms: i64, end_ms: i64) -> anyhow::Result<Vec<TimelinePoint>> {
        let store = self.pro_store().ok_or_else(|| anyhow::anyhow!("no storage in this edition"))?;
        let table = crate::store::tier_for(start_ms, end_ms);
        let (rows, _) = store.lock().unwrap().rollup_rows(table, start_ms, end_ms, 20_000)?;
        let step = rows.len().div_ceil(300).max(1);
        let engine = self.engine.lock().unwrap();
        let mut out = Vec::with_capacity(rows.len() / step + 1);
        for chunk in rows.chunks(step) {
            let n = chunk.len() as f32;
            let mut avg = ndarray::Array1::<f32>::zeros(xray_protocol::METRIC_DIM);
            let mut max = ndarray::Array1::<f32>::zeros(xray_protocol::METRIC_DIM);
            for (_, a, m) in chunk {
                for i in 0..xray_protocol::METRIC_DIM.min(a.len()).min(m.len()) {
                    avg[i] += a[i] / n;
                    max[i] = max[i].max(m[i]);
                }
            }
            let (_, v) = engine.score_vectors(&avg, &max, chunk.len());
            out.push(TimelinePoint {
                ts_ms: chunk[0].0,
                classes: v.classes.iter().map(|c| (c.class.clone(), c.aas)).collect(),
                cpu_cores: v.cpu_cores,
            });
        }
        Ok(out)
    }

    /// Records a session frame: broadcast to viewers, and kept for storage when there is storage.
    pub fn publish_sessions(&self, frame: SessionFrame) {
        if self.pro_store().is_some() {
            self.seglog.lock().unwrap().apply(&frame);
        }
        // A wait event without a catalog rule adds its node before the frame that uses it.
        let changed = {
            let ids = frame.upsert.iter().map(|u| u.node.as_str()).filter(|n| n.starts_with(crate::engine::catalog::AUTO_PREFIX));
            let mut c = self.catalog.lock().unwrap();
            c.observe(ids, crate::current_unix_ms()).then(|| c.catalog().clone())
        };
        if let Some(c) = changed {
            let _ = self.events.send(Event::Catalog(c));
        }
        let _ = self.events.send(Event::Sessions(frame));
    }

    /// One full sample of every process: node aggregates, change frame for viewers, storage.
    pub fn ingest_sessions(
        &self,
        ts: i64,
        states: Vec<xray_protocol::SessionState>,
        env: crate::collector::sessions::Env,
        cpu: Option<Vec<xray_protocol::ProcCpu>>,
    ) {
        self.flow.lock().unwrap().apply(ts, &states);
        // Auto nodes sessions sit on now stay; unused ones leave after a while.
        let swept = {
            let mut c = self.catalog.lock().unwrap();
            c.sweep(states.iter().map(|s| s.node.as_str()), ts).then(|| c.catalog().clone())
        };
        let frame = self.sessions.lock().unwrap().update(ts, states, env, cpu);
        self.publish_sessions(frame);
        if let Some(c) = swept {
            let _ = self.events.send(Event::Catalog(c));
        }
    }

    /// Sends the current node aggregates to viewers.
    pub fn publish_flow(&self) {
        let f = self.flow.lock().unwrap().snapshot();
        if f.ts_ms > 0 {
            let _ = self.events.send(Event::Flow(f));
        }
    }

    /// New server facts for the catalog; viewers get it again when it changed.
    pub fn update_catalog(&self, caps: &xray_protocol::PgCaps, features: crate::engine::catalog::Features) {
        let changed = {
            let mut c = self.catalog.lock().unwrap();
            c.update(caps, features).then(|| c.catalog().clone())
        };
        if let Some(c) = changed {
            let _ = self.events.send(Event::Catalog(c));
        }
    }

    /// The catalog again in the current language; viewers get it at once.
    pub fn relabel_catalog(&self) {
        let changed = {
            let mut c = self.catalog.lock().unwrap();
            c.relabel().then(|| c.catalog().clone())
        };
        if let Some(c) = changed {
            let _ = self.events.send(Event::Catalog(c));
        }
    }

    /// Writes closed segments to storage.
    pub fn flush_segments(&self) -> anyhow::Result<usize> {
        let Some(store) = self.pro_store() else { return Ok(0) };
        let (segs, cpu) = {
            let mut log = self.seglog.lock().unwrap();
            (log.take_closed(), log.take_cpu())
        };
        let st = store.lock().unwrap();
        st.insert_segments(&segs)?;
        st.insert_cpu(&cpu)?;
        Ok(segs.len())
    }

    /// Pro: sessions of a past period (at most 15 minutes) as replay frames.
    pub fn sessions_range(&self, start_ms: i64, end_ms: i64, now_ms: i64) -> anyhow::Result<(i64, i64, Vec<SessionFrame>, bool)> {
        const MAX_SPAN_MS: i64 = 15 * 60_000;
        const MAX_SEGMENTS: usize = 400_000;
        let store = self.pro_store().ok_or_else(|| anyhow::anyhow!("no storage in this edition"))?;
        let end = end_ms.min(now_ms);
        let start = start_ms.max(end - MAX_SPAN_MS);
        if start >= end {
            anyhow::bail!("empty period");
        }
        self.flush_segments()?;
        let (mut segs, more) = store.lock().unwrap().segments_between(start, end, MAX_SEGMENTS)?;
        segs.extend(self.seglog.lock().unwrap().open_until(now_ms));
        let cpu = store.lock().unwrap().cpu_between(start, end)?;
        let mut frames = frames_from_segments(start, end, segs);
        crate::collector::sessions::attach_cpu(&mut frames, cpu);
        if more {
            // Cut where the stored segments stop, so nothing after it is half-known.
            let cut = frames.iter().rev().nth(1).map(|f| f.ts_ms).unwrap_or(end);
            frames.retain(|f| f.ts_ms <= cut);
        }
        Ok((start, end, frames, more))
    }

    /// Judges the last 10 s for incidents; once a second. Returns what changed.
    pub fn judge_incidents(&self, now_ms: i64) -> Vec<crate::engine::incidents::Change> {
        let (ts, verdict) = {
            let e = self.engine.lock().unwrap();
            let Some(newest) = e.newest_ts() else { return vec![] };
            if now_ms - newest <= 3_000 {
                (newest, e.evaluate_ram_window(10_000).1)
            } else {
                // No data: time still passes (on the database clock), so an open incident can close.
                let mut v = e.evaluate_ram_window(10_000).1;
                v.state = "no_data".into();
                v.primary_class = None;
                (newest + (now_ms - newest), v)
            }
        };
        let (changes, open) = {
            let mut inc = self.incidents.lock().unwrap();
            let ch = inc.observe(ts, &verdict, || self.lock_blocker());
            (ch, inc.is_open())
        };
        // The baseline does not learn while a bottleneck lasts.
        self.engine.lock().unwrap().set_learning(!open && verdict.state != "bottleneck");
        self.save_baseline(now_ms);
        for c in &changes {
            let i = c.incident().clone();
            if let Some(store) = self.pro_store() {
                if let Err(e) = store.lock().unwrap().save_incident(&i) {
                    tracing::warn!("storing incident failed: {e}");
                }
            }
            let _ = self.events.send(Event::Incident(i));
        }
        self.alert(&changes, now_ms);
        changes
    }

    /// Alerts when the database stays unreachable, and when it is back (about once a second).
    /// Nothing before the first connection attempt or in demo mode.
    pub fn check_reachability(&self, now_ms: i64) {
        let Some(up) = self.pg_up() else { return };
        let alerts = {
            let mut m = self.alerts.lock().unwrap();
            m.reload_if_changed();
            let instance = self.instance_label();
            m.decide_availability(up, now_ms, &instance)
        };
        for a in alerts {
            crate::alerts::dispatch(self.alerts.clone(), a);
        }
    }

    /// Pro: evaluates the user rules over the last 10 s (every 5 s).
    pub fn evaluate_rules(&self, now_ms: i64) {
        let mut r = self.rules.lock().unwrap();
        r.reload_if_changed();
        if !self.edition().allows_storage() {
            r.states.clear();
            self.rule_warnings.lock().unwrap().clear();
            return;
        }
        let (pair, verdict) = {
            let e = self.engine.lock().unwrap();
            let fresh = e.newest_ts().is_some_and(|t| now_ms - t <= 3_000);
            (if fresh { e.build_rollup_pair(10_000) } else { None }, e.evaluate_ram_window(10_000).1)
        };
        let warnings = match &pair {
            Some((avg, max)) => {
                let w = crate::engine::rules::Window {
                    avg: avg.as_slice().unwrap_or(&[]),
                    max: max.as_slice().unwrap_or(&[]),
                    verdict: &verdict,
                };
                r.evaluate(now_ms, Some(&w))
            }
            None => r.evaluate(now_ms, None),
        };
        *self.rule_warnings.lock().unwrap() = warnings;
    }

    /// Fills the CPU part from the engine's frames, keeps the reading and sends it to viewers.
    pub fn publish_host(&self, mut h: xray_protocol::HostStats) {
        h.cpu_cores = self.topology.lock().unwrap().caps.vcpu_cores;
        {
            let e = self.engine.lock().unwrap();
            let cores = (h.cpu_cores as f64).max(1.0);
            let pct = |m| e.mean_recent(m, 5_000).map(|v| (v as f64 / 1000.0 / cores * 100.0).clamp(0.0, 100.0));
            h.cpu_busy_pct = pct(xray_protocol::MetricId::OsCpuBusyMs);
            h.cpu_iowait_pct = pct(xray_protocol::MetricId::OsCpuIowaitMs);
            h.run_queue = e.mean_recent(xray_protocol::MetricId::OsRunQueue, 5_000).map(|v| v as f64);
        }
        *self.host.lock().unwrap() = Some(h.clone());
        let _ = self.events.send(Event::Host(h));
    }

    /// Judges a health snapshot, keeps it, sends it to viewers and alerts on its warnings.
    pub fn publish_health(&self, mut h: xray_protocol::Health) {
        (h.old_tables, h.invalid_indexes, h.sequences, h.objects_ms, h.objects_errors, h.seq_unreadable) = self.dbstats.lock().unwrap().objects();
        let wal_avail = self
            .host
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|x| x.disks.iter().find(|d| d.holds.iter().any(|w| w == "wal")).map(|d| d.avail_bytes));
        let eff = self.criteria.lock().unwrap().clone();
        h.warnings = crate::engine::health::warnings_with(&h, &eff, wal_avail);
        h.warnings.extend(self.rule_warnings.lock().unwrap().iter().cloned());
        for e in &h.errors {
            tracing::debug!("health: {e}");
        }
        let alerts = {
            let mut m = self.alerts.lock().unwrap();
            m.reload_if_changed();
            let instance = self.instance_label();
            m.decide_health(&h.warnings, h.ts_ms, &instance)
        };
        for a in alerts {
            crate::alerts::dispatch(self.alerts.clone(), a);
        }
        *self.health.lock().unwrap() = Some(h.clone());
        let _ = self.events.send(Event::Health(h));
    }

    /// Sends the alerts incident changes call for (and re-reads alerts.json when it changed).
    fn alert(&self, changes: &[crate::engine::incidents::Change], now_ms: i64) {
        let alerts = {
            let mut m = self.alerts.lock().unwrap();
            m.reload_if_changed();
            if changes.is_empty() {
                return;
            }
            let instance = self.instance_label();
            m.decide(changes, now_ms, &instance)
        };
        for a in alerts {
            crate::alerts::dispatch(self.alerts.clone(), a);
        }
    }

    /// The session at the head of the most lock waits now, as "PID 4251 (app) · 5 waiting" (in the server language).
    pub fn lock_blocker(&self) -> Option<String> {
        let t = self.sessions.lock().unwrap();
        let waits: HashMap<i32, i32> = t.current().filter(|s| !s.blk.is_empty()).map(|s| (s.pid, s.blk[0])).collect();
        let root = |mut p: i32| {
            let mut seen = std::collections::HashSet::new();
            while let Some(&b) = waits.get(&p) {
                if !seen.insert(p) {
                    break;
                }
                p = b;
            }
            p
        };
        let mut count: HashMap<i32, usize> = HashMap::new();
        for &w in waits.keys() {
            *count.entry(root(w)).or_insert(0) += 1;
        }
        let (pid, n) = count.into_iter().max_by_key(|&(p, n)| (n, -p))?;
        let app = t.current().find(|s| s.pid == pid).map(|s| s.app.clone()).unwrap_or_default();
        Some(if app.is_empty() {
            tf!("state.lock_blocker", pid = pid, n = n)
        } else {
            tf!("state.lock_blocker_2", pid = pid, app = app, n = n)
        })
    }

    /// Incidents overlapping [start, end): stored ones (Pro) and those in memory, newest first.
    pub fn incidents_between(&self, start_ms: i64, end_ms: i64) -> Vec<xray_protocol::Incident> {
        let mut out = self.incidents.lock().unwrap().between(start_ms, end_ms);
        if let Some(store) = self.pro_store() {
            if let Ok(stored) = store.lock().unwrap().incidents_between(start_ms, end_ms, 500) {
                for i in stored {
                    if !out.iter().any(|o| o.id == i.id) {
                        out.push(i);
                    }
                }
            }
        }
        out.sort_by_key(|i| std::cmp::Reverse(i.start_ms));
        out
    }

    /// What a new viewer gets: the open incident and recent ones (without storage: the memory history).
    pub fn recent_incidents(&self, now_ms: i64) -> Vec<xray_protocol::Incident> {
        let since = if self.pro_store().is_some() { now_ms - 24 * 3_600_000 } else { now_ms - memory_ms() };
        if self.pro_store().is_some() {
            self.incidents_between(since, i64::MAX)
        } else {
            self.incidents.lock().unwrap().recent(since)
        }
    }

    pub fn data_age_ms(&self, now_ms: i64) -> i64 {
        self.engine.lock().unwrap().newest_ts().map(|t| now_ms - t).unwrap_or(-1)
    }
}

/// One viewer's interests. Dropping it releases them.
pub struct ViewerInterest {
    shared: Arc<Shared>,
    pid: Option<i32>,
    nodes: Vec<String>,
}

impl ViewerInterest {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared, pid: None, nodes: Vec::new() }
    }

    pub fn pid(&self) -> Option<i32> {
        self.pid
    }

    pub fn has_node(&self, id: &str) -> bool {
        self.nodes.iter().any(|n| n == id)
    }

    pub fn trace(&mut self, pid: Option<i32>) {
        let mut i = self.shared.interest.lock().unwrap();
        if let Some(old) = self.pid.take() {
            dec(&mut i.pids, &old);
        }
        if let Some(p) = pid {
            inc(&mut i.pids, p);
        }
        self.pid = pid;
    }

    pub fn subscribe(&mut self, node: String) {
        if self.has_node(&node) {
            return;
        }
        inc(&mut self.shared.interest.lock().unwrap().nodes, node.clone());
        self.nodes.push(node);
    }

    pub fn unsubscribe(&mut self, node: &str) {
        if let Some(pos) = self.nodes.iter().position(|n| n == node) {
            self.nodes.remove(pos);
            dec(&mut self.shared.interest.lock().unwrap().nodes, &node.to_string());
        }
    }
}

impl Drop for ViewerInterest {
    fn drop(&mut self) {
        self.trace(None);
        for n in std::mem::take(&mut self.nodes) {
            dec(&mut self.shared.interest.lock().unwrap().nodes, &n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_protocol::{PgCaps, PollIntervalsConfig};

    fn shared() -> Arc<Shared> {
        let caps = PgCaps::default();
        let topo = crate::engine::topology::build_topology(Edition::Free, &PollIntervalsConfig::default(), &caps);
        Shared::new(String::new(), None, TensorEngine::new(&caps), None, topo, false)
    }

    #[test]
    fn interests_are_reference_counted_per_viewer() {
        let s = shared();
        let mut a = ViewerInterest::new(s.clone());
        let mut b = ViewerInterest::new(s.clone());
        a.trace(Some(10));
        b.trace(Some(10));
        a.subscribe("zone_concurrency".into());
        assert_eq!(s.traced_pids(), vec![10]);
        a.trace(Some(11));
        let mut p = s.traced_pids();
        p.sort();
        assert_eq!(p, vec![10, 11]);
        drop(b);
        assert_eq!(s.traced_pids(), vec![11]);
        drop(a);
        assert!(s.traced_pids().is_empty());
        assert!(s.subscribed_nodes().is_empty());
    }

    #[test]
    fn without_storage_the_window_is_the_memory_history() {
        let s = shared();
        assert_eq!(s.scores(86_400.0, 0).0, 300.0);
        assert_eq!(s.scores(0.0, 0).0, 0.5);
    }
}
