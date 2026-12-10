//! Web login.
//!
//! Accounts come from `XRAY_USERS_FILE`, else `<XRAY_DATA_DIR>/users.txt`, one per line:
//! `name:role:argon2-hash` (role `viewer` or `admin`). They are managed in the web UI
//! (settings, admins) or with `pg-xray user ...`. Lines starting with `#` are comments.
//! The file is re-read when it changes; sessions of accounts removed, or whose role or password
//! changed, end.
//!
//! Login is always on. With no account yet, the login page creates the first admin; it asks
//! for a one-time setup code the server prints to its log and writes to
//! `<XRAY_DATA_DIR>/setup-code.txt`, so only someone who can see the server can claim it.
//! (`XRAY_ALLOW_OPEN=1` with no accounts still turns login off, for older test setups.)
//!
//! Sessions are random 256-bit tokens in an HttpOnly, SameSite=Strict cookie that ends with the
//! browser (Secure over HTTPS, also when a trusted proxy says so), kept in memory for at most
//! 12 hours and ended sooner after the idle time set in the settings (30 minutes by default).
//! Five failed logins from one address lock it out for a minute, doubling up to 15 minutes; ten
//! failed logins to one account, from anywhere, lock that account the same way. Behind trusted
//! proxies the address is the client's (X-Forwarded-For), see `security`.

use crate::lang::t;
use crate::tf;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The session cookie, named after the listening port: browsers keep cookies per host, not per
/// port, so two servers on one host (say Pro on 8080 and Free on 8090) would log each other out.
pub fn cookie_name() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let listen = std::env::var("XRAY_LISTEN").unwrap_or_default();
        let port = listen.rsplit(':').next().filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())).unwrap_or("8080");
        format!("xray_session_{port}")
    })
}
const SESSION_TTL: Duration = Duration::from_secs(12 * 3600);
const FREE_FAILURES: u32 = 5;
/// Failed logins to one account (from any address) before it is locked out for a while.
const ACCOUNT_FAILURES: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Admin,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub user: String,
    pub role: Role,
    /// Address the session logged in from ("local" without login).
    pub ip: String,
    expires: Instant,
    /// The latest use (request or open live connection); idle sessions end.
    last: Instant,
}

impl Session {
    fn new(user: &str, role: Role, ip: &str, ttl: Duration) -> Self {
        let now = Instant::now();
        Session { user: user.to_string(), role, ip: ip.to_string(), expires: now + ttl, last: now }
    }

    pub fn role_name(&self) -> &'static str {
        match self.role {
            Role::Admin => "admin",
            Role::Viewer => "viewer",
        }
    }

    /// Writes an action of this session to the audit log.
    pub fn audit(&self, action: &str, ok: bool, detail: impl AsRef<str>) {
        crate::audit::record(&self.user, self.role_name(), &self.ip, action, ok, detail);
    }
}

#[derive(Clone, PartialEq)]
pub struct User {
    pub role: Role,
    pub hash: String,
}

/// Parses a users file (`name:role:hash` lines).
pub fn parse_users(text: &str, path: &str) -> anyhow::Result<HashMap<String, User>> {
    let mut users = HashMap::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(3, ':');
        let (Some(name), Some(role), Some(hash)) = (parts.next(), parts.next(), parts.next()) else {
            anyhow::bail!("{path}:{}: expected name:role:hash", n + 1);
        };
        let role = match role {
            "viewer" => Role::Viewer,
            "admin" => Role::Admin,
            r => anyhow::bail!("{path}:{}: unknown role '{r}' (viewer or admin)", n + 1),
        };
        PasswordHash::new(hash).map_err(|e| anyhow::anyhow!("{path}:{}: bad hash: {e}", n + 1))?;
        users.insert(name.to_string(), User { role, hash: hash.to_string() });
    }
    Ok(users)
}

struct UserFile {
    path: String,
    mtime: Option<std::time::SystemTime>,
    checked: Instant,
    users: HashMap<String, User>,
}

#[derive(Default)]
struct Throttle {
    failures: u32,
    locked_until: Option<Instant>,
    /// The latest attempt.
    last: Option<Instant>,
}

