//! Sessions for the engine map: every process, mapped to the node it is in now.
//!
//! With the pg_xray extension, the extension samples every process's wait event from shared memory
//! every 50 ms and records only changes; `Fusion` drains those changes and joins them with
//! names, queries and blocking pids read from pg_stat_activity once a second. Without the
//! extension, `sample()` reads pg_stat_activity on every collector tick (250 ms) instead.
//! Only changes are sent to browsers; the last 300 s are kept for viewers that connect later.

use crate::engine::catalog;
use crate::lang::t;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use tokio_postgres::Client;
use xray_protocol::{ProcCpu, SessionFrame, SessionState};

const SQL: &str = "SELECT pid, coalesce(nullif(application_name, ''), backend_type, '') AS app,
        coalesce(datname::text, '') AS db, coalesce(usename::text, '') AS usr,
        coalesce(host(client_addr), CASE WHEN client_port = -1 THEN 'local' END, '') AS addr,
        coalesce(backend_type, '') AS bt, coalesce(state, '') AS state,
        coalesce(wait_event_type, '') AS wt, coalesce(wait_event, '') AS we,
        CASE WHEN state IN ('active', 'idle in transaction', 'idle in transaction (aborted)', 'fastpath function call')
             THEN left(query, 400) END AS q,
        CASE WHEN wait_event_type = 'Lock' THEN pg_blocking_pids(pid) END AS blk
   FROM pg_stat_activity
  WHERE pid <> pg_backend_pid() AND backend_type <> 'pg_xray collector'";

/// Per-frame values the map shows beside the sessions.
#[derive(Clone, Copy, Default, Debug)]
pub struct Env {
    pub evict_s: f32,
    pub archive_ready: f32,
    pub run_queue: f32,
}

