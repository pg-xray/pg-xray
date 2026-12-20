// Test code builds fixtures field by field and indexes parallel arrays on purpose.
#![cfg_attr(test, allow(clippy::field_reassign_with_default, clippy::needless_range_loop))]

pub mod addon;
pub mod alerts;
pub mod audit;
pub mod auth;
pub mod board;
pub mod cli;
pub mod collector;
pub mod config;
pub mod criteria;
pub mod engine;
pub mod lang;
pub mod layout;
pub mod plans;
pub mod security;
pub mod server_settings;
pub mod sessview;
pub mod settings_api;
pub mod state;
pub mod store;
pub mod targets;
pub mod tls;

use crate::lang::t;
use auth::{AuthRef, Role, Session};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Extension, State,
    },
    http::{header, HeaderMap, StatusCode, Uri},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use collector::poller::{run_collector, Retention};
use engine::{tensor::TensorEngine, topology::build_topology};
use rust_embed::RustEmbed;
use state::{Event, Shared, ViewerInterest};
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;
use tracing::{info, warn};
use xray_protocol::{Edition, PgCaps, PollIntervalsConfig, TopologyGraph, WsClientMessage, WsServerMessage};

/// The web UI, compiled into the binary so the server runs from any directory.
#[derive(RustEmbed)]
#[folder = "../../web/"]
struct WebAssets;