/// Failed attempts from an address are forgotten after this long without one (and no lockout
/// running), so the table does not grow with every address that ever failed once.
const THROTTLE_MEMORY: Duration = Duration::from_secs(15 * 60);
/// Above this many addresses, forgotten ones are swept on the next attempt.
const THROTTLE_SWEEP_AT: usize = 1024;

impl Throttle {
    fn stale(&self, now: Instant) -> bool {
        self.last.is_none_or(|l| now.duration_since(l) >= THROTTLE_MEMORY) && self.locked_until.is_none_or(|u| u <= now)
    }
}

/// The accounts file: XRAY_USERS_FILE, else users.txt in the data folder.
pub fn users_file() -> std::path::PathBuf {
    match std::env::var("XRAY_USERS_FILE").ok().filter(|s| !s.is_empty()) {
        Some(p) => p.into(),
        None => crate::server_settings::data_dir().join("users.txt"),
    }
}

pub const MIN_PASSWORD: usize = 10;

pub struct Auth {
    /// None: login disabled.
    file: Option<Mutex<UserFile>>,
    /// While there is no account: the code that lets the first admin be created.
    setup_code: Mutex<Option<String>>,
    sessions: Mutex<HashMap<String, Session>>,
    throttle: Mutex<HashMap<IpAddr, Throttle>>,
    /// Failed logins per account name.
    accounts: Mutex<HashMap<String, Throttle>>,
    /// TLS in this process.
    tls: bool,
}

pub type AuthRef = Arc<Auth>;

impl Auth {
    pub fn load(path: Option<&str>, tls: bool) -> anyhow::Result<Self> {
        let file = match path {
            Some(path) => {
                let text = match std::fs::read_to_string(path) {
                    Ok(t) => t,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(e) => anyhow::bail!("accounts file {path}: {e}"),
                };
                let users = parse_users(&text, path)?;
                let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                Some(Mutex::new(UserFile { path: path.to_string(), mtime, checked: Instant::now(), users }))
            }
            None => None,
        };
        let a = Self {
            file,
            setup_code: Mutex::new(None),
            sessions: Mutex::new(HashMap::new()),
            throttle: Mutex::new(HashMap::new()),
            accounts: Mutex::new(HashMap::new()),
            tls,
        };
        if a.needs_setup() {
            let mut raw = [0u8; 6];
            rand::thread_rng().fill_bytes(&mut raw);
            let code: String = raw.iter().map(|b| format!("{b:02X}")).collect();
            let code = format!("{}-{}-{}", &code[0..4], &code[4..8], &code[8..12]);
            let file = crate::server_settings::data_dir().join("setup-code.txt");
            crate::server_settings::write_private(&file, &format!("{code}\n")).ok();
            tracing::warn!(
                "no account yet: open the web UI and create the first admin with setup code {code} (also in {})",
                file.display()
            );
            *a.setup_code.lock().unwrap() = Some(code);
        } else {
            a.restore_sessions();
        }
        Ok(a)
    }

    /// No account yet: the login page offers to create the first admin.
    pub fn needs_setup(&self) -> bool {
        self.file.as_ref().is_some_and(|f| f.lock().unwrap().users.is_empty())
    }