/// Without the extension: one pg_stat_activity query, mapped.
pub async fn sample(client: &Client) -> Result<Vec<SessionState>, tokio_postgres::Error> {
    let rows = client.query(SQL, &[]).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let bt: String = r.get("bt");
            let state: String = r.get("state");
            let wt: String = r.get("wt");
            let we: String = r.get("we");
            build_state(
                r.get("pid"),
                r.get("app"),
                &bt,
                &state,
                &wt,
                &we,
                crate::security::sql(r.get("q")),
                r.get::<_, Option<Vec<i32>>>("blk").unwrap_or_default(),
            )
            .with_who(r.get("db"), r.get("usr"), crate::security::client_addr(r.get("addr")))
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
fn build_state(pid: i32, app: String, bt: &str, state: &str, wt: &str, we: &str, q: Option<String>, blk: Vec<i32>) -> SessionState {
    let (node, ev, act, itx) = map_node(bt, state, wt, we);
    SessionState { pid, app, kind: if bt == "client backend" { "client".into() } else { bt.to_string() }, node, ev, act, itx, blk, q, ..Default::default() }
}

trait WithWho {
    fn with_who(self, db: String, usr: String, addr: String) -> Self;
}

impl WithWho for SessionState {
    fn with_who(mut self, db: String, usr: String, addr: String) -> Self {
        self.db = db;
        self.usr = usr;
        self.addr = addr;
        self
    }
}

/// What the extension sampler says about one process.
#[derive(Clone, Debug, PartialEq)]
struct Raw {
    wt: String,
    we: String,
    client: bool,
    in_tx: bool,
}

/// What pg_stat_activity says, refreshed once a second.
#[derive(Clone, Debug, Default)]
struct Meta {
    app: String,
    db: String,
    usr: String,
    addr: String,
    bt: String,
    q: Option<String>,
    blk: Vec<i32>,
}

const F_CLIENT: i16 = 1;
const F_IN_TX: i16 = 2;
const F_GONE: i16 = 4;
const F_SNAPSHOT: i16 = 8;
const F_HEARTBEAT: i16 = 16;

const META_SQL: &str = "SELECT pid, coalesce(nullif(application_name, ''), backend_type, '') AS app,
        coalesce(datname::text, '') AS db, coalesce(usename::text, '') AS usr,
        coalesce(host(client_addr), CASE WHEN client_port = -1 THEN 'local' END, '') AS addr,
        coalesce(backend_type, '') AS bt,
        CASE WHEN state IS DISTINCT FROM 'idle' THEN left(query, 400) END AS q,
        CASE WHEN wait_event_type = 'Lock' THEN pg_blocking_pids(pid) END AS blk
   FROM pg_stat_activity";

/// Joins the extension's 50 ms change events with pg_stat_activity metadata.
pub struct Fusion {
    epoch: i64,
    last_seq: i64,
    self_pid: i32,
    raw: HashMap<i32, Raw>,
    meta: HashMap<i32, Meta>,
    last_meta_ms: i64,
    last_ts: i64,
    /// Per-process CPU: previous cumulative reading per pid.
    cpu_prev: HashMap<i32, (f64, Option<f64>, i64)>,
    cpu_read_max: i64,
    cpu_every_ms: i64,
    last_cpu_ms: i64,
    last_cpu_cfg_ms: i64,
    cpu_supported: bool,
    meta_every_ms: i64,
}

impl Fusion {
    pub fn new(self_pid: i32, meta_every_ms: i64) -> Self {
        Self {
            epoch: 0,
            last_seq: 0,
            self_pid,
            raw: HashMap::new(),
            meta: HashMap::new(),
            last_meta_ms: 0,
            last_ts: 0,
            cpu_prev: HashMap::new(),
            cpu_read_max: 0,
            cpu_every_ms: 1_000,
            last_cpu_ms: 0,
            last_cpu_cfg_ms: 0,
            cpu_supported: true,
            meta_every_ms,
        }
    }

    /// Per-process CPU since the previous reading, when the extension has a new one.
    /// Polled at the extension's xray.proc_cpu_interval_ms (re-read once a minute).
    pub async fn poll_cpu(&mut self, client: &Client, now_ms: i64) -> Option<Vec<ProcCpu>> {
        if !self.cpu_supported {
            return None;
        }
        if now_ms - self.last_cpu_cfg_ms >= 60_000 {
            self.last_cpu_cfg_ms = now_ms;
            match client.query_one("SELECT proc_cpu_interval_ms FROM xray_status()", &[]).await {
                Ok(r) => self.cpu_every_ms = r.get::<_, i32>(0) as i64,
                Err(_) => {
                    // No extension: no per-process CPU.
                    self.cpu_supported = false;
                    return None;
                }
            }
        }
        if self.cpu_every_ms <= 0 || now_ms - self.last_cpu_ms < self.cpu_every_ms {
            return None;
        }
        self.last_cpu_ms = now_ms;
        let rows = match client.query("SELECT pid, cpu_ms, cpu_wait_ms, read_ms FROM xray_session_cpu()", &[]).await {
            Ok(r) => r,
            Err(e) => {
                if e.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_FUNCTION) {
                    self.cpu_supported = false;
                }
                return None;
            }
        };
        let mut next = HashMap::with_capacity(rows.len());
        let mut read_max = self.cpu_read_max;
        let mut out = Vec::new();
        for r in rows {
            let pid: i32 = r.get(0);
            let (cpu, wait, read): (f64, Option<f64>, i64) = (r.get(1), r.get(2), r.get(3));
            read_max = read_max.max(read);
            next.insert(pid, (cpu, wait, read));
            if pid == self.self_pid {
                continue;
            }
            let Some(&(pc, pw, pr)) = self.cpu_prev.get(&pid) else { continue };
            // Not read again since: idle on its client, no CPU.
            let dt = (read - pr) as f64;
            if dt <= 0.0 {
                continue;
            }
            let c = ((cpu - pc) / dt * 100.0).max(0.0) as f32;
            let w = match (wait, pw) {
                (Some(a), Some(b)) => Some(((a - b) / dt * 100.0).max(0.0) as f32),
                _ => None,
            };
            // Every process read since the last time is listed, 0 % included: a pid missing from
            // the list then means only "no reading yet" (new process), shown as being measured.
            out.push(ProcCpu { pid, cpu: (c * 10.0).round() / 10.0, wait: w.map(|w| (w * 10.0).round() / 10.0) });
        }
        self.cpu_prev = next;
        let fresh = read_max > self.cpu_read_max;
        self.cpu_read_max = read_max;
        fresh.then(|| {
            out.sort_by_key(|p| p.pid);
            out
        })
    }

    /// Drains new changes. Returns the full state at each moment something changed, oldest first.
    pub async fn poll(&mut self, client: &Client, now_ms: i64) -> Result<Vec<(i64, Vec<SessionState>)>, tokio_postgres::Error> {
        let rows = client
            .query(
                "SELECT epoch_ms, seq, ts_ms, pid, coalesce(wait_event_type, ''), coalesce(wait_event, ''), flags
                   FROM xray_session_drain($1, $2)",
                &[&self.epoch, &self.last_seq],
            )
            .await?;
        // Apply events in order; remember the state at the end of each timestamp.
        let mut moments: Vec<(i64, HashMap<i32, Raw>)> = Vec::new();
        let mut snap_seq = None;
        let mut heartbeat = 0i64;
        for r in &rows {
            let ep: i64 = r.get(0);
            let seq: i64 = r.get(1);
            let ts: i64 = r.get(2);
            let pid: i32 = r.get(3);
            let flags: i16 = r.get(6);
            self.epoch = ep;
            if flags & F_HEARTBEAT != 0 {
                heartbeat = heartbeat.max(ts);
                continue;
            }
            if flags & F_SNAPSHOT != 0 && snap_seq != Some(seq) {
                snap_seq = Some(seq);
                self.raw.clear();
            }
            if pid != 0 && pid != self.self_pid {
                if flags & F_GONE != 0 {
                    self.raw.remove(&pid);
                    self.meta.remove(&pid);
                } else {
                    self.raw.insert(pid, Raw { wt: r.get(4), we: r.get(5), client: flags & F_CLIENT != 0, in_tx: flags & F_IN_TX != 0 });
                }
            }
            self.last_seq = self.last_seq.max(seq);
            if snap_seq == Some(seq) {
                self.last_seq = seq;
            }
            match moments.last_mut() {
                Some(m) if m.0 == ts => m.1 = self.raw.clone(),
                _ => moments.push((ts, self.raw.clone())),
            }
        }

        // Names and queries: once a second, or sooner for a process not seen there yet, or a
        // session that started a statement whose text is not known yet.
        let unknown = self.raw.iter().any(|(p, r)| {
            !self.meta.contains_key(p)
                || (r.client && is_active(r) && self.meta.get(p).is_some_and(|m| m.q.is_none()))
                || (r.wt == "Lock" && self.meta.get(p).is_some_and(|m| m.blk.is_empty()))
        });
        let refreshed =
            if now_ms - self.last_meta_ms >= self.meta_every_ms || (unknown && now_ms - self.last_meta_ms >= self.meta_every_ms.min(250)) {
                self.refresh_meta(client).await?;
                self.last_meta_ms = now_ms;
                true
            } else {
                false
            };

        let _ = refreshed;
        // Ends with the state as of the latest sample, so every poll yields a frame (the map's
        // side values ride on it) and refreshed names show. Timestamps are the database host's.
        let mut out: Vec<(i64, Vec<SessionState>)> = moments.into_iter().map(|(ts, raw)| (ts, self.build(&raw))).collect();
        let at = out.last().map(|o| o.0).unwrap_or(0).max(heartbeat).max(self.last_ts);
        if out.last().map(|o| o.0) != Some(at) {
            out.push((at, self.build(&self.raw)));
        } else if let Some(last) = out.last_mut() {
            last.1 = self.build(&self.raw);
        }
        self.last_ts = at;
        Ok(out)
    }

    async fn refresh_meta(&mut self, client: &Client) -> Result<(), tokio_postgres::Error> {
        let rows = client.query(META_SQL, &[]).await?;
        let mut meta = HashMap::with_capacity(rows.len());
        for r in rows {
            let pid: i32 = r.get("pid");
            let mut m =
                Meta {
                app: r.get("app"),
                db: r.get("db"),
                usr: r.get("usr"),
                addr: crate::security::client_addr(r.get("addr")),
                bt: r.get("bt"),
                q: crate::security::sql(r.get("q")),
                blk: r.get::<_, Option<Vec<i32>>>("blk").unwrap_or_default(),
            };
            // pg_stat_activity is read after the changes it is joined with: a statement that just
            // ended has no text there, a lock just granted no blocker. Keep what was known; the
            // derived state decides whether they are shown.
            if let Some(old) = self.meta.get(&pid) {
                if m.q.is_none() {
                    m.q = old.q.clone();
                }
                if m.blk.is_empty() {
                    m.blk = old.blk.clone();
                }
            }
            meta.insert(pid, m);
        }
        self.meta = meta;
        Ok(())
    }

    fn build(&self, raw: &HashMap<i32, Raw>) -> Vec<SessionState> {
        let empty = Meta::default();
        let mut out: Vec<SessionState> = raw
            .iter()
            .filter_map(|(&pid, r)| {
                let m = self.meta.get(&pid).unwrap_or(&empty);
                let bt = if !m.bt.is_empty() {
                    m.bt.as_str()
                } else if r.client {
                    "client backend"
                } else {
                    ""
                };
                if bt == "pg_xray collector" {
                    return None;
                }
                let state = if !r.client {
                    ""
                } else if !is_active(r) {
                    if r.in_tx {
                        "idle in transaction"
                    } else {
                        "idle"
                    }
                } else {
                    "active"
                };
                let app = if !m.app.is_empty() {
                    m.app.clone()
                } else if !bt.is_empty() {
                    bt.to_string()
                } else {
                    format!("pid {pid}")
                };
                let q = if state == "idle" { None } else { m.q.clone() };
                let blk = if r.wt == "Lock" { m.blk.clone() } else { vec![] };
                Some(build_state(pid, app, bt, state, &r.wt, &r.we, q, blk).with_who(m.db.clone(), m.usr.clone(), m.addr.clone()))
            })
            .collect();
        out.sort_by_key(|s| s.pid);
        out
    }
}

