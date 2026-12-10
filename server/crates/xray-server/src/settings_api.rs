//! Admin API behind the settings screen: what the server runs with, what the UI saved, and a
//! restart that applies it.
//!
//!   GET  /api/settings/server        fields, instances (passwords never sent), licence
//!   PUT  /api/settings/server        saves (settings.json); takes effect on restart
//!   GET/PUT /api/settings/security   SQL values, addresses, idle logout, trusted proxies (at once)
//!   POST /api/settings/test          tries one connection (as check-config does)
//!   POST /api/restart                restarts the server in place (same process id)

use crate::auth::{AuthRef, Role, Session};
use crate::lang::t;
use crate::server_settings::{self as ss, Instance, Stored};
use crate::tf;
use crate::Hub;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

struct Field {
    key: &'static str,
    label: &'static str,
    group: &'static str,
    default: String,
    desc: String,
    unit: &'static str,
    min: Option<i64>,
    max: Option<i64>,
}

fn fields() -> Vec<Field> {
    let text = |key, label, group, default: &str, desc: &str| Field {
        key,
        label,
        group,
        default: default.into(),
        desc: desc.into(),
        unit: "",
        min: None,
        max: None,
    };
    let mut v = vec![
        text("XRAY_LISTEN", t("settings.fields"), "server", "127.0.0.1:8080", t("settings.fields_2")),
        text("XRAY_TLS_CERT", t("settings.fields_3"), "server", "", t("settings.fields_4")),
        text("XRAY_TLS_KEY", t("settings.fields_5"), "server", "", t("settings.fields_6")),
    ];
    let labels = [
        ("XRAY_POLL_MS", t("settings.fields_7"), "interval"),
        ("XRAY_META_MS", t("settings.fields_8"), "interval"),
        ("XRAY_MEMORY_MINUTES", t("settings.fields_mem_min"), "interval"),
        ("XRAY_MEMORY_MB", t("settings.fields_mem_mb"), "interval"),
        ("XRAY_DBSTATS_SECS", t("settings.fields_dbs"), "interval"),
        ("XRAY_DBSTATS_KEEP_SECS", t("settings.fields_dbk"), "interval"),
        ("XRAY_DBSTATS_MAX_KB", t("settings.fields_dbm"), "interval"),
        ("XRAY_RETENTION_5S_DAYS", t("settings.fields_9"), "pro"),
        ("XRAY_RETENTION_1M_DAYS", t("settings.fields_10"), "pro"),
        ("XRAY_RETENTION_10M_DAYS", t("settings.fields_11"), "pro"),
        ("XRAY_RETENTION_SESSIONS_HOURS", t("settings.fields_12"), "pro"),
        ("XRAY_RETENTION_MAX_GB", t("settings.fields_ret_max"), "pro"),
    ];
    for b in crate::config::ALL {
        let (_, label, group) = labels.iter().find(|(k, _, _)| *k == b.env).copied().unwrap_or((b.env, b.env, "interval"));
        v.push(Field {
            key: b.env,
            label,
            group,
            default: b.default.to_string(),
            desc: b.desc().to_string(),
            unit: b.unit(),
            min: Some(b.min),
            max: Some(b.max),
        });
    }
    v.push(text("XRAY_STORE_DIR", t("settings.fields_13"), "pro", "", t("settings.fields_14")));
    // Stored history exists only with an addon (Pro).
    if crate::addon::get().is_none() {
        v.retain(|f| f.group != "pro");
    }
    v
}

fn forbid(s: &Session, what: &str) -> Option<Response> {
    (s.role != Role::Admin).then(|| {
        s.audit("denied", false, what);
        StatusCode::FORBIDDEN.into_response()
    })
}