    pub fn users(&self) -> Vec<(String, Role)> {
        self.refresh();
        let mut v: Vec<_> =
            self.file.as_ref().map(|f| f.lock().unwrap().users.iter().map(|(n, u)| (n.clone(), u.role)).collect()).unwrap_or_default();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// Changes the accounts file through `change` (old text -> new text), checks the result,
    /// writes it and applies it now (sessions of changed accounts end).
    pub fn change_users(&self, change: impl FnOnce(&str, &HashMap<String, User>) -> anyhow::Result<String>) -> anyhow::Result<()> {
        let Some(f) = &self.file else { anyhow::bail!("login is off") };
        let mut f = f.lock().unwrap();
        let old = std::fs::read_to_string(&f.path).unwrap_or_else(|_| "# PG X-Ray accounts: name:role:argon2-hash\n".into());
        let users_now = parse_users(&old, &f.path)?;
        let new = change(&old, &users_now)?;
        let users = parse_users(&new, &f.path)?;
        anyhow::ensure!(users.values().any(|u| u.role == Role::Admin), t("auth.change_users"));
        crate::server_settings::write_private(std::path::Path::new(&f.path), &new)?;
        f.mtime = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok();
        let old_users = std::mem::replace(&mut f.users, users);
        self.sessions.lock().unwrap().retain(|_, s| old_users.get(&s.user) == f.users.get(&s.user));
        Ok(())
    }

    /// Creates the first admin with the setup code. Returns false for a wrong code.
    fn setup(&self, code: &str, user: &str, password: &str) -> anyhow::Result<bool> {
        let want = self.setup_code.lock().unwrap().clone();
        let Some(want) = want.filter(|_| self.needs_setup()) else { anyhow::bail!("{}", t("auth.setup")) };
        let norm = |c: &str| c.trim().to_ascii_uppercase().replace(['-', ' '], "");
        if !constant_eq(norm(code).as_bytes(), norm(&want).as_bytes()) {
            return Ok(false);
        }
        anyhow::ensure!(crate::cli::valid_name(user), t("auth.put_user"));
        anyhow::ensure!(password.chars().count() >= MIN_PASSWORD, t("auth.change_password_2"));
        let hash = hash_password(password)?;
        self.change_users(|old, _| Ok(crate::cli::set_account(old, user, Some((Role::Admin, &hash)))))?;
        *self.setup_code.lock().unwrap() = None;
        std::fs::remove_file(crate::server_settings::data_dir().join("setup-code.txt")).ok();
        Ok(true)
    }

    fn new_session(&self, user: &str, role: Role, ip: &str) -> String {
        let mut raw = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut raw);
        let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        self.sessions
            .lock()
            .unwrap()
            .insert(token.clone(), Session::new(user, role, ip, SESSION_TTL));
        token
    }

    fn sessions_file() -> std::path::PathBuf {
        crate::server_settings::data_dir().join(".sessions")
    }

