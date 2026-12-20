//! Metric frames without the extension (managed services such as RDS, Aurora or Cloud SQL,
//! where pg_xray cannot be installed): the same metrics the extension's collector reads with SQL,
//! read from this server's own connection, so the engine judges and incidents and alerts work.
//!
//! What only the extension can measure stays at zero: planner, parse and execution hooks, and the
//! host's CPU and run queue from /proc. The engine treats a zero counter as a zero rate.
//!
//! The statements are the extension's (extension/crates/pg_xray/src/lib.rs `collect`), chosen by
//! the server version instead of at compile time. Each statement is read on its own: one that
//! fails (a view the monitoring role may not read on a managed service) keeps its metrics'
//! previous values, as in the extension.

use tokio_postgres::Client;
use xray_protocol::{MetricId, METRIC_DIM};

/// Counters of tier 2 are re-read every 2 s and tier 3 every 10 s, as the extension's defaults.
const TIER2_MS: i64 = 2_000;
const TIER3_MS: i64 = 10_000;

/// Sessions by what they do now: the extension's SQL_ACTIVITY.
const SQL_ACTIVITY: &str = "SELECT
    count(*) FILTER (WHERE backend_type = 'client backend')::float8,
    count(*) FILTER (WHERE backend_type = 'client backend' AND state = 'active')::float8,
    count(*) FILTER (WHERE backend_type = 'client backend' AND state IN ('idle in transaction', 'idle in transaction (aborted)')
                       AND state_change < clock_timestamp() - interval '1 second')::float8,
    count(*) FILTER (WHERE backend_type = 'client backend' AND state = 'active' AND wait_event_type = 'Client')::float8,
    count(*) FILTER (WHERE state = 'active' AND wait_event IS NULL)::float8,
    count(*) FILTER (WHERE backend_type = 'parallel worker' AND state = 'active')::float8,
    count(*) FILTER (WHERE wait_event_type = 'IO' AND (wait_event LIKE 'DataFile%' OR wait_event LIKE 'AioIo%'))::float8,
    count(*) FILTER (WHERE (wait_event_type = 'IO' AND lower(wait_event) IN ('walsync', 'walwrite'))
                        OR (wait_event_type = 'LWLock' AND wait_event IN ('WALWrite', 'WALInsert')))::float8,
    count(*) FILTER (WHERE wait_event_type = 'IPC' AND wait_event = 'SyncRep')::float8,
    count(*) FILTER (WHERE wait_event_type = 'Lock')::float8,
    count(*) FILTER (WHERE wait_event_type = 'LWLock' AND wait_event NOT IN ('WALWrite', 'WALInsert'))::float8,
    count(*) FILTER (WHERE wait_event_type = 'BufferPin')::float8,
    count(*) FILTER (WHERE backend_type = 'autovacuum worker')::float8,
    count(*) FILTER (WHERE wait_event_type = 'IO' AND lower(wait_event) LIKE 'buffile%')::float8,
    count(*) FILTER (WHERE state = 'active'
                       AND backend_type IN ('client backend', 'parallel worker', 'autovacuum worker')
                       AND ((wait_event_type = 'IO' AND wait_event NOT LIKE 'DataFile%' AND wait_event NOT LIKE 'AioIo%'
                             AND lower(wait_event) NOT IN ('walsync', 'walwrite') AND lower(wait_event) NOT LIKE 'buffile%')
                         OR (wait_event_type = 'IPC' AND wait_event <> 'SyncRep'
                             AND wait_event NOT LIKE 'Hash%' AND wait_event NOT LIKE 'MessageQueue%' AND wait_event NOT LIKE 'BgWorker%'
                             AND wait_event NOT IN ('ExecuteGather', 'ParallelFinish', 'ParallelBitmapScan', 'ParallelCreateIndexScan'))
                         OR wait_event_type = 'Extension'))::float8
 FROM pg_stat_activity
 WHERE pid <> pg_backend_pid()";

const ACTIVITY_TARGETS: [MetricId; 15] = [
    MetricId::ConnTotal,
    MetricId::ConnActive,
    MetricId::ConnIdleInTx,
    MetricId::WaitClient,
    MetricId::CpuActiveRunning,
    MetricId::ParallelWorkersActive,
    MetricId::WaitDataFileIo,
    MetricId::WaitWalSync,
    MetricId::WaitSyncRep,
    MetricId::WaitLock,
    MetricId::WaitLwLock,
    MetricId::WaitBufferPin,
    MetricId::AutovacuumWorkers,
    MetricId::WaitTempIo,
    MetricId::WaitOther,
];

