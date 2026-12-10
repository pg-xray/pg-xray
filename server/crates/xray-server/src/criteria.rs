//! Judgment criteria: every threshold the server and the screen judge by, in one table.
//!
//! Each indicator has a default warn/crit pair. An admin may set an individual value per indicator
//! (and, in Pro, per server). The sensitivity is a multiplier on whatever value applies:
//! effective = (server value | global value | default) × (server scale | global scale).
//! A scale below 1 is more sensitive (lower thresholds, shorter holds). Fixed indicators are
//! absolute limits of PostgreSQL itself (wraparound) and ignore the scale.
//! Saved values apply to judgments from then on; stored incidents are not judged again.

use crate::auth::{Role, Session};
use crate::lang::t;
use crate::server_settings as ss;
use crate::Hub;
use anyhow::{ensure, Result};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FILE: &str = "criteria.json";
pub const SCALE_MIN: f64 = 0.25;
pub const SCALE_MAX: f64 = 4.0;

/// One indicator. `single`: one value (a duration); `fixed`: not scaled by the sensitivity.
pub struct Def {
    pub key: &'static str,
    pub group: &'static str,
    pub unit: &'static str,
    pub warn: f64,
    pub crit: f64,
    pub single: bool,
    pub fixed: bool,
}

const fn d(key: &'static str, group: &'static str, unit: &'static str, warn: f64, crit: f64) -> Def {
    Def { key, group, unit, warn, crit, single: false, fixed: false }
}
const fn one(key: &'static str, unit: &'static str, v: f64) -> Def {
    Def { key, group: "time", unit, warn: v, crit: v, single: true, fixed: false }
}

/// Labels and descriptions come from lang: criteria.<key> and criteria.<key>_d.
pub const DEFS: &[Def] = &[
    // CPU: the only indicator measured against the vCPUs (sessions on CPU, incl. those waiting for one).
    d("cpu_pct", "load", "%", 100.0, 150.0),
    // A wait class: sessions waiting there AND that many times its usual level (both must hold).
    d("wait_sessions", "load", "sessions", 1.5, 2.5),
    d("wait_ratio", "load", "x", 2.0, 3.0),
    // Buffer evictions against their usual rate (floor 500/s so a quiet server's noise is ignored).
    d("evict_ratio", "load", "x", 3.0, 6.0),
    // WAL files waiting for the archiver (a failed archive is always critical).
    d("archive_ready", "load", "files", 10.0, 50.0),
    one("red_hold", "s", 30.0),
    one("incident_open", "s", 5.0),
    one("incident_close", "s", 15.0),
    // Pro: a statement running this long is mapped to its execution plan (plans.rs).
    // Not scaled by the sensitivity: it decides which plans are kept, not what turns red.
    Def { key: "long_query", group: "time", unit: "s", warn: 5.0, crit: 5.0, single: true, fixed: true },
    d("repl_lag", "repl", "s", 30.0, 300.0),
    // WAL a slot keeps, as % of the room WAL has (max_slot_wal_keep_size, or the WAL disk's free space).
    d("slot_pct", "repl", "%", 50.0, 80.0),
    // A standby's received-but-not-replayed WAL, as % of its WAL disk's free space.
    d("backlog_pct", "repl", "%", 30.0, 60.0),
    d("xmin_hours", "health", "h", 1.0, 6.0),
    Def { key: "xid_pct", group: "health", unit: "%", warn: 50.0, crit: 75.0, single: false, fixed: true },
];

pub fn def(key: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.key == key)
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Pair {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crit: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Layer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(default)]
    pub values: BTreeMap<String, Pair>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Criteria {
    #[serde(flatten)]
    pub global: Layer,
    /// Pro: per server (instance name; "" is the single target).
    #[serde(default)]
    pub servers: BTreeMap<String, Layer>,
}

/// The values one server judges by.
#[derive(Debug, Clone, PartialEq)]
pub struct Eff {
    pub scale: f64,
    v: Vec<(f64, f64)>,
}

impl Default for Eff {
    fn default() -> Self {
        Criteria::default().effective("", false)
    }
}

