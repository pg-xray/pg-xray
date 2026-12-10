//! Settings made in the web UI, kept in `<XRAY_DATA_DIR>/settings.json` (mode 0600).
//!
//! They are applied when the server starts, before anything reads the environment, so a value
//! set in the UI wins over the same environment variable. The environment (or the built-in
//! default) still applies to everything the UI has not set. Changes take effect on restart,
//! which the UI offers (POST /api/restart).
//!
//! The data folder itself (`XRAY_DATA_DIR`) is not a UI setting: it is where this file lives.

use crate::collector::pgconn::{self, SslMode};
use crate::lang::t;
use crate::tf;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const FILE: &str = "settings.json";

/// Environment variables the UI may set. Everything else stays environment-only.
pub const KEYS: [&str; 11] = [
    "XRAY_LISTEN",
    "XRAY_TLS_CERT",
    "XRAY_TLS_KEY",
    "XRAY_POLL_MS",
    "XRAY_META_MS",
    "XRAY_RETENTION_5S_DAYS",
    "XRAY_RETENTION_1M_DAYS",
    "XRAY_RETENTION_10M_DAYS",
    "XRAY_RETENTION_SESSIONS_HOURS",
    "XRAY_STORE_DIR",
    "XRAY_LICENSE_FILE",
];

pub const SSLMODES: [&str; 5] = ["disable", "prefer", "require", "verify-ca", "verify-full"];

/// One PostgreSQL to watch, as entered in the UI.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Instance {
    /// Empty for a single instance (keeps the data layout of PG_DSN).
    #[serde(default)]
    pub name: String,
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_db")]
    pub dbname: String,
    pub user: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_sslmode")]
    pub sslmode: String,
    #[serde(default)]
    pub sslrootcert: String,
}

fn default_port() -> u16 {
    5432
}
fn default_db() -> String {
    "postgres".into()
}
fn default_sslmode() -> String {
    "prefer".into()
}

/// A libpq key=value value: quoted when it is empty or has spaces, quotes or backslashes.
fn quote(v: &str) -> String {
    if !v.is_empty() && !v.chars().any(|c| c.is_whitespace() || c == '\'' || c == '\\') {
        return v.to_string();
    }
    format!("'{}'", v.replace('\\', "\\\\").replace('\'', "\\'"))
}

impl Instance {
    pub fn dsn(&self) -> String {
        let mut parts = vec![
            format!("host={}", quote(&self.host)),
            format!("port={}", self.port),
            format!("dbname={}", quote(&self.dbname)),
            format!("user={}", quote(&self.user)),
        ];
        if !self.password.is_empty() {
            parts.push(format!("password={}", quote(&self.password)));
        }
        parts.push(format!("sslmode={}", self.sslmode));
        if !self.sslrootcert.is_empty() {
            parts.push(format!("sslrootcert={}", quote(&self.sslrootcert)));
        }
        parts.join(" ")
    }

    /// The fields of an existing connection string (PG_DSN), so the UI can show and edit it.
    pub fn from_dsn(name: &str, dsn: &str) -> Option<Self> {
        let t = pgconn::parse_dsn(dsn).ok()?;
        let c = &t.config;
        let host = match c.get_hosts().first() {
            Some(tokio_postgres::config::Host::Tcp(h)) => h.clone(),
            #[cfg(unix)]
            Some(tokio_postgres::config::Host::Unix(p)) => p.display().to_string(),
            None => "localhost".into(),
        };
        Some(Self {
            name: name.to_string(),
            host,
            port: c.get_ports().first().copied().unwrap_or(5432),
            dbname: c.get_dbname().unwrap_or("postgres").to_string(),
            user: c.get_user().unwrap_or("").to_string(),
            password: c.get_password().map(|p| String::from_utf8_lossy(p).to_string()).unwrap_or_default(),
            sslmode: match t.mode {
                SslMode::Disable => "disable",
                SslMode::Prefer => "prefer",
                SslMode::Require => "require",
                SslMode::VerifyCa => "verify-ca",
                SslMode::VerifyFull => "verify-full",
            }
            .into(),
            sslrootcert: t.root_cert.unwrap_or_default(),
        })
    }