/// Buffer hits, evictions and bytes read and written: pg_stat_io counts bytes from PG 18 and
/// operations of `op_bytes` each in 16 and 17; PG 15 has no pg_stat_io.
fn sql_io(version_num: i32) -> &'static str {
    if version_num >= 180000 {
        "SELECT coalesce(sum(hits), 0)::float8, coalesce(sum(evictions), 0)::float8,
                coalesce(sum(read_bytes), 0)::float8, coalesce(sum(write_bytes), 0)::float8
         FROM pg_stat_io"
    } else if version_num >= 160000 {
        "SELECT coalesce(sum(hits), 0)::float8, coalesce(sum(evictions), 0)::float8,
                coalesce(sum(reads * op_bytes), 0)::float8, coalesce(sum(writes * op_bytes), 0)::float8
         FROM pg_stat_io"
    } else {
        "SELECT (SELECT coalesce(sum(blks_hit), 0) FROM pg_stat_database)::float8,
                (SELECT buffers_backend FROM pg_stat_bgwriter)::float8,
                (SELECT coalesce(sum(blks_read), 0) FROM pg_stat_database)::float8 * current_setting('block_size')::float8,
                (SELECT buffers_checkpoint + buffers_clean + buffers_backend FROM pg_stat_bgwriter)::float8 * current_setting('block_size')::float8"
    }
}

/// The checkpointer got its own view in PG 17.
fn sql_checkpoints(version_num: i32) -> &'static str {
    if version_num >= 170000 {
        "SELECT num_requested::float8, num_timed::float8 FROM pg_stat_checkpointer"
    } else {
        "SELECT checkpoints_req::float8, checkpoints_timed::float8 FROM pg_stat_bgwriter"
    }
}

/// The statements of one frame with the metrics each fills, for a server version and tier.
/// `pgss` is the schema-qualified pg_stat_statements view, when it can be read.
pub fn statements(version_num: i32, tier: u8, pgss: Option<&str>) -> Vec<(String, Vec<MetricId>)> {
    use MetricId::*;
    let mut out: Vec<(String, Vec<MetricId>)> = vec![(SQL_ACTIVITY.into(), ACTIVITY_TARGETS.to_vec())];
    // Asynchronous I/O exists from PG 18.
    if version_num >= 180000 {
        out.push(("SELECT count(*)::float8 FROM pg_aios".into(), vec![AioInflight]));
    }
    out.push(("SELECT count(*)::float8 FROM pg_stat_progress_vacuum".into(), vec![VacuumRunning]));
    if tier >= 2 {
        out.push((sql_io(version_num).into(), vec![BufferHits, BufferEvictions, IoReadBytes, IoWriteBytes]));
        out.push(("SELECT coalesce(sum(temp_bytes), 0)::float8 FROM pg_stat_database".into(), vec![TempBytes]));
        out.push((
            "SELECT wal_bytes::float8, wal_fpi::float8, wal_buffers_full::float8 FROM pg_stat_wal".into(),
            vec![WalBytes, WalFpi, WalBuffersFull],
        ));
        out.push((sql_checkpoints(version_num).into(), vec![CheckpointReq, CheckpointTimed]));
        out.push(("SELECT maxwritten_clean::float8 FROM pg_stat_bgwriter".into(), vec![BgwriterMaxWritten]));
        out.push((
            "SELECT failed_count::float8,
                    (SELECT count(*) FROM pg_ls_archive_statusdir() WHERE name LIKE '%.ready')::float8
             FROM pg_stat_archiver"
                .into(),
            vec![ArchiveFailedCount, ArchiveReadyCount],
        ));
        out.push((
            "SELECT coalesce(max(pg_wal_lsn_diff(sent_lsn, replay_lsn)), 0)::float8 FROM pg_stat_replication".into(),
            vec![ReplLagBytes],
        ));
    }
    if tier >= 3 {
        out.push(("SELECT coalesce(sum(blks_read), 0)::float8 FROM pg_stat_slru".into(), vec![SlruMiss]));
        if let Some(v) = pgss {
            out.push((
                format!(
                    "SELECT coalesce(sum(total_exec_time), 0)::float8,
                            coalesce(sum(jit_generation_time + jit_inlining_time + jit_optimization_time + jit_emission_time), 0)::float8,
                            coalesce(sum(calls), 0)::float8
                     FROM {v}"
                ),
                vec![PgssExecTimeMs, PgssJitTimeMs, PgssCalls],
            ));
        }
    }
    out
}

/// Which counters a frame re-reads, by when each tier was last read.
pub fn tier_due(now_ms: i64, last_t2_ms: Option<i64>, last_t3_ms: Option<i64>) -> u8 {
    if last_t3_ms.is_none_or(|t| now_ms - t >= TIER3_MS) {
        3
    } else if last_t2_ms.is_none_or(|t| now_ms - t >= TIER2_MS) {
        2
    } else {
        1
    }
}

/// The frame source for one connection. Make a new one after reconnecting.
pub struct SqlFrames {
    version_num: i32,
    pgss: Option<String>,
    values: Vec<f64>,
    last_t2_ms: Option<i64>,
    last_t3_ms: Option<i64>,
}

