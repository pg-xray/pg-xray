//! What the server lets out about people and machines, and how it answers browsers.
//!
//! - SQL text read from pg_stat_activity has its literal values (strings, numbers) replaced by
//!   `?` as it is collected, unless an admin chose to see statements as they are. Masked text is
//!   what is sent, kept in storage and exported.
//! - Addresses (IP, port) are not shown unless an admin chose to. While hidden, session client
//!   addresses are not collected at all, and replication peers are sent as stable pseudonyms
//!   (`host-xxxxxxxx`, keyed per process) so the overview can still join servers into a tree.
//! - Behind a reverse proxy listed in the trusted proxies, the client address and HTTPS come
//!   from X-Forwarded-For / X-Forwarded-Proto; from anyone else those headers are ignored.
//! - Every response carries headers against framing, MIME sniffing, referrer leaks and caching
//!   of API data.
//!
//! The switches live in the server settings and apply at once.

use crate::server_settings::Stored;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, HeaderValue, Request};
use axum::middleware::Next;
use axum::response::Response;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::RwLock;

/// Minutes without use after which a login ends, unless the settings say otherwise.
pub const DEFAULT_IDLE_MIN: u32 = 30;
/// Allowed idle settings: 0 (never) or 5 minutes to 12 hours.
pub const IDLE_MIN_RANGE: (u32, u32) = (5, 720);

static SHOW_ADDR: AtomicBool = AtomicBool::new(false);
static SHOW_SQL: AtomicBool = AtomicBool::new(false);
static IDLE_MIN: AtomicU32 = AtomicU32::new(DEFAULT_IDLE_MIN);
static PROXIES: RwLock<Vec<Net>> = RwLock::new(Vec::new());

/// Takes the switches from the saved settings (at start and after a change). Trusted proxies
/// come from XRAY_TRUSTED_PROXIES while none are saved.
pub fn apply(st: &Stored) {
    SHOW_ADDR.store(st.show_addr, Ordering::Relaxed);
    SHOW_SQL.store(st.show_sql, Ordering::Relaxed);
    IDLE_MIN.store(st.idle_minutes.unwrap_or(DEFAULT_IDLE_MIN), Ordering::Relaxed);
    let list = if st.trusted_proxies.is_empty() {
        std::env::var("XRAY_TRUSTED_PROXIES").ok().map(|v| split_list(&v)).unwrap_or_default()
    } else {
        st.trusted_proxies.clone()
    };
    let nets: Vec<Net> = list
        .iter()
        .filter_map(|s| match Net::parse(s) {
            Ok(n) => Some(n),
            Err(e) => {
                tracing::warn!("trusted proxy '{s}' ignored: {e}");
                None
            }
        })
        .collect();
    *PROXIES.write().unwrap() = nets;
}

pub fn show_addr() -> bool {
    SHOW_ADDR.load(Ordering::Relaxed)
}

pub fn show_sql() -> bool {
    SHOW_SQL.load(Ordering::Relaxed)
}

/// Minutes without use that end a login; 0: never.
pub fn idle_minutes() -> u32 {
    IDLE_MIN.load(Ordering::Relaxed)
}