    /// Keeps open sessions across a restart made from the UI (read back once, then deleted).
    pub fn save_sessions(&self) {
        let now = Instant::now();
        let list: Vec<_> = self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, s)| s.expires > now)
            .map(|(t, s)| serde_json::json!({"t": t, "u": s.user, "r": s.role, "ip": s.ip, "left": (s.expires - now).as_secs()}))
            .collect();
        crate::server_settings::write_private(&Self::sessions_file(), &serde_json::Value::Array(list).to_string()).ok();
    }

    fn restore_sessions(&self) {
        let f = Self::sessions_file();
        let age = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        let Ok(text) = std::fs::read_to_string(&f) else { return };
        std::fs::remove_file(&f).ok();
        // Only a fresh file: a restart takes seconds.
        if age.is_none_or(|a| a > Duration::from_secs(120)) {
            return;
        }
        let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(&text) else { return };
        let users = self.file.as_ref().map(|f| f.lock().unwrap().users.clone()).unwrap_or_default();
        let mut sessions = self.sessions.lock().unwrap();
        for v in list {
            let (Some(t), Some(u), Some(left)) = (v["t"].as_str(), v["u"].as_str(), v["left"].as_u64()) else { continue };
            let Ok(role) = serde_json::from_value::<Role>(v["r"].clone()) else { continue };
            if users.get(u).map(|x| x.role) != Some(role) {
                continue;
            }
            let ip = v["ip"].as_str().unwrap_or("").to_string();
            sessions.insert(
                t.to_string(),
                Session::new(u, role, &ip, Duration::from_secs(left.min(SESSION_TTL.as_secs()))),
            );
        }
    }

    /// Re-reads the users file when it changed (looked at most every 2 s). A file that does not
    /// parse, or has no accounts, keeps the accounts loaded before.
    fn refresh(&self) {
        let Some(f) = &self.file else { return };
        let mut f = f.lock().unwrap();
        if f.checked.elapsed() < Duration::from_secs(2) {
            return;
        }
        f.checked = Instant::now();
        let mtime = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok();
        if mtime == f.mtime {
            return;
        }
        f.mtime = mtime;
        let parsed = std::fs::read_to_string(&f.path).map_err(anyhow::Error::from).and_then(|t| parse_users(&t, &f.path));
        match parsed {
            Ok(users) if !users.is_empty() => {
                let old = std::mem::replace(&mut f.users, users);
                let mut sessions = self.sessions.lock().unwrap();
                let before = sessions.len();
                sessions.retain(|_, s| old.get(&s.user) == f.users.get(&s.user));
                tracing::info!("accounts re-read: {} account(s); {} session(s) ended", f.users.len(), before - sessions.len());
            }
            Ok(_) => tracing::warn!("{}: no accounts; keeping the accounts loaded before", f.path),
            Err(e) => tracing::warn!("{e:#}; keeping the accounts loaded before"),
        }
    }

    pub fn enabled(&self) -> bool {
        self.file.is_some()
    }

    pub fn user_count(&self) -> usize {
        self.file.as_ref().map(|f| f.lock().unwrap().users.len()).unwrap_or(0)
    }

    /// The session of a request, or an implicit admin when login is disabled.
    pub fn session(&self, headers: &HeaderMap) -> Option<Session> {
        self.session_for_token(token(headers).as_deref())
    }

    /// The session a token still belongs to, as it stands now: None once it logged out or
    /// expired, or its account was removed or changed. An implicit admin when login is disabled.
    /// Long-lived connections (WebSocket) call it again so they lose rights the account lost.
    pub fn session_for_token(&self, token: Option<&str>) -> Option<Session> {
        if !self.enabled() {
            return Some(Session::new("local", Role::Admin, "local", SESSION_TTL));
        }
        self.refresh();
        let token = token?;
        let mut sessions = self.sessions.lock().unwrap();
        let now = Instant::now();
        let idle = crate::security::idle_minutes();
        let fresh = |s: &Session| s.expires > now && (idle == 0 || now.duration_since(s.last) < Duration::from_secs(u64::from(idle) * 60));
        let mut ended = Vec::new();
        sessions.retain(|_, s| {
            let keep = fresh(s);
            if !keep && s.expires > now {
                ended.push(s.clone());
            }
            keep
        });
        drop(sessions);
        for s in ended {
            s.audit("logout_idle", true, "");
        }
        let mut sessions = self.sessions.lock().unwrap();
        let s = sessions.get_mut(token)?;
        s.last = now;
        Some(s.clone())
    }

    fn check_password(&self, user: &str, password: &str) -> Option<Role> {
        // Verify against a dummy hash for unknown users so timing does not reveal names.
        static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let dummy = DUMMY.get_or_init(|| hash_password("dummy-password").unwrap());
        self.refresh();
        let found = self.file.as_ref().and_then(|f| f.lock().unwrap().users.get(user).cloned());
        let (hash, role) = match &found {
            Some(u) => (u.hash.as_str(), Some(u.role)),
            None => (dummy.as_str(), None),
        };
        let parsed = PasswordHash::new(hash).ok()?;
        let ok = Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok();
        if ok {
            role
        } else {
            None
        }
    }

    /// Starts a password (or setup code) attempt from an address: Err(seconds to wait) while it
    /// is locked out. The attempt counts as a failure from here on, in the same lock as the
    /// check, so attempts sent in parallel cannot all pass before any failure is recorded;
    /// `succeeded` clears the count.
    fn begin_attempt(&self, ip: IpAddr) -> Result<(), u64> {
        attempt(&mut self.throttle.lock().unwrap(), ip, FREE_FAILURES)
    }

    /// The same for an account name, whatever address the attempt comes from (guessing spread
    /// over many addresses). Checked before the password, so a lockout holds for the right one too.
    fn begin_account(&self, user: &str) -> Result<(), u64> {
        attempt(&mut self.accounts.lock().unwrap(), user.to_string(), ACCOUNT_FAILURES)
    }

    fn succeeded(&self, ip: IpAddr) {
        self.throttle.lock().unwrap().remove(&ip);
    }

    fn account_succeeded(&self, user: &str) {
        self.accounts.lock().unwrap().remove(user);
    }

    /// The session cookie: no Max-Age, so it ends with the browser (the server still ends the
    /// session after 12 hours or the idle time). `max_age` 0 deletes it.
    fn cookie_header(&self, token: &str, delete: bool, secure: bool) -> String {
        format!(
            "{}={token}; Path=/; HttpOnly; SameSite=Strict{}{}",
            cookie_name(),
            if delete { "; Max-Age=0" } else { "" },
            if secure { "; Secure" } else { "" }
        )
    }

    /// Whether a request came over HTTPS (here, or through a trusted proxy).
    fn https(&self, addr: SocketAddr, headers: &HeaderMap) -> bool {
        crate::security::https(self.tls, Some(addr), headers)
    }
}

