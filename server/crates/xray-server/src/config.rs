//! Server-side settings (environment variables) with their allowed ranges.
//!
//! A value outside its range is clamped to the nearest bound, a value that is not a number falls
//! back to the default; both are logged. The same table is shown in the UI's settings pane.

use crate::lang::t;
use tracing::warn;
use xray_protocol::ServerSetting;

pub struct Bounded {
    pub env: &'static str,
    pub default: i64,
    pub min: i64,
    pub max: i64,
    /// Lang keys (lang/*.toml): `unit()` and `desc()` give the text.
    pub unit: &'static str,
    pub desc: &'static str,
}

pub const POLL_MS: Bounded = Bounded { env: "XRAY_POLL_MS", default: 250, min: 1, max: 5_000, unit: "unit.ms", desc: "config.poll_ms" };
pub const META_MS: Bounded = Bounded { env: "XRAY_META_MS", default: 1_000, min: 1, max: 10_000, unit: "unit.ms", desc: "config.meta_ms" };
pub const RET_5S_DAYS: Bounded =
    Bounded { env: "XRAY_RETENTION_5S_DAYS", default: 2, min: 1, max: 30, unit: "unit.days", desc: "config.ret_5s" };
pub const RET_1M_DAYS: Bounded =
    Bounded { env: "XRAY_RETENTION_1M_DAYS", default: 30, min: 1, max: 365, unit: "unit.days", desc: "config.ret_1m" };
pub const RET_10M_DAYS: Bounded =
    Bounded { env: "XRAY_RETENTION_10M_DAYS", default: 400, min: 1, max: 3_650, unit: "unit.days", desc: "config.ret_10m" };
pub const RET_SESSIONS_HOURS: Bounded =
    Bounded { env: "XRAY_RETENTION_SESSIONS_HOURS", default: 24, min: 1, max: 720, unit: "unit.hours", desc: "config.ret_sessions" };

/// How much recent history each instance keeps in memory: minutes, or (when set) a size in MB,
/// which then decides instead. Viewers see this far back without stored history.
pub const MEMORY_MINUTES: Bounded =
    Bounded { env: "XRAY_MEMORY_MINUTES", default: 5, min: 1, max: 180, unit: "unit.min", desc: "config.memory_minutes" };
pub const MEMORY_MB: Bounded =
    Bounded { env: "XRAY_MEMORY_MB", default: 0, min: 0, max: 4_096, unit: "unit.mb", desc: "config.memory_mb" };

/// Pro: all instances' stored data together kept under this size (0: periods only).
pub const RET_MAX_GB: Bounded =
    Bounded { env: "XRAY_RETENTION_MAX_GB", default: 0, min: 0, max: 100_000, unit: "unit.gb", desc: "config.ret_max_gb" };

/// Every database of the cluster, visited in turn by one connection (collector::dbstats).
pub const DBSTATS_SECS: Bounded =
    Bounded { env: "XRAY_DBSTATS_SECS", default: 60, min: 10, max: 3_600, unit: "unit.s", desc: "config.dbstats_secs" };
pub const DBSTATS_KEEP_SECS: Bounded =
    Bounded { env: "XRAY_DBSTATS_KEEP_SECS", default: 300, min: 60, max: 86_400, unit: "unit.s", desc: "config.dbstats_keep" };
pub const DBSTATS_MAX_KB: Bounded =
    Bounded { env: "XRAY_DBSTATS_MAX_KB", default: 4_096, min: 64, max: 1_048_576, unit: "unit.kb", desc: "config.dbstats_max" };

pub const ALL: [&Bounded; 12] =
    [&POLL_MS, &META_MS, &MEMORY_MINUTES, &MEMORY_MB, &DBSTATS_SECS, &DBSTATS_KEEP_SECS, &DBSTATS_MAX_KB, &RET_5S_DAYS, &RET_1M_DAYS, &RET_10M_DAYS, &RET_SESSIONS_HOURS, &RET_MAX_GB];

impl Bounded {
    pub fn unit(&self) -> &'static str {
        t(self.unit)
    }

    pub fn desc(&self) -> &'static str {
        t(self.desc)
    }

    /// The value from the environment, kept within range.
    pub fn get(&self) -> i64 {
        self.parse(std::env::var(self.env).ok().as_deref())
    }

    fn parse(&self, raw: Option<&str>) -> i64 {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else { return self.default };
        match raw.parse::<i64>() {
            Ok(v) if v < self.min || v > self.max => {
                let c = v.clamp(self.min, self.max);
                warn!("{}={v} is outside {}..{} {}: using {c}", self.env, self.min, self.max, self.unit());
                c
            }
            Ok(v) => v,
            Err(_) => {
                warn!("{}='{raw}' is not a number: using the default {}", self.env, self.default);
                self.default
            }
        }
    }
}

pub fn describe() -> Vec<ServerSetting> {
    ALL.iter()
        .map(|b| ServerSetting {
            env: b.env.into(),
            value: b.get(),
            default: b.default,
            min: b.min,
            max: b.max,
            unit: b.unit().into(),
            desc: b.desc().into(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_and_falls_back() {
        assert_eq!(POLL_MS.parse(None), 250);
        assert_eq!(POLL_MS.parse(Some("0")), 1);
        assert_eq!(POLL_MS.parse(Some("10")), 10);
        assert_eq!(POLL_MS.parse(Some("99999")), 5_000);
        assert_eq!(POLL_MS.parse(Some("500")), 500);
        assert_eq!(POLL_MS.parse(Some("fast")), 250);
    }
}
