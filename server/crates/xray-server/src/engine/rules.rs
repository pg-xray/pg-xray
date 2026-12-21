//! Pro: user rules. A rule watches one value over the last 10 s and becomes a warning once
//! its condition has held for `for_s` seconds. Warnings join the health warnings, so they
//! reach the screen and the alert channels the same way.
//!
//! `rules.json` in the data directory (or `XRAY_RULES_FILE`), re-read when it changes:
//! ```json
//! {"rules": [{"name": "WAL surge", "value": "wal_bytes", "agg": "avg", "op": ">", "threshold": 50000000,
//!             "for_s": 60, "level": "warn", "message": "check whether a batch job is running"}]}
//! ```
//! Values: any metric name (counters per second), `db_time_aas`, `load_pct`, `cpu_cores`,
//! `class.<cpu|io|wal|sync_rep|lock|lwlock|buffer_pin|temp|other>` (average sessions).

use crate::lang::t;
use crate::tf;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;
use xray_protocol::{HealthWarning, Verdict, METRIC_NAMES};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Rule {
    pub name: String,
    pub value: String,
    /// avg (default) | max — of the 10 s window; class and verdict values are averages.
    #[serde(default = "default_agg")]
    pub agg: String,
    pub op: String,
    pub threshold: f64,
    #[serde(default)]
    pub for_s: u32,
    /// warn (default) | critical
    #[serde(default = "default_level")]
    pub level: String,
    #[serde(default)]
    pub message: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn default_agg() -> String {
    "avg".into()
}
fn default_level() -> String {
    "warn".into()
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq)]
pub struct RulesFile {
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Rule {
    pub fn problem(&self) -> Option<String> {
        let known = METRIC_NAMES.contains(&self.value.as_str())
            || matches!(self.value.as_str(), "db_time_aas" | "load_pct" | "cpu_cores")
            || self
                .value
                .strip_prefix("class.")
                .is_some_and(|c| matches!(c, "cpu" | "io" | "wal" | "sync_rep" | "lock" | "lwlock" | "buffer_pin" | "temp" | "other"));
        if self.name.trim().is_empty() {
            Some(t("rules.problem").into())
        } else if !known {
            Some(tf!("rules.problem_2", value = self.value))
        } else if !matches!(self.op.as_str(), ">" | ">=" | "<" | "<=") {
            Some(tf!("rules.problem_3", op = self.op))
        } else if !matches!(self.agg.as_str(), "avg" | "max") {
            Some(tf!("rules.problem_4", agg = self.agg))
        } else if !matches!(self.level.as_str(), "warn" | "critical") {
            Some(tf!("rules.problem_5", level = self.level))
        } else {
            None
        }
    }

    fn holds(&self, v: f64) -> bool {
        match self.op.as_str() {
            ">" => v > self.threshold,
            ">=" => v >= self.threshold,
            "<" => v < self.threshold,
            "<=" => v <= self.threshold,
            _ => false,
        }
    }
}

/// What one evaluation looks at: the last 10 s.
pub struct Window<'a> {
    pub avg: &'a [f32],
    pub max: &'a [f32],
    pub verdict: &'a Verdict,
}

