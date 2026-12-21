//! Warnings from the health snapshot: wraparound, held-back horizons, slots, replication,
//! standby, SLRU. Each warning has a stable key, so alerts can tell new from ongoing.

use crate::lang::t;
use crate::tf;
use crate::criteria::Eff;
use xray_protocol::{Health, HealthWarning};

/// Transaction IDs (and multixact IDs) wrap at 2^31 of age.
pub const WRAP: i64 = 1 << 31;
const GIB: i64 = 1 << 30;
const HOUR_MS: i64 = 3_600_000;
/// A walsender sends a keepalive at least every wal_sender_timeout / 2 (30 s by default).
const SUB_QUIET_MS: i64 = 120_000;
const SEQ_WARN: f64 = 0.75;
const SEQ_CRIT: f64 = 0.9;

fn w(key: impl Into<String>, critical: bool, title: impl Into<String>, detail: impl Into<String>) -> HealthWarning {
    HealthWarning { key: key.into(), level: if critical { "critical" } else { "warn" }.into(), title: title.into(), detail: detail.into() }
}

pub fn bytes(b: i64) -> String {
    let f = b as f64;
    if b >= GIB {
        format!("{:.1} GiB", f / GIB as f64)
    } else if b >= 1 << 20 {
        format!("{:.0} MiB", f / (1 << 20) as f64)
    } else {
        format!("{:.0} KiB", f / 1024.0)
    }
}

pub fn dur(ms: i64) -> String {
    let s = ms / 1000;
    if s < 60 {
        tf!("health.dur", s = s)
    } else if s < 3600 {
        tf!("health.dur_2", p0 = s / 60)
    } else if s < 86_400 {
        tf!("health.dur_3", p0 = s / 3600, p1 = s % 3600 / 60)
    } else {
        tf!("health.dur_4", p0 = s / 86_400, p1 = s % 86_400 / 3600)
    }
}

fn millions(n: i64) -> String {
    tf!("health.millions", p0 = format!("{:.0}", n as f64 / 1e6))
}

/// The setting that sizes an SLRU (PG 17+), by its pg_stat_slru name (both spellings).
fn slru_setting(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().replace('_', "").as_str() {
        "xact" | "transaction" => "transaction_buffers",
        "subtrans" | "subtransaction" => "subtransaction_buffers",
        "multixactoffset" => "multixact_offset_buffers",
        "multixactmember" => "multixact_member_buffers",
        "committs" | "committimestamp" => "commit_timestamp_buffers",
        "notify" => "notify_buffers",
        "serial" | "serializable" => "serializable_buffers",
        _ => return None,
    })
}

/// With the default criteria and no disk information (tests).
#[cfg(test)]
pub fn warnings(h: &Health) -> Vec<HealthWarning> {
    warnings_with(h, &Eff::default(), None)
}

