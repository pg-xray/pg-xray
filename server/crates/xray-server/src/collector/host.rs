//! The database host's CPU, memory and storage, for the strip under the map.
//!
//! CPU comes from the extension's frames (/proc/stat counters, already in the engine).
//! Memory and filesystems come from `xray_host()` (the pg_xray extension) every 5 s; database and
//! WAL sizes from plain SQL every 60 s (they cost more: pg_database_size walks directories).

use crate::lang::t;
use std::collections::HashMap;
use tokio_postgres::Client;
use xray_protocol::{DiskStat, HostStats, MemStat};

pub const HOST_MS: i64 = 5_000;
const SIZES_MS: i64 = 60_000;

#[derive(Default)]
pub struct HostCollector {
    /// None until tried; false when xray_host() is missing (no extension).
    has_fn: Option<bool>,
    last_sizes_ms: i64,
    db_bytes: i64,
    wal_bytes: i64,
    shared_buffers: i64,
    tablespaces: HashMap<String, String>,
    size_errors: Vec<String>,
}

fn err(part: &str, e: &tokio_postgres::Error) -> String {
    let msg = e.as_db_error().map(|d| d.message().to_string()).unwrap_or_else(|| e.to_string());
    format!("{part}: {msg}")
}

/// One row of xray_host().
pub struct Row {
    pub kind: String,
    pub name: String,
    pub path: Option<String>,
    pub total: i64,
    pub used: i64,
    pub avail: i64,
    pub fs_id: i64,
}

/// Memory, swap and filesystems from xray_host() rows; filesystems shared by several parts of
/// the cluster are listed once.
pub fn fold(rows: &[Row], tablespaces: &HashMap<String, String>) -> (Option<MemStat>, Option<MemStat>, Option<MemStat>, Vec<DiskStat>) {
    let mut mem: Option<MemStat> = None;
    let mut cg = None;
    let mut swap = None;
    let mut disks: Vec<(i64, DiskStat)> = Vec::new();
    let ms = |r: &Row| MemStat { total_bytes: r.total, used_bytes: r.used, avail_bytes: r.avail, cache_bytes: 0 };
    for r in rows {
        match (r.kind.as_str(), r.name.as_str()) {
            ("memory", "host") => {
                let c = mem.as_ref().map_or(0, |m| m.cache_bytes);
                mem = Some(MemStat { cache_bytes: c, ..ms(r) })
            }
            ("memory", "cache") => mem.get_or_insert_with(MemStat::default).cache_bytes = r.used,
            // "max" (no limit) is not a number and never arrives; a limit above the host is no limit.
            ("memory", "cgroup") => cg = Some(ms(r)),
            ("swap", _) => swap = Some(ms(r)),
            ("disk", name) => {
                let label = match name.strip_prefix("tablespace:") {
                    Some(oid) => tablespaces.get(oid).cloned().unwrap_or_else(|| format!("tablespace {oid}")),
                    None => name.to_string(),
                };
                match disks.iter_mut().find(|(id, d)| {
                    (r.fs_id != 0 && *id == r.fs_id) || (r.fs_id == 0 && d.total_bytes == r.total && d.avail_bytes == r.avail)
                }) {
                    Some((_, d)) => d.holds.push(label),
                    None => disks.push((
                        r.fs_id,
                        DiskStat {
                            holds: vec![label],
                            path: r.path.clone(),
                            total_bytes: r.total,
                            used_bytes: r.used,
                            avail_bytes: r.avail,
                        },
                    )),
                }
            }
            _ => {}
        }
    }
    if let (Some(c), Some(m)) = (&cg, &mem) {
        if c.total_bytes >= m.total_bytes {
            cg = None;
        }
    }
    (mem, cg, swap, disks.into_iter().map(|(_, d)| d).collect())
}

impl HostCollector {
    /// Reads what the database can tell; CPU fields are filled by the caller from the engine.
    /// The extension changed: try xray_host() again.
    pub fn retry(&mut self) {
        self.has_fn = None;
    }

