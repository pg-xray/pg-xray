//! The extension's xray.* settings, read from pg_settings and changed with ALTER SYSTEM.

use crate::collector::pgconn::{self, PgTarget};
use crate::lang::t;
use crate::tf;
use anyhow::{bail, Context, Result};
use tokio_postgres::Client;
use xray_protocol::{PgSetting, WsServerMessage};

const READ_SQL: &str = "SELECT name, setting, unit, min_val, max_val, boot_val, context, short_desc,
        pending_restart, vartype,
        coalesce(has_parameter_privilege(name, 'ALTER SYSTEM'), false) AS can
   FROM pg_settings
  WHERE name LIKE 'xray.%' AND name <> 'xray.debug_fail_query'
  ORDER BY name";

struct Row {
    s: PgSetting,
    vartype: String,
    can: bool,
}

async fn read(client: &Client) -> Result<Vec<Row>> {
    let rows = client.query(READ_SQL, &[]).await?;
    Ok(rows
        .into_iter()
        .map(|r| Row {
            s: PgSetting {
                name: r.get(0),
                value: r.get(1),
                unit: r.get(2),
                min: r.get(3),
                max: r.get(4),
                default: r.get::<_, Option<String>>(5).unwrap_or_default(),
                context: r.get(6),
                desc: r.get::<_, Option<String>>(7).unwrap_or_default(),
                pending_restart: r.get(8),
                can: r.get(10),
            },
            vartype: r.get(9),
            can: r.get(10),
        })
        .collect())
}

/// The value postgresql.auto.conf holds for a setting now (None: not set there, in which case
/// undoing removes it).
async fn auto_conf_value(client: &Client, name: &str) -> Option<String> {
    let file = "SELECT setting FROM pg_file_settings
                 WHERE name = $1 AND sourcefile LIKE '%/postgresql.auto.conf' AND error IS NULL
                 ORDER BY seqno DESC LIMIT 1";
    if let Ok(row) = client.query_opt(file, &[&name]).await {
        return row.and_then(|r| r.get::<_, Option<String>>(0));
    }
    // pg_file_settings is for superusers. pg_monitor sees where the applied value came from,
    // which is the file's value: every change here is followed by a reload.
    let applied = "SELECT setting FROM pg_settings WHERE name = $1 AND sourcefile LIKE '%/postgresql.auto.conf'";
    client.query_opt(applied, &[&name]).await.ok().flatten().and_then(|r| r.get::<_, Option<String>>(0))
}

/// Puts settings back as they were in postgresql.auto.conf, newest first.
async fn undo(client: &Client, done: &[(String, Option<String>)]) -> Result<()> {
    for (name, before) in done.iter().rev() {
        let sql = match before {
            Some(v) => format!("ALTER SYSTEM SET \"{name}\" = '{}'", v.replace('\'', "''")),
            None => format!("ALTER SYSTEM RESET \"{name}\""),
        };
        client.batch_execute(&sql).await.with_context(|| sql.clone())?;
    }
    Ok(())
}

/// Settings message for one viewer.
pub async fn settings(target: Option<&PgTarget>, admin: bool) -> WsServerMessage {
    let server = crate::config::describe();
    let Some(target) = target else {
        return WsServerMessage::Settings { pg: vec![], server, can_apply: false, reason: Some(t("pgsettings.settings").into()) };
    };
    let res: Result<(Vec<Row>, bool)> = async {
        let client = pgconn::connect(target).await?;
        let rows = read(&client).await?;
        let reload: bool = client.query_one("SELECT has_function_privilege('pg_reload_conf()', 'EXECUTE')", &[]).await?.get(0);
        Ok((rows, reload))
    }
    .await;
    match res {
        Ok((rows, reload)) => {
            // Only the settings a reload applies are offered; xray.database (restart) is not.
            // Each is offered on its own grant: one missing grant (a setting added by a newer
            // extension, say) does not lock the others.
            let sighup = || rows.iter().filter(|r| r.s.context == "sighup");
            let some_can = sighup().any(|r| r.can);
            let missing: Vec<&str> = sighup().filter(|r| !r.can).map(|r| r.s.name.as_str()).collect();
            let (can_apply, reason) = if rows.is_empty() {
                (false, Some(t("pgsettings.settings_2").into()))
            } else if !admin {
                (false, Some(t("pgsettings.settings_3").into()))
            } else if !some_can || !reload {
                (false, Some(t("pgsettings.settings_4").into()))
            } else if !missing.is_empty() {
                (true, Some(tf!("pgsettings.settings_6", names = missing.join(", "))))
            } else {
                (true, None)
            };
            WsServerMessage::Settings { pg: rows.into_iter().map(|r| r.s).collect(), server, can_apply, reason }
        }
        Err(e) => WsServerMessage::Settings {
            pg: vec![],
            server,
            can_apply: false,
            reason: Some(tf!("pgsettings.settings_5", e = format!("{:#}", e))),
        },
    }
}

