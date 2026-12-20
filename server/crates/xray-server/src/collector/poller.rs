use crate::collector::drilldown::fetch_node_drilldown;
use crate::collector::pgconn::{self, PgTarget};
use crate::collector::session_trace::trace_single_session;
use crate::collector::sessions::{self, Env, Fusion};
use crate::collector::settings::fetch_pg_caps;
use crate::engine::topology::build_topology;
use crate::state::{Event, Shared};
use crate::tf;
use std::sync::Arc;
use tokio::time::{interval, Duration, MissedTickBehavior};
use tokio_postgres::Client;
use tracing::{info, warn};
use xray_protocol::{MetricId, PollIntervalsConfig, METRIC_DIM};

/// How long rollups are kept (Pro). Older rows are deleted once an hour.
#[derive(Clone, Copy, Debug)]
pub struct Retention {
    pub days_5s: i64,
    pub days_1m: i64,
    pub days_10m: i64,
    /// Session state segments (replay of past periods) are large: kept in hours.
    pub hours_sessions: i64,
}

impl Retention {
    pub fn from_env() -> Self {
        use crate::config::*;
        Self {
            days_5s: RET_5S_DAYS.get(),
            days_1m: RET_1M_DAYS.get(),
            days_10m: RET_10M_DAYS.get(),
            hours_sessions: RET_SESSIONS_HOURS.get(),
        }
    }
}

