//! Which PostgreSQL servers to watch. One: `PG_DSN` (as before). Several: a JSON file in
//! `XRAY_TARGETS`:
//! ```json
//! {"instances": [
//!   {"name": "orders",  "dsn_env": "ORDERS_DSN"},
//!   {"name": "billing", "dsn": "postgres://xray@billing-db/postgres?sslmode=verify-full"}
//! ]}
//! ```
//! `dsn_env` names an environment variable holding the connection string, so passwords stay
//! out of the file. Each instance keeps its data in `<store>/<name>`, where the store is
//! `XRAY_STORE_DIR` (Pro, settable in the UI) or else `XRAY_DATA_DIR`.
//! Instances saved in the web UI (settings.json) take the place of both.

use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
struct Entry {
    name: String,
    #[serde(default)]
    dsn: Option<String>,
    #[serde(default)]
    dsn_env: Option<String>,
}

#[derive(Debug, Deserialize)]
struct File {
    instances: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// "" for the single PG_DSN target (keeps the old data layout and alert names).
    pub name: String,
    /// None: demo mode (no PG_DSN).
    pub dsn: Option<String>,
    /// Where this instance's Pro store (DuckDB) lives.
    pub data_dir: PathBuf,
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Reads the targets from the environment.
pub fn from_env(data: &Path) -> anyhow::Result<Vec<Target>> {
    let store = std::env::var("XRAY_STORE_DIR").ok().filter(|s| !s.is_empty()).map(PathBuf::from);
    let base = store.as_deref().unwrap_or(data);
    if let Some(list) = crate::server_settings::instances() {
        return Ok(match list.as_slice() {
            [one] if one.name.is_empty() => vec![Target { name: String::new(), dsn: Some(one.dsn()), data_dir: base.to_path_buf() }],
            many => many.iter().map(|i| Target { name: i.name.clone(), dsn: Some(i.dsn()), data_dir: base.join(&i.name) }).collect(),
        });
    }
    match std::env::var("XRAY_TARGETS").ok().filter(|s| !s.is_empty()) {
        Some(path) => {
            let text = std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("XRAY_TARGETS {path}: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if text.contains("@") && std::fs::metadata(&path).map(|m| m.permissions().mode() & 0o077 != 0).unwrap_or(false) {
                    tracing::warn!("{path} can be read by other users and may hold passwords: use dsn_env, or chmod 600");
                }
            }
            parse(&text, base, |k| std::env::var(k).ok())
        }
        None => Ok(vec![Target {
            name: String::new(),
            dsn: std::env::var("PG_DSN").ok().filter(|s| !s.is_empty()),
            data_dir: base.to_path_buf(),
        }]),
    }
}

pub fn parse(text: &str, base: &Path, env: impl Fn(&str) -> Option<String>) -> anyhow::Result<Vec<Target>> {
    let f: File = serde_json::from_str(text)?;
    anyhow::ensure!(!f.instances.is_empty(), "XRAY_TARGETS lists no instances");
    let mut out: Vec<Target> = Vec::new();
    for e in f.instances {
        anyhow::ensure!(valid_name(&e.name), "instance name '{}': use 1–40 letters, digits, - or _", e.name);
        anyhow::ensure!(!out.iter().any(|t| t.name == e.name), "instance '{}' is listed twice", e.name);
        let dsn = match (e.dsn, e.dsn_env) {
            (Some(d), None) => d,
            (None, Some(k)) => env(&k)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("instance '{}': environment variable {k} is not set", e.name))?,
            _ => anyhow::bail!("instance '{}': give exactly one of dsn and dsn_env", e.name),
        };
        out.push(Target { data_dir: base.join(&e.name), name: e.name, dsn: Some(dsn) });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_dsn_and_env() {
        let t = parse(
            r#"{"instances":[{"name":"orders","dsn_env":"O"},{"name":"billing","dsn":"postgres://b/postgres"}]}"#,
            Path::new("/d"),
            |k| (k == "O").then(|| "postgres://o/postgres".to_string()),
        )
        .unwrap();
        assert_eq!(t[0], Target { name: "orders".into(), dsn: Some("postgres://o/postgres".into()), data_dir: "/d/orders".into() });
        assert_eq!(t[1].data_dir, PathBuf::from("/d/billing"));
    }

    #[test]
    fn refuses_bad_files() {
        let p = |s: &str| parse(s, Path::new("/d"), |_| None).unwrap_err().to_string();
        assert!(p(r#"{"instances":[]}"#).contains("no instances"));
        assert!(p(r#"{"instances":[{"name":"../x","dsn":"d"}]}"#).contains("letters, digits"));
        assert!(p(r#"{"instances":[{"name":"a","dsn":"d"},{"name":"a","dsn":"d"}]}"#).contains("twice"));
        assert!(p(r#"{"instances":[{"name":"a","dsn_env":"NOPE"}]}"#).contains("NOPE is not set"));
        assert!(p(r#"{"instances":[{"name":"a"}]}"#).contains("exactly one"));
    }
}