impl SqlFrames {
    pub async fn new(client: &Client) -> Self {
        let version_num =
            client.query_one("SELECT current_setting('server_version_num')::int", &[]).await.map(|r| r.get::<_, i32>(0)).unwrap_or(0);
        // pg_stat_statements, if it is installed and loaded (else its view raises an error).
        let pgss = client
            .query_opt(
                "SELECT quote_ident(n.nspname) || '.pg_stat_statements'
                 FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace
                 WHERE e.extname = 'pg_stat_statements'
                   AND current_setting('shared_preload_libraries') ~ '(^|[ ,])pg_stat_statements($|[ ,])'",
                &[],
            )
            .await
            .ok()
            .flatten()
            .map(|r| r.get::<_, String>(0));
        Self { version_num, pgss, values: vec![0.0; METRIC_DIM], last_t2_ms: None, last_t3_ms: None }
    }

    /// Reads one frame: (tier, values). Err only when the connection itself failed; a statement
    /// that fails otherwise keeps its metrics' previous values.
    pub async fn frame(&mut self, client: &Client, now_ms: i64) -> Result<(u8, Vec<f64>), tokio_postgres::Error> {
        let tier = tier_due(now_ms, self.last_t2_ms, self.last_t3_ms);
        for (sql, targets) in statements(self.version_num, tier, self.pgss.as_deref()) {
            match client.query_opt(sql.as_str(), &[]).await {
                Ok(Some(row)) => {
                    for (i, m) in targets.iter().enumerate() {
                        self.values[*m as usize] = row.try_get::<_, Option<f64>>(i).ok().flatten().unwrap_or(0.0);
                    }
                }
                Ok(None) => {}
                Err(e) if client.is_closed() => return Err(e),
                Err(e) => tracing::debug!("frame statement failed: {e}"),
            }
        }
        if tier >= 2 {
            self.last_t2_ms = Some(now_ms);
        }
        if tier >= 3 {
            self.last_t3_ms = Some(now_ms);
        }
        Ok((tier, self.values.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fills(v: i32, tier: u8) -> Vec<MetricId> {
        statements(v, tier, Some("public.pg_stat_statements")).into_iter().flat_map(|(_, m)| m).collect()
    }

    #[test]
    fn tiers_follow_their_intervals() {
        assert_eq!(tier_due(0, None, None), 3, "first frame reads everything");
        assert_eq!(tier_due(1_000, Some(0), Some(0)), 1);
        assert_eq!(tier_due(2_000, Some(0), Some(0)), 2);
        assert_eq!(tier_due(9_999, Some(7_000), Some(0)), 2);
        assert_eq!(tier_due(9_999, Some(8_000), Some(0)), 1);
        assert_eq!(tier_due(10_000, Some(8_000), Some(0)), 3);
    }

    #[test]
    fn every_metric_is_filled_at_its_own_tier_or_below() {
        for v in [150020, 160016, 170012, 180007, 190000] {
            for tier in 1..=3u8 {
                for m in fills(v, tier) {
                    assert!(
                        xray_protocol::METRIC_TIER[m as usize] <= tier,
                        "{m:?} read on tier {tier} but belongs to tier {}",
                        xray_protocol::METRIC_TIER[m as usize]
                    );
                }
            }
            // At tier 3 every metric that SQL can read is read: what the extension alone measures
            // (hooks, /proc) is all that is left out.
            let all = fills(v, 3);
            for m in [
                MetricId::WaitLock,
                MetricId::CpuActiveRunning,
                MetricId::WalBytes,
                MetricId::CheckpointReq,
                MetricId::PgssCalls,
                MetricId::SlruMiss,
            ] {
                assert!(all.contains(&m), "{m:?} missing for {v}");
            }
            assert_eq!(all.contains(&MetricId::AioInflight), v >= 180000, "pg_aios is PG 18+");
        }
    }

    #[test]
    fn statements_match_the_server_version() {
        let s = |v| statements(v, 2, None).into_iter().map(|(q, _)| q).collect::<Vec<_>>().join("\n");
        assert!(s(150020).contains("buffers_backend") && s(150020).contains("checkpoints_req"));
        assert!(s(160016).contains("op_bytes") && s(160016).contains("checkpoints_req"));
        assert!(s(170012).contains("op_bytes") && s(170012).contains("pg_stat_checkpointer"));
        assert!(s(180007).contains("read_bytes") && s(180007).contains("pg_stat_checkpointer"));
        assert!(!statements(180007, 3, None).iter().any(|(q, _)| q.contains("pg_stat_statements")), "no pgss: not read");
    }

    #[test]
    fn activity_matches_the_extension() {
        // Same statement as the extension's collector, so both modes judge the same sessions alike.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../extension/crates/pg_xray/src/lib.rs");
        let Ok(ext) = std::fs::read_to_string(path) else {
            eprintln!("extension tree not found at {path}: not compared");
            return;
        };
        let start = ext.find("const SQL_ACTIVITY: &str = \"").expect("extension SQL_ACTIVITY") + "const SQL_ACTIVITY: &str = \"".len();
        let body = &ext[start..start + ext[start..].find("\";").unwrap()];
        let norm =
            |s: &str| s.lines().map(|l| l.split("--").next().unwrap().trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        assert_eq!(norm(SQL_ACTIVITY), norm(body));
    }
}