/// Runs the server (or a command given on the command line). An addon, if any, is registered first
/// (`addon::set`).
pub async fn run() -> anyhow::Result<()> {
    if let Some(a) = addon::get() {
        lang::extend(a.phrases());
    }
    // Settings saved in the web UI go into the environment before anything reads it.
    let settings_problem = server_settings::apply_at_start();
    security::apply(&server_settings::load(&server_settings::data_dir()).unwrap_or_default());
    if let Some(code) = server_settings::load(&server_settings::data_dir()).ok().and_then(|s| s.language) {
        lang::set(&code);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(result) = cli::run(&args).await {
        // Commands report one line, not a backtrace.
        if let Err(e) = result {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    if let Some(p) = settings_problem {
        warn!("{p}");
    }

    let data_dir = server_settings::data_dir().to_string_lossy().to_string();
    audit::init(&data_dir);
    audit::record("system", "", "", "server_start", true, format!("v{}", env!("CARGO_PKG_VERSION")));
    let base = std::path::PathBuf::from(&data_dir);
    let addon = addon::get();
    if let Some(a) = addon {
        a.startup(&base);
    }
    // Local only by default. Set XRAY_LISTEN=0.0.0.0:8080 (with accounts) to expose it.
    let listen = std::env::var("XRAY_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let poll_ms = config::POLL_MS.get() as u64;
    let retention = Retention::from_env();
    let memory = state::init_memory(poll_ms);
    info!("memory history: {} s ({} frames)", memory.secs, memory.frames);

    let targets = targets::from_env(&base)?;
    let first_lic = addon.map(|a| a.licence(&base));
    let edition = first_lic.as_ref().map(|l| l.edition()).unwrap_or(Edition::Free);
    let limit = match &first_lic {
        Some(l) => l.instance_limit().unwrap_or(usize::MAX),
        None => addon::BASE_INSTANCES,
    };
    let mut hub = Hub::default();
    for (n, t) in targets.into_iter().enumerate() {
        let label = if t.name.is_empty() { "PostgreSQL".to_string() } else { format!("instance '{}'", t.name) };
        if n >= limit {
            warn!("{label} not watched: at most {limit} instance(s)");
            hub.skipped.push(t.name);
            continue;
        }
        let pg = match &t.dsn {
            Some(dsn) => {
                let p = collector::pgconn::parse_dsn(dsn).map_err(|e| anyhow::anyhow!("{label}: connection string: {e}"))?;
                info!("{label}: sslmode {:?}", p.mode);
                Some(p)
            }
            None => None,
        };
        // Each instance judges the licence itself; the clock it keeps is shared in the base folder.
        let lic = addon.map(|a| a.licence(&base));
        let store = match addon {
            Some(a) => a.open_store(&label, &t.data_dir)?,
            None => None,
        };
        let caps = PgCaps::default();
        let topology = build_topology(edition, &PollIntervalsConfig::default(), &caps);
        let shared = Shared::new(t.name.clone(), lic, TensorEngine::new(&caps), store, topology, pg.is_none());
        *shared.pg_target.lock().unwrap() = pg.clone();
        // Log lines from this instance's collector carry its name.
        let span = if t.name.is_empty() { tracing::Span::none() } else { tracing::info_span!("instance", name = %t.name) };
        tokio::spawn(tracing::Instrument::instrument(collector::dbstats::run(shared.clone()), span.clone()));
        tokio::spawn(tracing::Instrument::instrument(run_collector(shared.clone(), pg, poll_ms, retention), span));
        hub.list.push((t.name, shared));
    }
    drop(first_lic);
    let hub = Arc::new(hub);
    if let Some(a) = addon {
        a.spawn(&hub);
    }

    let tls = tls::TlsFiles::from_env()?;
    let users = auth::users_file();
    // Login is always on, except the old test switch with no accounts yet.
    let open = std::env::var("XRAY_ALLOW_OPEN").as_deref() == Ok("1")
        && std::fs::read_to_string(&users).map(|t| auth::parse_users(&t, "").map(|u| u.is_empty()).unwrap_or(false)).unwrap_or(true);
    let auth: AuthRef = Arc::new(auth::Auth::load((!open).then(|| users.to_string_lossy().to_string()).as_deref(), tls.is_some())?);
    let loopback = listen.starts_with("127.") || listen.starts_with("localhost") || listen.starts_with("[::1]");
    if open {
        warn!("XRAY_ALLOW_OPEN=1 and no accounts: no login. Remove it to require login");
        if !loopback {
            warn!("listening on {listen} without login");
        }
    } else if auth.needs_setup() {
        info!("login required; no account yet (accounts file {})", users.display());
    } else {
        info!("login required ({} account(s))", auth.user_count());
    }
    if !loopback && tls.is_none() {
        warn!("listening on {listen} without HTTPS: set XRAY_TLS_CERT and XRAY_TLS_KEY");
    }

    let auth_routes = Router::new()
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/me", get(auth::me))
        .route("/api/setup", get(auth::setup_status).post(auth::setup))
        .route("/api/users", get(auth::list_users).post(auth::put_user))
        .route("/api/users/:name", axum::routing::delete(auth::delete_user))
        .route("/api/password", post(auth::change_password))
        .with_state(auth.clone());
    let app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/topology", get(get_topology))
        .route("/api/catalog", get(get_catalog))
        .route("/api/catalog/forget", post(forget_auto_node))
        .route("/api/incidents", get(get_incidents))
        .route("/api/alerts", get(get_alerts))
        .route("/api/alerts/test", post(test_alerts))
        .route("/api/audit", get(get_audit))
        .route("/api/health/details", get(get_health))
        .route("/api/rules", get(get_rules))
        .route("/healthz", get(healthz))
        .route("/lang.js", get(lang_js))
        .route("/app.js", get(app_js))
        .route("/api/settings/language", axum::routing::put(settings_api::put_language))
        .route("/api/settings/security", get(settings_api::get_security).put(settings_api::put_security))
        .fallback(static_file)
        .route("/api/instances", get(get_instances))
        .route("/api/instances/history", get(get_instances_history))
        .route("/api/settings/server", get(settings_api::get).put(settings_api::put))
        .route("/api/board", get(board::get).put(board::put))
        .route("/api/criteria", get(criteria::get).put(criteria::put))
        .route("/api/sessions/timeline", get(sessview::timeline))
        .route("/api/sessions/list", get(sessview::list))
        .route("/api/sessions/track", get(sessview::track))
        .route("/api/dbstats", get(get_dbstats))
        .route("/api/layout", get(layout::get).put(layout::put))
        .route("/api/settings/test", post(settings_api::test))
        .route("/api/restart", post(settings_api::restart));
    let app = match addon {
        Some(a) => app.merge(a.routes()),
        None => app,
    };
    let app = app
        .with_state(hub.clone())
        .merge(auth_routes)
        .layer(Extension(auth.clone()))
        .layer(middleware::from_fn_with_state(auth.clone(), auth::require_login))
        .layer(middleware::from_fn_with_state(tls.is_some(), security::headers));

    let listener = tokio::net::TcpListener::bind(&listen).await?;
    match tls {
        Some(files) => {
            info!("PG X-Ray{} v{} listening on https://{listen}", edition_name(), env!("CARGO_PKG_VERSION"));
            tls::serve(listener, app, files).await
        }
        None => {
            info!("PG X-Ray{} v{} listening on http://{listen}", edition_name(), env!("CARGO_PKG_VERSION"));
            axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await?;
            Ok(())
        }
    }
}

/// The phrases of the language chosen in the settings (web/lang.js is the default's copy), and
/// the display settings every page needs before it draws (whether addresses are shown).
async fn lang_js() -> Response {
    let body = format!(
        "{}\nwindow.SHOW_ADDR={};window.SHOW_SQL={};window.IDLE_MIN={};",
        lang::script(),
        security::show_addr(),
        security::show_sql(),
        security::idle_minutes()
    );
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], body).into_response()
}

fn edition_name() -> String {
    addon::get().map(|a| format!(" {}", a.name())).unwrap_or_default()
}

/// web/app.js, with the addon's part of the web UI put at its `/*@addon*/` marker: inside the
/// block that holds app.js's variables, so the addon's code shares them.
async fn app_js() -> Response {
    let f = WebAssets::get("app.js").expect("web/app.js");
    let base = String::from_utf8_lossy(&f.data);
    let body = match addon::get() {
        Some(a) => base.replacen("/*@addon*/", a.script(), 1),
        None => base.into_owned(),
    };
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], body).into_response()
}

