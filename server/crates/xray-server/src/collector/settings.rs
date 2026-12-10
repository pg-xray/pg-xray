use anyhow::Result;
use tokio_postgres::Client;
use xray_protocol::PgCaps;

pub async fn fetch_pg_caps(client: &Client) -> Result<PgCaps> {
    let mut caps = PgCaps::default();

    let rows = client
        .query(
            "SELECT name, setting, unit FROM pg_settings WHERE name IN (
                'server_version', 'cluster_name', 'max_connections',
                'shared_buffers', 'work_mem', 'max_wal_size',
                'autovacuum_max_workers', 'io_method', 'io_workers',
                'archive_mode', 'archive_command', 'synchronous_standby_names'
            )",
            &[],
        )
        .await?;

    for row in rows {
        let name: String = row.get(0);
        let setting: String = row.get(1);
        let unit: Option<String> = row.get(2);

        match name.as_str() {
            "server_version" => caps.pg_version = setting,
            "cluster_name" if !setting.is_empty() => caps.instance_name = setting,
            "max_connections" => caps.max_connections = setting.parse().unwrap_or(200.0),
            "autovacuum_max_workers" => caps.autovacuum_max_workers = setting.parse().unwrap_or(3.0),
            "io_method" => caps.io_method = setting,
            "io_workers" => caps.io_workers = setting.parse().unwrap_or(3.0),
            "archive_mode" => caps.archive_mode = setting == "on" || setting == "always",
            "archive_command" => caps.archive_command = setting,
            "synchronous_standby_names" => {
                caps.sync_replication = !setting.trim().is_empty();
                caps.synchronous_standby_names = setting;
            }
            "shared_buffers" => {
                caps.shared_buffers_bytes = parse_pg_bytes(&setting, unit.as_deref());
            }
            "work_mem" => {
                caps.work_mem_bytes = parse_pg_bytes(&setting, unit.as_deref());
            }
            "max_wal_size" => {
                caps.max_wal_size_bytes = parse_pg_bytes(&setting, unit.as_deref()) as f32;
            }
            _ => {}
        }
    }

    if let Ok(row) = client.query_one("SELECT exists(SELECT 1 FROM pg_extension WHERE extname = 'pg_stat_statements')", &[]).await {
        caps.has_pg_stat_statements = row.get(0);
    }

    // CPUs of the database host, as the collector sees them (pg_settings has no such value).
    if let Ok(row) = client.query_one("SELECT ncpu FROM xray_status()", &[]).await {
        let n: i32 = row.get(0);
        if n > 0 {
            caps.vcpu_cores = n as f32;
        }
    }

    Ok(caps)
}

fn parse_pg_bytes(val: &str, unit: Option<&str>) -> f64 {
    let n: f64 = val.parse().unwrap_or(0.0);
    match unit {
        Some("8kB") => n * 8192.0,
        Some("kB") => n * 1024.0,
        Some("MB") => n * 1024.0 * 1024.0,
        Some("GB") => n * 1024.0 * 1024.0 * 1024.0,
        _ => n,
    }
}

/// The installed pg_xray version, if any.
pub async fn ext_version(client: &Client) -> Option<String> {
    client
        .query_opt(
            "SELECT extversion FROM pg_extension WHERE extname = 'pg_xray'",
            &[],
        )
        .await
        .ok()
        .flatten()
        .map(|r| r.get(0))
}

/// Which pg_xray is installed, as "oid name version": changes when it is installed, upgraded,
/// or dropped and created again. None: not installed.
pub async fn ext_identity(client: &Client) -> Option<String> {
    client
        .query_opt(
            "SELECT oid::text || ' ' || extname || ' ' || extversion FROM pg_extension WHERE extname = 'pg_xray'",
            &[],
        )
        .await
        .ok()
        .flatten()
        .map(|r| r.get(0))
}

/// What the catalog needs to know about this server: extension version and features, and the
/// wait events it can report. Every read is optional; a missing piece leaves its default.
pub async fn fetch_features(client: &Client) -> crate::engine::catalog::Features {
    use crate::engine::catalog::{parse_version, Features};
    let mut f = Features { poll_ms: crate::config::POLL_MS.get(), ..Default::default() };
    if let Some(v) = ext_version(client).await {
        f.ext = parse_version(&v);
    }
    if let Ok(r) = client
        .query_one(
            "SELECT current_setting('xray.track_planning', true),
                    (SELECT setting FROM pg_settings WHERE name = 'xray.session_sample_interval_ms'),
                    current_setting('xray.track_execution', true)",
            &[],
        )
        .await
    {
        f.track_planning = r.get::<_, Option<String>>(0).map(|v| v == "on");
        f.session_ms = r.get::<_, Option<String>>(1).and_then(|v| v.parse().ok());
        f.track_execution = r.get::<_, Option<String>>(2).map(|v| v == "on");
    }
    if f.ext.is_some() {
        if let Ok(r) = client.query_one("SELECT schedstat FROM xray_status()", &[]).await {
            f.schedstat = r.get(0);
        }
    }
    // pg_wait_events exists from PG 17.
    if let Ok(rows) = client.query("SELECT type, name, coalesce(description, '') FROM pg_wait_events ORDER BY 1, 2", &[]).await {
        f.waits = rows.iter().map(|r| (r.get(0), r.get(1), r.get(2))).collect();
    }
    f
}
