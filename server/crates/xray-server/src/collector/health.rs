//! Slow-moving server state, read every 10 s on the collector's connection: transaction ID
//! wraparound, what holds the xmin horizon back, replication slots, standbys, this server as
//! a standby, and SLRU caches. Each part is read on its own: one that fails (a permission, a
//! column an older version lacks) is reported in `errors` and the rest still arrive.
//! Version differences are absorbed by reading slots as JSON (PG 17 added columns).

use crate::tf;
use std::collections::HashMap;
use tokio_postgres::Client;
use xray_protocol::{ArchStat, Health, RecoveryStat, ReplicaStat, SlotStat, SlruStat, SubStat, XidStat, XminHolder};

pub const HEALTH_MS: i64 = 10_000;

#[derive(Default)]
pub struct HealthCollector {
    /// name -> (ts_ms, zeroed, hit, read, written, flushes, truncates)
    prev_slru: HashMap<String, (i64, [i64; 6])>,
}

fn err(part: &str, e: &tokio_postgres::Error) -> String {
    let msg = e.as_db_error().map(|d| d.message().to_string()).unwrap_or_else(|| e.to_string());
    format!("{part}: {msg}")
}

/// The LSN this server is at: replayed on a standby, written on a primary.
const LSN_NOW: &str = "CASE WHEN pg_is_in_recovery() THEN pg_last_wal_replay_lsn() ELSE pg_current_wal_lsn() END";