/// Drains the extension's ring into the engine, stores rollups (Pro) and fetches what viewers
/// asked for. PG_DSN unset: demo mode with synthetic data. PG_DSN set: real data only; if the
/// database is unreachable the screen says so and never shows synthetic values.
pub async fn run_collector(shared: Arc<Shared>, pg: Option<PgTarget>, poll_ms: u64, retention: Retention) {
    let mut tick_timer = interval(Duration::from_millis(poll_ms));
    tick_timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_seq_id: i64 = 0;
    let mut epoch_ms: i64 = 0;
    let mut lost_frames: u64 = 0;
    let mut tick_count: u64 = 0;
    let mut last_rollup_5s_ms: i64 = 0;
    let mut last_rollup_1m_ms: i64 = 0;
    let mut last_rollup_10m_ms: i64 = 0;
    let mut last_retention_ms: i64 = 0;
    let mut synth_cum = vec![0.0f64; METRIC_DIM];

    let synthetic = pg.is_none();
    if synthetic {
        info!("PG_DSN not set; running in synthetic demo mode");
    }
    let mut pg_client: Option<Client> = None;
    // The extension's session sampler; None until connected.
    let mut fusion: Option<Fusion> = None;
    let mut fusion_supported = true;
    // The extension's metric ring. Without the extension (managed services), the same metrics are
    // read with SQL (sqlframes.rs) so the judgment, incidents and alerts still work.
    let mut drain_supported = true;
    let mut sql_frames: Option<crate::collector::sqlframes::SqlFrames> = None;
    // Execution plans from the extension (Pro). Off after "function does not exist" until the
    // extension changes or the connection is made again.
    let mut plans_supported = true;
    // The installed extension (oid and version), re-read once a minute: when it changes (installed
    // after the server connected, upgraded, or created again), the functions marked missing above
    // are tried again.
    let mut ext_seen: Option<Option<String>> = None;
    let mut last_ext_check_ms: i64 = 0;
    let mut last_seg_flush_ms: i64 = 0;
    let mut last_license_ms: i64 = 0;
    let mut last_rollback_warn_ms: i64 = 0;
    // Polls run 4 times a second: the same failure is logged once a minute, not 240 times.
    let mut quiet = Quiet::default();
    let mut last_connect_attempt_ms: i64 = 0;
    let mut health = crate::collector::health::HealthCollector::default();
    let mut last_health_ms: i64 = 0;
    let mut host = crate::collector::host::HostCollector::default();
    let mut last_host_ms: i64 = 0;

    loop {
        tokio::select! {
            _ = shared.refresh_settings.notified() => {
                if let Some(client) = &pg_client {
                    refresh_caps(&shared, client).await;
                }
            }
            _ = tick_timer.tick() => {
                tick_count += 1;
                let now_ms = current_unix_ms();

                if let Some(target) = &pg {
                    if pg_client.as_ref().is_some_and(|c| c.is_closed()) {
                        pg_client = None;
                    }
                    if pg_client.is_none() && now_ms - last_connect_attempt_ms >= 2_000 {
                        last_connect_attempt_ms = now_ms;
                        match pgconn::connect(target).await {
                            Ok(client) => {
                                info!("connected to PostgreSQL");
                                refresh_caps(&shared, &client).await;
                                let me: i32 = client.query_one("SELECT pg_backend_pid()", &[]).await.map(|r| r.get(0)).unwrap_or(0);
                                fusion = Some(Fusion::new(me, crate::config::META_MS.get()));
                                fusion_supported = true;
                                drain_supported = true;
                                sql_frames = None;
                                plans_supported = true;
                                host.retry();
                                ext_seen = Some(crate::collector::settings::ext_identity(&client).await);
                                last_ext_check_ms = now_ms;
                                last_license_ms = 0;
                                pg_client = Some(client);
                            }
                            Err(e) => warn!("cannot connect to PostgreSQL: {e:#}"),
                        }
                    }
                    shared.set_pg_up(pg_client.is_some());
                }

                let mut lost_connection = false;
                if let Some(client) = &pg_client {
                    if now_ms - last_ext_check_ms >= 60_000 {
                        last_ext_check_ms = now_ms;
                        let v = crate::collector::settings::ext_identity(client).await;
                        if ext_seen.as_ref().is_some_and(|old| *old != v) {
                            info!("collector extension changed ({}): trying its functions again", v.as_deref().unwrap_or("missing"));
                            let me: i32 = client.query_one("SELECT pg_backend_pid()", &[]).await.map(|r| r.get(0)).unwrap_or(0);
                            fusion = Some(Fusion::new(me, crate::config::META_MS.get()));
                            fusion_supported = true;
                            drain_supported = true;
                            sql_frames = None;
                            plans_supported = true;
                            host.retry();
                            refresh_caps(&shared, client).await;
                        }
                        ext_seen = Some(v);
                    }
                    // Licence time: the database clock, never moved back (see license.rs). Every 10 minutes.
                    if shared.licence.is_some() && now_ms - last_license_ms >= 600_000 {
                        last_license_ms = now_ms;
                        check_license(&shared, client, now_ms, &mut last_rollback_warn_ms).await;
                    }
                    let drained = if drain_supported {
                        client
                            .query(
                                "SELECT epoch_ms, seq_id, ts_ms, tier, vals FROM xray_drain($1, $2)",
                                &[&epoch_ms, &last_seq_id],
                            )
                            .await
                    } else {
                        Ok(vec![])
                    };
                    match drained {
                        Ok(rows) => {
                            *shared.collect_error.lock().unwrap() = None;
                            let mut eng = shared.engine.lock().unwrap();
                            for row in rows {
                                let ep: i64 = row.get(0);
                                let seq: i64 = row.get(1);
                                if ep != epoch_ms {
                                    // PostgreSQL restarted: sequence numbers and counters start over.
                                    if epoch_ms != 0 {
                                        warn!("collector epoch changed ({epoch_ms} -> {ep}); resetting counter baselines");
                                    }
                                    eng.reset_counters();
                                    epoch_ms = ep;
                                } else if seq > last_seq_id + 1 && last_seq_id > 0 {
                                    lost_frames += (seq - last_seq_id - 1) as u64;
                                }
                                let ts: i64 = row.get(2);
                                let tier: i16 = row.get(3);
                                let mut vals: Vec<f64> = row.get(4);
                                // An older extension sends fewer metrics (the newer ones read as 0).
                                if vals.len() <= METRIC_DIM && vals.len() >= 37 {
                                    vals.resize(METRIC_DIM, 0.0);
                                    eng.push_raw_tick(ts, tier as u8, &vals);
                                }
                                last_seq_id = seq;
                            }
                        }
                        Err(e) if e.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_FUNCTION) => {
                            info!("pg_xray is not installed: reading metrics with SQL instead (no planner, execution or host CPU figures)");
                            drain_supported = false;
                            *shared.collect_error.lock().unwrap() = None;
                            shared.engine.lock().unwrap().reset_counters();
                        }
                        Err(e) => {
                            quiet.warn(now_ms, "xray_drain", &e);
                            *shared.collect_error.lock().unwrap() = Some(pg_msg(&e));
                            lost_connection = client.is_closed();
                        }
                    }
                    if !drain_supported && !lost_connection {
                        if sql_frames.is_none() {
                            sql_frames = Some(crate::collector::sqlframes::SqlFrames::new(client).await);
                        }
                        let sf = sql_frames.as_mut().expect("just made");
                        match sf.frame(client, now_ms).await {
                            Ok((tier, vals)) => {
                                *shared.collect_error.lock().unwrap() = None;
                                shared.engine.lock().unwrap().push_raw_tick(now_ms, tier, &vals);
                            }
                            Err(e) => {
                                quiet.warn(now_ms, "metric sample", &e);
                                *shared.collect_error.lock().unwrap() = Some(pg_msg(&e));
                                lost_connection = client.is_closed();
                            }
                        }
                    }

                    // Engine-map sessions, always: incidents and alerts need the blocking session even
                    // when nobody is watching (one ring read per poll).
                    if !lost_connection {
                        let env = {
                            let e = shared.engine.lock().unwrap();
                            Env {
                                evict_s: e.latest(MetricId::BufferEvictions),
                                archive_ready: e.latest(MetricId::ArchiveReadyCount),
                                run_queue: e.latest(MetricId::OsRunQueue),
                            }
                        };
                        match (fusion_supported, fusion.as_mut()) {
                            (true, Some(fu)) => match fu.poll(client, now_ms).await {
                                Ok(moments) => {
                                    // The CPU reading rides on the newest moment.
                                    let mut cpu = fu.poll_cpu(client, now_ms).await;
                                    let n = moments.len();
                                    for (i, (ts, states)) in moments.into_iter().enumerate() {
                                        let c = if i + 1 == n { cpu.take() } else { None };
                                        shared.ingest_sessions(ts, states, env, c);
                                    }
                                }
                                Err(e) if e.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_FUNCTION) => {
                                    info!("pg_xray is not installed: sampling pg_stat_activity every tick instead");
                                    fusion_supported = false;
                                }
                                Err(e) => quiet.warn(now_ms, "session drain", &e),
                            },
                            _ => match sessions::sample(client).await {
                                Ok(sample) => {
                                    shared.ingest_sessions(now_ms, sample, env, None);
                                }
                                Err(e) => quiet.warn(now_ms, "session sample", &e),
                            },
                        }
                        shared.publish_flow();
                    }

                    for pid in shared.traced_pids() {
                        if let Ok(Some(trace)) = trace_single_session(client, pid, now_ms).await {
                            let _ = shared.events.send(Event::Trace(trace));
                        }
                    }

                    // Plans of long-running statements, once a second (Pro; Free leaves the
                    // extension's ring to overwrite itself).
                    if tick_count.is_multiple_of(4)
                        && plans_supported
                        && !lost_connection
                        && shared.pro_store().is_some()
                        && shared.collect_error.lock().unwrap().is_none()
                    {
                        match poll_plans(&shared, client, now_ms).await {
                            Ok(()) => {}
                            Err(e) if e.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_FUNCTION) => {
                                info!("pg_xray is not installed: no execution plans");
                                plans_supported = false;
                            }
                            Err(e) => quiet.warn(now_ms, "plan poll", &e),
                        }
                    }

                    // Drilldowns for expanded nodes, once a second.
                    if tick_count.is_multiple_of(4) {
                        for node_id in shared.subscribed_nodes() {
                            if let Ok(rows) = fetch_node_drilldown(client, &shared, &node_id).await {
                                let _ = shared.events.send(Event::Drilldown { node_id, ts_ms: now_ms, rows });
                            }
                        }
                    }
                } else if synthetic {
                    let v = generate_synthetic_tick(tick_count, &mut synth_cum);
                    shared.engine.lock().unwrap().push_raw_tick(now_ms, 3, &v);
                }
                if lost_connection || (pg_client.is_none() && !synthetic) {
                    if lost_connection {
                        pg_client = None;
                        shared.set_pg_up(false);
                    }
                    // Sessions of an unreachable database are unknown, not frozen in their last state.
                    let cleared = shared.sessions.lock().unwrap().clear_sessions(now_ms);
                    if let Some(frame) = cleared {
                        shared.publish_sessions(frame);
                    }
                    fusion = None;
                    sql_frames = None;
                }

                if let Some(store) = shared.pro_store() {
                    // Store only live data: while disconnected the ring still holds the last frames.
                    let live = shared.engine.lock().unwrap().newest_ts().is_some_and(|t| now_ms - t < 3_000);
                    if live && now_ms - last_rollup_5s_ms >= 5_000 {
                        last_rollup_5s_ms = now_ms;
                        let pair = shared.engine.lock().unwrap().build_rollup_pair(5_000);
                        if let Some((avg_v, max_v)) = pair {
                            let _ = store.lock().unwrap().insert_rollup_5s(now_ms, &avg_v, &max_v);
                        }
                    }
                    if now_ms - last_rollup_1m_ms >= 60_000 {
                        last_rollup_1m_ms = now_ms;
                        let _ = store.lock().unwrap().promote_5s_to_1m(now_ms);
                    }
                    if now_ms - last_rollup_10m_ms >= 600_000 {
                        last_rollup_10m_ms = now_ms;
                        let _ = store.lock().unwrap().promote_1m_to_10m(now_ms);
                    }
                    if now_ms - last_seg_flush_ms >= 5_000 {
                        last_seg_flush_ms = now_ms;
                        if let Err(e) = shared.flush_segments() {
                            warn!("storing session segments failed: {e}");
                        }
                    }
                    if now_ms - last_retention_ms >= 3_600_000 {
                        last_retention_ms = now_ms;
                        match store.lock().unwrap().apply_retention(now_ms, retention.days_5s, retention.days_1m, retention.days_10m) {
                            Ok(n) if n > 0 => info!("retention: deleted {n} old rollup rows"),
                            Ok(_) => {}
                            Err(e) => warn!("retention failed: {e}"),
                        }
                        let cutoff = now_ms - retention.hours_sessions * 3_600_000;
                        match store.lock().unwrap().delete_segments_before(cutoff) {
                            Ok(n) if n > 0 => info!("retention: deleted {n} old session segments"),
                            Ok(_) => {}
                            Err(e) => warn!("session retention failed: {e}"),
                        }
                    }
                }

                // Wraparound, slots, replication, SLRU: every 10 s.
                if now_ms - last_health_ms >= crate::collector::health::HEALTH_MS {
                    if let Some(client) = &pg_client {
                        last_health_ms = now_ms;
                        let h = health.read(client).await;
                        shared.publish_health(h);
                    }
                }

                // Host CPU, memory and storage: every 5 s.
                if now_ms - last_host_ms >= crate::collector::host::HOST_MS {
                    if let Some(client) = &pg_client {
                        last_host_ms = now_ms;
                        let h = host.read(client, now_ms).await;
                        shared.publish_host(h);
                    }
                }

                // Pro user rules: every 5 s.
                if tick_count.is_multiple_of(20) && pg.is_some() {
                    shared.evaluate_rules(now_ms);
                }

                // Incidents: judged once a second, whether or not anyone is watching; and whether
                // the database itself can be reached.
                if tick_count.is_multiple_of(4) && pg.is_some() {
                    shared.judge_incidents(now_ms);
                    shared.check_reachability(now_ms);
                }
                let _ = shared.events.send(Event::Tick { now_ms, dropped_frames: lost_frames });
            }
        }
    }
}