/// Counts an attempt for `key` in `t`: Err(seconds to wait) while it is locked out.
fn attempt<K: std::hash::Hash + Eq>(t: &mut HashMap<K, Throttle>, key: K, free: u32) -> Result<(), u64> {
    let now = Instant::now();
    if t.len() >= THROTTLE_SWEEP_AT {
        t.retain(|_, e| !e.stale(now));
    }
    let e = t.entry(key).or_default();
    if e.stale(now) {
        *e = Throttle::default();
    }
    if let Some(until) = e.locked_until.filter(|u| *u > now) {
        return Err((until - now).as_secs() + 1);
    }
    e.last = Some(now);
    e.failures += 1;
    if e.failures >= free {
        let n = (e.failures - free).min(4);
        e.locked_until = Some(now + Duration::from_secs((60u64 << n).min(900)));
    }
    Ok(())
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let salt = SaltString::encode_b64(&salt).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(Argon2::default().hash_password(password.as_bytes(), &salt).map_err(|e| anyhow::anyhow!("{e}"))?.to_string())
}

/// The session token a request carries.
pub fn token(headers: &HeaderMap) -> Option<String> {
    cookie(headers, cookie_name())
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

#[derive(Deserialize)]
pub struct LoginReq {
    user: String,
    password: String,
}

pub async fn login(
    State(auth): State<AuthRef>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<LoginReq>,
) -> Response {
    if !auth.enabled() {
        return (StatusCode::OK, Json(serde_json::json!({"user": "local", "role": "admin"}))).into_response();
    }
    let ip = crate::security::client_ip(addr, &headers);
    if let Err(wait) = auth.begin_attempt(ip) {
        crate::audit::record(&req.user, "", &ip.to_string(), "login_locked", false, tf!("auth.login", wait = wait));
        return (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"error": tf!("auth.login_2", wait = wait)}))).into_response();
    }
    if let Err(wait) = auth.begin_account(&req.user) {
        crate::audit::record(&req.user, "", &ip.to_string(), "login_locked_account", false, tf!("auth.login", wait = wait));
        return (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"error": tf!("auth.login_2", wait = wait)}))).into_response();
    }
    let auth2 = auth.clone();
    let (user, password) = (req.user, req.password);
    let user2 = user.clone();
    // Argon2 takes tens of milliseconds: keep it off the async workers.
    let role = tokio::task::spawn_blocking(move || auth2.check_password(&user2, &password)).await.ok().flatten();
    let Some(role) = role else {
        tracing::warn!("failed login for '{user}' from {ip}");
        crate::audit::record(&user, "", &ip.to_string(), "login_failed", false, "");
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error": t("auth.login_3")}))).into_response();
    };
    auth.succeeded(ip);
    auth.account_succeeded(&user);
    let token = auth.new_session(&user, role, &ip.to_string());
    tracing::info!("login '{user}' ({role:?}) from {ip}");
    crate::audit::record(&user, if role == Role::Admin { "admin" } else { "viewer" }, &ip.to_string(), "login", true, "");
    let cookie = auth.cookie_header(&token, false, auth.https(addr, &headers));
    ([(header::SET_COOKIE, cookie)], Json(serde_json::json!({"user": user, "role": role}))).into_response()
}

pub async fn logout(State(auth): State<AuthRef>, ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    if let Some(token) = cookie(&headers, cookie_name()) {
        if let Some(s) = auth.sessions.lock().unwrap().remove(&token) {
            s.audit("logout", true, "");
        }
    }
    ([(header::SET_COOKIE, auth.cookie_header("", true, auth.https(addr, &headers)))], StatusCode::NO_CONTENT).into_response()
}