    pub fn validate(&self, several: bool) -> Result<()> {
        let label = if self.name.is_empty() {
            t("server_settings.validate").to_string()
        } else {
            tf!("server_settings.validate_2", name = self.name)
        };
        if several || !self.name.is_empty() {
            ensure!(
                !self.name.is_empty()
                    && self.name.len() <= 40
                    && self.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "{}",
                tf!("server_settings.validate_3", name = self.name)
            );
        }
        ensure!(!self.host.trim().is_empty(), t("server_settings.validate_4"));
        ensure!(self.port > 0, t("server_settings.validate_5"));
        ensure!(!self.dbname.trim().is_empty(), t("server_settings.validate_6"));
        ensure!(!self.user.trim().is_empty(), t("server_settings.validate_7"));
        ensure!(SSLMODES.contains(&self.sslmode.as_str()), "{label}: sslmode '{}'", self.sslmode);
        pgconn::parse_dsn(&self.dsn()).with_context(|| tf!("server_settings.validate_8", label = label))?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Stored {
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    /// Empty: the environment decides (PG_DSN / XRAY_TARGETS).
    #[serde(default)]
    pub instances: Vec<Instance>,
    /// Pro: the colour each instance is drawn in (instance name -> #rrggbb). Applies at once.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, String>,
    /// Pro: the name each instance is shown by (instance name -> label). Applies at once.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// The language of every screen and message (a code from lang/language.toml). None: the
    /// file's first. Applies at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Show server and client addresses (IP, port) on the screens. Off by default: they can be
    /// sensitive. Applies at once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_addr: bool,
    /// Show SQL statements as they are, literal values included. Off by default: values can be
    /// personal data or secrets, so they are replaced by `?` when collected. Applies at once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_sql: bool,
    /// Minutes without use that end a login (0: never). None: the default (30). Applies at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_minutes: Option<u32>,
    /// Reverse proxies (addresses or CIDR ranges) whose X-Forwarded-For / X-Forwarded-Proto are
    /// believed. Empty: XRAY_TRUSTED_PROXIES, else none. Applies at once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trusted_proxies: Vec<String>,
}

/// A display name as the UI sends it: trimmed, 1–40 characters, no control characters.
pub fn check_label(raw: &str) -> Result<String> {
    let v = raw.trim();
    ensure!(!v.is_empty() && v.chars().count() <= 40 && !v.chars().any(char::is_control), "{}", tf!("server_settings.check_label", v = raw));
    Ok(v.to_string())
}

/// The saved display names (empty when none or the file cannot be read).
pub fn labels() -> BTreeMap<String, String> {
    load(&data_dir()).map(|s| s.labels).unwrap_or_default()
}

/// A colour as the UI sends it: `#rrggbb`, lower-cased.
pub fn check_color(raw: &str) -> Result<String> {
    let v = raw.trim().to_ascii_lowercase();
    ensure!(v.len() == 7 && v.starts_with('#') && v[1..].chars().all(|c| c.is_ascii_hexdigit()), "{}", tf!("server_settings.check_color", v = raw));
    Ok(v)
}

/// The saved instance colours (empty when none or the file cannot be read).
pub fn colors() -> BTreeMap<String, String> {
    load(&data_dir()).map(|s| s.colors).unwrap_or_default()
}

pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("XRAY_DATA_DIR").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "./data".into()))
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> Result<Stored> {
    match std::fs::read_to_string(path(dir)) {
        Ok(t) => serde_json::from_str(&t).with_context(|| format!("{}", path(dir).display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(e) => Err(e).with_context(|| format!("{}", path(dir).display())),
    }
}

/// Writes a file readable by this account only, replacing it atomically.
pub fn write_private(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp).with_context(|| format!("{}", tmp.display()))?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("{}", path.display()))?;
    Ok(())
}

pub fn save(dir: &Path, s: &Stored) -> Result<()> {
    write_private(&path(dir), &serde_json::to_string_pretty(s)?)
}