/// A list typed in the UI or the environment: commas, spaces or new lines between entries.
pub fn split_list(v: &str) -> Vec<String> {
    v.split(|c: char| c == ',' || c.is_whitespace()).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

// ---- SQL ------------------------------------------------------------------------------------

/// Statement text as it may leave the collector: literals masked unless shown.
pub fn sql(q: Option<String>) -> Option<String> {
    if show_sql() {
        q
    } else {
        q.map(|q| mask_sql(&q))
    }
}

/// Replaces the literal values in SQL text with `?`: quoted strings (also E'', B'', X'', U&''
/// and dollar-quoted bodies) and numbers. Identifiers, quoted identifiers, comments and
/// parameters ($1) stay. Text cut off inside a literal is masked to the end.
pub fn mask_sql(q: &str) -> String {
    let c: Vec<char> = q.chars().collect();
    let n = c.len();
    let ident = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '$';
    let mut out = String::with_capacity(q.len());
    let mut i = 0;
    while i < n {
        let ch = c[i];
        let prev = if i > 0 { Some(c[i - 1]) } else { None };
        match ch {
            '\'' => {
                // E'..' takes backslash escapes; the prefix letter was already copied.
                let esc = matches!(prev, Some('e' | 'E')) && (i < 2 || !ident(c[i - 2]));
                i += 1;
                while i < n {
                    if esc && c[i] == '\\' {
                        i += 2;
                        continue;
                    }
                    if c[i] == '\'' {
                        if i + 1 < n && c[i + 1] == '\'' {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
                out.push('?');
            }
            '"' => {
                let start = i;
                i += 1;
                while i < n && c[i] != '"' {
                    i += 1;
                }
                i = (i + 1).min(n);
                out.extend(&c[start..i]);
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                let start = i;
                while i < n && c[i] != '\n' {
                    i += 1;
                }
                out.extend(&c[start..i]);
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                let start = i;
                i += 2;
                while i < n && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i = (i + 2).min(n);
                out.extend(&c[start..i]);
            }
            '$' if !prev.is_some_and(ident) => {
                // $1 is a parameter; $tag$ / $$ opens a dollar-quoted body.
                let mut j = i + 1;
                while j < n && (c[j].is_alphanumeric() || c[j] == '_') {
                    j += 1;
                }
                let tag_ok = j < n && c[j] == '$' && !c.get(i + 1).is_some_and(|d| d.is_ascii_digit());
                if !tag_ok {
                    out.push('$');
                    i += 1;
                    continue;
                }
                let tag: Vec<char> = c[i..=j].to_vec();
                let mut k = j + 1;
                let mut end = n;
                while k + tag.len() <= n {
                    if c[k..k + tag.len()] == tag[..] {
                        end = k + tag.len();
                        break;
                    }
                    k += 1;
                }
                out.push('?');
                i = end;
            }
            d if (d.is_ascii_digit() || (d == '.' && c.get(i + 1).is_some_and(|x| x.is_ascii_digit())))
                && !prev.is_some_and(|p| ident(p) || (p == '.' && i >= 2 && ident(c[i - 2]))) =>
            {
                i += 1;
                while i < n {
                    let x = c[i];
                    if x.is_ascii_alphanumeric() || x == '.' || x == '_' {
                        i += 1;
                    } else if (x == '+' || x == '-') && matches!(c[i - 1], 'e' | 'E') {
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push('?');
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

// ---- addresses ------------------------------------------------------------------------------

fn local_name(h: &str) -> bool {
    let x = h.to_ascii_lowercase();
    matches!(x.as_str(), "" | "local" | "localhost" | "127.0.0.1" | "::1") || x.starts_with('/')
}

/// An address as it may leave the server: itself when shown, else a pseudonym that is the same
/// for the same address (within this process) but says nothing about it. Local names stay.
pub fn addr(h: &str) -> String {
    if show_addr() || local_name(h) {
        return h.to_string();
    }
    use std::hash::{BuildHasher, Hasher};
    static KEY: std::sync::OnceLock<std::collections::hash_map::RandomState> = std::sync::OnceLock::new();
    let mut s = KEY.get_or_init(Default::default).build_hasher();
    s.write(h.to_ascii_lowercase().as_bytes());
    format!("host-{:08x}", s.finish() as u32)
}

/// A session's client address as collected: dropped while addresses are hidden.
pub fn client_addr(a: String) -> String {
    if show_addr() || a == "local" {
        a
    } else {
        String::new()
    }
}

/// Health as it may leave the server: replication peers pseudonymised while hidden.
pub fn health(h: &xray_protocol::Health) -> std::borrow::Cow<'_, xray_protocol::Health> {
    if show_addr() {
        return std::borrow::Cow::Borrowed(h);
    }
    let mut h = h.clone();
    for r in &mut h.replicas {
        r.client_addr = addr(&r.client_addr);
    }
    if let Some(r) = h.recovery.as_mut() {
        r.sender_host = addr(&r.sender_host);
    }
    for s in &mut h.subscriptions {
        s.host = addr(&s.host);
    }
    std::borrow::Cow::Owned(h)
}

/// An address inside a message for people (health warnings, alerts).
pub fn addr_text(h: &str) -> String {
    if show_addr() || local_name(h) {
        h.to_string()
    } else {
        crate::lang::t("web.adr_hidden").to_string()
    }
}

// ---- reverse proxies ------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Net {
    ip: IpAddr,
    bits: u8,
}

impl Net {
    /// `10.0.0.1`, `10.0.0.0/8`, `::1`, `fd00::/8`.
    pub fn parse(s: &str) -> Result<Self, String> {
        let bad = || crate::tf!("security.bad_proxy", v = s);
        let (a, b) = match s.split_once('/') {
            Some((a, b)) => (a, Some(b)),
            None => (s, None),
        };
        let ip: IpAddr = a.trim().parse().map_err(|_| bad())?;
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let bits = match b {
            Some(b) => b.trim().parse::<u8>().ok().filter(|b| *b <= max).ok_or_else(bad)?,
            None => max,
        };
        Ok(Self { ip, bits })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        };
        match (self.ip, ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let m = if self.bits == 0 { 0 } else { u32::MAX << (32 - self.bits) };
                u32::from(n) & m == u32::from(a) & m
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let m = if self.bits == 0 { 0 } else { u128::MAX << (128 - self.bits) };
                u128::from(n) & m == u128::from(a) & m
            }
            _ => false,
        }
    }
}

fn trusted(ip: IpAddr) -> bool {
    PROXIES.read().unwrap().iter().any(|n| n.contains(ip))
}

/// The address a request came from: the peer, or behind trusted proxies the nearest address in
/// X-Forwarded-For that is not one of them.
pub fn client_ip(peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    client_ip_with(peer.ip(), headers, trusted)
}

fn client_ip_with(peer: IpAddr, headers: &HeaderMap, trusted: impl Fn(IpAddr) -> bool) -> IpAddr {
    if !trusted(peer) {
        return peer;
    }
    let hops: Vec<IpAddr> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|s| parse_hop(s.trim()))
        .collect();
    for ip in hops.iter().rev() {
        if !trusted(*ip) {
            return *ip;
        }
    }
    hops.first()
        .copied()
        .or_else(|| headers.get("x-real-ip").and_then(|v| v.to_str().ok()).and_then(|s| parse_hop(s.trim())))
        .unwrap_or(peer)
}

/// `1.2.3.4`, `1.2.3.4:5678`, `::1`, `[::1]:5678`.
fn parse_hop(s: &str) -> Option<IpAddr> {
    s.parse().ok().or_else(|| s.parse::<SocketAddr>().ok().map(|a| a.ip()))
}

/// The browser reached us over HTTPS: TLS here, or a trusted proxy that says so.
pub fn https(tls: bool, peer: Option<SocketAddr>, headers: &HeaderMap) -> bool {
    tls || (peer.is_some_and(|p| trusted(p.ip()))
        && headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("https")))
}

// ---- response headers -----------------------------------------------------------------------

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
connect-src 'self'; font-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// Adds the security headers to every response (state: TLS in this process).
pub async fn headers(State(tls): State<bool>, req: Request<Body>, next: Next) -> Response {
    let path = req.uri().path();
    let api = path.starts_with("/api/") || path == "/ws";
    let secure = https(tls, req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0), req.headers());
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    let set = |h: &mut HeaderMap, k: &'static str, v: &'static str| {
        h.entry(k).or_insert(HeaderValue::from_static(v));
    };
    set(h, "x-content-type-options", "nosniff");
    set(h, "x-frame-options", "DENY");
    set(h, "referrer-policy", "no-referrer");
    set(h, "cross-origin-opener-policy", "same-origin");
    set(h, "cross-origin-resource-policy", "same-origin");
    set(h, "permissions-policy", "camera=(), microphone=(), geolocation=(), payment=()");
    set(h, "content-security-policy", CSP);
    if api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    } else if h.get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"text/html")) {
        set(h, "cache-control", "no-cache");
    }
    if secure {
        set(h, "strict-transport-security", "max-age=31536000");
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_are_masked() {
        let m = mask_sql;
        assert_eq!(m("SELECT * FROM t WHERE ssn = '900101-1234567' AND id = 42"), "SELECT * FROM t WHERE ssn = ? AND id = ?");
        assert_eq!(m("select 'it''s', E'a\\'b', 1.5e-3, .5, -7 from t1"), "select ?, E?, ?, ?, -? from t1");
        assert_eq!(m("SELECT $1, $$secret$$, $q$x 'y'$q$ FROM \"T 1\" -- note 'z'\n"), "SELECT $1, ?, ? FROM \"T 1\" -- note 'z'\n");
        assert_eq!(m("SELECT a1, t.c2, x::int4 /* 'k' */ FROM s.t2 LIMIT 10"), "SELECT a1, t.c2, x::int4 /* 'k' */ FROM s.t2 LIMIT ?");
        assert_eq!(m("INSERT INTO t VALUES ('cut off at 40"), "INSERT INTO t VALUES (?");
        assert_eq!(m("SELECT 0x1F, 1_000, 3.14"), "SELECT ?, ?, ?");
        assert_eq!(m("SELECT '한글 이름', 이름2 FROM 사용자"), "SELECT ?, 이름2 FROM 사용자");
    }

    #[test]
    fn proxies() {
        let n = Net::parse("10.0.0.0/8").unwrap();
        assert!(n.contains("10.1.2.3".parse().unwrap()));
        assert!(n.contains("::ffff:10.1.2.3".parse().unwrap()));
        assert!(!n.contains("11.0.0.1".parse().unwrap()));
        assert!(Net::parse("::1").unwrap().contains("::1".parse().unwrap()));
        assert!(Net::parse("10.0.0.0/33").is_err() && Net::parse("proxy").is_err());
        let list = [Net::parse("10.0.0.0/8").unwrap()];
        let tr = |ip: IpAddr| list.iter().any(|n| n.contains(ip));
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "6.6.6.6, 203.0.113.9, 10.0.0.7".parse().unwrap());
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(client_ip_with(ip("10.0.0.2"), &h, tr), ip("203.0.113.9"), "nearest untrusted hop, not the spoofable first");
        assert_eq!(client_ip_with(ip("198.51.100.1"), &h, tr), ip("198.51.100.1"), "headers from others are ignored");
        assert_eq!(client_ip_with(ip("10.0.0.2"), &HeaderMap::new(), tr), ip("10.0.0.2"));
    }

    #[test]
    fn pseudonyms_are_stable() {
        assert_eq!(addr("10.0.0.5"), addr("10.0.0.5"));
        assert_ne!(addr("10.0.0.5"), addr("10.0.0.6"));
        assert!(addr("10.0.0.5").starts_with("host-"));
        assert_eq!(addr("localhost"), "localhost");
        assert_eq!(client_addr("10.0.0.5".into()), "");
        assert_eq!(client_addr("local".into()), "local");
    }
}