pub async fn me(State(auth): State<AuthRef>, headers: HeaderMap) -> Response {
    match auth.session(&headers) {
        Some(s) => Json(serde_json::json!({"user": s.user, "role": s.role, "login": auth.enabled()})).into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

#[derive(Deserialize)]
pub struct SetupReq {
    code: String,
    user: String,
    password: String,
}

/// Public: whether the first admin still has to be created.
pub async fn setup_status(State(auth): State<AuthRef>) -> Response {
    Json(serde_json::json!({"needed": auth.needs_setup()})).into_response()
}

/// Public: creates the first admin with the setup code and logs it in.
pub async fn setup(
    State(auth): State<AuthRef>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<SetupReq>,
) -> Response {
    let ip = crate::security::client_ip(addr, &headers);
    if let Err(wait) = auth.begin_attempt(ip) {
        return (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"error": tf!("auth.setup_2", wait = wait)}))).into_response();
    }
    let auth2 = auth.clone();
    let (code, user, password) = (req.code, req.user.trim().to_string(), req.password);
    let user2 = user.clone();
    let r = tokio::task::spawn_blocking(move || auth2.setup(&code, &user2, &password)).await;
    match r {
        Ok(Ok(true)) => {
            auth.succeeded(ip);
            crate::audit::record(&user, "admin", &ip.to_string(), "setup_first_admin", true, "");
            tracing::info!("first admin '{user}' created from {ip}");
            let token = auth.new_session(&user, Role::Admin, &ip.to_string());
            let cookie = auth.cookie_header(&token, false, auth.https(addr, &headers));
            ([(header::SET_COOKIE, cookie)], Json(serde_json::json!({"user": user}))).into_response()
        }
        Ok(Ok(false)) => {
            crate::audit::record(&user, "", &ip.to_string(), "setup_first_admin", false, "wrong code");
            (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error": t("auth.setup_3")}))).into_response()
        }
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": format!("{e:#}")}))).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn forbid(s: &Session, what: &str) -> Option<Response> {
    (s.role != Role::Admin).then(|| {
        s.audit("denied", false, what);
        StatusCode::FORBIDDEN.into_response()
    })
}

fn bad(e: anyhow::Error) -> Response {
    (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": format!("{e:#}")}))).into_response()
}

/// Admin: the accounts.
pub async fn list_users(State(auth): State<AuthRef>, axum::Extension(s): axum::Extension<Session>) -> Response {
    if let Some(r) = forbid(&s, "GET /api/users") {
        return r;
    }
    let list: Vec<_> = auth.users().into_iter().map(|(n, r)| serde_json::json!({"name": n, "role": r})).collect();
    Json(serde_json::json!({"users": list, "me": s.user, "login": auth.enabled()})).into_response()
}

#[derive(Deserialize)]
pub struct UserReq {
    name: String,
    role: Role,
    /// New account: required. Existing: empty keeps the password.
    #[serde(default)]
    password: String,
}

/// Admin: adds an account, or changes one's role and/or password.
pub async fn put_user(State(auth): State<AuthRef>, axum::Extension(s): axum::Extension<Session>, Json(req): Json<UserReq>) -> Response {
    if let Some(r) = forbid(&s, "POST /api/users") {
        return r;
    }
    let name = req.name.trim().to_string();
    let pw = req.password;
    let role = req.role;
    let name2 = name.clone();
    let auth2 = auth.clone();
    let r = tokio::task::spawn_blocking(move || -> anyhow::Result<bool> {
        anyhow::ensure!(crate::cli::valid_name(&name2), t("auth.put_user"));
        anyhow::ensure!(pw.is_empty() || pw.chars().count() >= MIN_PASSWORD, t("auth.change_password_2"));
        let hash = if pw.is_empty() { None } else { Some(hash_password(&pw)?) };
        let mut created = false;
        auth2.change_users(|old, users| {
            let hash = match (users.get(&name2), &hash) {
                (_, Some(h)) => h.clone(),
                (Some(u), None) => u.hash.clone(),
                (None, None) => anyhow::bail!("{}", t("auth.put_user_2")),
            };
            created = !users.contains_key(&name2);
            Ok(crate::cli::set_account(old, &name2, Some((role, &hash))))
        })?;
        Ok(created)
    })
    .await;
    match r {
        Ok(Ok(created)) => {
            s.audit(if created { "user_add" } else { "user_change" }, true, format!("{name} ({})", crate::cli::role_name(role)));
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(Err(e)) => bad(e),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Admin: removes an account (not one's own).
pub async fn delete_user(
    State(auth): State<AuthRef>,
    axum::Extension(s): axum::Extension<Session>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Response {
    if let Some(r) = forbid(&s, "DELETE /api/users") {
        return r;
    }
    if name == s.user {
        return bad(anyhow::anyhow!("{}", t("auth.delete_user")));
    }
    match auth.change_users(|old, users| {
        anyhow::ensure!(users.contains_key(&name), t("auth.delete_user_2"));
        Ok(crate::cli::set_account(old, &name, None))
    }) {
        Ok(()) => {
            s.audit("user_del", true, &name);
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Err(e) => bad(e),
    }
}

#[derive(Deserialize)]
pub struct PasswordReq {
    current: String,
    new: String,
}

/// Any user: changes their own password (their sessions end; they log in again).
/// Checking the current password counts against the address like a login, so a stolen session
/// cannot be used to guess it.
pub async fn change_password(
    State(auth): State<AuthRef>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::Extension(s): axum::Extension<Session>,
    Json(req): Json<PasswordReq>,
) -> Response {
    let ip = crate::security::client_ip(addr, &headers);
    if let Err(wait) = auth.begin_attempt(ip).and_then(|_| auth.begin_account(&s.user)) {
        s.audit("user_passwd_locked", false, tf!("auth.login", wait = wait));
        return (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"error": tf!("auth.login_2", wait = wait)}))).into_response();
    }
    let auth2 = auth.clone();
    let user = s.user.clone();
    // Ok(false): the current password is wrong.
    let r = tokio::task::spawn_blocking(move || -> anyhow::Result<bool> {
        if auth2.check_password(&user, &req.current).is_none() {
            return Ok(false);
        }
        auth2.succeeded(ip);
        auth2.account_succeeded(&user);
        anyhow::ensure!(req.new.chars().count() >= MIN_PASSWORD, t("auth.change_password_2"));
        let hash = hash_password(&req.new)?;
        auth2.change_users(|old, users| {
            let role = users.get(&user).map(|u| u.role).ok_or_else(|| anyhow::anyhow!("{}", t("auth.change_password_3")))?;
            Ok(crate::cli::set_account(old, &user, Some((role, &hash))))
        })?;
        Ok(true)
    })
    .await;
    match r {
        Ok(Ok(true)) => {
            s.audit("user_passwd", true, &s.user);
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(Ok(false)) => {
            s.audit("user_passwd", false, "wrong current password");
            bad(anyhow::anyhow!("{}", t("auth.change_password")))
        }
        Ok(Err(e)) => bad(e),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Paths reachable without a session: the login page and what it needs, and the health check.
fn public(path: &str) -> bool {
    matches!(
        path,
        "/login.html" | "/login.js" | "/lang.js" | "/i18n.js" | "/styles.css" | "/api/login" | "/api/setup" | "/healthz" | "/favicon.ico"
    )
}

pub async fn require_login(State(auth): State<AuthRef>, mut req: Request<Body>, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if public(&path) {
        return next.run(req).await;
    }
    // Without login nothing else protects the API: refuse other sites and DNS rebinding as the
    // WebSocket does (loopback Host only, Origin, when sent, the same as Host).
    if !auth.enabled() && !origin_ok(req.headers(), false) {
        tracing::warn!("refused {} {path} from origin {:?} (login is off)", req.method(), req.headers().get(header::ORIGIN));
        return StatusCode::FORBIDDEN.into_response();
    }
    match auth.session(req.headers()) {
        Some(s) => {
            req.extensions_mut().insert(s);
            next.run(req).await
        }
        None if path == "/" || path.ends_with(".html") => Redirect::to("/login.html").into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

/// Blocks cross-site use: a page on another site must not drive this UI with the viewer's
/// cookie (WebSocket), or at all when login is off (every request). When login is off, also
/// refuses Host names other than loopback, so a DNS-rebinding page cannot reach a local server.
pub fn origin_ok(headers: &HeaderMap, login_enabled: bool) -> bool {
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !login_enabled {
        let name = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
        if !matches!(name, "localhost" | "127.0.0.1" | "[::1]") {
            return false;
        }
    }
    match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        None => true, // not a browser
        Some(origin) => origin.split_once("://").map(|(_, rest)| rest) == Some(host),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_round_trip_and_lockout() {
        let dir = std::env::temp_dir().join(format!("xray-users-{}", std::process::id()));
        let h = hash_password("s3cret").unwrap();
        std::fs::write(&dir, format!("# test\nkim:admin:{h}\n")).unwrap();
        let a = Auth::load(Some(dir.to_str().unwrap()), false).unwrap();
        assert_eq!(a.check_password("kim", "s3cret"), Some(Role::Admin));
        assert_eq!(a.check_password("kim", "wrong"), None);
        assert_eq!(a.check_password("nobody", "s3cret"), None);
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        for _ in 0..5 {
            assert!(a.begin_attempt(ip).is_ok());
        }
        assert!(a.begin_attempt(ip).is_err(), "five attempts lock the address, even before they fail");
        a.succeeded(ip);
        assert!(a.begin_attempt(ip).is_ok());
        // An address quiet for long enough is forgotten.
        a.throttle.lock().unwrap().get_mut(&ip).unwrap().last = Some(Instant::now() - THROTTLE_MEMORY);
        for i in 0..THROTTLE_SWEEP_AT as u32 {
            a.throttle.lock().unwrap().insert(IpAddr::from((0x0a01_0000u32 + i).to_be_bytes()), Throttle::default());
        }
        let other: IpAddr = "10.0.0.2".parse().unwrap();
        assert!(a.begin_attempt(other).is_ok());
        assert_eq!(a.throttle.lock().unwrap().len(), 1, "only the address just seen is left");
        assert!(!a.throttle.lock().unwrap().contains_key(&ip), "stale address swept");
        // Guessing one account from many addresses locks the account.
        for _ in 0..ACCOUNT_FAILURES {
            assert!(a.begin_account("kim").is_ok());
        }
        assert!(a.begin_account("kim").is_err(), "ten attempts lock the account");
        assert!(a.begin_account("lee").is_ok(), "other accounts are not affected");
        a.account_succeeded("kim");
        assert!(a.begin_account("kim").is_ok());
        // Idle sessions end; used ones stay.
        let t = a.new_session("kim", Role::Admin, "10.0.0.1");
        assert!(a.session_for_token(Some(&t)).is_some());
        let idle = Duration::from_secs(u64::from(crate::security::idle_minutes()) * 60 + 1);
        a.sessions.lock().unwrap().get_mut(&t).unwrap().last = Instant::now() - idle;
        assert!(a.session_for_token(Some(&t)).is_none(), "idle past the limit");
        assert!(!a.cookie_header("x", false, false).contains("Max-Age"), "ends with the browser");
        assert!(a.cookie_header("", true, true).contains("Max-Age=0; Secure"));
        std::fs::remove_file(dir).ok();
    }

    #[test]
    fn origin_checks() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "127.0.0.1:8080".parse().unwrap());
        assert!(origin_ok(&h, false));
        h.insert(header::ORIGIN, "http://127.0.0.1:8080".parse().unwrap());
        assert!(origin_ok(&h, false));
        h.insert(header::ORIGIN, "http://evil.example".parse().unwrap());
        assert!(!origin_ok(&h, false));
        let mut r = HeaderMap::new();
        r.insert(header::HOST, "evil.example:8080".parse().unwrap());
        r.insert(header::ORIGIN, "http://evil.example:8080".parse().unwrap());
        assert!(!origin_ok(&r, false), "DNS rebinding to a local server");
        assert!(origin_ok(&r, true), "with login the cookie protects it");
    }
}