/// A client backend reading from its client is between statements.
fn is_active(r: &Raw) -> bool {
    !(r.wt == "Client" && r.we == "ClientRead")
}

/// Wait event → engine-map node (see `engine::catalog`). Returns (node, event label, active,
/// idle in transaction). A wait event no catalog rule covers maps to its own auto node.
pub fn map_node(bt: &str, state: &str, wt: &str, we: &str) -> (String, String, bool, bool) {
    let ev = if wt.is_empty() { String::new() } else { format!("{wt}:{we}") };
    let client = bt == "client backend";
    let itx = state.starts_with("idle in transaction");

    // Background processes resting in their main loop sit on their own node, inactive.
    if wt == "Activity" || (wt == "Timeout" && we.ends_with("Delay") && !client) {
        let n = bg_node(bt).unwrap_or("b.bgw");
        let busy = we == "VacuumDelay" || we == "CheckpointWriteDelay";
        return (n.into(), ev, busy, false);
    }
    if let Some(node) = catalog::node_for_wait(wt, we) {
        // A walsender waiting on its client (WalSenderWaitForWal …) is replication work.
        let node = if node == "cl.read" && bt == "walsender" && !we.eq_ignore_ascii_case("ClientRead") { "b.wsnd" } else { node };
        // Waiting for the client is idle time, except inside a running statement (COPY FROM STDIN).
        // A session idle in a transaction is not working but holds its locks: cl.read, marked itx.
        let act = node != "cl.read" || state == "active";
        return (node.into(), ev, act, itx);
    }
    if !client {
        if let Some(n) = bg_node(bt) {
            return (n.into(), if ev.is_empty() { t("sessions.map_node").into() } else { ev }, true, false);
        }
    }
    if !wt.is_empty() {
        return (catalog::auto_id(wt, we), ev, state != "idle", itx);
    }
    match state {
        "active" | "fastpath function call" => ("q.exec".into(), t("sessions.map_node_2").into(), true, false),
        s if s.starts_with("idle in transaction") => ("cl.read".into(), "idle in transaction".into(), false, true),
        _ => ("cl.read".into(), t("sessions.map_node_3").into(), false, false),
    }
}

