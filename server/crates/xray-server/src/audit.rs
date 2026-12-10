//! Audit log: who logged in, who changed what, and attempts that were refused.
//!
//! One JSON object per line in `audit.log` in the data directory (or `XRAY_AUDIT_FILE`),
//! appended and never rewritten. Each line carries the SHA-256 of the line before it, so a
//! line removed or edited breaks the chain: `pg-xray verify-audit <file>` checks it.
//! The last entries are also kept in memory for `GET /api/audit` (admins).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const KEEP: usize = 1000;
const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub seq: u64,
    pub ts_ms: i64,
    pub user: String,
    pub role: String,
    pub ip: String,
    /// login, login_failed, login_locked, logout, settings_change, refresh_settings, alert_test, denied, server_start
    pub action: String,
    pub ok: bool,
    pub detail: String,
    pub prev: String,
    #[serde(default)]
    pub hash: String,
}

impl Entry {
    fn digest(&self) -> String {
        let mut e = self.clone();
        e.hash = String::new();
        let body = serde_json::to_string(&e).expect("entry");
        hex(&Sha256::digest(body.as_bytes()))
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub struct AuditLog {
    path: Option<PathBuf>,
    seq: u64,
    last_hash: String,
    recent: VecDeque<Entry>,
}

impl AuditLog {
    /// Opens the log, continuing its chain. `None`: memory only.
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut log = Self { path, seq: 0, last_hash: GENESIS.into(), recent: VecDeque::new() };
        if let Some(p) = &log.path {
            if let Ok(f) = std::fs::File::open(p) {
                for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                    if let Ok(e) = serde_json::from_str::<Entry>(&line) {
                        log.seq = e.seq;
                        log.last_hash = e.hash.clone();
                        log.recent.push_back(e);
                        if log.recent.len() > KEEP {
                            log.recent.pop_front();
                        }
                    }
                }
            }
        }
        log
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append(&mut self, ts_ms: i64, user: &str, role: &str, ip: &str, action: &str, ok: bool, detail: &str) -> Entry {
        self.seq += 1;
        let mut e = Entry {
            seq: self.seq,
            ts_ms,
            user: user.into(),
            role: role.into(),
            ip: ip.into(),
            action: action.into(),
            ok,
            detail: detail.chars().take(2000).collect(),
            prev: self.last_hash.clone(),
            hash: String::new(),
        };
        e.hash = e.digest();
        self.last_hash = e.hash.clone();
        if let Some(p) = &self.path {
            if let Err(err) = write_line(p, &e) {
                tracing::error!("audit log {}: {err}", p.display());
            }
        }
        self.recent.push_back(e.clone());
        if self.recent.len() > KEEP {
            self.recent.pop_front();
        }
        e
    }

    /// Newest first.
    pub fn recent(&self, limit: usize, action: Option<&str>) -> Vec<Entry> {
        self.recent.iter().rev().filter(|e| action.is_none_or(|a| e.action == a)).take(limit).cloned().collect()
    }
}

fn write_line(p: &Path, e: &Entry) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(p)?;
    writeln!(f, "{}", serde_json::to_string(e).expect("entry"))?;
    f.sync_data()
}

/// Checks the chain of a log file: the number of entries, or the first line that breaks it.
pub fn verify(path: &Path) -> anyhow::Result<u64> {
    let f = std::fs::File::open(path)?;
    let mut prev = GENESIS.to_string();
    let mut seq = 0;
    for (n, line) in std::io::BufReader::new(f).lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let e: Entry = serde_json::from_str(&line).map_err(|err| anyhow::anyhow!("line {}: not an entry: {err}", n + 1))?;
        anyhow::ensure!(e.prev == prev, "line {}: does not follow the line before it (a line was removed or changed)", n + 1);
        anyhow::ensure!(e.digest() == e.hash, "line {}: its content was changed", n + 1);
        anyhow::ensure!(e.seq == seq + 1, "line {}: sequence {} after {seq}", n + 1, e.seq);
        prev = e.hash;
        seq = e.seq;
    }
    Ok(seq)
}

static LOG: OnceLock<Mutex<AuditLog>> = OnceLock::new();

/// `XRAY_AUDIT_FILE`, or audit.log in the data directory.
pub fn init(data_dir: &str) {
    let path = std::env::var("XRAY_AUDIT_FILE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(data_dir).join("audit.log"));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    tracing::info!("audit log: {}", path.display());
    let _ = LOG.set(Mutex::new(AuditLog::open(Some(path))));
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `init` without the log line, for command-line tools.
pub fn init_quiet(data_dir: &str) {
    let path = std::env::var("XRAY_AUDIT_FILE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(data_dir).join("audit.log"));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = LOG.set(Mutex::new(AuditLog::open(Some(path))));
}

/// Records an action (memory only until `init`).
pub fn record(user: &str, role: &str, ip: &str, action: &str, ok: bool, detail: impl AsRef<str>) {
    LOG.get_or_init(|| Mutex::new(AuditLog::open(None))).lock().unwrap().append(now_ms(), user, role, ip, action, ok, detail.as_ref());
}

pub fn recent(limit: usize, action: Option<&str>) -> Vec<Entry> {
    LOG.get().map(|l| l.lock().unwrap().recent(limit, action)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_continues_across_restarts_and_detects_edits() {
        let dir = std::env::temp_dir().join(format!("xray-audit-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("audit.log");
        let _ = std::fs::remove_file(&p);
        {
            let mut l = AuditLog::open(Some(p.clone()));
            l.append(1, "kim", "admin", "10.0.0.1", "login", true, "");
            l.append(2, "kim", "admin", "10.0.0.1", "settings_change", true, "xray.session_sample_interval_ms=50");
        }
        let mut l = AuditLog::open(Some(p.clone()));
        assert_eq!(l.recent(10, None).len(), 2);
        l.append(3, "lee", "viewer", "10.0.0.2", "denied", false, "settings_change");
        assert_eq!(verify(&p).unwrap(), 3);
        assert_eq!(l.recent(10, Some("denied"))[0].user, "lee");

        let text = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, text.replace("session_sample_interval_ms=50", "session_sample_interval_ms=10")).unwrap();
        assert!(verify(&p).unwrap_err().to_string().contains("line 2: its content was changed"));
        let lines: Vec<&str> = text.lines().collect();
        std::fs::write(&p, format!("{}\n{}\n", lines[0], lines[2])).unwrap();
        assert!(verify(&p).unwrap_err().to_string().contains("line 2: does not follow"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