/// GET /api/settings/security: the security switches (any user may read them; the screens
/// follow them).
pub async fn get_security() -> Response {
    let st = ss::load(&ss::data_dir()).unwrap_or_default();
    Json(serde_json::json!({
        "show_addr": crate::security::show_addr(),
        "show_sql": crate::security::show_sql(),
        "idle_minutes": crate::security::idle_minutes(),
        "idle_range": [crate::security::IDLE_MIN_RANGE.0, crate::security::IDLE_MIN_RANGE.1],
        "trusted_proxies": st.trusted_proxies,
        "env_proxies": std::env::var("XRAY_TRUSTED_PROXIES").unwrap_or_default(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct SecurityReq {
    show_addr: Option<bool>,
    show_sql: Option<bool>,
    idle_minutes: Option<u32>,
    trusted_proxies: Option<String>,
}

/// PUT /api/settings/security: changes any of the switches; they apply at once.
pub async fn put_security(Extension(s): Extension<Session>, Json(req): Json<SecurityReq>) -> Response {
    if let Some(r) = forbid(&s, "PUT /api/settings/security") {
        return r;
    }
    let dir = ss::data_dir();
    let mut st = match ss::load(&dir) {
        Ok(x) => x,
        Err(e) => return bad(format!("{e:#}")),
    };
    let mut changed = Vec::new();
    if let Some(v) = req.show_addr.filter(|v| *v != st.show_addr) {
        st.show_addr = v;
        changed.push(format!("addresses={}", if v { "show" } else { "hide" }));
    }
    if let Some(v) = req.show_sql.filter(|v| *v != st.show_sql) {
        st.show_sql = v;
        changed.push(format!("sql={}", if v { "show" } else { "mask" }));
    }
    if let Some(v) = req.idle_minutes {
        let (lo, hi) = crate::security::IDLE_MIN_RANGE;
        if v != 0 && !(lo..=hi).contains(&v) {
            return bad(tf!("security.idle_range", lo = lo, hi = hi));
        }
        let v = (v != crate::security::DEFAULT_IDLE_MIN).then_some(v);
        if v != st.idle_minutes {
            st.idle_minutes = v;
            changed.push(format!("idle={}", v.unwrap_or(crate::security::DEFAULT_IDLE_MIN)));
        }
    }
    if let Some(text) = req.trusted_proxies {
        let list = crate::security::split_list(&text);
        for x in &list {
            if let Err(e) = crate::security::Net::parse(x) {
                return bad(e);
            }
        }
        if list != st.trusted_proxies {
            changed.push(format!("proxies={}", if list.is_empty() { "-".to_string() } else { list.join(",") }));
            st.trusted_proxies = list;
        }
    }
    if changed.is_empty() {
        return Json(serde_json::json!({"ok": true})).into_response();
    }
    if let Err(e) = ss::save(&dir, &st) {
        return bad(format!("{e:#}"));
    }
    crate::security::apply(&st);
    s.audit("security", true, changed.join(" "));
    Json(serde_json::json!({"ok": true})).into_response()
}

#[derive(Deserialize)]
pub struct LangReq {
    code: String,
}

/// PUT /api/settings/language: the language of every screen and message, for the whole server,
/// at once and after a restart.
pub async fn put_language(
    axum::extract::State(hub): axum::extract::State<std::sync::Arc<crate::Hub>>,
    Extension(s): Extension<Session>,
    Json(req): Json<LangReq>,
) -> Response {
    if let Some(r) = forbid(&s, "PUT /api/settings/language") {
        return r;
    }
    if !crate::lang::languages().iter().any(|l| l.code == req.code) {
        return bad(tf!("settings.lang_unknown", v = req.code));
    }
    let dir = ss::data_dir();
    let mut st = match ss::load(&dir) {
        Ok(x) => x,
        Err(e) => return bad(format!("{e:#}")),
    };
    st.language = Some(req.code.clone());
    if let Err(e) = ss::save(&dir, &st) {
        return bad(format!("{e:#}"));
    }
    crate::lang::set(&req.code);
    for (_, sh) in &hub.list {
        sh.relabel_catalog();
    }
    s.audit("language", true, &req.code);
    Json(serde_json::json!({"ok": true, "code": req.code})).into_response()
}

fn bad(msg: impl std::fmt::Display) -> Response {
    (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": msg.to_string()}))).into_response()
}

/// The instances to show: saved in the UI, else what the environment configures.
fn current_instances(saved: &Stored) -> (Vec<Instance>, &'static str) {
    if !saved.instances.is_empty() {
        return (saved.instances.clone(), "ui");
    }
    let targets = crate::targets::from_env(&ss::data_dir()).unwrap_or_default();
    let list: Vec<Instance> = targets.iter().filter_map(|t| t.dsn.as_deref().and_then(|d| Instance::from_dsn(&t.name, d))).collect();
    let src = if list.is_empty() { "demo" } else { "env" };
    (list, src)
}

pub async fn get(State(hub): State<Arc<Hub>>, Extension(s): Extension<Session>) -> Response {
    if let Some(r) = forbid(&s, "GET /api/settings/server") {
        return r;
    }
    let dir = ss::data_dir();
    let saved = match ss::load(&dir) {
        Ok(x) => x,
        Err(e) => return bad(format!("{e:#}")),
    };
    let fields: Vec<_> = fields()
        .into_iter()
        .map(|f| {
            serde_json::json!({
                "key": f.key, "label": f.label, "group": f.group, "default": f.default, "desc": f.desc,
                "unit": f.unit, "min": f.min, "max": f.max,
                "running": std::env::var(f.key).ok().filter(|v| !v.is_empty()),
                "saved": saved.values.get(f.key),
            })
        })
        .collect();
    let (instances, source) = current_instances(&saved);
    let instances: Vec<_> = instances
        .iter()
        .map(|i| {
            serde_json::json!({"name": i.name, "host": i.host, "port": i.port, "dbname": i.dbname, "user": i.user,
                "sslmode": i.sslmode, "sslrootcert": i.sslrootcert, "has_password": !i.password.is_empty()})
        })
        .collect();
    let first = hub.list.first().map(|(_, s)| s.clone());
    let lic = first.as_ref().and_then(|sh| sh.licence.clone());
    let edition = first.as_ref().map(|sh| sh.edition()).unwrap_or(xray_protocol::Edition::Free);
    let licence = lic.as_ref().map(|l| l.describe());
    let licensed = match &lic {
        Some(l) => l.instance_limit(),
        None => Some(crate::addon::BASE_INSTANCES),
    };
    let lic_file = saved.values.get("XRAY_LICENSE_FILE").cloned();
    Json(serde_json::json!({
        "data_dir": dir.display().to_string(),
        "file": ss::path(&dir).display().to_string(),
        "pending_restart": ss::pending_restart(&dir),
        "edition": edition,
        "licence": licence,
        "licensed_instances": licensed,
        // No licence at all without an addon: the UI shows no licence pane.
        "licensing": crate::addon::get().is_some(),
        "licence_file": lic_file.or_else(|| std::env::var("XRAY_LICENSE_FILE").ok()),
        "instances_source": source,
        "instances": instances,
        "colors": saved.colors,
        "labels": saved.labels,
        "fields": fields,
        "sslmodes": ss::SSLMODES,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct InstanceIn {
    #[serde(default)]
    name: String,
    host: String,
    port: u16,
    dbname: String,
    user: String,
    /// Empty: keep the password the instance of that name (or the only one) has now.
    #[serde(default)]
    password: String,
    sslmode: String,
    #[serde(default)]
    sslrootcert: String,
}

#[derive(Deserialize)]
pub struct SaveReq {
    /// Key -> value; an empty value removes the UI setting (back to environment or default).
    #[serde(default)]
    values: BTreeMap<String, String>,
    /// None: unchanged.
    #[serde(default)]
    instances: Option<Vec<InstanceIn>>,
    /// Instance name -> #rrggbb; an empty value removes that colour. None: unchanged.
    #[serde(default)]
    colors: Option<BTreeMap<String, String>>,
    /// Instance name -> display name; an empty value removes it. None: unchanged.
    #[serde(default)]
    labels: Option<BTreeMap<String, String>>,
    /// Licence text to install (saved as license.lic in the data folder).
    #[serde(default)]
    licence_text: Option<String>,
    /// Stop using the licence set in the UI.
    #[serde(default)]
    licence_clear: bool,
}

/// The password an instance keeps when the form leaves it empty.
fn keep_password(old: &[Instance], new: &InstanceIn, only: bool) -> String {
    old.iter()
        .find(|o| o.name == new.name)
        .or_else(|| if only && old.len() == 1 { old.first() } else { None })
        .map(|o| o.password.clone())
        .unwrap_or_default()
}

fn to_instances(list: Vec<InstanceIn>, old: &[Instance]) -> anyhow::Result<Vec<Instance>> {
    anyhow::ensure!(!list.is_empty(), t("settings.to_instances"));
    let only = list.len() == 1;
    let mut out: Vec<Instance> = Vec::new();
    for i in list {
        let password = if i.password.is_empty() { keep_password(old, &i, only) } else { i.password.clone() };
        let inst = Instance {
            name: i.name.trim().to_string(),
            host: i.host.trim().to_string(),
            port: i.port,
            dbname: i.dbname.trim().to_string(),
            user: i.user.trim().to_string(),
            password,
            sslmode: i.sslmode,
            sslrootcert: i.sslrootcert.trim().to_string(),
        };
        inst.validate(!only)?;
        anyhow::ensure!(!out.iter().any(|o| o.name == inst.name), "{}", tf!("settings.to_instances_2", name = inst.name));
        out.push(inst);
    }
    Ok(out)
}

pub async fn put(State(hub): State<Arc<Hub>>, Extension(s): Extension<Session>, Json(req): Json<SaveReq>) -> Response {
    if let Some(r) = forbid(&s, "PUT /api/settings/server") {
        return r;
    }
    let dir = ss::data_dir();
    let mut st = match ss::load(&dir) {
        Ok(x) => x,
        Err(e) => return bad(format!("{e:#}")),
    };
    let mut changed = Vec::new();
    for (k, v) in &req.values {
        if k == "XRAY_LICENSE_FILE" {
            continue;
        }
        if v.trim().is_empty() {
            if st.values.remove(k).is_some() {
                changed.push(tf!("settings.put", k = k));
            }
            continue;
        }
        match ss::check_value(k, v) {
            Ok(n) => {
                if st.values.get(k) != Some(&n) {
                    changed.push(format!("{k}={n}"));
                    st.values.insert(k.clone(), n);
                }
            }
            Err(e) => return bad(format!("{e:#}")),
        }
    }
    let (cert, key) = (st.values.contains_key("XRAY_TLS_CERT"), st.values.contains_key("XRAY_TLS_KEY"));
    if cert != key {
        return bad(t("settings.put_2"));
    }
    let mut notes = Vec::new();
    if let Some(list) = req.instances {
        let (old, _) = current_instances(&st);
        match to_instances(list, &old) {
            Ok(new) => {
                let licensed = hub
                    .list
                    .first()
                    .and_then(|(_, s)| s.licence.as_ref().map(|l| l.instance_limit()))
                    .unwrap_or(Some(crate::addon::BASE_INSTANCES))
                    .unwrap_or(usize::MAX);
                if new.len() > licensed {
                    notes.push(tf!("settings.put_3", licensed = licensed, p0 = new.len() - licensed));
                }
                if new != st.instances {
                    changed.push(format!(
                        "instances: {}",
                        new.iter().map(|i| format!("{}@{}", i.name, i.host)).collect::<Vec<_>>().join(", ")
                    ));
                    st.instances = new;
                }
            }
            Err(e) => return bad(format!("{e:#}")),
        }
    }
    if let Some(cs) = req.colors {
        for (name, c) in cs {
            if c.trim().is_empty() {
                if st.colors.remove(&name).is_some() {
                    changed.push(format!("color {name}: -"));
                }
                continue;
            }
            match ss::check_color(&c) {
                Ok(c) => {
                    if st.colors.get(&name) != Some(&c) {
                        changed.push(format!("color {name}: {c}"));
                        st.colors.insert(name, c);
                    }
                }
                Err(e) => return bad(format!("{e:#}")),
            }
        }
    }
    if let Some(ls) = req.labels {
        for (name, l) in ls {
            if l.trim().is_empty() {
                if st.labels.remove(&name).is_some() {
                    changed.push(format!("label {name}: -"));
                }
                continue;
            }
            match ss::check_label(&l) {
                Ok(l) => {
                    if st.labels.get(&name) != Some(&l) {
                        changed.push(format!("label {name}: {l}"));
                        st.labels.insert(name, l);
                    }
                }
                Err(e) => return bad(format!("{e:#}")),
            }
        }
    }
    if req.licence_clear && st.values.remove("XRAY_LICENSE_FILE").is_some() {
        changed.push(t("settings.put_4").into());
    }
    if let Some(text) = req.licence_text.filter(|t| !t.trim().is_empty()) {
        let Some(addon) = crate::addon::get() else { return bad(t("settings.no_licence").to_string()) };
        match addon.check_licence(text.trim()) {
            Err(why) => return bad(tf!("settings.put_5", p0 = why)),
            Ok(desc) => notes.push(desc),
        }
        let f = dir.join("license.lic");
        if let Err(e) = ss::write_private(&f, &format!("{}\n", text.trim())) {
            return bad(format!("{e:#}"));
        }
        st.values.insert("XRAY_LICENSE_FILE".into(), f.display().to_string());
        changed.push(t("settings.put_6").into());
    }
    if changed.is_empty() {
        return Json(serde_json::json!({"ok": true, "changed": false, "message": t("settings.put_7"), "notes": notes})).into_response();
    }
    if let Err(e) = ss::save(&dir, &st) {
        return bad(format!("{e:#}"));
    }
    // Passwords are not logged.
    s.audit("settings_save", true, changed.join("; "));
    Json(serde_json::json!({
        "ok": true, "changed": true, "pending_restart": ss::pending_restart(&dir),
        "message": t("settings.put_8"), "notes": notes,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct TestReq {
    instance: InstanceIn,
}

pub async fn test(Extension(s): Extension<Session>, Json(req): Json<TestReq>) -> Response {
    if let Some(r) = forbid(&s, "POST /api/settings/test") {
        return r;
    }
    let st = ss::load(&ss::data_dir()).unwrap_or_default();
    let (old, _) = current_instances(&st);
    let inst = match to_instances(vec![req.instance], &old) {
        Ok(mut v) => v.remove(0),
        Err(e) => return bad(format!("{e:#}")),
    };
    let lines = match crate::collector::pgconn::parse_dsn(&inst.dsn()) {
        Ok(tg) => match tokio::time::timeout(std::time::Duration::from_secs(10), crate::cli::check_target(&tg)).await {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => vec![(false, tf!("settings.test", e = format!("{:#}", e)))],
            Err(_) => vec![(false, t("settings.test_2").into())],
        },
        Err(e) => vec![(false, format!("{e:#}"))],
    };
    let lines: Vec<_> = lines.into_iter().map(|(ok, t)| serde_json::json!({"ok": ok, "text": t})).collect();
    Json(serde_json::json!({"lines": lines})).into_response()
}

pub async fn restart(Extension(s): Extension<Session>, Extension(auth): Extension<AuthRef>) -> Response {
    if let Some(r) = forbid(&s, "POST /api/restart") {
        return r;
    }
    s.audit("server_restart", true, "from the settings screen");
    tracing::warn!("restart requested by '{}' from the settings screen", s.user);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        auth.save_sessions();
        restart_self();
    });
    Json(serde_json::json!({"ok": true})).into_response()
}

/// Replaces this process with a fresh start of the same binary and arguments (same process
/// id, so systemd keeps following it).
#[cfg(unix)]
fn restart_self() {
    use std::os::unix::process::CommandExt;
    ss::restore_env();
    // Everything but stdin/stdout/stderr closes on exec: the listening socket and the DuckDB
    // files must not reach the new process.
    if let Ok(rd) = std::fs::read_dir("/proc/self/fd") {
        let fds: Vec<i32> = rd.flatten().filter_map(|e| e.file_name().to_string_lossy().parse().ok()).collect();
        for fd in fds.into_iter().filter(|fd| *fd > 2) {
            // SAFETY: only sets the close-on-exec flag of descriptors this process holds.
            unsafe {
                let fl = libc::fcntl(fd, libc::F_GETFD);
                if fl >= 0 {
                    libc::fcntl(fd, libc::F_SETFD, fl | libc::FD_CLOEXEC);
                }
            }
        }
    }
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("restart: cannot find the server binary: {e}");
            std::process::exit(1)
        }
    };
    let err = std::process::Command::new(exe).args(std::env::args_os().skip(1)).exec();
    tracing::error!("restart failed: {err}");
    std::process::exit(1);
}

#[cfg(not(unix))]
fn restart_self() {
    tracing::warn!("restart: not supported on this platform; exiting so the service manager starts the server again");
    std::process::exit(75);
}