fn bg_node(bt: &str) -> Option<&'static str> {
    Some(match bt {
        "autovacuum worker" | "autovacuum launcher" => "b.av",
        "background writer" => "b.bgw",
        "checkpointer" => "b.ckpt",
        "io worker" => "b.iow",
        "walwriter" => "b.walw",
        "walsender" | "walsummarizer" => "b.wsnd",
        "walreceiver" => "b.wrcv",
        _ => return None,
    })
}

/// Turns full samples into change frames and keeps the recent ones for new viewers.
pub struct SessionTracker {
    cur: HashMap<i32, SessionState>,
    base: HashMap<i32, SessionState>,
    base_ts: i64,
    frames: VecDeque<SessionFrame>,
    keep_ms: i64,
}

impl SessionTracker {
    /// Every process as of the latest sample.
    pub fn current(&self) -> impl Iterator<Item = &SessionState> {
        self.cur.values()
    }

    pub fn new(keep_ms: i64) -> Self {
        Self { cur: HashMap::new(), base: HashMap::new(), base_ts: 0, frames: VecDeque::new(), keep_ms }
    }

    /// Records a sample; returns the change frame to broadcast.
    pub fn update(&mut self, ts_ms: i64, sample: Vec<SessionState>, env: Env, cpu: Option<Vec<ProcCpu>>) -> SessionFrame {
        let mut upsert = Vec::new();
        let mut next = HashMap::with_capacity(sample.len());
        for s in sample {
            if self.cur.get(&s.pid) != Some(&s) {
                upsert.push(s.clone());
            }
            next.insert(s.pid, s);
        }
        let gone: Vec<i32> = self.cur.keys().filter(|p| !next.contains_key(p)).copied().collect();
        self.cur = next;
        let frame =
            SessionFrame { ts_ms, upsert, gone, evict_s: env.evict_s, archive_ready: env.archive_ready, run_queue: env.run_queue, cpu };
        if self.frames.is_empty() && self.base.is_empty() {
            self.base_ts = ts_ms;
        }
        self.frames.push_back(frame.clone());
        while self.frames.front().is_some_and(|f| f.ts_ms < ts_ms - self.keep_ms) {
            let f = self.frames.pop_front().unwrap();
            for s in f.upsert {
                self.base.insert(s.pid, s);
            }
            for p in f.gone {
                self.base.remove(&p);
            }
            self.base_ts = f.ts_ms;
        }
        frame
    }