    pub async fn read(&mut self, c: &Client, now_ms: i64) -> HostStats {
        let mut h = HostStats { ts_ms: now_ms, ..Default::default() };
        if now_ms - self.last_sizes_ms >= SIZES_MS {
            self.last_sizes_ms = now_ms;
            self.read_sizes(c).await;
        }
        h.db_bytes = self.db_bytes;
        h.wal_bytes = self.wal_bytes;
        h.shared_buffers_bytes = self.shared_buffers;
        h.errors = self.size_errors.clone();
        if self.has_fn != Some(false) {
            match c.query("SELECT kind, name, path, total_bytes, used_bytes, avail_bytes, fs_id FROM xray_host()", &[]).await {
                Ok(rows) => {
                    self.has_fn = Some(true);
                    let rows: Vec<Row> = rows
                        .iter()
                        .map(|r| Row {
                            kind: r.get(0),
                            name: r.get(1),
                            path: r.get(2),
                            total: r.get(3),
                            used: r.get(4),
                            avail: r.get(5),
                            fs_id: r.get(6),
                        })
                        .collect();
                    let (m, cg, sw, d) = fold(&rows, &self.tablespaces);
                    h.memory = m;
                    h.cgroup_memory = cg;
                    h.swap = sw;
                    h.disks = d;
                }
                Err(e) if e.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_FUNCTION) => {
                    tracing::info!("pg_xray is not installed: memory and disk are not shown");
                    self.has_fn = Some(false);
                }
                Err(e) => h.errors.push(err("xray_host", &e)),
            }
        }
        if self.has_fn == Some(false) {
            h.errors.push(t("host.read").into());
        }
        h
    }

    async fn read_sizes(&mut self, c: &Client) {
        self.size_errors.clear();
        match c.query_one("SELECT coalesce(sum(pg_database_size(oid)), 0)::bigint FROM pg_database WHERE datallowconn", &[]).await {
            Ok(r) => self.db_bytes = r.get(0),
            Err(e) => self.size_errors.push(err("pg_database_size", &e)),
        }
        // pg_ls_waldir needs pg_monitor (granted to the monitoring role).
        match c.query_one("SELECT coalesce(sum(size), 0)::bigint FROM pg_ls_waldir()", &[]).await {
            Ok(r) => self.wal_bytes = r.get(0),
            Err(e) => self.size_errors.push(err("pg_ls_waldir", &e)),
        }
        match c
            .query_one(
                "SELECT (setting::bigint * pg_size_bytes(coalesce(unit, '8kB'))) FROM pg_settings WHERE name = 'shared_buffers'",
                &[],
            )
            .await
        {
            Ok(r) => self.shared_buffers = r.get(0),
            Err(e) => self.size_errors.push(err("shared_buffers", &e)),
        }
        if let Ok(rows) = c.query("SELECT oid::text, spcname::text FROM pg_tablespace", &[]).await {
            self.tablespaces = rows.iter().map(|r| (r.get(0), r.get(1))).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str, name: &str, total: i64, used: i64, fs: i64) -> Row {
        Row { kind: kind.into(), name: name.into(), path: None, total, used, avail: total - used, fs_id: fs }
    }

    #[test]
    fn same_filesystem_listed_once() {
        let ts: HashMap<String, String> = [("16400".to_string(), "fast".to_string())].into();
        let rows = vec![
            row("memory", "host", 100, 40, 0),
            row("memory", "cache", 100, 30, 0),
            row("memory", "cgroup", 1 << 60, 10, 0),
            row("disk", "data", 1000, 500, 7),
            row("disk", "wal", 1000, 500, 7),
            row("disk", "tablespace:16400", 5000, 100, 9),
        ];
        let (m, cg, sw, d) = fold(&rows, &ts);
        let m = m.unwrap();
        assert_eq!((m.total_bytes, m.used_bytes, m.cache_bytes), (100, 40, 30));
        assert!(cg.is_none(), "a limit above the host is no limit");
        assert!(sw.is_none());
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].holds, vec!["data", "wal"]);
        assert_eq!(d[1].holds, vec!["fast"]);
    }
}
