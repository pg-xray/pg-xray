//! Every database of the cluster, read by one connection at a time.
//!
//! PostgreSQL lets a connection read the catalogs of its own database only, so per-database
//! statistics (tables, indexes, relation names, installed extensions) need a connection to each
//! database. Instead of one connection per database, a single connection visits them in turn
//! (XRAY_DBSTATS_SECS) and is closed after the round: the cluster sees at most one extra backend.
//! Cluster-wide views (pg_stat_database, pg_stat_database_conflicts) come from the first stop.
//!
//! The rounds are kept in memory as a ring bounded by time (XRAY_DBSTATS_KEEP_SECS, 300 s by
//! default) and by size (XRAY_DBSTATS_MAX_KB), whichever is reached first; rates are the
//! difference between the newest and the oldest round kept.

use crate::collector::pgconn::{self, PgTarget};
use crate::state::Shared;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use tokio_postgres::Client;
use tracing::{debug, warn};
use xray_protocol::{FreezeTable, ObjError, ObjRef, SeqStat};

const TOP_TABLES: i64 = 40;
const TOP_INDEXES: i64 = 20;
/// Per database: the oldest tables (freeze age), invalid indexes, the most used sequences.
const TOP_FREEZE: i64 = 10;
const TOP_SEQS: usize = 5;