    /// Frames a new viewer needs: the full state at the start of the kept period, then the changes.
    pub fn history(&self) -> Vec<SessionFrame> {
        let mut out = Vec::with_capacity(self.frames.len() + 1);
        if !self.base.is_empty() {
            out.push(SessionFrame {
                ts_ms: self.base_ts,
                upsert: self.base.values().cloned().collect(),
                gone: vec![],
                evict_s: 0.0,
                archive_ready: 0.0,
                run_queue: 0.0,
                cpu: None,
            });
        }
        out.extend(self.frames.iter().cloned());
        out
    }

    /// Forget everything, e.g. when the database connection was lost.
    pub fn clear_sessions(&mut self, ts_ms: i64) -> Option<SessionFrame> {
        if self.cur.is_empty() {
            return None;
        }
        Some(self.update(ts_ms, vec![], Env::default(), None))
    }
}

/// A stretch of time one process spent in one state (Pro stores these for replay).
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub st: SessionState,
}

/// Turns change frames into segments: a segment closes when its process changes state or exits.
#[derive(Default)]
pub struct SegmentLog {
    open: HashMap<i32, (i64, SessionState)>,
    closed: Vec<Segment>,
    cpu: Vec<(i64, Vec<ProcCpu>)>,
}

impl SegmentLog {
    pub fn apply(&mut self, f: &SessionFrame) {
        if let Some(c) = &f.cpu {
            self.cpu.push((f.ts_ms, c.clone()));
        }
        for u in &f.upsert {
            if let Some((a, st)) = self.open.insert(u.pid, (f.ts_ms, u.clone())) {
                if f.ts_ms > a {
                    self.closed.push(Segment { start_ms: a, end_ms: f.ts_ms, st });
                }
            }
        }
        for p in &f.gone {
            if let Some((a, st)) = self.open.remove(p) {
                self.closed.push(Segment { start_ms: a, end_ms: f.ts_ms, st });
            }
        }
    }

    /// Segments closed since the last call, for storage.
    /// CPU readings not yet stored.
    pub fn take_cpu(&mut self) -> Vec<(i64, Vec<ProcCpu>)> {
        std::mem::take(&mut self.cpu)
    }

    pub fn take_closed(&mut self) -> Vec<Segment> {
        std::mem::take(&mut self.closed)
    }

    /// Segments still running, ending (for now) at `now_ms`.
    pub fn open_until(&self, now_ms: i64) -> Vec<Segment> {
        self.open.values().map(|(a, st)| Segment { start_ms: *a, end_ms: now_ms.max(*a), st: st.clone() }).collect()
    }
}