/// `wal_avail`: free bytes on the filesystem holding pg_wal, when the host reading has it.
pub fn warnings_with(h: &Health, eff: &Eff, wal_avail: Option<i64>) -> Vec<HealthWarning> {
    let mut out = Vec::new();
    // Room WAL still has: max_slot_wal_keep_size, or what is kept plus the WAL disk's free space.
    let room = |kept: i64, cap: Option<i64>| cap.filter(|c| *c > 0).or(wal_avail.map(|a| a.max(0) + kept)).filter(|r| *r > 0);
    let now = h.ts_ms;

    // Wraparound: the oldest database decides.
    for (key, label, age, limit) in [
        (
            "xid_age",
            t("health.warnings"),
            h.databases.iter().max_by_key(|d| d.xid_age).map(|d| (d.xid_age, d.database.clone())),
            h.freeze_max_age,
        ),
        (
            "mxid_age",
            t("health.warnings_2"),
            h.databases.iter().max_by_key(|d| d.mxid_age).map(|d| (d.mxid_age, d.database.clone())),
            h.mxid_freeze_max_age,
        ),
    ] {
        let Some((age, db)) = age else { continue };
        let pct = age as f64 / WRAP as f64 * 100.0;
        if pct >= eff.warn("xid_pct") as f64 || (limit > 0 && age >= 2 * limit) {
            out.push(w(
                key,
                pct >= eff.crit("xid_pct") as f64,
                tf!("health.warnings_3", label = label, db = db, pct = format!("{:.0}", pct)),
                tf!("health.warnings_4", p0 = millions(age), p1 = millions(limit)),
            ));
        }
    }

    for x in &h.xmin_holders {
        let held = x.since_ms.map(|t| now - t).unwrap_or(0);
        let key = match (x.kind.as_str(), x.pid) {
            ("backend", Some(p)) => format!("xmin:backend:{p}"),
            _ => format!("xmin:{}:{}", x.kind, x.who),
        };
        let hours = |k: f32| (k as f64 * HOUR_MS as f64) as i64;
        let too_old = x.kind != "slot" && held >= hours(eff.warn("xmin_hours"));
        let too_far = h.freeze_max_age > 0 && x.xid_age >= h.freeze_max_age;
        if too_old || too_far {
            out.push(w(
                key,
                too_far || (x.kind != "slot" && held >= hours(eff.crit("xmin_hours"))),
                tf!("health.warnings_5", who = x.who),
                tf!(
                    "health.warnings_6",
                    p0 = if held > 0 { tf!("health.warnings_7", p0 = dur(held)) } else { String::new() },
                    p1 = millions(x.xid_age)
                ),
            ));
        }
    }

    for s in &h.slots {
        let key = format!("slot:{}", s.name);
        let retained = s.retained_bytes.unwrap_or(0);
        if s.wal_status.as_deref() == Some("lost") || s.invalidation_reason.is_some() {
            out.push(w(
                key,
                true,
                tf!("health.warnings_8", name = s.name),
                tf!("health.warnings_9", p0 = s.invalidation_reason.as_ref().map(|r| format!(" ({r})")).unwrap_or_default()),
            ));
        } else if s.conflicting == Some(true) {
            out.push(w(key, true, tf!("health.warnings_10", name = s.name), t("health.warnings_11")));
        } else if s.wal_status.as_deref() == Some("unreserved") {
            out.push(w(
                key,
                true,
                tf!("health.warnings_12", name = s.name),
                tf!("health.warnings_13", p0 = bytes(retained), p1 = s.safe_wal_size.map(bytes).unwrap_or("-".into())),
            ));
        } else if let Some(crit) = slot_level(retained, room(retained, h.max_slot_wal_keep_bytes), s.active, eff) {
            let idle = s.inactive_since_ms.map(|t| tf!("health.warnings_14", p0 = dur(now - t))).unwrap_or_default();
            out.push(w(
                key,
                crit,
                tf!("health.warnings_15", name = s.name),
                tf!(
                    "health.warnings_16",
                    p0 = if s.active { t("health.warnings_17") } else { t("health.warnings_18") },
                    p1 = bytes(retained),
                    idle = idle,
                    name = s.name
                ),
            ));
        } else if let (false, Some(t)) = (s.active, s.inactive_since_ms) {
            if now - t >= 24 * HOUR_MS {
                out.push(w(
                    key,
                    false,
                    tf!("health.warnings_19", name = s.name),
                    tf!("health.warnings_20", p0 = dur(now - t), p1 = bytes(retained)),
                ));
            }
        }
        if let Some(age) = s.xmin_age.into_iter().chain(s.catalog_xmin_age).max() {
            if h.freeze_max_age > 0 && age >= h.freeze_max_age / 2 {
                out.push(w(
                    format!("slot_xmin:{}", s.name),
                    age >= h.freeze_max_age,
                    tf!("health.warnings_21", name = s.name),
                    tf!("health.warnings_22", p0 = millions(age)),
                ));
            }
        }
    }

    for r in &h.replicas {
        let key = format!("replica:{}", if r.application_name.is_empty() { &r.client_addr } else { &r.application_name });
        let name = if r.application_name.is_empty() { crate::security::addr_text(&r.client_addr) } else { r.application_name.clone() };
        let lag = r.replay_lag_ms.unwrap_or(0);
        let lag_b = r.replay_lag_bytes.unwrap_or(0);
        if r.state != "streaming" {
            out.push(w(key, false, tf!("health.warnings_23", name = name), tf!("health.warnings_24", state = r.state, p1 = bytes(lag_b))));
        } else if lag as f64 >= eff.warn("repl_lag") as f64 * 1000.0 {
            out.push(w(
                key,
                lag as f64 >= eff.crit("repl_lag") as f64 * 1000.0,
                tf!("health.warnings_25", name = name, p0 = dur(lag)),
                tf!(
                    "health.warnings_26",
                    p0 = if r.sync_state == "async" { t("health.warnings_27") } else { t("health.warnings_28") },
                    p1 = dur(lag),
                    p2 = bytes(lag_b)
                ),
            ));
        }
    }

    if let Some(rc) = &h.recovery {
        if rc.receiver_status != "streaming" {
            out.push(w(
                "standby:receiver",
                rc.receiver_status != "none" || rc.streams,
                t("health.warnings_29"),
                if rc.receiver_status == "none" && rc.streams {
                    t("health.warnings_30").to_string()
                } else if rc.receiver_status == "none" {
                    t("health.warnings_31").to_string()
                } else {
                    tf!(
                        "health.warnings_32",
                        receiver_status = rc.receiver_status,
                        p1 = if rc.sender_host.is_empty() { "-".to_string() } else { crate::security::addr_text(&rc.sender_host) }
                    )
                },
            ));
        }
        if rc.replay_paused {
            out.push(w("standby:paused", false, t("health.warnings_33"), t("health.warnings_34")));
        }
        let backlog = rc.replay_backlog_bytes.unwrap_or(0);
        let lvl = match room(backlog, None) {
            Some(r) => eff.level("backlog_pct", backlog as f64 / r as f64 * 100.0),
            None => (backlog >= GIB) as u8 + (backlog >= 10 * GIB) as u8,
        };
        if lvl > 0 {
            out.push(w(
                "standby:backlog",
                lvl >= 2,
                t("health.warnings_35"),
                tf!("health.warnings_36", p0 = bytes(rc.replay_backlog_bytes.unwrap_or(0))),
            ));
        }
    }

    if let Some(a) = &h.archiver {
        // Failing now: the last attempt failed after the last success.
        if a.mode != "off" && a.failed_count > 0 && a.last_failed_ms > a.last_archived_ms {
            out.push(w(
                "archiver",
                true,
                t("health.arch_fail"),
                tf!(
                    "health.arch_fail_d",
                    wal = a.last_failed_wal.clone().unwrap_or_default(),
                    ago = a.last_failed_ms.map(|x| dur(now - x)).unwrap_or_default(),
                    ok = a.last_archived_ms.map(|x| tf!("health.ago", v = dur(now - x))).unwrap_or_else(|| t("health.arch_never").into())
                ),
            ));
        }
    }

    for s in &h.subscriptions {
        let key = format!("sub:{}", s.name);
        if !s.enabled {
            out.push(w(key, false, tf!("health.sub_off", name = s.name), t("health.sub_off_d")));
        } else if s.pid.is_none() {
            out.push(w(key, true, tf!("health.sub_noworker", name = s.name), t("health.sub_noworker_d")));
        } else if let Some(age) = s.last_msg_age_ms.filter(|a| *a >= SUB_QUIET_MS) {
            out.push(w(key, age >= 5 * SUB_QUIET_MS, tf!("health.sub_quiet", name = s.name), tf!("health.sub_quiet_d", p0 = dur(age))));
        }
        if let Some(n) = s.errors.filter(|n| *n > 0) {
            out.push(w(format!("sub_err:{}", s.name), false, tf!("health.sub_err", name = s.name), tf!("health.sub_err_d", n = n)));
        }
    }

    if !h.invalid_indexes.is_empty() {
        let list: Vec<String> = h.invalid_indexes.iter().take(5).map(|i| format!("{}.{}", i.database, i.name)).collect();
        let more = h.invalid_indexes.len().saturating_sub(5);
        out.push(w(
            "invalid_idx",
            false,
            tf!("health.inv_idx", n = h.invalid_indexes.len()),
            tf!("health.inv_idx_d", list = list.join(", ") + &if more > 0 { format!(" +{more}") } else { String::new() }),
        ));
    }

    for s in h.sequences.iter().filter(|s| s.used >= SEQ_WARN) {
        out.push(w(
            format!("seq:{}.{}", s.database, s.name),
            s.used >= SEQ_CRIT,
            tf!("health.seq_near", pct = format!("{:.0}", s.used * 100.0), name = s.name),
            tf!("health.seq_near_d", db = s.database, ty = s.data_type, max = s.max_value, last = s.last_value),
        ));
    }

    for s in &h.slru {
        if s.read_per_s >= 100.0 && s.hit_ratio.is_some_and(|r| r < 0.9) {
            let tip = slru_setting(&s.name).map(|k| tf!("health.warnings_37", k = k)).unwrap_or_default();
            let sub = if slru_setting(&s.name) == Some("subtransaction_buffers") { t("health.warnings_38") } else { "" };
            out.push(w(
                format!("slru:{}", s.name),
                false,
                tf!("health.warnings_39", name = s.name),
                tf!(
                    "health.warnings_40",
                    read_per_s = format!("{:.0}", s.read_per_s),
                    p1 = format!("{:.0}", s.hit_ratio.unwrap_or(0.0) * 100.0),
                    sub = sub,
                    tip = tip
                ),
            ));
        }
    }

    out.sort_by_key(|w| w.level != "critical");
    out
}

