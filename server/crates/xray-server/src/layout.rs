//! Each account's screen layout (sizes of the dragged dividers), kept in
//! `<XRAY_DATA_DIR>/layouts.json` (mode 0600) so it follows the account across browsers and restarts.

use crate::auth::Session;
use crate::server_settings as ss;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_KEYS: usize = 32;

static LOCK: Mutex<()> = Mutex::new(());

fn path() -> PathBuf {
    ss::data_dir().join("layouts.json")
}

fn load() -> Map<String, Value> {
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Only numbers under short keys: sizes in px (or %), nothing else is kept.
pub fn clean(v: &Value) -> Option<Map<String, Value>> {
    let o = v.as_object()?;
    let m: Map<String, Value> = o
        .iter()
        .filter(|(k, v)| k.len() <= 24 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && v.as_f64().is_some_and(|x| x.is_finite() && (0.0..=10_000.0).contains(&x)))
        .take(MAX_KEYS)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Some(m)
}

/// GET /api/layout: the signed-in account's layout ({} when none).
pub async fn get(Extension(s): Extension<Session>) -> Response {
    let _g = LOCK.lock().unwrap();
    Json(load().remove(&s.user).unwrap_or_else(|| Value::Object(Map::new()))).into_response()
}

/// PUT /api/layout: replaces the account's layout ({} resets it).
pub async fn put(Extension(s): Extension<Session>, Json(v): Json<Value>) -> Response {
    let Some(m) = clean(&v) else { return StatusCode::BAD_REQUEST.into_response() };
    let _g = LOCK.lock().unwrap();
    let mut all = load();
    if m.is_empty() {
        all.remove(&s.user);
    } else {
        all.insert(s.user.clone(), Value::Object(m.clone()));
    }
    let text = serde_json::to_string_pretty(&all).unwrap_or_default();
    if let Err(e) = ss::write_private(&path(), &text) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": format!("{e:#}")}))).into_response();
    }
    Json(Value::Object(m)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sizes_are_kept() {
        let v = serde_json::json!({"pw": 420, "fh": 160.5, "bad key": 1, "x": "text", "neg": -3, "big": 1e9});
        let m = clean(&v).unwrap();
        assert_eq!(m.len(), 2);
        assert!(clean(&serde_json::json!([1, 2])).is_none());
    }
}
