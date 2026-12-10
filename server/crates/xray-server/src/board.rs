//! Nodes users add to the engine map, kept in `<XRAY_DATA_DIR>/board.json` (mode 0600).
//!
//! A user node only combines what the extension already streams to the browser: the session
//! states (node, wait event, application, idle in transaction, blocked) and the streamed rates.
//! The browser evaluates it; nothing here or there sends a query to PostgreSQL, so a user node
//! cannot change what the monitored server runs.
//!
//! Free keeps up to [`FREE_NODES`] nodes; Pro has no edition limit (a sanity cap still applies).

use crate::auth::{Role, Session};
use crate::lang::t;
use crate::server_settings as ss;
use crate::tf;
use crate::Hub;
use anyhow::{ensure, Result};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FILE: &str = "board.json";
pub const FREE_NODES: usize = 3;
/// Not an edition limit: keeps the map and the file sane.
const MAX_NODES: usize = 200;
const MAX_SECTIONS: usize = 12;
const MAX_LIST: usize = 40;

/// Values the browser can compute from the stream alone.
pub const METRICS: [&str; 6] = ["active", "itx", "blocked", "evict", "archive", "runq"];
pub const ONLY: [&str; 3] = ["", "itx", "blocked"];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct UserNode {
    pub id: String,
    pub label: String,
    /// A built-in region id (cl, q, c, m, s, d, b) or a user section id.
    pub section: String,
    /// `sessions`: active sessions matching the filters. `metric`: one streamed value.
    pub kind: String,
    /// sessions: built-in node ids; a session in any of them matches.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// sessions: wait events `Type:Event`, or `Type:` for the whole type.
    #[serde(default)]
    pub events: Vec<String>,
    /// sessions: application name contains this (case ignored).
    #[serde(default)]
    pub app: String,
    /// sessions: "" any active, "itx" idle in transaction, "blocked" waiting on another session.
    #[serde(default)]
    pub only: String,
    /// metric: one of [`METRICS`].
    #[serde(default)]
    pub metric: String,
    /// Amber at or above this value (None: the map's usual rule).
    #[serde(default)]
    pub warn: Option<f64>,
    /// Red at or above this value.
    #[serde(default)]
    pub crit: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Board {
    #[serde(default)]
    pub sections: Vec<Section>,
    #[serde(default)]
    pub nodes: Vec<UserNode>,
}

const REGIONS: [&str; 7] = ["cl", "q", "c", "m", "s", "d", "b"];

fn id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn text_ok(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.chars().any(char::is_control)
}

fn finite(v: Option<f64>) -> bool {
    v.map_or(true, |x| x.is_finite() && x >= 0.0)
}

impl Board {
    /// Checks the board and trims its texts. `limit`: the most nodes this edition keeps.
    pub fn check(mut self, limit: usize) -> Result<Self> {
        ensure!(self.sections.len() <= MAX_SECTIONS, "{}", tf!("board.sections", max = MAX_SECTIONS));
        ensure!(self.nodes.len() <= limit.min(MAX_NODES), "{}", tf!("board.limit", max = limit.min(MAX_NODES)));
        let mut ids = std::collections::HashSet::new();
        for s in &mut self.sections {
            s.label = s.label.trim().to_string();
            ensure!(id_ok(&s.id) && !REGIONS.contains(&s.id.as_str()), "{}", tf!("board.bad_id", v = s.id));
            ensure!(!s.label.is_empty() && text_ok(&s.label, 30), "{}", tf!("board.bad_label", v = s.label));
            ensure!(ids.insert(s.id.clone()), "{}", tf!("board.bad_id", v = s.id));
        }
        let mut nids = std::collections::HashSet::new();
        for n in &mut self.nodes {
            n.label = n.label.trim().to_string();
            n.app = n.app.trim().to_string();
            ensure!(id_ok(&n.id) && nids.insert(n.id.clone()), "{}", tf!("board.bad_id", v = n.id));
            ensure!(!n.label.is_empty() && text_ok(&n.label, 30), "{}", tf!("board.bad_label", v = n.label));
            ensure!(REGIONS.contains(&n.section.as_str()) || ids.contains(&n.section), "{}", tf!("board.bad_section", v = n.section));
            match n.kind.as_str() {
                "sessions" => {
                    ensure!(n.nodes.len() <= MAX_LIST && n.events.len() <= MAX_LIST, "{}", t("board.too_many"));
                    for x in n.nodes.iter().chain(n.events.iter()) {
                        ensure!(!x.is_empty() && text_ok(x, 80), "{}", tf!("board.bad_source", v = x));
                    }
                    ensure!(text_ok(&n.app, 60), "{}", tf!("board.bad_source", v = n.app));
                    ensure!(ONLY.contains(&n.only.as_str()), "{}", tf!("board.bad_source", v = n.only));
                    n.metric.clear();
                }
                "metric" => {
                    ensure!(METRICS.contains(&n.metric.as_str()), "{}", tf!("board.bad_source", v = n.metric));
                    n.nodes.clear();
                    n.events.clear();
                    n.app.clear();
                    n.only.clear();
                }
                k => anyhow::bail!("{}", tf!("board.bad_kind", v = k)),
            }
            ensure!(finite(n.warn) && finite(n.crit), "{}", t("board.bad_level"));
            if let (Some(w), Some(c)) = (n.warn, n.crit) {
                ensure!(w <= c, "{}", t("board.bad_level"));
            }
        }
        Ok(self)
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> Result<Board> {
    match std::fs::read_to_string(path(dir)) {
        Ok(t) => Ok(serde_json::from_str(&t)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Board::default()),
        Err(e) => Err(e.into()),
    }
}

fn limit(hub: &Hub) -> usize {
    let pro = hub.list.first().map(|(_, s)| s.edition().allows_storage()).unwrap_or(false);
    if pro {
        MAX_NODES
    } else {
        FREE_NODES
    }
}

fn reply(b: &Board, hub: &Hub) -> Response {
    let lim = limit(hub);
    Json(serde_json::json!({
        "sections": b.sections,
        // Free shows the first nodes it keeps (a board saved under Pro may hold more).
        "nodes": b.nodes.iter().take(lim).collect::<Vec<_>>(),
        "hidden": b.nodes.len().saturating_sub(lim),
        "limit": if lim >= MAX_NODES { serde_json::Value::Null } else { lim.into() },
        "metrics": METRICS,
    }))
    .into_response()
}

fn bad(msg: impl std::fmt::Display) -> Response {
    (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": msg.to_string()}))).into_response()
}

/// GET /api/board: every signed-in user sees the board.
pub async fn get(State(hub): State<Arc<Hub>>) -> Response {
    match load(&ss::data_dir()) {
        Ok(b) => reply(&b, &hub),
        Err(e) => bad(format!("{e:#}")),
    }
}

/// PUT /api/board: admins replace it.
pub async fn put(State(hub): State<Arc<Hub>>, Extension(s): Extension<Session>, Json(req): Json<Board>) -> Response {
    if s.role != Role::Admin {
        s.audit("denied", false, "PUT /api/board");
        return StatusCode::FORBIDDEN.into_response();
    }
    let b = match req.check(limit(&hub)) {
        Ok(b) => b,
        Err(e) => return bad(format!("{e:#}")),
    };
    let text = match serde_json::to_string_pretty(&b) {
        Ok(t) => t,
        Err(e) => return bad(e),
    };
    if let Err(e) = ss::write_private(&path(&ss::data_dir()), &text) {
        return bad(format!("{e:#}"));
    }
    s.audit("board", true, format!("{} node(s), {} section(s)", b.nodes.len(), b.sections.len()));
    reply(&b, &hub)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str) -> UserNode {
        UserNode { id: id.into(), label: "결제 락".into(), section: "c".into(), kind: "sessions".into(), events: vec!["Lock:".into()], ..Default::default() }
    }

    #[test]
    fn free_keeps_three_nodes() {
        let b = Board { sections: vec![], nodes: (0..4).map(|i| node(&format!("n{i}"))).collect() };
        assert!(b.clone().check(FREE_NODES).is_err());
        assert!(b.check(MAX_NODES).is_ok());
    }

    #[test]
    fn rejects_unknown_metric_section_and_levels() {
        let mut n = node("a");
        n.kind = "metric".into();
        n.metric = "select 1".into();
        assert!(Board { sections: vec![], nodes: vec![n] }.check(9).is_err());
        let mut n = node("a");
        n.section = "nowhere".into();
        assert!(Board { sections: vec![], nodes: vec![n] }.check(9).is_err());
        let mut n = node("a");
        n.warn = Some(5.0);
        n.crit = Some(2.0);
        assert!(Board { sections: vec![], nodes: vec![n] }.check(9).is_err());
    }

    #[test]
    fn user_sections_hold_nodes() {
        let mut n = node("a");
        n.section = "pay".into();
        let b = Board { sections: vec![Section { id: "pay".into(), label: " 결제 ".into() }], nodes: vec![n] }.check(9).unwrap();
        assert_eq!(b.sections[0].label, "결제");
        assert!(Board { sections: vec![Section { id: "q".into(), label: "x".into() }], nodes: vec![] }.check(9).is_err());
    }
}