/// None: fine. Some(critical). Without the room WAL has, the old absolute sizes decide.
fn slot_level(retained: i64, room: Option<i64>, active: bool, eff: &Eff) -> Option<bool> {
    match room {
        Some(r) => {
            let pct = retained as f64 / r as f64 * 100.0;
            match eff.level("slot_pct", pct) {
                2 => Some(true),
                1 => Some(false),
                // An inactive slot only grows: warn at half the threshold.
                _ => (!active && pct >= eff.warn("slot_pct") as f64 / 2.0 && retained >= 64 << 20).then_some(false),
            }
        }
        None => (retained >= 10 * GIB || (!active && retained >= GIB)).then_some(retained >= 10 * GIB),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_protocol::{RecoveryStat, ReplicaStat, SlotStat, SlruStat, XidStat, XminHolder};

    fn base() -> Health {
        Health {
            ts_ms: 100 * HOUR_MS,
            freeze_max_age: 200_000_000,
            mxid_freeze_max_age: 400_000_000,
            databases: vec![XidStat { database: "app".into(), xid_age: 1_000_000, mxid_age: 10 }],
            ..Default::default()
        }
    }

    fn keys(h: &Health) -> Vec<(String, String)> {
        warnings(h).into_iter().map(|w| (w.key, w.level)).collect()
    }

    #[test]
    fn archiver_subscriptions_and_objects() {
        use xray_protocol::{ArchStat, ObjRef, SeqStat, SubStat};
        let mut h = base();
        h.archiver = Some(ArchStat { mode: "on".into(), failed_count: 3, last_archived_ms: Some(1), last_failed_ms: Some(2), ..Default::default() });
        h.subscriptions = vec![
            SubStat { name: "a".into(), enabled: false, ..Default::default() },
            SubStat { name: "b".into(), enabled: true, pid: None, ..Default::default() },
            SubStat { name: "c".into(), enabled: true, pid: Some(1), last_msg_age_ms: Some(5_000), errors: Some(2), ..Default::default() },
        ];
        h.invalid_indexes = vec![ObjRef { database: "app".into(), name: "public.i".into(), table: "t".into() }];
        h.sequences = vec![SeqStat { database: "app".into(), name: "s".into(), used: 0.95, ..Default::default() }, SeqStat { used: 0.5, ..Default::default() }];
        assert_eq!(
            keys(&h),
            [
                ("archiver".into(), "critical".into()),
                ("sub:b".into(), "critical".into()),
                ("seq:app.s".into(), "critical".into()),
                ("sub:a".into(), "warn".into()),
                ("sub_err:c".into(), "warn".into()),
                ("invalid_idx".into(), "warn".into()),
            ]
        );
        // Recovered: the last success came after the last failure.
        h.archiver.as_mut().unwrap().last_archived_ms = Some(3);
        assert!(!keys(&h).iter().any(|k| k.0 == "archiver"));
    }

    #[test]
    fn quiet_server_has_no_warnings() {
        assert!(warnings(&base()).is_empty());
    }

    #[test]
    fn wraparound_levels() {
        let mut h = base();
        h.databases[0].xid_age = 450_000_000; // past 2 × autovacuum_freeze_max_age
        assert_eq!(keys(&h), [("xid_age".into(), "warn".into())]);
        h.databases[0].xid_age = 1_700_000_000;
        assert_eq!(keys(&h), [("xid_age".into(), "critical".into())]);
        assert!(warnings(&h)[0].title.contains("app 79%"));
    }

    #[test]
    fn old_transactions_and_slots_holding_things_back() {
        let mut h = base();
        h.xmin_holders = vec![
            XminHolder {
                kind: "backend".into(),
                who: "PID 7 (app) · idle in transaction".into(),
                xid_age: 5_000,
                since_ms: Some(h.ts_ms - 2 * HOUR_MS),
                pid: Some(7),
            },
            XminHolder { kind: "backend".into(), who: "PID 8".into(), xid_age: 5_000, since_ms: Some(h.ts_ms - 60_000), pid: Some(8) },
        ];
        h.slots = vec![
            SlotStat {
                name: "old".into(),
                kind: "physical".into(),
                active: false,
                retained_bytes: Some(3 * GIB),
                inactive_since_ms: Some(h.ts_ms - 30 * HOUR_MS),
                ..Default::default()
            },
            SlotStat { name: "live".into(), kind: "physical".into(), active: true, retained_bytes: Some(3 * GIB), ..Default::default() },
            SlotStat { name: "gone".into(), wal_status: Some("lost".into()), ..Default::default() },
            SlotStat { name: "logi".into(), active: true, catalog_xmin_age: Some(150_000_000), ..Default::default() },
        ];
        let k = keys(&h);
        assert!(k.contains(&("xmin:backend:7".into(), "warn".into())));
        assert!(!k.iter().any(|(k, _)| k == "xmin:backend:8"), "a short transaction is fine");
        assert!(k.contains(&("slot:old".into(), "warn".into())));
        assert!(!k.iter().any(|(k, _)| k == "slot:live"), "an active slot under 10 GiB is fine");
        assert!(k.contains(&("slot:gone".into(), "critical".into())));
        assert!(k.contains(&("slot_xmin:logi".into(), "warn".into())));
        assert_eq!(k[0].1, "critical", "critical first");
        assert!(warnings(&h)
            .iter()
            .find(|w| w.key == "slot:old")
            .unwrap()
            .detail
            .contains("3.0 GiB of WAL from being removed, inactive for 1 d 6 h"));
    }

    #[test]
    fn slots_against_the_room_wal_has() {
        let mut h = base();
        h.slots = vec![SlotStat { name: "a".into(), active: true, retained_bytes: Some(3 * GIB), ..Default::default() }];
        let e = Eff::default();
        // 3 GiB kept with 1 GiB free: 75 % of the room, a warning (an absolute 10 GiB rule missed it).
        let k = warnings_with(&h, &e, Some(GIB));
        assert_eq!(k[0].level, "warn");
        assert_eq!(warnings_with(&h, &e, Some(GIB / 2))[0].level, "critical");
        assert!(warnings_with(&h, &e, Some(100 * GIB)).is_empty());
        // max_slot_wal_keep_size decides when set.
        h.max_slot_wal_keep_bytes = Some(7 * GIB / 2);
        assert_eq!(warnings_with(&h, &e, Some(100 * GIB))[0].level, "critical");
    }

    #[test]
    fn replication_standby_and_slru() {
        let mut h = base();
        h.replicas = vec![
            ReplicaStat {
                application_name: "s1".into(),
                state: "streaming".into(),
                sync_state: "async".into(),
                replay_lag_ms: Some(45_000),
                ..Default::default()
            },
            ReplicaStat { application_name: "s2".into(), state: "streaming".into(), replay_lag_ms: Some(500), ..Default::default() },
        ];
        h.recovery = Some(RecoveryStat { receiver_status: "waiting".into(), replay_paused: true, ..Default::default() });
        h.slru = vec![
            SlruStat { name: "subtransaction".into(), read_per_s: 400.0, hit_per_s: 100.0, hit_ratio: Some(0.2), ..Default::default() },
            SlruStat { name: "transaction".into(), read_per_s: 400.0, hit_per_s: 100_000.0, hit_ratio: Some(0.996), ..Default::default() },
        ];
        let k = keys(&h);
        assert_eq!(
            k,
            [
                ("standby:receiver".to_string(), "critical".to_string()),
                ("replica:s1".into(), "warn".into()),
                ("standby:paused".into(), "warn".into()),
                ("slru:subtransaction".into(), "warn".into())
            ]
        );
        assert!(warnings(&h).iter().any(|w| w.detail.contains("subtransaction_buffers")));
    }
}