async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match WebAssets::get(path) {
        Some(f) => ([(header::CONTENT_TYPE, f.metadata.mimetype().to_string())], f.data).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(serde::Deserialize)]
struct IncidentQuery {
    from: Option<i64>,
    to: Option<i64>,
}

/// Incidents overlapping [from, to) (milliseconds; default: the last 24 hours), newest first.
/// The watched instances, in the order of the targets file.
#[derive(Default)]
pub struct Hub {
    pub list: Vec<(String, Arc<Shared>)>,
    /// Listed but beyond the licence.
    pub skipped: Vec<String>,
}

impl Hub {
    pub fn get(&self, name: Option<&str>) -> Option<Arc<Shared>> {
        match name {
            None | Some("") => self.list.first().map(|(_, s)| s.clone()),
            Some(n) => self.list.iter().find(|(k, _)| k == n).map(|(_, s)| s.clone()),
        }
    }
}

/// The instance a request is about: `?instance=<name>`, else the first one.
pub struct Inst(pub Arc<Shared>);

#[axum::async_trait]
impl axum::extract::FromRequestParts<Arc<Hub>> for Inst {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut axum::http::request::Parts, hub: &Arc<Hub>) -> Result<Self, Response> {
        let name = parts.uri.query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("instance=")));
        hub.get(name).map(Inst).ok_or_else(|| {
            (StatusCode::NOT_FOUND, Json(serde_json::json!({"error": tf!("main.from_request_parts", p0 = name.unwrap_or(""))})))
                .into_response()
        })
    }
}

/// Every instance at a glance: connection, verdict, open incident, warnings.
/// GET /api/dbstats?instance=: the newest round of every database, the oldest kept (rates are the
/// difference), and the ring's use.
async fn get_dbstats(Inst(s): Inst) -> Response {
    let g = s.dbstats.lock().unwrap();
    Json(serde_json::json!({
        "newest": g.newest(),
        "oldest": if g.len() > 1 { g.oldest() } else { None },
        "rounds": g.len(),
        "bytes": g.bytes(),
        "keep_secs": config::DBSTATS_KEEP_SECS.get(),
        "max_kb": config::DBSTATS_MAX_KB.get(),
        "every_secs": config::DBSTATS_SECS.get(),
        "error": g.last_error,
    }))
    .into_response()
}

async fn get_instances(State(hub): State<Arc<Hub>>) -> Response {
    let now = current_unix_ms();
    let colors = server_settings::colors();
    let labels = server_settings::labels();
    let mut out: Vec<serde_json::Value> = hub
        .list
        .iter()
        .map(|(name, s)| {
            let (_, mut verdict) = s.engine.lock().unwrap().evaluate_ram_window(10_000);
            // An unreachable database is not idle: the window holds only the frames from before.
            if s.pg_up() == Some(false) {
                down_verdict(&mut verdict);
            }
            let open = s.recent_incidents(now).into_iter().find(|i| i.end_ms.is_none());
            let warnings = s.health.lock().unwrap().as_ref().map(|h| h.warnings.clone()).unwrap_or_default();
            // Sessions doing work (or idle in a transaction) per map node, as of the latest sample.
            let mut nodes = std::collections::BTreeMap::<String, u32>::new();
            for st in s.sessions.lock().unwrap().current() {
                if st.act || st.itx {
                    *nodes.entry(st.node.clone()).or_default() += 1;
                }
            }
            serde_json::json!({
                "name": name,
                "nodes": nodes,
                "label": s.instance_label(),
                "color": colors.get(name),
                "alias": labels.get(name),
                "now_ms": now,
                "load_pct": verdict.load_pct,
                // The largest value/usual among the evidence: the overview colours with it.
                "ratio": verdict.evidence.iter().filter_map(|e| e.ratio).fold(0.0f32, f32::max),
                // 0/1/2 from the criteria, and which held.
                "level": verdict.level,
                "reasons": verdict.reasons,
                "hold_ms": s.criteria.lock().unwrap().ms("red_hold"),
                "repl": repl_info(s),
                "primary_class": verdict.primary_class,
                "database": match s.pg_up() { Some(true) => "up", Some(false) => "down", None => "demo" },
                "data_age_ms": s.data_age_ms(now),
                "collect_error": s.collect_error.lock().unwrap().clone(),
                "edition": s.edition(),
                "state": verdict.state,
                "headline": verdict.headline,
                "db_time_aas": verdict.db_time_aas,
                "cpu_cores": verdict.cpu_cores,
                "open_incident": open,
                "critical": warnings.iter().filter(|w| w.level == "critical").count(),
                "warn": warnings.iter().filter(|w| w.level == "warn").count(),
            })
        })
        .collect();
    for name in &hub.skipped {
        out.push(serde_json::json!({ "name": name, "database": "not_licensed" }));
    }
    Json(out).into_response()
}