static INSTANCES: OnceLock<Vec<Instance>> = OnceLock::new();
/// The environment as it was before the UI values went in (restored before a restart, so a
/// value removed in the UI does not survive in the inherited environment).
static ORIGINAL: OnceLock<Vec<(&'static str, Option<String>)>> = OnceLock::new();
static STARTED: OnceLock<Stored> = OnceLock::new();

/// Puts the saved values into the environment. Call once, first thing, before other threads
/// read it. Returns a problem to log (the server then runs on the environment alone).
pub fn apply_at_start() -> Option<String> {
    let dir = data_dir();
    let st = match load(&dir) {
        Ok(s) => s,
        Err(e) => {
            STARTED.set(Stored::default()).ok();
            return Some(format!("{e:#}: settings made in the UI are not applied"));
        }
    };
    ORIGINAL.set(KEYS.iter().map(|k| (*k, std::env::var(k).ok())).collect()).ok();
    for (k, v) in &st.values {
        if KEYS.contains(&k.as_str()) {
            std::env::set_var(k, v);
        }
    }
    if !st.instances.is_empty() {
        INSTANCES.set(st.instances.clone()).ok();
    }
    STARTED.set(st).ok();
    None
}

pub fn restore_env() {
    for (k, v) in ORIGINAL.get().map(Vec::as_slice).unwrap_or(&[]) {
        match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
}

/// The instances saved in the UI, when there are any.
pub fn instances() -> Option<&'static Vec<Instance>> {
    INSTANCES.get()
}

/// The saved file differs from what this process started with: a restart applies it.
pub fn pending_restart(dir: &Path) -> bool {
    match (STARTED.get(), load(dir)) {
        // Colours, names, the language and the security switches apply without a restart.
        (Some(a), Ok(b)) => {
            let plain = |s: Stored| Stored {
                colors: BTreeMap::new(),
                labels: BTreeMap::new(),
                language: None,
                show_addr: false,
                show_sql: false,
                idle_minutes: None,
                trusted_proxies: Vec::new(),
                ..s
            };
            plain(a.clone()) != plain(b)
        }
        _ => false,
    }
}

/// Checks one UI value. Returns it normalised.
pub fn check_value(key: &str, raw: &str) -> Result<String> {
    let v = raw.trim();
    if let Some(b) = crate::config::ALL.iter().find(|b| b.env == key) {
        let n: i64 = v.parse().map_err(|_| anyhow::anyhow!("{}", tf!("server_settings.check_value", key = key)))?;
        ensure!(n >= b.min && n <= b.max, "{}", tf!("server_settings.check_value_2", key = key, min = b.min, max = b.max, unit = b.unit()));
        return Ok(n.to_string());
    }
    match key {
        "XRAY_LISTEN" => {
            let a: std::net::SocketAddr = v.parse().map_err(|_| anyhow::anyhow!("{}", t("server_settings.check_value_3")))?;
            Ok(a.to_string())
        }
        "XRAY_TLS_CERT" | "XRAY_TLS_KEY" | "XRAY_LICENSE_FILE" => {
            if !v.is_empty() {
                std::fs::metadata(v).with_context(|| tf!("server_settings.check_value_4", key = key, v = v))?;
            }
            Ok(v.to_string())
        }
        "XRAY_STORE_DIR" => {
            if !v.is_empty() {
                let d = Path::new(v);
                std::fs::create_dir_all(d).with_context(|| tf!("server_settings.check_value_5", v = v))?;
                let probe = d.join(".xray-write-test");
                std::fs::write(&probe, b"ok").with_context(|| tf!("server_settings.check_value_6", v = v))?;
                std::fs::remove_file(&probe).ok();
            }
            Ok(v.to_string())
        }
        _ => bail!("{}", tf!("server_settings.check_value_7", key = key)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsn_round_trip_with_quoting() {
        let i = Instance {
            name: String::new(),
            host: "db.example".into(),
            port: 5433,
            dbname: "postgres".into(),
            user: "xray_mon".into(),
            password: "it's a pass\\word".into(),
            sslmode: "require".into(),
            sslrootcert: String::new(),
        };
        let back = Instance::from_dsn("", &i.dsn()).unwrap();
        assert_eq!(back, i);
        assert!(i.validate(false).is_ok());
        assert!(Instance { name: "a b".into(), ..i.clone() }.validate(true).is_err());
        assert!(Instance { name: String::new(), ..i.clone() }.validate(true).is_err());
        assert!(Instance { host: " ".into(), ..i }.validate(false).is_err());
    }

    #[test]
    fn values_are_checked() {
        assert_eq!(check_value("XRAY_POLL_MS", " 500 ").unwrap(), "500");
        assert!(check_value("XRAY_POLL_MS", "0").is_err());
        assert!(check_value("XRAY_POLL_MS", "fast").is_err());
        assert_eq!(check_value("XRAY_LISTEN", "0.0.0.0:8080").unwrap(), "0.0.0.0:8080");
        assert!(check_value("XRAY_LISTEN", "8080").is_err());
        assert!(check_value("PG_DSN", "x").is_err());
        assert!(check_value("XRAY_TLS_CERT", "/nonexistent/cert").is_err());
        assert_eq!(check_value("XRAY_TLS_CERT", "").unwrap(), "");
    }
}