#[derive(Debug, Clone, Default, Serialize)]
pub struct DbRow {
    pub oid: u32,
    pub name: String,
    pub size_bytes: i64,
    pub backends: i32,
    pub commits: i64,
    pub rollbacks: i64,
    pub blks_read: i64,
    pub blks_hit: i64,
    pub tup_returned: i64,
    pub tup_fetched: i64,
    pub tup_inserted: i64,
    pub tup_updated: i64,
    pub tup_deleted: i64,
    pub conflicts: i64,
    pub temp_files: i64,
    pub temp_bytes: i64,
    pub deadlocks: i64,
    pub checksum_failures: Option<i64>,
    /// Standby only: queries cancelled by recovery, by cause.
    pub conf_lock: i64,
    pub conf_snapshot: i64,
    pub conf_bufferpin: i64,
    pub conf_deadlock: i64,
    pub conf_tablespace: i64,
    /// PG 14+: time sessions spent connected, running statements, idle in a transaction (ms),
    /// and how sessions ended (None before PG 14).
    pub session_time_ms: Option<f64>,
    pub active_time_ms: Option<f64>,
    pub idle_tx_time_ms: Option<f64>,
    pub sessions: Option<i64>,
    pub sessions_abandoned: Option<i64>,
    pub sessions_fatal: Option<i64>,
    pub sessions_killed: Option<i64>,
    pub stats_reset_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TableRow {
    pub relid: u32,
    pub schema: String,
    pub name: String,
    /// relpages × block size (no lock taken; the size as of the last vacuum/analyze).
    pub est_bytes: i64,
    pub seq_scan: i64,
    pub seq_tup_read: i64,
    pub idx_scan: i64,
    pub n_live: i64,
    pub n_dead: i64,
    pub n_mod: i64,
    pub ins: i64,
    pub upd: i64,
    pub del: i64,
    pub last_vacuum_ms: Option<i64>,
    pub last_analyze_ms: Option<i64>,
    pub autovacuum_count: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct IndexRow {
    pub schema: String,
    pub table: String,
    pub name: String,
    pub est_bytes: i64,
    pub idx_scan: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DbDetail {
    pub oid: u32,
    pub name: String,
    pub tables: Vec<TableRow>,
    /// Never-used, non-unique indexes, largest first.
    pub unused_indexes: Vec<IndexRow>,
    pub extensions: Vec<String>,
    pub freeze: Vec<FreezeTable>,
    pub invalid: Vec<ObjRef>,
    pub seqs: Vec<SeqStat>,
    /// Object lists of this database that could not be read.
    pub obj_errors: Vec<ObjError>,
    /// Sequences the account may not read.
    pub seq_unreadable: i64,
    pub error: Option<String>,
    pub read_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Round {
    pub ts_ms: i64,
    pub in_recovery: bool,
    pub dbs: Vec<DbRow>,
    pub detail: Vec<DbDetail>,
    pub took_ms: i64,
}

/// Rounds in memory, and relation names learnt on the way (for lock and vacuum details).
#[derive(Default)]
pub struct DbStats {
    ring: VecDeque<(Round, usize)>,
    bytes: usize,
    names: HashMap<(u32, u32), String>,
    pending: HashSet<(u32, u32)>,
    pub last_error: Option<String>,
}

impl DbStats {
    pub fn push(&mut self, r: Round, keep_ms: i64, max_bytes: usize) {
        for d in &r.detail {
            for t in &d.tables {
                self.names.insert((d.oid, t.relid), format!("{}.{}", t.schema, t.name));
            }
        }
        let size = serde_json::to_vec(&r).map(|v| v.len()).unwrap_or(0);
        let now = r.ts_ms;
        self.bytes += size;
        self.ring.push_back((r, size));
        // Keep at least the newest round, whatever its size.
        while self.ring.len() > 1 && (now - self.ring[0].0.ts_ms > keep_ms || self.bytes > max_bytes) {
            let (_, s) = self.ring.pop_front().unwrap();
            self.bytes -= s;
        }
        if self.names.len() > 50_000 {
            self.names.clear();
        }
    }

    pub fn newest(&self) -> Option<&Round> {
        self.ring.back().map(|x| &x.0)
    }

    pub fn oldest(&self) -> Option<&Round> {
        self.ring.front().map(|x| &x.0)
    }

    pub fn len(&self) -> usize {
        self.ring.len()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// A relation name of another database, if a round has seen it; otherwise asked for next round.
    pub fn name_of(&mut self, db: u32, rel: u32) -> Option<String> {
        let n = self.names.get(&(db, rel)).cloned();
        if n.is_none() && self.pending.len() < 1_000 {
            self.pending.insert((db, rel));
        }
        n
    }

    /// From the newest round, across databases: the 10 oldest tables, every invalid index and
    /// the 10 most used sequences, with the round's time, what could not be read, and how many
    /// sequences the account may not read.
    pub fn objects(&self) -> Objects {
        let Some(r) = self.newest() else { return Default::default() };
        let mut t: Vec<FreezeTable> = r.detail.iter().flat_map(|d| d.freeze.iter().cloned()).collect();
        t.sort_by_key(|x| std::cmp::Reverse(x.xid_age.max(x.mxid_age)));
        t.truncate(TOP_FREEZE as usize);
        let i = r.detail.iter().flat_map(|d| d.invalid.iter().cloned()).collect();
        let mut s: Vec<SeqStat> = r.detail.iter().flat_map(|d| d.seqs.iter().cloned()).collect();
        s.sort_by(|a, b| b.used.total_cmp(&a.used));
        s.truncate(10);
        let errors = r
            .detail
            .iter()
            .flat_map(|d| {
                d.obj_errors.iter().cloned().chain(
                    d.error.as_ref().map(|e| ObjError { database: d.name.clone(), kind: "db".into(), error: e.clone() }),
                )
            })
            .collect();
        let hidden = r.detail.iter().map(|d| d.seq_unreadable).sum();
        (t, i, s, Some(r.ts_ms), errors, hidden)
    }

    fn take_pending(&mut self) -> HashMap<u32, Vec<u32>> {
        let mut m: HashMap<u32, Vec<u32>> = HashMap::new();
        for (d, r) in self.pending.drain() {
            m.entry(d).or_default().push(r);
        }
        m
    }
}

fn to_ms(t: Option<std::time::SystemTime>) -> Option<i64> {
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64)
}

async fn guard(c: &Client) {
    // A monitor must never wait behind the application's locks.
    let _ = c.batch_execute("SET lock_timeout = '500ms'; SET statement_timeout = '10s'").await;
}

async fn cluster(c: &Client) -> anyhow::Result<(bool, Vec<DbRow>)> {
    let rec: bool = c.query_one("SELECT pg_is_in_recovery()", &[]).await?.get(0);
    let rows = c
        .query(
            "SELECT d.oid::bigint, d.datname::text, pg_database_size(d.oid),
                    coalesce(s.numbackends, 0), coalesce(s.xact_commit, 0), coalesce(s.xact_rollback, 0),
                    coalesce(s.blks_read, 0), coalesce(s.blks_hit, 0), coalesce(s.tup_returned, 0), coalesce(s.tup_fetched, 0),
                    coalesce(s.tup_inserted, 0), coalesce(s.tup_updated, 0), coalesce(s.tup_deleted, 0),
                    coalesce(s.conflicts, 0), coalesce(s.temp_files, 0), coalesce(s.temp_bytes, 0), coalesce(s.deadlocks, 0),
                    s.checksum_failures,
                    coalesce(f.confl_lock, 0), coalesce(f.confl_snapshot, 0), coalesce(f.confl_bufferpin, 0),
                    coalesce(f.confl_deadlock, 0), coalesce(f.confl_tablespace, 0),
                    -- PG 14+ columns, read by name so older servers give NULL
                    (to_jsonb(s)->>'session_time')::float8, (to_jsonb(s)->>'active_time')::float8,
                    (to_jsonb(s)->>'idle_in_transaction_time')::float8, (to_jsonb(s)->>'sessions')::bigint,
                    (to_jsonb(s)->>'sessions_abandoned')::bigint, (to_jsonb(s)->>'sessions_fatal')::bigint,
                    (to_jsonb(s)->>'sessions_killed')::bigint,
                    (extract(epoch FROM s.stats_reset) * 1000)::bigint
               FROM pg_database d
               LEFT JOIN pg_stat_database s ON s.datid = d.oid
               LEFT JOIN pg_stat_database_conflicts f ON f.datid = d.oid
              WHERE d.datallowconn AND NOT d.datistemplate
              ORDER BY d.datname",
            &[],
        )
        .await?;
    Ok((
        rec,
        rows.iter()
            .map(|r| DbRow {
                oid: r.get::<_, i64>(0) as u32,
                name: r.get(1),
                size_bytes: r.get(2),
                backends: r.get(3),
                commits: r.get(4),
                rollbacks: r.get(5),
                blks_read: r.get(6),
                blks_hit: r.get(7),
                tup_returned: r.get(8),
                tup_fetched: r.get(9),
                tup_inserted: r.get(10),
                tup_updated: r.get(11),
                tup_deleted: r.get(12),
                conflicts: r.get(13),
                temp_files: r.get(14),
                temp_bytes: r.get(15),
                deadlocks: r.get(16),
                checksum_failures: r.get(17),
                conf_lock: r.get(18),
                conf_snapshot: r.get(19),
                conf_bufferpin: r.get(20),
                conf_deadlock: r.get(21),
                conf_tablespace: r.get(22),
                session_time_ms: r.get(23),
                active_time_ms: r.get(24),
                idle_tx_time_ms: r.get(25),
                sessions: r.get(26),
                sessions_abandoned: r.get(27),
                sessions_fatal: r.get(28),
                sessions_killed: r.get(29),
                stats_reset_ms: r.get(30),
            })
            .collect(),
    ))
}

async fn detail(c: &Client, oid: u32, name: &str, want: &[u32]) -> anyhow::Result<(DbDetail, Vec<(u32, String)>)> {
    let t0 = std::time::Instant::now();
    let tables = c
        .query(
            "WITH t AS (
               SELECT s.relid, s.schemaname::text AS sch, s.relname::text AS rel,
                      c.relpages::bigint * current_setting('block_size')::bigint AS est,
                      coalesce(s.seq_scan, 0) AS seq_scan, coalesce(s.seq_tup_read, 0) AS seq_tup_read,
                      coalesce(s.idx_scan, 0) AS idx_scan, s.n_live_tup, s.n_dead_tup, s.n_mod_since_analyze,
                      s.n_tup_ins, s.n_tup_upd, s.n_tup_del,
                      greatest(s.last_vacuum, s.last_autovacuum) AS lv, greatest(s.last_analyze, s.last_autoanalyze) AS la,
                      s.autovacuum_count
                 FROM pg_stat_user_tables s JOIN pg_class c ON c.oid = s.relid)
             SELECT * FROM (
               (SELECT * FROM t ORDER BY n_dead_tup DESC LIMIT $1)
               UNION (SELECT * FROM t ORDER BY seq_tup_read DESC LIMIT $1)
               UNION (SELECT * FROM t ORDER BY est DESC LIMIT $1)
               UNION (SELECT * FROM t ORDER BY n_tup_ins + n_tup_upd + n_tup_del DESC LIMIT $1)) x",
            &[&TOP_TABLES],
        )
        .await?;
    let tables: Vec<TableRow> = tables
        .iter()
        .map(|r| TableRow {
            relid: r.get::<_, u32>(0),
            schema: r.get(1),
            name: r.get(2),
            est_bytes: r.get(3),
            seq_scan: r.get(4),
            seq_tup_read: r.get(5),
            idx_scan: r.get(6),
            n_live: r.get(7),
            n_dead: r.get(8),
            n_mod: r.get(9),
            ins: r.get(10),
            upd: r.get(11),
            del: r.get(12),
            last_vacuum_ms: to_ms(r.get(13)),
            last_analyze_ms: to_ms(r.get(14)),
            autovacuum_count: r.get(15),
        })
        .collect();
    let idx = c
        .query(
            "SELECT s.schemaname::text, s.relname::text, s.indexrelname::text,
                    c.relpages::bigint * current_setting('block_size')::bigint, s.idx_scan
               FROM pg_stat_user_indexes s JOIN pg_class c ON c.oid = s.indexrelid JOIN pg_index i ON i.indexrelid = s.indexrelid
              WHERE s.idx_scan = 0 AND NOT i.indisunique AND NOT i.indisprimary
              ORDER BY 4 DESC LIMIT $1",
            &[&TOP_INDEXES],
        )
        .await?;
    let unused_indexes = idx
        .iter()
        .map(|r| IndexRow { schema: r.get(0), table: r.get(1), name: r.get(2), est_bytes: r.get(3), idx_scan: r.get(4) })
        .collect();
    let extensions =
        c.query("SELECT extname::text FROM pg_extension ORDER BY 1", &[]).await?.iter().map(|r| r.get(0)).collect();
    let (freeze, invalid, seqs, obj_errors, seq_unreadable) = objects(c, name).await;
    let mut names = vec![];
    if !want.is_empty() {
        let oids: Vec<u32> = want.to_vec();
        for r in c.query("SELECT c.oid, n.nspname::text || '.' || c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.oid = ANY($1)", &[&oids]).await? {
            names.push((r.get::<_, u32>(0), r.get::<_, String>(1)));
        }
    }
    Ok((
        DbDetail {
            oid,
            name: name.into(),
            tables,
            unused_indexes,
            extensions,
            freeze,
            invalid,
            seqs,
            obj_errors,
            seq_unreadable,
            error: None,
            read_ms: t0.elapsed().as_millis() as i64,
        },
        names,
    ))
}

pub type Objects = (Vec<FreezeTable>, Vec<ObjRef>, Vec<SeqStat>, Option<i64>, Vec<ObjError>, i64);

/// What can run out in one database: transaction ID age per table, invalid indexes, sequences.
/// Each is read on its own; one that fails (a permission) leaves its list empty and says so.
async fn objects(c: &Client, db: &str) -> (Vec<FreezeTable>, Vec<ObjRef>, Vec<SeqStat>, Vec<ObjError>, i64) {
    let mut errors = vec![];
    let mut fail = |kind: &str, e: tokio_postgres::Error| {
        errors.push(ObjError { database: db.into(), kind: kind.into(), error: e.as_db_error().map(|d| d.message().to_string()).unwrap_or_else(|| e.to_string()) });
    };
    let freeze = c
        .query(
            "SELECT c.relnamespace::regnamespace::text || '.' || c.relname,
                    greatest(age(c.relfrozenxid), age(t.relfrozenxid))::bigint,
                    greatest(mxid_age(c.relminmxid), mxid_age(t.relminmxid))::bigint,
                    (c.relpages::bigint + coalesce(t.relpages, 0)) * current_setting('block_size')::bigint AS bytes,
                    (extract(epoch FROM greatest(s.last_vacuum, s.last_autovacuum)) * 1000)::bigint
               FROM pg_class c LEFT JOIN pg_class t ON t.oid = c.reltoastrelid
               LEFT JOIN pg_stat_all_tables s ON s.relid = c.oid
              WHERE c.relkind IN ('r', 'm')
              ORDER BY greatest(age(c.relfrozenxid), age(t.relfrozenxid), mxid_age(c.relminmxid), mxid_age(t.relminmxid)) DESC, bytes DESC LIMIT $1",
            &[&TOP_FREEZE],
        )
        .await
        .map(|rows| {
            rows.iter()
                .map(|r| FreezeTable {
                    database: db.into(),
                    name: r.get(0),
                    xid_age: r.get(1),
                    mxid_age: r.get(2),
                    bytes: r.get(3),
                    last_vacuum_ms: r.get(4),
                })
                .collect()
        })
        .unwrap_or_else(|e| {
            fail("freeze", e);
            vec![]
        });
    let invalid = c
        .query(
            "SELECT ic.relnamespace::regnamespace::text || '.' || ic.relname, tc.relname::text
               FROM pg_index i JOIN pg_class ic ON ic.oid = i.indexrelid JOIN pg_class tc ON tc.oid = i.indrelid
              WHERE NOT i.indisvalid ORDER BY 1 LIMIT 50",
            &[],
        )
        .await
        .map(|rows| rows.iter().map(|r| ObjRef { database: db.into(), name: r.get(0), table: r.get(1) }).collect())
        .unwrap_or_else(|e| {
            fail("invalid", e);
            vec![]
        });
    // last_value is NULL without the privilege to read the sequence (counted apart: those are not
    // checked), or before its first nextval.
    let mut unreadable = 0i64;
    let mut seqs: Vec<SeqStat> = c
        .query(
            "SELECT schemaname::text || '.' || sequencename::text, data_type::text, last_value, min_value, max_value, increment_by,
                    has_sequence_privilege(format('%I.%I', schemaname, sequencename), 'SELECT,USAGE')
               FROM pg_sequences WHERE NOT cycle",
            &[],
        )
        .await
        .map(|rows| {
            rows.iter()
                .filter_map(|r| {
                    if !r.get::<_, bool>(6) {
                        unreadable += 1;
                        return None;
                    }
                    let Some(last) = r.get::<_, Option<i64>>(2) else { return None };
                    let (min, max, inc): (i64, i64, i64) = (r.get(3), r.get(4), r.get(5));
                    seq_used(last, min, max, inc).map(|used| SeqStat {
                        database: db.into(),
                        name: r.get(0),
                        data_type: r.get(1),
                        last_value: last,
                        max_value: if inc > 0 { max } else { min },
                        used,
                    })
                })
                .collect()
        })
        .unwrap_or_else(|e| {
            fail("seqs", e);
            vec![]
        });
    seqs.sort_by(|a, b| b.used.total_cmp(&a.used));
    seqs.truncate(TOP_SEQS);
    (freeze, invalid, seqs, errors, unreadable)
}

/// Share of a sequence's range used so far, in the direction it counts.
fn seq_used(last: i64, min: i64, max: i64, inc: i64) -> Option<f64> {
    let span = max as f64 - min as f64;
    if span <= 0.0 || inc == 0 {
        return None;
    }
    let done = if inc > 0 { last as f64 - min as f64 } else { max as f64 - last as f64 };
    Some((done / span).clamp(0.0, 1.0))
}

/// One round: the cluster views, then each database in turn over one connection.
pub async fn round(target: &PgTarget, mut want: HashMap<u32, Vec<u32>>) -> anyhow::Result<(Round, Vec<(u32, u32, String)>)> {
    let t0 = std::time::Instant::now();
    let first_db = target.config.get_dbname().unwrap_or("postgres").to_string();
    let mut conn = pgconn::connect(target).await?;
    guard(&conn).await;
    let (in_recovery, dbs) = cluster(&conn).await?;
    let mut cur = first_db.clone();
    let mut out = Round { ts_ms: crate::current_unix_ms(), in_recovery, dbs: dbs.clone(), ..Default::default() };
    let mut learnt = vec![];
    for d in &dbs {
        if d.name != cur {
            drop(conn);
            let mut t = target.clone();
            t.config.dbname(&d.name);
            conn = match pgconn::connect(&t).await {
                Ok(c) => c,
                Err(e) => {
                    out.detail.push(DbDetail { oid: d.oid, name: d.name.clone(), error: Some(format!("{e:#}")), ..Default::default() });
                    // Back to a database that answers, for the next stop.
                    conn = pgconn::connect(target).await?;
                    cur = first_db.clone();
                    continue;
                }
            };
            guard(&conn).await;
            cur = d.name.clone();
        }
        let w = want.remove(&d.oid).unwrap_or_default();
        match detail(&conn, d.oid, &d.name, &w).await {
            Ok((det, names)) => {
                learnt.extend(names.into_iter().map(|(r, n)| (d.oid, r, n)));
                out.detail.push(det);
            }
            Err(e) => out.detail.push(DbDetail { oid: d.oid, name: d.name.clone(), error: Some(format!("{e:#}")), ..Default::default() }),
        }
    }
    drop(conn);
    out.took_ms = t0.elapsed().as_millis() as i64;
    Ok((out, learnt))
}

/// The collector of one instance: a round every XRAY_DBSTATS_SECS.
pub async fn run(shared: Arc<Shared>) {
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    loop {
        let every = crate::config::DBSTATS_SECS.get().max(10) as u64;
        let target = shared.pg_target.lock().unwrap().clone();
        if let Some(t) = target {
            let want = shared.dbstats.lock().unwrap().take_pending();
            match round(&t, want).await {
                Ok((r, learnt)) => {
                    debug!("database round: {} database(s) in {} ms", r.dbs.len(), r.took_ms);
                    let mut g = shared.dbstats.lock().unwrap();
                    for (d, rel, n) in learnt {
                        g.names.insert((d, rel), n);
                    }
                    g.last_error = None;
                    g.push(r, crate::config::DBSTATS_KEEP_SECS.get() * 1000, crate::config::DBSTATS_MAX_KB.get() as usize * 1024);
                }
                Err(e) => {
                    warn!("database round failed: {e:#}");
                    shared.dbstats.lock().unwrap().last_error = Some(format!("{e:#}"));
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(every)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(ts: i64, pad: usize) -> Round {
        Round { ts_ms: ts, detail: vec![DbDetail { name: "x".repeat(pad), ..Default::default() }], ..Default::default() }
    }

    #[test]
    fn sequence_use_counts_in_its_direction() {
        assert_eq!(seq_used(1, 1, 101, 1), Some(0.0));
        assert_eq!(seq_used(76, 1, 101, 1), Some(0.75));
        assert_eq!(seq_used(-51, -101, -1, -1), Some(0.5));
        assert_eq!(seq_used(i32::MAX as i64, 1, i32::MAX as i64, 1), Some(1.0));
        assert_eq!(seq_used(5, 5, 5, 1), None);
    }

    #[test]
    fn ring_keeps_time_or_size_whichever_first() {
        let mut s = DbStats::default();
        for i in 0..10 {
            s.push(round(i * 60_000, 10), 300_000, 1 << 20);
        }
        assert_eq!(s.len(), 6, "rounds within 300 s of the newest");
        assert_eq!(s.oldest().unwrap().ts_ms, 4 * 60_000);
        let mut s = DbStats::default();
        for i in 0..10 {
            s.push(round(i * 1_000, 1_000), 300_000, 3_500);
        }
        assert!(s.len() <= 3 && s.bytes() <= 3_500, "{} rounds, {} bytes", s.len(), s.bytes());
        // A round larger than the limit stays alone.
        s.push(round(20_000, 10_000), 300_000, 3_500);
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn unknown_names_are_asked_for() {
        let mut s = DbStats::default();
        assert_eq!(s.name_of(5, 100), None);
        let p = s.take_pending();
        assert_eq!(p.get(&5), Some(&vec![100]));
        s.names.insert((5, 100), "public.t".into());
        assert_eq!(s.name_of(5, 100).as_deref(), Some("public.t"));
    }
}