impl HealthCollector {
    pub async fn read(&mut self, c: &Client) -> Health {
        let mut h = Health::default();
        match c
            .query_one(
                "SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint, pg_is_in_recovery(),
                        current_setting('autovacuum_freeze_max_age')::bigint,
                        current_setting('autovacuum_multixact_freeze_max_age')::bigint,
                        (SELECT CASE WHEN setting::bigint < 0 THEN NULL ELSE setting::bigint * 1024 * 1024 END
                           FROM pg_settings WHERE name = 'max_slot_wal_keep_size')",
                &[],
            )
            .await
        {
            Ok(r) => {
                h.ts_ms = r.get(0);
                h.in_recovery = r.get(1);
                h.freeze_max_age = r.get(2);
                h.mxid_freeze_max_age = r.get(3);
                h.max_slot_wal_keep_bytes = r.get(4);
            }
            Err(e) => {
                h.errors.push(err("server", &e));
                return h;
            }
        }

        match c
            .query("SELECT datname::text, age(datfrozenxid)::bigint, mxid_age(datminmxid)::bigint FROM pg_database ORDER BY 2 DESC", &[])
            .await
        {
            Ok(rows) => h.databases = rows.iter().map(|r| XidStat { database: r.get(0), xid_age: r.get(1), mxid_age: r.get(2) }).collect(),
            Err(e) => h.errors.push(err("databases", &e)),
        }

        // Sessions and prepared transactions holding the horizon (slots come with the slots).
        match c
            .query(
                "SELECT pid, coalesce(nullif(application_name, ''), backend_type, '')::text, coalesce(usename::text, ''),
                        coalesce(state, ''), age(coalesce(backend_xid, backend_xmin))::bigint,
                        (extract(epoch FROM xact_start) * 1000)::bigint
                   FROM pg_stat_activity
                  WHERE coalesce(backend_xid, backend_xmin) IS NOT NULL AND pid <> pg_backend_pid()
                  ORDER BY 5 DESC LIMIT 5",
                &[],
            )
            .await
        {
            Ok(rows) => {
                for r in rows {
                    let (app, user, state): (String, String, String) = (r.get(1), r.get(2), r.get(3));
                    h.xmin_holders.push(XminHolder {
                        kind: "backend".into(),
                        who: format!("PID {} ({app}{}{})", r.get::<_, i32>(0), if user.is_empty() { "" } else { ", " }, user)
                            + &if state.is_empty() { String::new() } else { format!(" · {state}") },
                        xid_age: r.get(4),
                        since_ms: r.get(5),
                        pid: Some(r.get(0)),
                    });
                }
            }
            Err(e) => h.errors.push(err("xmin holders", &e)),
        }
        match c
            .query(
                "SELECT gid, owner::text, database::text, age(transaction)::bigint, (extract(epoch FROM prepared) * 1000)::bigint
                   FROM pg_prepared_xacts ORDER BY 4 DESC LIMIT 5",
                &[],
            )
            .await
        {
            Ok(rows) => {
                for r in rows {
                    h.xmin_holders.push(XminHolder {
                        kind: "prepared".into(),
                        who: tf!(
                            "collect_health.read",
                            name = r.get::<_, String>(0),
                            owner = r.get::<_, String>(1),
                            database = r.get::<_, String>(2)
                        ),
                        xid_age: r.get(3),
                        since_ms: r.get(4),
                        pid: None,
                    });
                }
            }
            Err(e) => h.errors.push(err("prepared transactions", &e)),
        }

        let slots_sql = "SELECT (to_jsonb(s) || jsonb_build_object(
                        'retained_bytes', pg_wal_lsn_diff(CASE WHEN pg_is_in_recovery() THEN pg_last_wal_receive_lsn() ELSE pg_current_wal_lsn() END, s.restart_lsn)::bigint,
                        'xmin_age', age(s.xmin)::bigint,
                        'catalog_xmin_age', age(s.catalog_xmin)::bigint,
                        'inactive_since_ms', (extract(epoch FROM (to_jsonb(s) ->> 'inactive_since')::timestamptz) * 1000)::bigint))::text
               FROM pg_replication_slots s ORDER BY s.slot_name";
        match c.query(slots_sql, &[]).await {
            Ok(rows) => {
                for r in rows {
                    let Ok(v) = serde_json::from_str::<serde_json::Value>(r.get::<_, &str>(0)) else { continue };
                    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
                    let i = |k: &str| v.get(k).and_then(|x| x.as_i64());
                    let slot = SlotStat {
                        name: s("slot_name").unwrap_or_default(),
                        kind: s("slot_type").unwrap_or_default(),
                        database: s("database"),
                        active: v.get("active").and_then(|x| x.as_bool()).unwrap_or(false),
                        active_pid: i("active_pid").map(|p| p as i32),
                        wal_status: s("wal_status"),
                        retained_bytes: i("retained_bytes"),
                        safe_wal_size: i("safe_wal_size"),
                        xmin_age: i("xmin_age"),
                        catalog_xmin_age: i("catalog_xmin_age"),
                        inactive_since_ms: i("inactive_since_ms"),
                        conflicting: v.get("conflicting").and_then(|x| x.as_bool()),
                        invalidation_reason: s("invalidation_reason"),
                    };
                    if let Some(age) = slot.xmin_age.into_iter().chain(slot.catalog_xmin_age).max().filter(|a| *a > 0) {
                        h.xmin_holders.push(XminHolder {
                            kind: "slot".into(),
                            who: tf!("collect_health.read_2", name = slot.name),
                            xid_age: age,
                            since_ms: None,
                            pid: None,
                        });
                    }
                    h.slots.push(slot);
                }
            }
            Err(e) => h.errors.push(err("slots", &e)),
        }
        h.xmin_holders.sort_by_key(|x| std::cmp::Reverse(x.xid_age));

        let repl_sql = format!(
            "WITH c AS (SELECT {LSN_NOW} AS lsn)
             SELECT pid, coalesce(application_name, ''), coalesce(host(client_addr), ''), coalesce(state, ''), coalesce(sync_state, ''),
                    pg_wal_lsn_diff(c.lsn, sent_lsn)::bigint, pg_wal_lsn_diff(c.lsn, replay_lsn)::bigint,
                    (extract(epoch FROM write_lag) * 1000)::bigint, (extract(epoch FROM flush_lag) * 1000)::bigint,
                    (extract(epoch FROM replay_lag) * 1000)::bigint,
                    coalesce(s.slot_type, 'physical'), s.slot_name::text
               FROM pg_stat_replication r CROSS JOIN c
               LEFT JOIN pg_replication_slots s ON s.active_pid = r.pid ORDER BY 2"
        );
        match c.query(repl_sql.as_str(), &[]).await {
            Ok(rows) => {
                h.replicas = rows
                    .iter()
                    .map(|r| ReplicaStat {
                        pid: r.get(0),
                        application_name: r.get(1),
                        client_addr: r.get(2),
                        state: r.get(3),
                        sync_state: r.get(4),
                        sent_lag_bytes: r.get(5),
                        replay_lag_bytes: r.get(6),
                        write_lag_ms: r.get(7),
                        flush_lag_ms: r.get(8),
                        replay_lag_ms: r.get(9),
                        kind: r.get(10),
                        slot_name: r.get(11),
                    })
                    .collect()
            }
            Err(e) => h.errors.push(err("replication", &e)),
        }

        if h.in_recovery {
            match c
                .query_one(
                    "SELECT coalesce((SELECT status FROM pg_stat_wal_receiver), 'none'),
                            coalesce((SELECT sender_host FROM pg_stat_wal_receiver), ''),
                            pg_wal_lsn_diff(pg_last_wal_receive_lsn(), pg_last_wal_replay_lsn())::bigint,
                            (extract(epoch FROM clock_timestamp() - pg_last_xact_replay_timestamp()) * 1000)::bigint,
                            pg_is_wal_replay_paused(),
                            coalesce(current_setting('primary_conninfo', true), '') <> '',
                            (SELECT sender_port FROM pg_stat_wal_receiver)",
                    &[],
                )
                .await
            {
                Ok(r) => {
                    h.recovery = Some(RecoveryStat {
                        receiver_status: r.get(0),
                        sender_host: r.get(1),
                        replay_backlog_bytes: r.get(2),
                        last_replay_age_ms: r.get(3),
                        replay_paused: r.get(4),
                        streams: r.get(5),
                        sender_port: r.get(6),
                    })
                }
                Err(e) => h.errors.push(err("recovery", &e)),
            }
        }

        // Logical subscriptions: the publisher's address comes from the conninfo, which only
        // superusers (and pg_read_all_settings is not enough) can read; without it the link is
        // shown without a parent.
        let sub_sql = "SELECT s.subname::text, s.subenabled,
                    (SELECT pid FROM pg_stat_subscription w WHERE w.subid = s.oid AND w.relid IS NULL LIMIT 1),
                    (SELECT (extract(epoch FROM clock_timestamp() - max(w.last_msg_receipt_time)) * 1000)::bigint
                       FROM pg_stat_subscription w WHERE w.subid = s.oid),
                    (SELECT (to_jsonb(x) ->> 'apply_error_count')::bigint + coalesce((to_jsonb(x) ->> 'sync_error_count')::bigint, 0)
                       FROM pg_stat_subscription_stats x WHERE x.subid = s.oid)
               FROM pg_subscription s ORDER BY 1";
        match c.query(sub_sql, &[]).await {
            Ok(rows) => {
                h.subscriptions = rows
                    .iter()
                    .map(|r| SubStat {
                        name: r.get(0),
                        enabled: r.get(1),
                        pid: r.get(2),
                        last_msg_age_ms: r.get(3),
                        errors: r.get(4),
                        ..Default::default()
                    })
                    .collect();
                if !h.subscriptions.is_empty() {
                    if let Ok(rows) = c.query("SELECT subname::text, subconninfo FROM pg_subscription", &[]).await {
                        for r in rows {
                            let (n, ci): (String, String) = (r.get(0), r.get(1));
                            if let Some(s) = h.subscriptions.iter_mut().find(|s| s.name == n) {
                                (s.host, s.port) = conninfo_addr(&ci);
                            }
                        }
                    }
                }
            }
            Err(e) => h.errors.push(err("subscriptions", &e)),
        }

        match c
            .query_one(
                "SELECT current_setting('archive_mode'), archived_count, failed_count,
                        (extract(epoch FROM last_archived_time) * 1000)::bigint,
                        (extract(epoch FROM last_failed_time) * 1000)::bigint, last_failed_wal
                   FROM pg_stat_archiver",
                &[],
            )
            .await
        {
            Ok(r) => {
                h.archiver = Some(ArchStat {
                    mode: r.get(0),
                    archived_count: r.get(1),
                    failed_count: r.get(2),
                    last_archived_ms: r.get(3),
                    last_failed_ms: r.get(4),
                    last_failed_wal: r.get(5),
                })
            }
            Err(e) => h.errors.push(err("archiver", &e)),
        }

        match c
            .query("SELECT name, blks_zeroed, blks_hit, blks_read, blks_written, flushes, truncates FROM pg_stat_slru ORDER BY name", &[])
            .await
        {
            Ok(rows) => {
                for r in rows {
                    let name: String = r.get(0);
                    let now = [r.get(1), r.get(2), r.get(3), r.get(4), r.get(5), r.get(6)];
                    if let Some(st) = self.slru_rate(&name, h.ts_ms, now) {
                        h.slru.push(st);
                    }
                }
            }
            Err(e) => h.errors.push(err("slru", &e)),
        }
        h
    }

    /// Per-second rates since the last read of this SLRU; None on the first read or after a reset.
    fn slru_rate(&mut self, name: &str, ts: i64, now: [i64; 6]) -> Option<SlruStat> {
        let prev = self.prev_slru.insert(name.to_string(), (ts, now))?;
        let secs = (ts - prev.0) as f64 / 1000.0;
        if secs <= 0.0 || now.iter().zip(prev.1).any(|(a, b)| *a < b) {
            return None;
        }
        let d = |k: usize| (now[k] - prev.1[k]) as f64 / secs;
        let (hit, read) = (d(1), d(2));
        Some(SlruStat {
            name: name.to_string(),
            zeroed_per_s: d(0),
            hit_per_s: hit,
            read_per_s: read,
            written_per_s: d(3),
            flushes_per_s: d(4),
            truncates_per_s: d(5),
            hit_ratio: (hit + read > 0.0).then(|| hit / (hit + read)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slru_rates_need_two_reads_and_skip_resets() {
        let mut c = HealthCollector::default();
        assert!(c.slru_rate("Xact", 0, [0, 100, 0, 0, 0, 0]).is_none());
        let s = c.slru_rate("Xact", 10_000, [0, 1100, 1000, 50, 0, 0]).unwrap();
        assert_eq!((s.hit_per_s, s.read_per_s, s.written_per_s), (100.0, 100.0, 5.0));
        assert_eq!(s.hit_ratio, Some(0.5));
        assert!(c.slru_rate("Xact", 20_000, [0, 10, 0, 0, 0, 0]).is_none(), "pg_stat_reset_slru");
        assert_eq!(c.slru_rate("Xact", 30_000, [0, 10, 0, 0, 0, 0]).unwrap().hit_ratio, None);
    }
}

/// host and port of a libpq conninfo (key=value or URI form).
pub fn conninfo_addr(ci: &str) -> (String, Option<i32>) {
    let ci = ci.trim();
    if let Some(rest) = ci.strip_prefix("postgresql://").or_else(|| ci.strip_prefix("postgres://")) {
        let auth = rest.split(['/', '?']).next().unwrap_or("");
        let hp = auth.rsplit('@').next().unwrap_or("");
        let (h, p) = match hp.rsplit_once(':') {
            Some((h, p)) if !h.ends_with(']') || h.starts_with('[') => (h, p.parse().ok()),
            _ => (hp, None),
        };
        return (h.trim_matches(['[', ']']).to_string(), p);
    }
    let (mut host, mut port) = (String::new(), None);
    for kv in ci.split_whitespace() {
        if let Some((k, v)) = kv.split_once('=') {
            let v = v.trim_matches('\'');
            match k {
                "host" | "hostaddr" if host.is_empty() || k == "host" => host = v.split(',').next().unwrap_or("").to_string(),
                "port" => port = v.split(',').next().and_then(|p| p.parse().ok()),
                _ => {}
            }
        }
    }
    (host, port)
}

#[cfg(test)]
mod conninfo_tests {
    #[test]
    fn parses_both_forms() {
        assert_eq!(super::conninfo_addr("host=10.0.0.5 port=5433 dbname=app user=rep"), ("10.0.0.5".into(), Some(5433)));
        assert_eq!(super::conninfo_addr("postgresql://rep:pw@db1:6432/app?sslmode=require"), ("db1".into(), Some(6432)));
        assert_eq!(super::conninfo_addr("dbname=app"), ("".into(), None));
    }
}
