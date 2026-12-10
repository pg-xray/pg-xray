use anyhow::Result;
use tokio_postgres::Client;
use xray_protocol::SessionTrace;

pub async fn trace_single_session(client: &Client, pid: i32, ts_ms: i64) -> Result<Option<SessionTrace>> {
    let row_opt = client
        .query_opt(
            "SELECT
                coalesce(state, 'unknown'),
                wait_event_type,
                wait_event,
                pg_blocking_pids(pid)
             FROM pg_stat_activity
             WHERE pid = $1",
            &[&pid],
        )
        .await?;

    let Some(row) = row_opt else {
        return Ok(None);
    };

    let state: String = row.get(0);
    let wait_event_type: Option<String> = row.get(1);
    let wait_event: Option<String> = row.get(2);
    let blocking_pids: Vec<i32> = row.get::<_, Option<Vec<i32>>>(3).unwrap_or_default();

    let (read_bytes, write_bytes) = client
        .query_one(
            "SELECT coalesce(sum(read_bytes), 0)::float8, coalesce(sum(write_bytes), 0)::float8
             FROM pg_stat_get_backend_io($1)",
            &[&pid],
        )
        .await
        .map(|r| (r.get::<_, f64>(0), r.get::<_, f64>(1)))
        .unwrap_or((0.0, 0.0));

    let wal_bytes: f64 = client
        .query_one("SELECT coalesce(wal_bytes, 0)::float8 FROM pg_stat_get_backend_wal($1)", &[&pid])
        .await
        .map(|r| r.get(0))
        .unwrap_or(0.0);

    let mut active_nodes = vec!["zone_ingress".to_string()];
    if state == "active" {
        active_nodes.push("zone_compute".to_string());
    }
    match wait_event_type.as_deref() {
        Some("Lock") | Some("LWLock") | Some("BufferPin") => {
            active_nodes.push("zone_concurrency".to_string());
        }
        Some("IO") => {
            active_nodes.push("zone_memory".to_string());
            active_nodes.push("zone_storage_io".to_string());
        }
        _ => {}
    }
    // PG18 names: IO:WalSync/WalWrite, LWLock:WALWrite/WALInsert, IPC:SyncRep
    if let Some(ev) = wait_event.as_deref() {
        if ev.to_ascii_lowercase().starts_with("wal") || ev == "SyncRep" {
            active_nodes.push("zone_durability_ha".to_string());
        }
    }

    Ok(Some(SessionTrace {
        pid,
        ts_ms,
        state,
        wait_event_type,
        wait_event,
        active_nodes,
        blocking_pids,
        backend_read_bytes: read_bytes,
        backend_write_bytes: write_bytes,
        backend_wal_bytes: wal_bytes,
    }))
}