/// Rebuilds the frames of [start, end) from stored segments: a first frame with the state of
/// every process at `start`, then each change. A process whose last segment ends before `end`
/// with nothing after it has exited.
/// Puts CPU readings on the replay frames (on a frame of the same time, or a frame of its own).
pub fn attach_cpu(frames: &mut Vec<SessionFrame>, cpu: Vec<(i64, Vec<ProcCpu>)>) {
    for (ts, list) in cpu {
        match frames.binary_search_by_key(&ts, |f| f.ts_ms) {
            Ok(i) => frames[i].cpu = Some(list),
            Err(i) => frames.insert(
                i,
                SessionFrame { ts_ms: ts, upsert: vec![], gone: vec![], evict_s: 0.0, archive_ready: 0.0, run_queue: 0.0, cpu: Some(list) },
            ),
        }
    }
}

pub fn frames_from_segments(start_ms: i64, end_ms: i64, mut segs: Vec<Segment>) -> Vec<SessionFrame> {
    segs.retain(|s| s.start_ms < end_ms && s.end_ms > start_ms);
    segs.sort_by_key(|s| (s.start_ms, s.st.pid));
    let starts: HashSet<(i32, i64)> = segs.iter().map(|s| (s.st.pid, s.start_ms)).collect();
    let mut at: BTreeMap<i64, (Vec<SessionState>, Vec<i32>)> = BTreeMap::new();
    at.insert(start_ms, (vec![], vec![]));
    for s in &segs {
        let t = s.start_ms.max(start_ms);
        at.entry(t).or_default().0.push(s.st.clone());
        if s.end_ms < end_ms && !starts.contains(&(s.st.pid, s.end_ms)) {
            at.entry(s.end_ms).or_default().1.push(s.st.pid);
        }
    }
    at.into_iter()
        .map(|(ts_ms, (upsert, gone))| SessionFrame { ts_ms, upsert, gone, evict_s: 0.0, archive_ready: 0.0, run_queue: 0.0, cpu: None })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(pid: i32, node: &str) -> SessionState {
        SessionState {
            pid,
            app: "a".into(),
            kind: "client".into(),
            node: node.into(),
            ev: String::new(),
            act: true,
            itx: false,
            blk: vec![],
            q: None,
            ..Default::default()
        }
    }

    #[test]
    fn mapping() {
        assert_eq!(map_node("client backend", "active", "Lock", "transactionid").0, "c.row");
        assert_eq!(map_node("client backend", "active", "IO", "WalSync").0, "d.wsync");
        assert_eq!(map_node("client backend", "active", "LWLock", "WALInsert").0, "m.walbuf");
        assert_eq!(map_node("client backend", "active", "IO", "AioIoCompletion").0, "s.aio");
        assert_eq!(map_node("client backend", "active", "IO", "BufFileWrite").0, "q.temp");
        assert_eq!(map_node("client backend", "active", "IO", "BuffileRead").0, "q.temp");
        assert_eq!(map_node("client backend", "active", "Client", "SslOpenServer").0, "cl.auth");
        assert_eq!(map_node("client backend", "active", "IPC", "BgworkerStartup").0, "q.par");
        assert_eq!(map_node("client backend", "active", "LWLock", "XactSLRU").0, "m.slru");
        let (n, _, act, itx) = map_node("client backend", "active", "", "");
        assert_eq!((n.as_str(), act, itx), ("q.exec", true, false));
        let (n, _, act, itx) = map_node("client backend", "idle", "Client", "ClientRead");
        assert_eq!((n.as_str(), act, itx), ("cl.read", false, false));
        let (n, _, act, itx) = map_node("client backend", "idle in transaction", "Client", "ClientRead");
        assert_eq!((n.as_str(), act, itx), ("cl.read", false, true));
        let (n, _, act, _) = map_node("checkpointer", "", "Activity", "CheckpointerMain");
        assert_eq!((n.as_str(), act), ("b.ckpt", false));
        let (n, _, act, _) = map_node("checkpointer", "", "IO", "DataFileSync");
        assert_eq!((n.as_str(), act), ("s.sync", true));
        assert_eq!(map_node("autovacuum worker", "", "Timeout", "VacuumDelay").0, "b.av");
        // No rule: a client gets an auto node, a background process stays on its own node.
        let (n, ev, act, _) = map_node("client backend", "active", "Timeout", "PgSleep");
        assert_eq!((n.as_str(), ev.as_str(), act), ("auto.Timeout.PgSleep", "Timeout:PgSleep", true));
        assert_eq!(map_node("checkpointer", "", "IO", "ControlFileWrite").0, "b.ckpt");
        assert_eq!(map_node("walsender", "active", "Client", "WalSenderWaitForWal").0, "b.wsnd");
    }

    #[test]
    fn deltas_and_history() {
        let mut t = SessionTracker::new(1_000);
        let f = t.update(0, vec![st(1, "q.exec"), st(2, "cl.read")], Env::default(), None);
        assert_eq!(f.upsert.len(), 2);
        let f = t.update(250, vec![st(1, "q.exec"), st(2, "c.row")], Env::default(), None);
        assert_eq!(f.upsert, vec![st(2, "c.row")]);
        let f = t.update(500, vec![st(2, "c.row")], Env::default(), None);
        assert!(f.upsert.is_empty());
        assert_eq!(f.gone, vec![1]);
        t.update(1_600, vec![st(2, "c.row"), st(3, "q.exec")], Env::default(), None);
        // Frames older than 1 s folded into the base: pid 2 at c.row; pid 1 gone.
        let h = t.history();
        let base = &h[0];
        assert_eq!(base.upsert, vec![st(2, "c.row")]);
        assert_eq!(h.last().unwrap().upsert, vec![st(3, "q.exec")]);
    }

    #[test]
    fn segments_roundtrip() {
        let mut log = SegmentLog::default();
        let mut t = SessionTracker::new(60_000);
        for f in [
            t.update(1_000, vec![st(1, "q.exec"), st(2, "cl.read")], Env::default(), None),
            t.update(1_200, vec![st(1, "c.row"), st(2, "cl.read")], Env::default(), None),
            t.update(1_500, vec![st(2, "cl.read")], Env::default(), None),
            t.update(2_000, vec![st(2, "q.exec"), st(3, "s.read")], Env::default(), None),
        ] {
            log.apply(&f);
        }
        let mut segs = log.take_closed();
        assert_eq!(segs.len(), 3); // 1 q.exec, 1 c.row, 2 cl.read
        segs.extend(log.open_until(2_500));
        // Replay [1100, 2400): pid 1 at q.exec then c.row then gone; pid 2 idle then q.exec; pid 3 appears.
        let fr = frames_from_segments(1_100, 2_400, segs);
        assert_eq!(fr[0].ts_ms, 1_100);
        assert_eq!(fr[0].upsert, vec![st(1, "q.exec"), st(2, "cl.read")]);
        assert_eq!(fr[1].ts_ms, 1_200);
        assert_eq!(fr[1].upsert, vec![st(1, "c.row")]);
        assert_eq!(fr[2].ts_ms, 1_500);
        assert_eq!(fr[2].gone, vec![1]);
        assert_eq!(fr[3].ts_ms, 2_000);
        assert_eq!(fr[3].upsert, vec![st(2, "q.exec"), st(3, "s.read")]);
        assert_eq!(fr.len(), 4);
    }

    #[test]
    fn fusion_states() {
        let f = Fusion::new(99, 1_000);
        let mut raw = HashMap::new();
        raw.insert(5, Raw { wt: "Client".into(), we: "ClientRead".into(), client: true, in_tx: true });
        raw.insert(6, Raw { wt: String::new(), we: String::new(), client: true, in_tx: true });
        raw.insert(7, Raw { wt: "Activity".into(), we: "CheckpointerMain".into(), client: false, in_tx: false });
        let mut fm = f;
        fm.meta.insert(7, Meta { app: "checkpointer".into(), bt: "checkpointer".into(), ..Default::default() });
        let out = fm.build(&raw);
        assert_eq!(out[0].node, "cl.read");
        assert!(out[0].itx && !out[0].act);
        assert_eq!(out[1].node, "q.exec");
        assert!(out[1].act);
        assert_eq!(out[2].node, "b.ckpt");
        assert_eq!(out[2].kind, "checkpointer");
    }
}
