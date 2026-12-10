//! What another edition adds to this server. The plain build has none: no licence, no stored
//! history, memory only. The Pro edition (pro-server) registers one before `run`.

use crate::store::Store;
use crate::Hub;
use axum::Router;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use xray_protocol::Edition;

/// Instances watched without an addon.
pub const BASE_INSTANCES: usize = 5;

/// What the licence clock saw on one reading of the database clock.
pub struct Observation {
    /// How far the database clock is behind the latest time already seen.
    pub behind_ms: i64,
    /// The edition changed (licence installed, expired, ...), with the reason.
    pub changed: Option<(Edition, String)>,
}

/// One instance's view of the licence (each instance judges it by its own database clock).
pub trait Licence: Send + Sync {
    fn edition(&self) -> Edition;
    fn describe(&self) -> String;
    /// None: no limit.
    fn instance_limit(&self) -> Option<usize>;
    fn observe(&self, db_now_ms: i64, evidence: &[i64]) -> Observation;
    /// How far behind the database clock may be before viewers are warned.
    fn rollback_warn_ms(&self) -> i64;
}

pub trait Addon: Send + Sync {
    /// Name in the log line at start ("Pro").
    fn name(&self) -> &'static str;
    /// Log lines at start (licence, retention).
    fn startup(&self, base: &Path);
    fn licence(&self, base: &Path) -> Arc<dyn Licence>;
    /// The instance's stored history, when the licence allows it.
    fn open_store(&self, label: &str, dir: &Path) -> anyhow::Result<Option<Box<dyn Store>>>;
    /// Extra API routes.
    fn routes(&self) -> Router<Arc<Hub>>;
    /// Background tasks over every instance (e.g. the storage size limit).
    fn spawn(&self, hub: &Arc<Hub>);
    /// The web UI's addition, placed inside web/app.js when it is served.
    fn script(&self) -> &'static str;
    /// Phrases (lang.json of the addon's language file), merged over the server's.
    fn phrases(&self) -> &'static str;
    /// Checks a pasted licence: Ok(description) or Err(why it is refused).
    fn check_licence(&self, text: &str) -> Result<String, String>;
    /// `pg-xray check`: one line about the licence, and whether it is a warning.
    fn check_lines(&self, base: &Path) -> Vec<(bool, String)>;
}

static ADDON: OnceLock<Box<dyn Addon>> = OnceLock::new();

/// Registers the addon; call once, before `run`.
pub fn set(a: Box<dyn Addon>) {
    if ADDON.set(a).is_err() {
        panic!("addon registered twice");
    }
}

pub fn get() -> Option<&'static dyn Addon> {
    ADDON.get().map(|b| b.as_ref())
}