/// Replication as the overview draws it: where this server connects to, who streams from it and
/// which publishers it subscribes to. The browser joins servers by host:port into a tree.
/// The verdict while the database cannot be reached: no judgment, and a headline that says so
/// (the frames in memory are from before, and an empty window would read as idle).
fn down_verdict(v: &mut xray_protocol::Verdict) {
    v.state = "no_data".into();
    v.primary_zone = None;
    v.primary_class = None;
    v.headline = crate::lang::t("verdict.headline.down").into();
    v.db_time_aas = 0.0;
    v.load_pct = 0.0;
    v.classes.clear();
    v.evidence.clear();
    v.level = 0;
    v.reasons.clear();
}

fn repl_info(s: &Shared) -> serde_json::Value {
    let (host, port) = s
        .pg_target
        .lock()
        .unwrap()
        .as_ref()
        .map(|t| {
            let h = match t.config.get_hosts().first() {
                Some(tokio_postgres::config::Host::Tcp(h)) => h.clone(),
                _ => "localhost".into(),
            };
            (h, t.config.get_ports().first().copied().unwrap_or(5432))
        })
        .unwrap_or_default();
    let h = s.health.lock().unwrap();
    let host = security::addr(&host);
    let Some(h) = h.as_ref() else { return serde_json::json!({ "host": host, "port": port }) };
    let rc = h.recovery.as_ref();
    serde_json::json!({
        "host": host,
        "port": port,
        "in_recovery": h.in_recovery,
        "upstream": rc.map(|r| serde_json::json!({
            "host": security::addr(&r.sender_host), "port": r.sender_port, "status": r.receiver_status,
            "age_ms": r.last_replay_age_ms, "backlog": r.replay_backlog_bytes,
        })),
        "replicas": h.replicas.iter().map(|r| serde_json::json!({
            "name": r.application_name, "addr": security::addr(&r.client_addr), "kind": if r.kind.is_empty() { "physical" } else { &r.kind },
            "state": r.state, "sync": r.sync_state, "lag_ms": r.replay_lag_ms, "lag_bytes": r.replay_lag_bytes, "slot": r.slot_name,
        })).collect::<Vec<_>>(),
        "subs": h.subscriptions.iter().map(|x| serde_json::json!({
            "name": x.name, "host": security::addr(&x.host), "port": x.port, "enabled": x.enabled, "running": x.pid.is_some(),
            "age_ms": x.last_msg_age_ms, "errors": x.errors,
        })).collect::<Vec<_>>(),
    })
}

#[derive(serde::Deserialize)]
struct HistoryQuery {
    secs: Option<i64>,
}

/// Pro overview: each instance's DB load (% of its vCPUs) every 5 s over the last minutes, from
/// memory, so the overview chart starts filled. {name: [[ts_ms, load_pct], ...]}
async fn get_instances_history(State(hub): State<Arc<Hub>>, axum::extract::Query(q): axum::extract::Query<HistoryQuery>) -> Response {
    let secs = q.secs.unwrap_or(300).clamp(10, 900);
    let list = hub.list.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut m = serde_json::Map::new();
        for (name, s) in &list {
            let mut pts = Vec::new();
            let end = s.engine.lock().unwrap().newest_ts();
            if let Some(end) = end {
                let mut t = end - secs * 1000;
                while t <= end {
                    let v = s.engine.lock().unwrap().evaluate_ram_at(t, 10_000).map(|(_, v)| v.load_pct);
                    if let Some(v) = v {
                        pts.push(serde_json::json!([t, v]));
                    }
                    t += 5_000;
                }
            }
            m.insert(name.clone(), serde_json::Value::Array(pts));
        }
        serde_json::Value::Object(m)
    })
    .await
    .unwrap_or_default();
    Json(out).into_response()
}