/// Settings once the requested values show (up to about 2 s after a reload).
pub async fn settings_after(target: Option<&PgTarget>, admin: bool, want: &[(String, String)]) -> WsServerMessage {
    let same = |a: &str, b: &str| match (a.parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.eq_ignore_ascii_case(b.trim()),
    };
    let mut m = settings(target, admin).await;
    for _ in 0..8 {
        let done = match &m {
            WsServerMessage::Settings { pg, .. } => want.iter().all(|(n, v)| pg.iter().any(|p| &p.name == n && same(&p.value, v))),
            _ => true,
        };
        if done {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        m = settings(target, admin).await;
    }
    m
}

/// Checks every value against pg_settings, then ALTER SYSTEM SET each and reloads once.
/// Returns a summary. Nothing is changed when a value is refused, or when one ALTER SYSTEM
/// fails: those already written are put back as they were in postgresql.auto.conf.
pub async fn apply(target: &PgTarget, values: &[(String, String)]) -> Result<String> {
    if values.is_empty() {
        bail!("{}", t("pgsettings.apply"));
    }
    let client = pgconn::connect(target).await?;
    let rows = read(&client).await?;
    let mut stmts = Vec::new();
    let mut restart = Vec::new();
    for (name, value) in values {
        let Some(r) = rows.iter().find(|r| &r.s.name == name) else { bail!("{}", tf!("pgsettings.apply_2", name = name)) };
        if r.s.context == "sighup" && !r.can {
            bail!("{}", tf!("pgsettings.apply_grant", name = name));
        }
        let v = value.trim();
        let norm = match r.vartype.as_str() {
            "integer" | "real" => {
                let x: f64 = v.parse().with_context(|| tf!("pgsettings.apply_3", name = name, v = v))?;
                let lo: f64 = r.s.min.as_deref().and_then(|m| m.parse().ok()).unwrap_or(f64::MIN);
                let hi: f64 = r.s.max.as_deref().and_then(|m| m.parse().ok()).unwrap_or(f64::MAX);
                if !x.is_finite() || x < lo || x > hi {
                    bail!("{}", tf!("pgsettings.apply_4", name = name, v = v, lo = lo, hi = hi));
                }
                if r.vartype == "integer" {
                    if x.fract() != 0.0 {
                        bail!("{}", tf!("pgsettings.apply_5", name = name, v = v));
                    }
                    format!("{}", x as i64)
                } else {
                    format!("{x}")
                }
            }
            "bool" => match v.to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => "on".into(),
                "off" | "false" | "0" => "off".into(),
                _ => bail!("{}", tf!("pgsettings.apply_6", name = name, v = v)),
            },
            _ => bail!("{}", tf!("pgsettings.apply_7", name = name)),
        };
        if r.s.context == "postmaster" {
            restart.push(name.clone());
        }
        // The name is one PostgreSQL listed and the value was normalised above: safe to inline.
        stmts.push((name.clone(), format!("ALTER SYSTEM SET \"{name}\" = '{norm}'")));
    }
    // ALTER SYSTEM cannot run in a transaction: remember what each one replaces to undo it.
    let mut done: Vec<(String, Option<String>)> = Vec::new();
    for (name, s) in &stmts {
        let before = auto_conf_value(&client, name).await;
        if let Err(e) = client.batch_execute(s).await {
            let err = anyhow::Error::new(e).context(tf!("pgsettings.apply_8", s = s));
            return Err(match undo(&client, &done).await {
                Ok(()) => err,
                Err(u) => {
                    let names: Vec<&str> = done.iter().map(|(n, _)| n.as_str()).collect();
                    err.context(tf!("pgsettings.apply_12", p0 = names.join(", "), e = format!("{u:#}")))
                }
            });
        }
        done.push((name.clone(), before));
    }
    client.batch_execute("SELECT pg_reload_conf()").await.context(t("pgsettings.apply_9"))?;
    let mut msg = tf!("pgsettings.apply_10", p0 = stmts.len());
    if !restart.is_empty() {
        msg.push_str(&tf!("pgsettings.apply_11", p0 = restart.join(", ")));
    }
    Ok(msg)
}