impl Eff {
    fn get(&self, key: &str) -> (f64, f64) {
        DEFS.iter().position(|d| d.key == key).map(|i| self.v[i]).unwrap_or((f64::MAX, f64::MAX))
    }
    pub fn warn(&self, key: &str) -> f32 {
        self.get(key).0 as f32
    }
    pub fn crit(&self, key: &str) -> f32 {
        self.get(key).1 as f32
    }
    /// A single-valued duration in ms.
    pub fn ms(&self, key: &str) -> i64 {
        (self.get(key).0 * 1000.0).round() as i64
    }
    /// 0, 1 (warn) or 2 (crit) for a value where higher is worse.
    pub fn level(&self, key: &str, v: f64) -> u8 {
        let (w, c) = self.get(key);
        if v >= c {
            2
        } else if v >= w {
            1
        } else {
            0
        }
    }
    pub fn json(&self) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        for (d, (w, c)) in DEFS.iter().zip(&self.v) {
            m.insert(d.key.into(), serde_json::json!({"warn": round(*w), "crit": round(*c)}));
        }
        serde_json::Value::Object(m)
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Criteria {
    pub fn effective(&self, name: &str, pro: bool) -> Eff {
        let srv = if pro { self.servers.get(name) } else { None };
        let scale = srv.and_then(|s| s.scale).or(self.global.scale).unwrap_or(1.0).clamp(SCALE_MIN, SCALE_MAX);
        let v = DEFS
            .iter()
            .map(|d| {
                let pick = |f: fn(&Pair) -> Option<f64>| {
                    srv.and_then(|s| s.values.get(d.key)).and_then(f).or_else(|| self.global.values.get(d.key).and_then(f))
                };
                let w = pick(|p| p.warn).unwrap_or(d.warn);
                let c = if d.single { w } else { pick(|p| p.crit).unwrap_or(d.crit).max(w) };
                if d.fixed {
                    (w, c)
                } else {
                    (w * scale, c * scale)
                }
            })
            .collect();
        Eff { scale, v }
    }

    fn check(mut self, pro: bool) -> Result<Self> {
        if !pro {
            self.servers.clear();
        }
        let mut layers: Vec<&mut Layer> = vec![&mut self.global];
        layers.extend(self.servers.values_mut());
        for l in layers {
            if let Some(s) = l.scale {
                ensure!(s.is_finite() && (SCALE_MIN..=SCALE_MAX).contains(&s), "{}", t("criteria.bad_scale"));
            }
            l.values.retain(|_, p| p.warn.is_some() || p.crit.is_some());
            for (k, p) in &l.values {
                let d = def(k).ok_or_else(|| anyhow::anyhow!("{}: {k}", t("criteria.bad_key")))?;
                for v in [p.warn, p.crit].into_iter().flatten() {
                    ensure!(v.is_finite() && v > 0.0 && v < 1e12, "{}: {k}", t("criteria.bad_value"));
                }
                if let (Some(w), Some(c)) = (p.warn, p.crit) {
                    ensure!(d.single || w <= c, "{}: {k}", t("criteria.bad_order"));
                }
            }
        }
        self.servers.retain(|_, l| l.scale.is_some() || !l.values.is_empty());
        Ok(self)
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> Criteria {
    match std::fs::read_to_string(path(dir)) {
        Ok(t) => serde_json::from_str(&t).unwrap_or_else(|e| {
            tracing::warn!("{FILE}: {e}; using the defaults");
            Criteria::default()
        }),
        Err(_) => Criteria::default(),
    }
}

fn pro(hub: &Hub) -> bool {
    hub.list.first().map(|(_, s)| s.edition().allows_storage()).unwrap_or(false)
}

/// Gives every server the values it judges by now.
pub fn apply(hub: &Hub, c: &Criteria) {
    let pro = pro(hub);
    for (name, s) in &hub.list {
        s.set_criteria(c.effective(name, pro));
    }
}

#[derive(Deserialize)]
pub struct Q {
    instance: Option<String>,
}

fn reply(c: &Criteria, hub: &Hub, inst: Option<&str>) -> Response {
    let pro = pro(hub);
    let defs: Vec<_> = DEFS
        .iter()
        .map(|d| {
            serde_json::json!({
                "key": d.key, "group": d.group, "unit": d.unit, "warn": d.warn, "crit": d.crit,
                "single": d.single, "fixed": d.fixed,
                "label": t(&format!("criteria.{}", d.key)), "desc": t(&format!("criteria.{}_d", d.key)),
            })
        })
        .collect();
    let mut eff = serde_json::Map::new();
    for (name, _) in &hub.list {
        if inst.is_none_or(|i| i == name) {
            eff.insert(name.clone(), c.effective(name, pro).json());
        }
    }
    Json(serde_json::json!({
        "scale": c.global.scale.unwrap_or(1.0),
        "values": c.global.values,
        "servers": if pro { serde_json::to_value(&c.servers).unwrap_or_default() } else { serde_json::json!({}) },
        "defs": defs,
        "effective": eff,
        "pro": pro,
        "scale_min": SCALE_MIN, "scale_max": SCALE_MAX,
    }))
    .into_response()
}

fn bad(msg: impl std::fmt::Display) -> Response {
    (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": msg.to_string()}))).into_response()
}

/// GET /api/criteria[?instance=]: the table, the saved values and what each server judges by.
pub async fn get(State(hub): State<Arc<Hub>>, Query(q): Query<Q>) -> Response {
    reply(&load(&ss::data_dir()), &hub, q.instance.as_deref())
}

#[derive(Deserialize)]
pub struct Put {
    #[serde(default)]
    scale: Option<f64>,
    #[serde(default)]
    values: BTreeMap<String, Pair>,
    #[serde(default)]
    servers: BTreeMap<String, Layer>,
}

/// PUT /api/criteria: admins replace the saved values; they apply from the next judgment on.
pub async fn put(State(hub): State<Arc<Hub>>, Extension(s): Extension<Session>, Json(req): Json<Put>) -> Response {
    if s.role != Role::Admin {
        s.audit("denied", false, "PUT /api/criteria");
        return StatusCode::FORBIDDEN.into_response();
    }
    let scale = req.scale.filter(|x| (x - 1.0).abs() > 1e-9);
    let c = Criteria { global: Layer { scale, values: req.values }, servers: req.servers };
    let c = match c.check(pro(&hub)) {
        Ok(c) => c,
        Err(e) => return bad(format!("{e:#}")),
    };
    let text = match serde_json::to_string_pretty(&c) {
        Ok(t) => t,
        Err(e) => return bad(e),
    };
    if let Err(e) = ss::write_private(&path(&ss::data_dir()), &text) {
        return bad(format!("{e:#}"));
    }
    apply(&hub, &c);
    s.audit(
        "criteria",
        true,
        format!("scale {:.2}, {} value(s), {} server(s)", c.global.scale.unwrap_or(1.0), c.global.values.len(), c.servers.len()),
    );
    reply(&c, &hub, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_multiplies_the_value_that_applies() {
        let mut c = Criteria::default();
        let e = c.effective("a", true);
        assert_eq!(e.warn("cpu_pct"), 100.0);
        c.global.scale = Some(1.5);
        c.global.values.insert("cpu_pct".into(), Pair { warn: Some(120.0), crit: None });
        let e = c.effective("a", true);
        assert_eq!(e.warn("cpu_pct"), 180.0);
        assert_eq!(e.crit("cpu_pct"), 225.0);
        assert_eq!(e.ms("red_hold"), 45_000);
        // Fixed: PostgreSQL's own limit.
        assert_eq!(e.warn("xid_pct"), 50.0);
        // Per server, Pro only.
        c.servers.insert("a".into(), Layer { scale: Some(0.5), values: BTreeMap::new() });
        assert_eq!(c.effective("a", true).warn("cpu_pct"), 60.0);
        assert_eq!(c.effective("a", false).warn("cpu_pct"), 180.0);
        assert_eq!(c.effective("b", true).warn("cpu_pct"), 180.0);
    }

    #[test]
    fn check_rejects_bad_values() {
        let mut c = Criteria::default();
        c.global.values.insert("nope".into(), Pair { warn: Some(1.0), crit: None });
        assert!(c.clone().check(true).is_err());
        c.global.values.clear();
        c.global.values.insert("cpu_pct".into(), Pair { warn: Some(200.0), crit: Some(100.0) });
        assert!(c.clone().check(true).is_err());
        c.global.values.clear();
        c.global.scale = Some(9.0);
        assert!(c.clone().check(true).is_err());
        c.global.scale = Some(2.0);
        c.servers.insert("x".into(), Layer { scale: Some(0.5), values: BTreeMap::new() });
        assert!(c.clone().check(false).unwrap().servers.is_empty());
        assert_eq!(c.check(true).unwrap().servers.len(), 1);
    }
}
