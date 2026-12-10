use anyhow::Result;
use serde_json::json;
use tokio_postgres::Client;

/// On-demand detailed catalog drilldown when a user expands a node in the UI.
/// Focuses on engine-internal state rather than SQL plans.
/// A relation of another database: its name is in that database's catalog only, so it comes from
/// the database rounds (collector::dbstats); until then the database and the oid.
fn other_db_name(shared: &crate::state::Shared, db: Option<u32>, rel: Option<u32>, dbname: &str) -> String {
    match (db, rel) {
        (Some(d), Some(r)) if d != 0 => shared.dbstats.lock().unwrap().name_of(d, r).map(|n| format!("{dbname}: {n}")).unwrap_or_else(|| format!("{dbname}: oid {r}")),
        _ => String::new(),
    }
}

fn name_or(n: String, other: impl FnOnce() -> String) -> String {
    if n.is_empty() {
        other()
    } else {
        n
    }
}

pub async fn fetch_node_drilldown(client: &Client, shared: &crate::state::Shared, node_id: &str) -> Result<serde_json::Value> {
    match node_id {
        "zone_concurrency" | "child_lwlock" => {
            let rows = client
                .query(
                    "SELECT
                        l.pid,
                        l.locktype,
                        l.mode,
                        l.granted,
                        coalesce(c.relname::text, '') AS relation,
                        pg_blocking_pids(l.pid) AS blockers,
                        l.database, l.relation AS relid, coalesce(d.datname::text, '') AS dbname
                     FROM pg_locks l
                     LEFT JOIN pg_class c ON l.relation = c.oid AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database())
                     LEFT JOIN pg_database d ON d.oid = l.database
                     WHERE NOT l.granted OR cardinality(pg_blocking_pids(l.pid)) > 0
                     LIMIT 25",
                    &[],
                )
                .await?;
            let list: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "pid": r.get::<_, i32>(0),
                        "locktype": r.get::<_, String>(1),
                        "mode": r.get::<_, String>(2),
                        "granted": r.get::<_, bool>(3),
                        "relation": name_or(r.get(4), || other_db_name(shared, r.get(6), r.get(7), &r.get::<_, String>(8))),
                        "database": r.get::<_, String>(8),
                        "blockers": r.get::<_, Option<Vec<i32>>>(5).unwrap_or_default(),
                    })
                })
                .collect();
            Ok(json!({ "locks": list }))
        }
        "zone_storage_io" | "child_pg18_aios" => {
            // PG18 pg_aios: one row per in-flight AIO handle.
            let rows = client
                .query(
                    "SELECT state, operation, target, count(*)::bigint AS handles,
                            coalesce(sum(length), 0)::bigint AS bytes,
                            count(*) FILTER (WHERE f_sync)::bigint AS sync_handles
                     FROM pg_aios
                     GROUP BY 1, 2, 3
                     ORDER BY 4 DESC
                     LIMIT 25",
                    &[],
                )
                .await?;
            let list: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "state": r.get::<_, String>(0),
                        "operation": r.get::<_, String>(1),
                        "target": r.get::<_, String>(2),
                        "handles": r.get::<_, i64>(3),
                        "bytes": r.get::<_, i64>(4),
                        "sync_handles": r.get::<_, i64>(5),
                    })
                })
                .collect();
            Ok(json!({ "pg_aios": list }))
        }
        "zone_maintenance" | "child_autovacuum" => {
            let rows = client
                .query(
                    "SELECT
                        p.pid,
                        coalesce(c.relname::text, '') AS table_name,
                        p.phase,
                        p.heap_blks_total,
                        p.heap_blks_scanned,
                        p.heap_blks_vacuumed,
                        p.index_vacuum_count,
                        p.datid, p.relid, p.datname::text
                     FROM pg_stat_progress_vacuum p
                     LEFT JOIN pg_class c ON p.relid = c.oid AND p.datid = (SELECT oid FROM pg_database WHERE datname = current_database())
                     LIMIT 25",
                    &[],
                )
                .await?;
            let list: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "pid": r.get::<_, i32>(0),
                        "table": name_or(r.get(1), || other_db_name(shared, r.get(7), r.get(8), &r.get::<_, String>(9))),
                        "database": r.get::<_, String>(9),
                        "phase": r.get::<_, String>(2),
                        "blks_total": r.get::<_, i64>(3),
                        "blks_scanned": r.get::<_, i64>(4),
                        "blks_vacuumed": r.get::<_, i64>(5),
                        "index_vacuum_count": r.get::<_, i64>(6),
                    })
                })
                .collect();
            Ok(json!({ "active_vacuums": list }))
        }
        _ => Ok(json!({ "info": "No extra rows for this node in current snapshot" })),
    }
}