const CLOCK_SQL: &str = "SELECT (extract(epoch FROM now()) * 1000)::bigint,
    coalesce((extract(epoch FROM greatest(
        pg_postmaster_start_time(),
        (SELECT stats_reset FROM pg_stat_bgwriter), (SELECT stats_reset FROM pg_stat_checkpointer),
        (SELECT stats_reset FROM pg_stat_wal), (SELECT max(stats_reset) FROM pg_stat_io),
        (SELECT greatest(stats_reset, last_archived_time, last_failed_time) FROM pg_stat_archiver)
    )) * 1000)::bigint, 0)";

async fn check_license(shared: &Shared, client: &Client, now_ms: i64, last_warn_ms: &mut i64) {
    let Some(licence) = shared.licence.as_ref() else { return };
    // PostgreSQL 15-16 have no pg_stat_checkpointer, 15 no pg_stat_io: then without those.
    let row = match client.query_one(CLOCK_SQL, &[]).await {
        Ok(r) => Ok(r),
        Err(e) if e.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_TABLE) => {
            let sql = CLOCK_SQL
                .replace("(SELECT stats_reset FROM pg_stat_checkpointer),", "")
                .replace(", (SELECT max(stats_reset) FROM pg_stat_io)", "");
            client.query_one(sql.as_str(), &[]).await
        }
        Err(e) => Err(e),
    };
    let row = match row {
        Ok(r) => r,
        Err(e) => {
            warn!("cannot read the database clock for the licence: {e}");
            return;
        }
    };
    let db_now: i64 = row.get(0);
    let mut evidence = vec![row.get::<_, i64>(1)];
    // The latest time the extension has seen, kept in $PGDATA.
    if let Ok(r) = client.query_one("SELECT clock_high_water_ms FROM xray_status()", &[]).await {
        evidence.push(r.get(0));
    }
    if let Some(store) = &shared.store {
        if let Ok(t) = store.lock().unwrap().latest_ts() {
            evidence.push(t);
        }
    }
    let obs = licence.observe(db_now, &evidence);
    if obs.behind_ms >= licence.rollback_warn_ms() && now_ms - *last_warn_ms >= 3_600_000 {
        *last_warn_ms = now_ms;
        let days = obs.behind_ms as f64 / 86_400_000.0;
        warn!("the database clock is {days:.1} day(s) behind the latest time already seen; the licence is judged by the latest time");
        let _ = shared
            .events
            .send(Event::Notice { level: "error".into(), message: tf!("poller.check_license", days = format!("{:.1}", days)) });
    }
    if let Some((edition, why)) = obs.changed {
        warn!("licence: {why}");
        let _ = shared.events.send(Event::Notice {
            level: if edition == xray_protocol::Edition::Pro { "info".into() } else { "error".into() },
            message: tf!("poller.check_license_2", why = why),
        });
    }
}

