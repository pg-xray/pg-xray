//! The database host's memory and the filesystems the cluster lives on (Linux).
//!
//! Read on demand by `xray_host()`, in the calling backend: its working directory is the data
//! directory, so `.`, `pg_wal` and `pg_tblspc/*` resolve without knowing where PGDATA is.

use pgrx::prelude::*;
use std::os::unix::fs::MetadataExt;

/// One row: (kind, name, path, total, used, avail, fs_id). Bytes; fs_id tells rows on the same
/// filesystem apart (0 when unknown).
type Row = (String, String, Option<String>, i64, i64, i64, i64);

fn meminfo(text: &str) -> std::collections::HashMap<&str, i64> {
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            let kb: i64 = v.split_ascii_whitespace().next()?.parse().ok()?;
            Some((k.trim(), kb * 1024))
        })
        .collect()
}

fn memory_rows(out: &mut Vec<Row>) {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else { return };
    let m = meminfo(&text);
    let g = |k: &str| m.get(k).copied().unwrap_or(0);
    let total = g("MemTotal");
    if total > 0 {
        let avail = if m.contains_key("MemAvailable") { g("MemAvailable") } else { g("MemFree") + g("Cached") + g("Buffers") };
        out.push(("memory".into(), "host".into(), None, total, total - avail, avail, 0));
        // Page cache: what PostgreSQL reads hit when shared_buffers misses.
        let cache = g("Cached") + g("Buffers");
        out.push(("memory".into(), "cache".into(), None, total, cache, avail, 0));
    }
    let st = g("SwapTotal");
    if st > 0 {
        let sf = g("SwapFree");
        out.push(("swap".into(), "host".into(), None, st, st - sf, sf, 0));
    }
    // cgroup v2 limit (containers, systemd MemoryMax=): the memory PostgreSQL can really use.
    if let Some(dir) = cgroup_dir() {
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok().map(|s| s.trim().to_string());
        if let (Some(max), Some(cur)) = (read("memory.max"), read("memory.current")) {
            if let (Ok(max), Ok(cur)) = (max.parse::<i64>(), cur.parse::<i64>()) {
                out.push(("memory".into(), "cgroup".into(), Some(dir.display().to_string()), max, cur, (max - cur).max(0), 0));
            }
        }
    }
}

fn cgroup_dir() -> Option<std::path::PathBuf> {
    let text = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let rel = text.lines().find_map(|l| l.strip_prefix("0::"))?;
    Some(std::path::Path::new("/sys/fs/cgroup").join(rel.trim_start_matches('/')))
}

fn disk_row(name: &str, path: &str, shown: Option<String>) -> Option<Row> {
    let c = std::ffi::CString::new(path).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let f = s.f_frsize as i64;
    let total = s.f_blocks as i64 * f;
    let used = (s.f_blocks as i64 - s.f_bfree as i64) * f;
    let avail = s.f_bavail as i64 * f;
    let dev = std::fs::metadata(path).map(|m| m.dev() as i64).unwrap_or(0);
    Some(("disk".into(), name.into(), shown, total, used, avail, dev))
}

fn disk_rows(out: &mut Vec<Row>) {
    let abs = |p: &str| std::fs::canonicalize(p).ok().map(|x| x.display().to_string());
    out.extend(disk_row("data", ".", abs(".")));
    out.extend(disk_row("wal", "pg_wal", abs("pg_wal")));
    if let Ok(rd) = std::fs::read_dir("pg_tblspc") {
        for e in rd.flatten() {
            let oid = e.file_name().to_string_lossy().into_owned();
            let p = format!("pg_tblspc/{oid}");
            out.extend(disk_row(&format!("tablespace:{oid}"), &p, abs(&p)));
        }
    }
}

/// Memory, swap and the filesystems of the data directory, WAL and tablespaces, in bytes.
/// kind: memory (name host, cache or cgroup), swap, disk (name data, wal or tablespace:<oid>).
#[pg_extern]
fn xray_host() -> TableIterator<
    'static,
    (
        name!(kind, String),
        name!(name, String),
        name!(path, Option<String>),
        name!(total_bytes, i64),
        name!(used_bytes, i64),
        name!(avail_bytes, i64),
        name!(fs_id, i64),
    ),
> {
    let mut out = Vec::new();
    memory_rows(&mut out);
    disk_rows(&mut out);
    TableIterator::new(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn meminfo_parses_kb() {
        let m = super::meminfo("MemTotal:       16000 kB\nMemAvailable:    4000 kB\nHugePages_Total:       0\n");
        assert_eq!(m["MemTotal"], 16000 * 1024);
        assert_eq!(m["MemAvailable"], 4000 * 1024);
    }
}