impl Window<'_> {
    pub fn value(&self, r: &Rule) -> Option<f64> {
        if let Some(i) = METRIC_NAMES.iter().position(|m| *m == r.value) {
            let v = if r.agg == "max" { self.max.get(i) } else { self.avg.get(i) };
            return v.map(|x| *x as f64);
        }
        Some(match r.value.as_str() {
            "db_time_aas" => self.verdict.db_time_aas as f64,
            "load_pct" => self.verdict.load_pct as f64,
            "cpu_cores" => self.verdict.cpu_cores as f64,
            v => {
                let c = v.strip_prefix("class.")?;
                self.verdict.classes.iter().find(|x| x.class == c).map(|x| x.aas as f64).unwrap_or(0.0)
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RuleState {
    pub name: String,
    pub value: Option<f64>,
    /// When the condition started holding (still holding).
    pub since_ms: Option<i64>,
    pub firing: bool,
    pub problem: Option<String>,
}

#[derive(Default)]
pub struct RuleEngine {
    path: Option<PathBuf>,
    mtime: Option<SystemTime>,
    pub file: RulesFile,
    since: HashMap<String, i64>,
    pub states: Vec<RuleState>,
}

impl RuleEngine {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut e = Self { path, ..Default::default() };
        e.reload_if_changed();
        e
    }

    pub fn path_from_env() -> Option<PathBuf> {
        match std::env::var("XRAY_RULES_FILE").ok().filter(|s| !s.is_empty()) {
            Some(p) => Some(PathBuf::from(p)),
            None => Some(PathBuf::from(std::env::var("XRAY_DATA_DIR").unwrap_or_else(|_| "./data".into())).join("rules.json")),
        }
    }

    pub fn reload_if_changed(&mut self) {
        let Some(path) = &self.path else { return };
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if mtime == self.mtime {
            return;
        }
        self.mtime = mtime;
        if mtime.is_none() {
            self.file = RulesFile::default();
            return;
        }
        match std::fs::read_to_string(path).map_err(anyhow::Error::from).and_then(|s| Ok(serde_json::from_str::<RulesFile>(&s)?)) {
            Ok(f) => {
                for r in &f.rules {
                    if let Some(p) = r.problem() {
                        tracing::warn!("rules: '{}': {p}", r.name);
                    }
                }
                tracing::info!("rules: {} rule(s) from {}", f.rules.len(), path.display());
                self.file = f;
                self.since.clear();
            }
            Err(e) => tracing::warn!("rules: cannot read {}: {e:#}; keeping the previous rules", path.display()),
        }
    }

    /// Evaluates every rule at `now_ms`; returns the warnings of rules that hold long enough.
    pub fn evaluate(&mut self, now_ms: i64, w: Option<&Window>) -> Vec<HealthWarning> {
        let mut out = vec![];
        let mut states = vec![];
        for r in &self.file.rules {
            let problem = r.problem();
            let value = if problem.is_none() && r.enabled { w.and_then(|w| w.value(r)) } else { None };
            let holds = value.is_some_and(|v| r.holds(v));
            let since = if holds {
                Some(*self.since.entry(r.name.clone()).or_insert(now_ms))
            } else {
                self.since.remove(&r.name);
                None
            };
            let firing = since.is_some_and(|s| now_ms - s >= r.for_s as i64 * 1000);
            if firing {
                let v = value.unwrap_or(0.0);
                out.push(HealthWarning {
                    key: format!("rule:{}", r.name),
                    level: r.level.clone(),
                    title: tf!("rules.evaluate", name = r.name),
                    detail: format!(
                        "{} {} {} {} {}{}{}",
                        r.value,
                        if r.agg == "max" { t("rules.evaluate_2") } else { t("rules.evaluate_3") },
                        short(v),
                        r.op,
                        short(r.threshold),
                        if r.for_s > 0 { tf!("rules.evaluate_4", for_s = r.for_s) } else { String::new() },
                        if r.message.is_empty() { String::new() } else { format!(". {}", r.message) }
                    ),
                });
            }
            states.push(RuleState { name: r.name.clone(), value, since_ms: since, firing, problem });
        }
        self.states = states;
        out
    }
}

fn short(v: f64) -> String {
    let a = v.abs();
    if a >= 1e9 {
        format!("{:.2}G", v / 1e9)
    } else if a >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if a >= 1e3 {
        format!("{:.1}k", v / 1e3)
    } else if a >= 10.0 || v == v.trunc() {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_protocol::{ClassShare, MetricId, ZoneId, METRIC_DIM};

    fn verdict(lock: f32) -> Verdict {
        Verdict {
            state: "ok".into(),
            primary_zone: None,
            primary_class: None,
            headline: String::new(),
            db_time_aas: lock + 0.5,
            cpu_cores: 4.0,
            load_pct: 0.0,
            classes: vec![ClassShare { class: "lock".into(), label: "Locks".into(), zone: ZoneId::Concurrency, aas: lock, share: 0.9 }],
            evidence: vec![],
            level: 0,
            reasons: vec![],
        }
    }

    fn engine(json: &str) -> RuleEngine {
        RuleEngine { file: serde_json::from_str(json).unwrap(), ..Default::default() }
    }

    #[test]
    fn fires_after_holding_for_its_duration_and_clears() {
        let mut e =
            engine(r#"{"rules":[{"name":"WAL 폭증","value":"wal_bytes","op":">","threshold":50000000,"for_s":60,"message":"배치 확인"}]}"#);
        let mut avg = vec![0.0f32; METRIC_DIM];
        avg[MetricId::WalBytes as usize] = 63_200_000.0;
        let v = verdict(0.0);
        let w = Window { avg: &avg, max: &avg, verdict: &v };
        assert!(e.evaluate(0, Some(&w)).is_empty());
        assert!(e.evaluate(55_000, Some(&w)).is_empty(), "not yet 60 s");
        let out = e.evaluate(60_000, Some(&w));
        assert_eq!(out[0].key, "rule:WAL 폭증");
        assert_eq!(out[0].detail, "wal_bytes avg 63.20M > 50.00M, for over 60s. 배치 확인");
        assert!(e.states[0].firing);
        // a dip resets the clock
        avg[MetricId::WalBytes as usize] = 1.0;
        let w2 = Window { avg: &avg, max: &avg, verdict: &v };
        assert!(e.evaluate(65_000, Some(&w2)).is_empty());
        assert_eq!(e.states[0].since_ms, None);
        // no data: nothing holds
        assert!(e.evaluate(70_000, None).is_empty());
    }

    #[test]
    fn class_values_max_agg_and_bad_rules() {
        let mut e = engine(
            r#"{"rules":[
              {"name":"락","value":"class.lock","op":">=","threshold":2,"level":"critical"},
              {"name":"최대 연결","value":"conn_total","agg":"max","op":">","threshold":90},
              {"name":"오타","value":"wal_byte","op":">","threshold":1},
              {"name":"꺼짐","value":"conn_total","op":">","threshold":0,"enabled":false}]}"#,
        );
        let mut avg = vec![0.0f32; METRIC_DIM];
        let mut max = avg.clone();
        avg[MetricId::ConnTotal as usize] = 50.0;
        max[MetricId::ConnTotal as usize] = 95.0;
        let v = verdict(2.5);
        let out = e.evaluate(0, Some(&Window { avg: &avg, max: &max, verdict: &v }));
        assert_eq!(
            out.iter().map(|w| (w.key.as_str(), w.level.as_str())).collect::<Vec<_>>(),
            [("rule:락", "critical"), ("rule:최대 연결", "warn")]
        );
        assert_eq!(e.states[2].problem.as_deref(), Some("Unknown value 'wal_byte'"));
        assert!(!e.states[3].firing);
    }
}