async fn refresh_caps(shared: &Shared, client: &Client) {
    if let Ok(caps) = fetch_pg_caps(client).await {
        let topo = build_topology(shared.edition(), &PollIntervalsConfig::default(), &caps);
        *shared.topology.lock().unwrap() = topo.clone();
        shared.engine.lock().unwrap().update_caps(&caps);
        let _ = shared.events.send(Event::Topology(topo));
        let features = super::settings::fetch_features(client).await;
        shared.update_catalog(&caps, features);
    }
}

fn generate_synthetic_tick(t: u64, cum: &mut [f64]) -> Vec<f64> {
    let mut v = vec![0.0f64; METRIC_DIM];
    let wave = ((t as f64) * 0.15).sin() * 0.5 + 0.5;
    let spike = if t.is_multiple_of(37) { 1.0 } else { 0.0 };

    v[MetricId::ConnTotal as usize] = 85.0 + wave * 30.0;
    v[MetricId::ConnActive as usize] = 10.0 + wave * 8.0;
    v[MetricId::ConnIdleInTx as usize] = 2.0 + spike * 12.0;
    v[MetricId::CpuActiveRunning as usize] = 3.5 + wave * 3.0;
    v[MetricId::ParallelWorkersActive as usize] = 2.0;
    v[MetricId::AioInflight as usize] = 8.0 + wave * 18.0;
    v[MetricId::WaitDataFileIo as usize] = 6.0 + wave * 9.0;
    v[MetricId::WaitWalSync as usize] = 1.5 + spike * 8.5;
    v[MetricId::WaitLock as usize] = 1.0 + spike * 7.0;
    v[MetricId::WaitLwLock as usize] = 2.0 + spike * 8.0;
    v[MetricId::AutovacuumWorkers as usize] = 1.0;

    cum[MetricId::BufferEvictions as usize] += 400.0 + wave * 800.0;
    cum[MetricId::TempBytes as usize] += 3_000_000.0 + wave * 6_000_000.0;
    cum[MetricId::WalBytes as usize] += 2_000_000.0 + wave * 4_000_000.0;
    cum[MetricId::WalFpi as usize] += 50.0 + spike * 300.0;
    cum[MetricId::PlanTimeMs as usize] += 30.0 + wave * 60.0;
    cum[MetricId::ParseTimeMs as usize] += 8.0 + wave * 12.0;
    cum[MetricId::PgssJitTimeMs as usize] += 5.0 + spike * 40.0;
    cum[MetricId::SlruMiss as usize] += 15.0 + wave * 40.0;
    cum[MetricId::CheckpointReq as usize] += if t.is_multiple_of(80) { 1.0 } else { 0.0 };
    cum[MetricId::VacuumTimeMs as usize] += 20.0 + wave * 50.0;

    for i in 0..METRIC_DIM {
        if xray_protocol::IS_COUNTER[i] {
            v[i] = cum[i];
        }
    }
    v
}