async fn get_incidents(
    Inst(shared): Inst,
    axum::extract::Query(q): axum::extract::Query<IncidentQuery>,
) -> Json<Vec<xray_protocol::Incident>> {
    let now = current_unix_ms();
    let (from, to) = (q.from.unwrap_or(now - 86_400_000), q.to.unwrap_or(i64::MAX));
    Json(tokio::task::spawn_blocking(move || shared.incidents_between(from, to)).await.unwrap_or_default())
}

#[derive(serde::Deserialize)]
struct AuditQuery {
    limit: Option<usize>,
    action: Option<String>,
}

/// Admin: the newest audit entries (`?limit=`, default 200, at most 1000; `?action=`).
async fn get_audit(Extension(s): Extension<Session>, axum::extract::Query(q): axum::extract::Query<AuditQuery>) -> Response {
    if s.role != Role::Admin {
        s.audit("denied", false, "GET /api/audit");
        return StatusCode::FORBIDDEN.into_response();
    }
    Json(audit::recent(q.limit.unwrap_or(200).min(1000), q.action.as_deref())).into_response()
}

async fn get_alerts(Inst(shared): Inst, Extension(s): Extension<Session>) -> Response {
    if s.role != Role::Admin {
        s.audit("denied", false, "GET /api/alerts");
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut m = shared.alerts.lock().unwrap();
    m.reload_if_changed();
    Json(m.status(current_unix_ms())).into_response()
}

/// Admin: sends a test message to every channel now and returns each result.
async fn test_alerts(Inst(shared): Inst, Extension(s): Extension<Session>) -> Response {
    if s.role != Role::Admin {
        s.audit("denied", false, "POST /api/alerts/test");
        return StatusCode::FORBIDDEN.into_response();
    }
    let (channels, alert) = {
        let mut m = shared.alerts.lock().unwrap();
        m.reload_if_changed();
        let instance = shared.instance_label();
        (m.cfg.channels.clone(), m.test_alert(&instance))
    };
    info!("alert test by '{}' to {} channel(s)", s.user, channels.len());
    let mut out = vec![];
    for c in &channels {
        let r = alerts::send(c, &alert).await;
        shared.alerts.lock().unwrap().record(
            current_unix_ms(),
            "test",
            "",
            &c.name,
            if r.is_ok() { "sent" } else { "failed" },
            r.clone().err().unwrap_or_default(),
        );
        out.push(serde_json::json!({ "channel": c.name, "ok": r.is_ok(), "error": r.err() }));
    }
    let failed: Vec<&str> = out.iter().filter(|o| o["ok"] == false).filter_map(|o| o["channel"].as_str()).collect();
    s.audit(
        "alert_test",
        failed.is_empty(),
        format!("{} channel(s){}", out.len(), if failed.is_empty() { String::new() } else { format!(", failed: {}", failed.join(", ")) }),
    );
    Json(out).into_response()
}

/// User rules (Pro): the file, each rule with its current value, and problems.
async fn get_rules(Inst(shared): Inst) -> Response {
    let r = shared.rules.lock().unwrap();
    Json(serde_json::json!({
        "pro": shared.pro_store().is_some(),
        "rules": r.file.rules,
        "states": r.states,
    }))
    .into_response()
}

/// The latest health snapshot (wraparound, slots, replication, SLRU) and its warnings; 204 before the first read.
async fn get_health(Inst(shared): Inst) -> Response {
    match shared.health.lock().unwrap().clone() {
        Some(h) => Json(security::health(&h)).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ForgetReq {
    id: String,
}

/// Removes an automatically added node (a wait event without a catalog rule) from the map.
async fn forget_auto_node(Inst(shared): Inst, Extension(s): Extension<Session>, Json(q): Json<ForgetReq>) -> Response {
    if s.role != Role::Admin {
        s.audit("denied", false, "POST /api/catalog/forget");
        return StatusCode::FORBIDDEN.into_response();
    }
    let r = {
        let mut c = shared.catalog.lock().unwrap();
        c.forget(&q.id).map(|changed| changed.then(|| c.catalog().clone()))
    };
    match r {
        Ok(changed) => {
            s.audit("forget_node", true, &q.id);
            if let Some(c) = changed {
                let _ = shared.events.send(Event::Catalog(c));
            }
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Err(e) => (StatusCode::CONFLICT, Json(serde_json::json!({ "error": e }))).into_response(),
    }
}

async fn get_catalog(Inst(shared): Inst) -> Json<xray_protocol::Catalog> {
    Json(shared.catalog.lock().unwrap().catalog().clone())
}

async fn get_topology(Inst(shared): Inst) -> Json<TopologyGraph> {
    Json(shared.topology.lock().unwrap().clone())
}

/// 200 when data is live; 503 when the database is unreachable or no frame arrived for 5 s.
async fn healthz(State(hub): State<Arc<Hub>>) -> Response {
    let now = current_unix_ms();
    let mut all_ok = true;
    let list: Vec<serde_json::Value> = hub
        .list
        .iter()
        .map(|(name, s)| {
            let age = s.data_age_ms(now);
            let ok = (0..5_000).contains(&age) && s.pg_up() != Some(false);
            all_ok &= ok;
            serde_json::json!({
                "instance": name,
                "edition": s.edition(),
                "database": match s.pg_up() { Some(true) => "up", Some(false) => "down", None => "demo" },
                "data_age_ms": age,
                "ok": ok,
            })
        })
        .collect();
    // One instance: the same flat body as before.
    let body = if list.len() == 1 { list[0].clone() } else { serde_json::json!({ "ok": all_ok, "instances": list }) };
    (if all_ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }, Json(body)).into_response()
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    Inst(shared): Inst,
    Extension(auth): Extension<AuthRef>,
    Extension(session): Extension<Session>,
    headers: HeaderMap,
) -> Response {
    if !auth::origin_ok(&headers, auth.enabled()) {
        warn!("refused WebSocket from origin {:?}", headers.get(header::ORIGIN));
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = auth::token(&headers);
    ws.on_upgrade(move |socket| handle_socket(socket, shared, session, auth, token))
}

fn connection_notice(up: bool) -> WsServerMessage {
    WsServerMessage::Notice {
        level: if up { "info" } else { "error" }.into(),
        message: if up { t("main.connection_notice").into() } else { t("main.connection_notice_2").into() },
    }
}

async fn send(socket: &mut WebSocket, msg: &WsServerMessage) -> bool {
    match serde_json::to_string(msg) {
        Ok(text) => socket.send(Message::Text(text)).await.is_ok(),
        Err(_) => true,
    }
}

/// One viewer. Its window, traced session and expanded nodes are its own.
/// The session is looked up again on every tick and command: a logout, expiry, or a change to
/// the account (removed, role or password changed) closes the connection instead of leaving it
/// with the rights it had when it opened.
async fn handle_socket(mut socket: WebSocket, shared: Arc<Shared>, mut session: Session, auth: AuthRef, token: Option<String>) {
    let login = auth.enabled();
    let role = session.role;
    let mut rx = shared.events.subscribe();
    let mut window_secs = 1.0f64;
    let mut interest = ViewerInterest::new(shared.clone());

    let topo = shared.topology.lock().unwrap().clone();
    let hello = WsServerMessage::Hello {
        mode: if shared.demo { "demo" } else { "live" }.into(),
        edition: shared.edition(),
        user: session.user.clone(),
        role: if role == Role::Admin { "admin" } else { "viewer" }.into(),
        login,
        instance: if shared.name.is_empty() { topo.caps.instance_name.clone() } else { shared.name.clone() },
        pg_version: topo.caps.pg_version.clone(),
        cores: topo.caps.vcpu_cores,
        history_secs: state::memory().secs,
        db_now_ms: shared.engine.lock().unwrap().newest_ts().unwrap_or(0),
    };
    let catalog = shared.catalog.lock().unwrap().catalog().clone();
    if !send(&mut socket, &hello).await
        || !send(&mut socket, &WsServerMessage::Topology { graph: topo }).await
        || !send(&mut socket, &WsServerMessage::Catalog { catalog }).await
    {
        return;
    }
    let incidents = shared.recent_incidents(current_unix_ms());
    if !send(&mut socket, &WsServerMessage::Incidents { incidents }).await {
        return;
    }
    let health = shared.health.lock().unwrap().clone();
    if let Some(health) = health {
        if !send(&mut socket, &WsServerMessage::Health { health: security::health(&health).into_owned() }).await {
            return;
        }
    }
    let host = shared.host.lock().unwrap().clone();
    if let Some(host) = host {
        if !send(&mut socket, &WsServerMessage::Host { host }).await {
            return;
        }
    }
    let frames = shared.sessions.lock().unwrap().history();
    if !frames.is_empty() && !send(&mut socket, &WsServerMessage::SessionsHistory { frames }).await {
        return;
    }
    if shared.pg_up() == Some(false) && !send(&mut socket, &connection_notice(false)).await {
        return;
    }

    loop {
        tokio::select! {
            ev = rx.recv() => {
                let msg = match ev {
                    Ok(Event::Tick { now_ms, dropped_frames }) => {
                        // Logged out, expired or account changed: close (commands re-read the role).
                        if auth.session_for_token(token.as_deref()).is_none() {
                            break;
                        }
                        let (win, source_tier, scores, verdict) = if shared.scores_read_storage(window_secs) {
                            // A stored window reads DuckDB: not on the async workers.
                            let (sh, w) = (shared.clone(), window_secs);
                            match tokio::task::spawn_blocking(move || sh.scores(w, now_ms)).await {
                                Ok(s) => s,
                                Err(_) => continue,
                            }
                        } else {
                            shared.scores(window_secs, now_ms)
                        };
                        Some(WsServerMessage::TickUpdate {
                            ts_ms: now_ms,
                            data_age_ms: shared.data_age_ms(now_ms),
                            window_secs: win,
                            source_tier,
                            scores,
                            verdict,
                            dropped_frames,
                        })
                    }
                    Ok(Event::Sessions(frame)) => Some(WsServerMessage::Sessions { frame }),
                    Ok(Event::Trace(trace)) => (interest.pid() == Some(trace.pid)).then_some(WsServerMessage::SessionTraceUpdate { trace }),
                    Ok(Event::Drilldown { node_id, ts_ms, rows }) => {
                        interest.has_node(&node_id).then_some(WsServerMessage::DrilldownData { node_id, ts_ms, rows })
                    }
                    Ok(Event::Topology(graph)) => Some(WsServerMessage::Topology { graph }),
                    Ok(Event::Catalog(catalog)) => Some(WsServerMessage::Catalog { catalog }),
                    Ok(Event::Flow(flow)) => Some(WsServerMessage::NodeFlow { flow }),
                    Ok(Event::Incident(incident)) => Some(WsServerMessage::IncidentUpdate { incident }),
                    Ok(Event::Health(health)) => Some(WsServerMessage::Health { health: security::health(&health).into_owned() }),
                    Ok(Event::Host(host)) => Some(WsServerMessage::Host { host }),
                    Ok(Event::Connection(up)) => Some(connection_notice(up)),
                    Ok(Event::Notice { level, message }) => Some(WsServerMessage::Notice { level, message }),
                    Err(RecvError::Lagged(_)) => None, // a slow viewer skips ticks; the next one is complete
                    Err(RecvError::Closed) => break,
                };
                if let Some(m) = msg {
                    if !send(&mut socket, &m).await {
                        break;
                    }
                }
            }
            incoming = socket.recv() => {
                let Some(Ok(frame)) = incoming else { break };
                let Message::Text(txt) = frame else { continue };
                let Ok(cmd) = serde_json::from_str::<WsClientMessage>(&txt) else { continue };
                match auth.session_for_token(token.as_deref()) {
                    Some(s) => session = s,
                    None => break,
                }
                let role = session.role;
                match cmd {
                    WsClientMessage::SetWindow { seconds } => {
                        window_secs = if seconds.is_finite() { seconds } else { 1.0 };
                    }
                    WsClientMessage::SetIntervals { .. } => {
                        let notice = WsServerMessage::Notice {
                            level: "info".into(),
                            message: t("main.handle_socket_2").into(),
                        };
                        if !send(&mut socket, &notice).await {
                            break;
                        }
                    }
                    WsClientMessage::GetSettings => {
                        let target = shared.pg_target.lock().unwrap().clone();
                        let m = collector::pgsettings::settings(target.as_ref(), role == Role::Admin).await;
                        if !send(&mut socket, &m).await {
                            break;
                        }
                    }
                    WsClientMessage::SetPgSettings { values } => {
                        let target = shared.pg_target.lock().unwrap().clone();
                        let notice = match (role == Role::Admin, target.as_ref()) {
                            (false, _) => {
                                session.audit("denied", false, format!("settings_change {values:?}"));
                                WsServerMessage::Notice { level: "error".into(), message: t("main.handle_socket_3").into() }
                            }
                            (true, None) => WsServerMessage::Notice { level: "error".into(), message: t("main.handle_socket_4").into() },
                            (true, Some(t)) => match collector::pgsettings::apply(t, &values).await {
                                Ok(m) => {
                                    tracing::info!(user = %session.user, "xray settings changed: {values:?}");
                                    session.audit("settings_change", true, format!("{values:?}"));
                                    WsServerMessage::Notice { level: "info".into(), message: m }
                                }
                                Err(e) => {
                                    session.audit("settings_change", false, format!("{values:?}: {e:#}"));
                                    WsServerMessage::Notice { level: "error".into(), message: tf!("main.handle_socket_5", e = format!("{:#}", e)) }
                                }
                            },
                        };
                        if !send(&mut socket, &notice).await {
                            break;
                        }
                        // New sessions see the new values once the postmaster has handled the reload.
                        let m = collector::pgsettings::settings_after(target.as_ref(), role == Role::Admin, &values).await;
                        if !send(&mut socket, &m).await {
                            break;
                        }
                    }
                    WsClientMessage::RefreshSettings if role == Role::Admin => {
                        session.audit("refresh_settings", true, "");
                        shared.refresh_settings.notify_one()
                    }
                    WsClientMessage::RefreshSettings => session.audit("denied", false, "refresh_settings"),
                    WsClientMessage::TraceSession { pid } => interest.trace(pid),
                    WsClientMessage::IncidentsRange { start_ms, end_ms } => {
                        let sh = shared.clone();
                        let incidents = tokio::task::spawn_blocking(move || sh.incidents_between(start_ms, end_ms)).await.unwrap_or_default();
                        if !send(&mut socket, &WsServerMessage::Incidents { incidents }).await {
                            break;
                        }
                    }
                    WsClientMessage::SessionPath { pid } => {
                        let steps = shared.flow.lock().unwrap().path(pid);
                        if !send(&mut socket, &WsServerMessage::SessionPath { pid, steps }).await {
                            break;
                        }
                    }
                    WsClientMessage::SubscribeNode { node_id } => interest.subscribe(node_id),
                    WsClientMessage::UnsubscribeNode { node_id } => interest.unsubscribe(&node_id),
                    WsClientMessage::VerdictAt { end_ms, window_ms } => {
                        let sh = shared.clone();
                        let (source_tier, verdict) = tokio::task::spawn_blocking(move || sh.verdict_at(end_ms, window_ms))
                            .await
                            .unwrap_or_else(|_| ("none".into(), None));
                        let reply = WsServerMessage::VerdictAt { end_ms, window_ms, source_tier, verdict };
                        if !send(&mut socket, &reply).await {
                            break;
                        }
                    }
                    WsClientMessage::QueryRange { start_ms, end_ms } => {
                        let reply = if shared.pro_store().is_none() {
                            WsServerMessage::Notice { level: "info".into(), message: t("main.handle_socket_6").into() }
                        } else if end_ms <= start_ms {
                            WsServerMessage::Notice { level: "error".into(), message: t("main.handle_socket_7").into() }
                        } else {
                            let sh = shared.clone();
                            match tokio::task::spawn_blocking(move || sh.range(start_ms, end_ms)).await {
                                Ok(Ok((source_tier, scores, verdict))) => {
                                    WsServerMessage::RangeResult { start_ms, end_ms, source_tier, verdict, scores }
                                }
                                Ok(Err(e)) => WsServerMessage::Notice { level: "error".into(), message: tf!("main.handle_socket_8", e = e) },
                                Err(_) => WsServerMessage::Notice { level: "error".into(), message: t("main.handle_socket_9").into() },
                            }
                        };
                        if !send(&mut socket, &reply).await {
                            break;
                        }
                    }
                    WsClientMessage::QuerySessions { start_ms, end_ms } => {
                        let reply = if shared.pro_store().is_none() {
                            WsServerMessage::Notice { level: "info".into(), message: t("main.handle_socket_10").into() }
                        } else {
                            let sh = shared.clone();
                            let now = current_unix_ms();
                            match tokio::task::spawn_blocking(move || sh.sessions_range(start_ms, end_ms, now)).await {
                                Ok(Ok((start_ms, end_ms, frames, truncated))) => {
                                    WsServerMessage::SessionsRange { start_ms, end_ms, frames, truncated }
                                }
                                Ok(Err(e)) => WsServerMessage::Notice { level: "error".into(), message: tf!("main.handle_socket_11", e = e) },
                                Err(_) => WsServerMessage::Notice { level: "error".into(), message: t("main.handle_socket_12").into() },
                            }
                        };
                        if !send(&mut socket, &reply).await {
                            break;
                        }
                    }
                }
            }
        }
    }
}

pub fn current_unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