fn current_unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The database's own message ("pg_xray must be loaded via shared_preload_libraries"), not
/// tokio-postgres's bare "db error".
pub fn pg_msg(e: &tokio_postgres::Error) -> String {
    match e.as_db_error() {
        Some(d) => format!("{}: {}", d.code().code(), d.message()),
        None => format!("{e:#}"),
    }
}

/// Logs a repeating failure when its message changes, and otherwise once a minute.
#[derive(Default)]
struct Quiet {
    last: std::collections::HashMap<&'static str, (String, i64, u64)>,
}

impl Quiet {
    fn warn(&mut self, now_ms: i64, what: &'static str, e: &tokio_postgres::Error) {
        let msg = pg_msg(e);
        let ent = self.last.entry(what).or_insert((String::new(), i64::MIN / 2, 0));
        if ent.0 != msg || now_ms - ent.1 >= 60_000 {
            let again = if ent.0 == msg && ent.2 > 0 { format!(" ({} more since the last report)", ent.2) } else { String::new() };
            warn!("{what} failed: {msg}{again}");
            *ent = (msg, now_ms, 0);
        } else {
            ent.2 += 1;
        }
    }
}

/// One plan poll: what runs now, and plan texts published since the last poll.
async fn poll_plans(shared: &Shared, client: &tokio_postgres::Client, now_ms: i64) -> Result<(), tokio_postgres::Error> {
    use crate::plans::{Cur, Text};
    let cur: Vec<Cur> = client
        .query("SELECT pid, plan_hash, query_id, start_ms FROM xray_plan_current()", &[])
        .await?
        .iter()
        .map(|r| Cur { pid: r.get(0), hash: r.get(1), query_id: r.get(2), start_ms: r.get(3) })
        .collect();
    let (epoch, seq) = {
        let t = shared.plans.lock().unwrap();
        (t.epoch_ms, t.last_seq)
    };
    let rows = client
        .query(
            "SELECT epoch_ms, seq, ts_ms, plan_hash, query_id, analyzed, duration_ms, plan FROM xray_plan_drain($1, $2)",
            &[&epoch, &seq],
        )
        .await?;
    let mut texts = Vec::with_capacity(rows.len());
    {
        let mut t = shared.plans.lock().unwrap();
        for r in &rows {
            t.epoch_ms = r.get(0);
            t.last_seq = t.last_seq.max(r.get(1));
            if r.get::<_, i64>(0) != epoch {
                t.last_seq = r.get(1);
            }
            texts.push(Text { ts_ms: r.get(2), hash: r.get(3), query_id: r.get(4), analyzed: r.get(5), duration_ms: r.get(6), text: r.get(7) });
        }
    }
    let ingest = {
        let shared_cur = cur;
        move || shared.ingest_plans(now_ms, shared_cur, texts)
    };
    if ingest() {
        client.execute("SELECT xray_plan_forget()", &[]).await?;
    }
    Ok(())
}
