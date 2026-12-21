//! Alerts on incidents: webhook, Slack and email, with repeat suppression and silences.
//!
//! Configured in `alerts.json` in the data directory (or `XRAY_ALERTS_FILE`), re-read when it
//! changes. No file, no alerts. An incident alerts when it opens (or later, once its peak
//! reaches `min_peak_aas`), and again when it closes if `notify_close`. A class that alerted
//! within `repeat_after_min` does not alert again; silences hold every alert back.
//! Secrets stay out of the file where possible: the SMTP password is read from the
//! environment variable the file names.
//! The database itself going unreachable alerts too (`down`, after `down_after_s`), and its
//! return (`up`) when the down alert went out.

use crate::engine::incidents::Change;
use crate::lang::t;
use crate::tf;
use chrono::{DateTime, Datelike, FixedOffset, NaiveTime, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use tracing::{info, warn};
use xray_protocol::Incident;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChannelKind {
    /// POST of a JSON body: {event, instance, text, incident}.
    Webhook {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
    /// Slack incoming webhook: {text}.
    Slack { url: String },
    Email {
        smtp_host: String,
        #[serde(default = "default_smtp_port")]
        smtp_port: u16,
        /// STARTTLS on the port (587); false: TLS from the start (465).
        #[serde(default = "yes")]
        starttls: bool,
        #[serde(default)]
        username: String,
        /// Name of the environment variable holding the SMTP password.
        #[serde(default)]
        password_env: String,
        from: String,
        to: Vec<String>,
    },
}

fn default_smtp_port() -> u16 {
    587
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Channel {
    pub name: String,
    #[serde(flatten)]
    pub kind: ChannelKind,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Rules {
    /// Wait classes that alert (cpu, io, wal, sync_rep, lock, lwlock, buffer_pin, temp, other); empty: all.
    #[serde(default)]
    pub classes: Vec<String>,
    /// Alert only once the class's average sessions reached this (0: on opening).
    #[serde(default)]
    pub min_peak_aas: f32,
    #[serde(default = "yes")]
    pub notify_close: bool,
    /// The same class alerts at most once in this many minutes.
    #[serde(default = "default_repeat")]
    pub repeat_after_min: u32,
    /// Alert on health warnings (wraparound, slots, replication, SLRU).
    #[serde(default = "yes")]
    pub health: bool,
    /// A health warning still present alerts again after this many hours.
    #[serde(default = "default_health_repeat")]
    pub health_repeat_hours: u32,
    /// Alert when the database cannot be reached (and again when it is back, with `notify_close`).
    #[serde(default = "yes")]
    pub availability: bool,
    /// Seconds the database must stay unreachable before the alert: a restart takes a few.
    #[serde(default = "default_down_after")]
    pub down_after_s: u32,
}

fn default_down_after() -> u32 {
    15
}

fn default_health_repeat() -> u32 {
    6
}

fn default_repeat() -> u32 {
    30
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            classes: vec![],
            min_peak_aas: 0.0,
            notify_close: true,
            repeat_after_min: default_repeat(),
            health: true,
            health_repeat_hours: default_health_repeat(),
            availability: true,
            down_after_s: default_down_after(),
        }
    }
}

/// A period without alerts: once (`from`/`to` as RFC 3339) or weekly (`days`, `from`/`to` as HH:MM).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Silence {
    pub from: String,
    pub to: String,
    /// mon … sun; present: weekly, at `utc_offset`.
    #[serde(default)]
    pub days: Vec<String>,
    #[serde(default = "default_offset")]
    pub utc_offset: String,
    #[serde(default)]
    pub reason: String,
}

fn default_offset() -> String {
    "+00:00".into()
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct AlertConfig {
    #[serde(default)]
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub rules: Rules,
    #[serde(default)]
    pub silences: Vec<Silence>,
    /// Times in messages, e.g. "+09:00".
    #[serde(default = "default_offset")]
    pub utc_offset: String,
    /// Link to the screen in messages, e.g. "https://xray.example.com".
    #[serde(default)]
    pub public_url: String,
}

fn offset(s: &str) -> FixedOffset {
    DateTime::parse_from_rfc3339(&format!("2000-01-01T00:00:00{s}")).map(|d| *d.offset()).unwrap_or(FixedOffset::east_opt(0).unwrap())
}

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

impl Silence {
    /// Whether `ms` falls in this silence. A weekly window that ends before it starts runs past midnight.
    pub fn covers(&self, ms: i64) -> bool {
        if self.days.is_empty() {
            return match (DateTime::parse_from_rfc3339(&self.from), DateTime::parse_from_rfc3339(&self.to)) {
                (Ok(a), Ok(b)) => a.timestamp_millis() <= ms && ms < b.timestamp_millis(),
                _ => false,
            };
        }
        let (Ok(a), Ok(b)) = (NaiveTime::parse_from_str(&self.from, "%H:%M"), NaiveTime::parse_from_str(&self.to, "%H:%M")) else {
            return false;
        };
        let Some(t) = offset(&self.utc_offset).timestamp_millis_opt(ms).single() else { return false };
        let now = t.time().with_second(0).unwrap_or(t.time());
        let day = |d: chrono::Weekday| self.days.iter().any(|x| x.eq_ignore_ascii_case(DAYS[d.num_days_from_monday() as usize]));
        if a <= b {
            day(t.weekday()) && a <= now && now < b
        } else {
            // e.g. sat 23:00–02:00: Saturday from 23:00, and Sunday until 02:00
            (day(t.weekday()) && now >= a) || (day(t.weekday().pred()) && now < b)
        }
    }
}

impl AlertConfig {
    pub fn silenced(&self, ms: i64) -> Option<&Silence> {
        self.silences.iter().find(|s| s.covers(ms))
    }

    fn wants(&self, class: &str) -> bool {
        self.rules.classes.is_empty() || self.rules.classes.iter().any(|c| c == class)
    }

    /// Problems worth a warning when the file is read.
    pub fn check(&self) -> Vec<String> {
        let mut out = vec![];
        for c in &self.channels {
            match &c.kind {
                ChannelKind::Webhook { url, .. } | ChannelKind::Slack { url }
                    if !url.starts_with("https://") && !url.starts_with("http://") =>
                {
                    out.push(format!("channel {}: url must start with https://", c.name))
                }
                ChannelKind::Email { password_env, .. } if !password_env.is_empty() && std::env::var(password_env).is_err() => {
                    out.push(format!("channel {}: environment variable {password_env} is not set", c.name))
                }
                _ => {}
            }
        }
        for s in &self.silences {
            let ok = if s.days.is_empty() {
                DateTime::parse_from_rfc3339(&s.from).is_ok() && DateTime::parse_from_rfc3339(&s.to).is_ok()
            } else {
                NaiveTime::parse_from_str(&s.from, "%H:%M").is_ok()
                    && NaiveTime::parse_from_str(&s.to, "%H:%M").is_ok()
                    && s.days.iter().all(|d| DAYS.contains(&d.to_ascii_lowercase().as_str()))
            };
            if !ok {
                out.push(format!("silence {}–{}: cannot read it (RFC 3339 times, or days mon…sun with HH:MM)", s.from, s.to));
            }
        }
        out
    }
}

/// One alert to send.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alert {
    /// opened | closed | health | health_resolved | down | up | test
    pub event: String,
    pub instance: String,
    pub text: String,
    pub incident: Option<Incident>,
    /// health and health_resolved alerts
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<xray_protocol::HealthWarning>,
}

/// What happened to an alert (latest kept for the status endpoint).
#[derive(Debug, Clone, Serialize)]
pub struct Delivery {
    pub ts_ms: i64,
    pub event: String,
    pub class: String,
    pub channel: String,
    /// sent | failed | suppressed_repeat | silenced | below_threshold
    pub outcome: String,
    pub detail: String,
}

#[derive(Default)]
pub struct AlertManager {
    path: Option<PathBuf>,
    mtime: Option<SystemTime>,
    pub cfg: AlertConfig,
    /// class -> when it last alerted
    last_sent: HashMap<String, i64>,
    /// incidents that alerted (so their close is reported)
    alerted: HashSet<i64>,
    /// incidents already held back (reported once)
    held: HashSet<i64>,
    pub log: VecDeque<Delivery>,
    /// Health warnings seen: key -> state.
    health_open: HashMap<String, HealthSeen>,
    /// Since when the database has been unreachable (None: reachable, or not tried yet).
    down_since: Option<i64>,
    /// The down alert went out (so the return is reported), or a silence held it.
    down_alerted: bool,
    down_held: bool,
}

struct HealthSeen {
    level: String,
    /// Last alert (or hold by a silence).
    last_ms: i64,
    sent: bool,
    /// Consecutive reads without the warning; resolved at HEALTH_GONE.
    missing: u32,
    warning: xray_protocol::HealthWarning,
}

/// Reads in a row without a warning before it counts as resolved (30 s at 10 s reads).
const HEALTH_GONE: u32 = 3;

impl AlertManager {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut m = Self { path, ..Default::default() };
        m.reload_if_changed();
        m
    }

    #[cfg(test)]
    pub fn with_config(cfg: AlertConfig) -> Self {
        Self { cfg, ..Default::default() }
    }

    /// Re-reads the file when it changed. A file that does not parse keeps the previous config.
    pub fn reload_if_changed(&mut self) {
        let Some(path) = &self.path else { return };
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if mtime == self.mtime {
            return;
        }
        self.mtime = mtime;
        if mtime.is_none() {
            if !self.cfg.channels.is_empty() {
                info!("alerts: {} removed, alerts off", path.display());
            }
            self.cfg = AlertConfig::default();
            return;
        }
        match std::fs::read_to_string(path).map_err(anyhow::Error::from).and_then(|s| Ok(serde_json::from_str::<AlertConfig>(&s)?)) {
            Ok(cfg) => {
                for p in cfg.check() {
                    warn!("alerts: {p}");
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if std::fs::metadata(path).map(|m| m.permissions().mode() & 0o077 != 0).unwrap_or(false) {
                        warn!("alerts: {} can be read by other users; it may hold webhook URLs and tokens (chmod 600)", path.display());
                    }
                }
                info!("alerts: {} channel(s), {} silence(s) from {}", cfg.channels.len(), cfg.silences.len(), path.display());
                self.cfg = cfg;
            }
            Err(e) => warn!("alerts: cannot read {}: {e:#}; keeping the previous settings", path.display()),
        }
    }

    pub fn record(&mut self, ts: i64, event: &str, class: &str, channel: &str, outcome: &str, detail: String) {
        self.log.push_back(Delivery {
            ts_ms: ts,
            event: event.into(),
            class: class.into(),
            channel: channel.into(),
            outcome: outcome.into(),
            detail,
        });
        while self.log.len() > 100 {
            self.log.pop_front();
        }
    }

    /// Decides which alerts incident changes produce at `now_ms`. Sending is the caller's.
    pub fn decide(&mut self, changes: &[Change], now_ms: i64, instance: &str) -> Vec<Alert> {
        if self.cfg.channels.is_empty() {
            return vec![];
        }
        let mut out = vec![];
        for ch in changes {
            let i = ch.incident();
            if !self.cfg.wants(&i.class) {
                continue;
            }
            match ch {
                Change::Opened(_) | Change::Worse(_) if !self.alerted.contains(&i.id) && !self.held.contains(&i.id) => {
                    if i.peak_class_aas < self.cfg.rules.min_peak_aas {
                        continue; // may still reach it while open
                    }
                    if let Some(s) = self.cfg.silenced(now_ms) {
                        let why = if s.reason.is_empty() { format!("{}–{}", s.from, s.to) } else { s.reason.clone() };
                        self.held.insert(i.id);
                        self.record(now_ms, "opened", &i.class, "-", "silenced", why);
                        continue;
                    }
                    let repeat_ms = self.cfg.rules.repeat_after_min as i64 * 60_000;
                    if let Some(&t) = self.last_sent.get(&i.class) {
                        if now_ms - t < repeat_ms {
                            self.held.insert(i.id);
                            self.record(
                                now_ms,
                                "opened",
                                &i.class,
                                "-",
                                "suppressed_repeat",
                                tf!("alerts.decide", repeat_after_min = self.cfg.rules.repeat_after_min),
                            );
                            continue;
                        }
                    }
                    self.last_sent.insert(i.class.clone(), now_ms);
                    self.alerted.insert(i.id);
                    out.push(Alert {
                        event: "opened".into(),
                        instance: instance.into(),
                        text: self.text("opened", i, instance),
                        incident: Some(i.clone()),
                        warning: None,
                    });
                }
                Change::Closed(_) if self.alerted.remove(&i.id) => {
                    if self.cfg.rules.notify_close && self.cfg.silenced(now_ms).is_none() {
                        out.push(Alert {
                            event: "closed".into(),
                            instance: instance.into(),
                            text: self.text("closed", i, instance),
                            incident: Some(i.clone()),
                            warning: None,
                        });
                    }
                }
                Change::Closed(_) => {
                    self.held.remove(&i.id);
                }
                _ => {}
            }
        }
        out
    }

    /// Alerts for health warnings: new ones, ones that became critical, reminders after
    /// `health_repeat_hours`, and (with `notify_close`) resolved ones that had alerted.
    pub fn decide_health(&mut self, warnings: &[xray_protocol::HealthWarning], now_ms: i64, instance: &str) -> Vec<Alert> {
        let on = !self.cfg.channels.is_empty() && self.cfg.rules.health;
        let mut out = vec![];
        let silenced =
            self.cfg.silenced(now_ms).map(|s| if s.reason.is_empty() { format!("{}–{}", s.from, s.to) } else { s.reason.clone() });
        let repeat_ms = self.cfg.rules.health_repeat_hours as i64 * 3_600_000;
        for w in warnings {
            let (send, why) = match self.health_open.get_mut(&w.key) {
                None => (true, "health"),
                Some(seen) => {
                    seen.missing = 0;
                    let worse = seen.level != "critical" && w.level == "critical";
                    seen.level = w.level.clone();
                    seen.warning = w.clone();
                    if worse {
                        (true, "health")
                    } else {
                        (now_ms - seen.last_ms >= repeat_ms, "health_repeat")
                    }
                }
            };
            let seen = self.health_open.entry(w.key.clone()).or_insert(HealthSeen {
                level: w.level.clone(),
                last_ms: now_ms,
                sent: false,
                missing: 0,
                warning: w.clone(),
            });
            if !send || !on {
                continue;
            }
            seen.last_ms = now_ms;
            if let Some(why) = &silenced {
                let why = why.clone();
                self.record(now_ms, "health", &w.key, "-", "silenced", why);
                continue;
            }
            seen.sent = true;
            let mark = if w.level == "critical" { t("alerts.decide_health") } else { t("alerts.decide_health_2") };
            let again = if why == "health_repeat" { t("alerts.decide_health_3") } else { "" };
            out.push(Alert {
                event: "health".into(),
                instance: instance.into(),
                text: format!("[{instance}] {mark}{again}: {} — {}{}", w.title, w.detail, self.link()),
                incident: None,
                warning: Some(w.clone()),
            });
        }
        let present: HashSet<&str> = warnings.iter().map(|w| w.key.as_str()).collect();
        let mut gone = vec![];
        for (k, seen) in self.health_open.iter_mut() {
            if !present.contains(k.as_str()) {
                seen.missing += 1;
                if seen.missing >= HEALTH_GONE {
                    gone.push(k.clone());
                }
            }
        }
        for k in gone {
            let seen = self.health_open.remove(&k).expect("seen");
            if on && seen.sent && self.cfg.rules.notify_close && silenced.is_none() {
                out.push(Alert {
                    event: "health_resolved".into(),
                    instance: instance.into(),
                    text: tf!("alerts.decide_health_4", instance = instance, title = seen.warning.title, p1 = self.link()),
                    incident: None,
                    warning: Some(seen.warning),
                });
            }
        }
        out
    }

    /// Alerts on the database's reachability, called about once a second with the latest
    /// connection state: `down` once it has been unreachable for `down_after_s`, and `up` when it
    /// answers again after a down alert went out (with `notify_close`). A silence holds the down
    /// alert back for this outage.
    pub fn decide_availability(&mut self, up: bool, now_ms: i64, instance: &str) -> Vec<Alert> {
        let on = !self.cfg.channels.is_empty() && self.cfg.rules.availability;
        if up {
            let Some(since) = self.down_since.take() else { return vec![] };
            let alerted = std::mem::take(&mut self.down_alerted);
            self.down_held = false;
            if on && alerted && self.cfg.rules.notify_close && self.cfg.silenced(now_ms).is_none() {
                let text = tf!("alerts.up", instance = instance, p1 = human((now_ms - since) / 1000), link = self.link());
                return vec![Alert { event: "up".into(), instance: instance.into(), text, incident: None, warning: None }];
            }
            return vec![];
        }
        let since = *self.down_since.get_or_insert(now_ms);
        if !on || self.down_alerted || self.down_held || now_ms - since < self.cfg.rules.down_after_s as i64 * 1000 {
            return vec![];
        }
        if let Some(s) = self.cfg.silenced(now_ms) {
            let why = if s.reason.is_empty() { format!("{}–{}", s.from, s.to) } else { s.reason.clone() };
            self.down_held = true;
            self.record(now_ms, "down", "database", "-", "silenced", why);
            return vec![];
        }
        self.down_alerted = true;
        let text =
            tf!("alerts.down", instance = instance, p1 = self.fmt_time(since), p2 = human((now_ms - since) / 1000), link = self.link());
        vec![Alert { event: "down".into(), instance: instance.into(), text, incident: None, warning: None }]
    }

    fn link(&self) -> String {
        if self.cfg.public_url.is_empty() {
            String::new()
        } else {
            format!("\n{}", self.cfg.public_url)
        }
    }

    fn fmt_time(&self, ms: i64) -> String {
        offset(&self.cfg.utc_offset).timestamp_millis_opt(ms).single().map(|t| t.format("%m-%d %H:%M:%S").to_string()).unwrap_or_default()
    }

    pub fn text(&self, event: &str, i: &Incident, instance: &str) -> String {
        let link = if self.cfg.public_url.is_empty() { String::new() } else { format!("\n{}", self.cfg.public_url) };
        let blocker = i.blocker.as_ref().map(|b| format!(" · {b}")).unwrap_or_default();
        match event {
            "opened" => tf!(
                "alerts.text",
                instance = instance,
                label = i.label,
                p1 = self.fmt_time(i.start_ms),
                peak_class_aas = format!("{:.1}", i.peak_class_aas),
                p3 = format!("{:.0}", i.peak_share * 100.0),
                blocker = blocker,
                link = link
            ),
            _ => tf!(
                "alerts.text_2",
                instance = instance,
                label = i.label,
                p1 = human((i.end_ms.unwrap_or(i.last_ms) - i.start_ms) / 1000),
                peak_class_aas = format!("{:.1}", i.peak_class_aas),
                blocker = blocker,
                link = link
            ),
        }
    }

    /// For admins: channels (no URLs or addresses), rules, silences, the one in force, recent outcomes.
    pub fn status(&self, now_ms: i64) -> serde_json::Value {
        let channels: Vec<_> = self
            .cfg
            .channels
            .iter()
            .map(|c| {
                let kind = match &c.kind {
                    ChannelKind::Webhook { .. } => "webhook",
                    ChannelKind::Slack { .. } => "slack",
                    ChannelKind::Email { .. } => "email",
                };
                serde_json::json!({ "name": c.name, "kind": kind })
            })
            .collect();
        serde_json::json!({
            "file": self.path.as_ref().map(|p| p.display().to_string()),
            "loaded": self.mtime.is_some(),
            "channels": channels,
            "rules": self.cfg.rules,
            "silences": self.cfg.silences,
            "silenced_now": self.cfg.silenced(now_ms),
            "problems": self.cfg.check(),
            "log": self.log.iter().rev().collect::<Vec<_>>(),
        })
    }

    pub fn test_alert(&self, instance: &str) -> Alert {
        Alert {
            event: "test".into(),
            instance: instance.into(),
            text: tf!("alerts.test_alert", instance = instance, p0 = self.fmt_time(Utc::now().timestamp_millis())),
            incident: None,
            warning: None,
        }
    }
}

fn human(s: i64) -> String {
    if s < 60 {
        tf!("alerts.human", s = s)
    } else if s < 3600 {
        tf!("alerts.human_2", p0 = s / 60, p1 = s % 60)
    } else {
        tf!("alerts.human_3", p0 = s / 3600, p1 = s % 3600 / 60)
    }
}

/// `XRAY_ALERTS_FILE`, or alerts.json in the data directory.
pub fn path_from_env() -> Option<PathBuf> {
    match std::env::var("XRAY_ALERTS_FILE").ok().filter(|s| !s.is_empty()) {
        Some(p) => Some(PathBuf::from(p)),
        None => Some(PathBuf::from(std::env::var("XRAY_DATA_DIR").unwrap_or_else(|_| "./data".into())).join("alerts.json")),
    }
}

/// Sends an alert to every channel in the background and records each outcome.
pub fn dispatch(m: std::sync::Arc<std::sync::Mutex<AlertManager>>, alert: Alert) {
    let channels = m.lock().unwrap().cfg.channels.clone();
    let Ok(rt) = tokio::runtime::Handle::try_current() else { return };
    // One task per channel: a channel that is down does not hold back the others.
    for c in channels {
        let (m, alert) = (m.clone(), alert.clone());
        rt.spawn(async move {
            let r = send(&c, &alert).await;
            let class = match (&alert.incident, alert.event.as_str()) {
                (Some(i), _) => i.class.clone(),
                (None, "down" | "up") => "database".into(),
                _ => String::new(),
            };
            match &r {
                Ok(()) => info!("alert {} sent to {}", alert.event, c.name),
                Err(e) => warn!("alert {} to {} failed: {e}", alert.event, c.name),
            }
            let (outcome, detail) = match r {
                Ok(()) => ("sent", String::new()),
                Err(e) => ("failed", e),
            };
            m.lock().unwrap().record(Utc::now().timestamp_millis(), &alert.event, &class, &c.name, outcome, detail);
        });
    }
}

/// Sends one alert to one channel (10 s timeout, one retry). Err holds a short reason.
pub async fn send(channel: &Channel, alert: &Alert) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        match tokio::time::timeout(Duration::from_secs(10), send_once(channel, alert)).await {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(e)) => last = e,
            Err(_) => last = t("alerts.send").into(),
        }
    }
    Err(last)
}

async fn send_once(channel: &Channel, alert: &Alert) -> Result<(), String> {
    match &channel.kind {
        ChannelKind::Webhook { url, headers } => {
            let mut req = http().post(url).json(alert);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            check(req.send().await).await
        }
        ChannelKind::Slack { url } => check(http().post(url).json(&serde_json::json!({ "text": alert.text })).send().await).await,
        ChannelKind::Email { smtp_host, smtp_port, starttls, username, password_env, from, to } => {
            use lettre::{
                message::Mailbox, transport::smtp::authentication::Credentials, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
            };
            let subject = alert.text.lines().next().unwrap_or("PG X-Ray").to_string();
            let mut b = Message::builder().from(from.parse::<Mailbox>().map_err(|e| format!("from: {e}"))?).subject(subject);
            for t in to {
                b = b.to(t.parse::<Mailbox>().map_err(|e| format!("to {t}: {e}"))?);
            }
            let body = match &alert.incident {
                Some(i) => format!("{}\n\n{}", alert.text, serde_json::to_string_pretty(i).unwrap_or_default()),
                None => alert.text.clone(),
            };
            let msg = b.body(body).map_err(|e| e.to_string())?;
            let builder = if *starttls {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(smtp_host)
            } else {
                AsyncSmtpTransport::<Tokio1Executor>::relay(smtp_host)
            }
            .map_err(|e| e.to_string())?
            .port(*smtp_port);
            let builder = if username.is_empty() {
                builder
            } else {
                let pw = std::env::var(password_env).map_err(|_| tf!("alerts.send_once", password_env = password_env))?;
                builder.credentials(Credentials::new(username.clone(), pw))
            };
            builder.build().send(msg).await.map(|_| ()).map_err(|e| e.to_string())
        }
    }
}

fn http() -> reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().user_agent("pg-xray-alerts").timeout(Duration::from_secs(10)).build().expect("http client"))
        .clone()
}

async fn check(r: reqwest::Result<reqwest::Response>) -> Result<(), String> {
    let r = r.map_err(|e| e.to_string())?;
    if r.status().is_success() {
        Ok(())
    } else {
        let code = r.status();
        let body: String = r.text().await.unwrap_or_default().chars().take(200).collect();
        Err(format!("HTTP {code} {body}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inc(id: i64, class: &str, aas: f32, end: Option<i64>) -> Incident {
        Incident {
            id,
            start_ms: id,
            last_ms: id + 20_000,
            end_ms: end,
            class: class.into(),
            label: "Locks".into(),
            headline: String::new(),
            peak_ms: id,
            peak_db_time: aas,
            peak_class_aas: aas,
            peak_share: 0.9,
            cpu_cores: 4.0,
            evidence: vec![],
            blocker: Some("PID 1 (batch) · 5 waiting".into()),
        }
    }

    fn cfg(json: &str) -> AlertConfig {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn config_reads_all_channel_kinds_with_defaults() {
        let c = cfg(r#"{"channels":[
            {"name":"ops","kind":"slack","url":"https://hooks.slack.com/services/x"},
            {"name":"hook","kind":"webhook","url":"https://example.com/h","headers":{"Authorization":"Bearer t"}},
            {"name":"mail","kind":"email","smtp_host":"smtp.example.com","from":"x@example.com","to":["dba@example.com"]}
        ]}"#);
        assert_eq!(c.channels.len(), 3);
        assert!(matches!(&c.channels[2].kind, ChannelKind::Email { smtp_port: 587, starttls: true, .. }));
        assert_eq!(c.rules, Rules::default());
        assert!(c.check().is_empty());
        assert_eq!(cfg(r#"{"channels":[{"name":"x","kind":"slack","url":"hooks"}]}"#).check().len(), 1);
    }

    #[test]
    fn opens_alert_once_close_follows_and_repeats_are_suppressed() {
        let mut m = AlertManager::with_config(cfg(r#"{"channels":[{"name":"s","kind":"slack","url":"https://x"}],"utc_offset":"+09:00"}"#));
        let a = m.decide(&[Change::Opened(inc(1_000, "lock", 4.0, None))], 1_000, "db1");
        assert_eq!(a.len(), 1);
        assert!(a[0].text.starts_with("[db1] Locks bottleneck started · 01-01 09:00:01 · avg 4.0 sessions (90% of DB time) · PID 1 (batch)"), "{}", a[0].text);
        assert!(m.decide(&[Change::Worse(inc(1_000, "lock", 6.0, None))], 2_000, "db1").is_empty(), "one alert per incident");
        let c = m.decide(&[Change::Closed(inc(1_000, "lock", 6.0, Some(21_000)))], 40_000, "db1");
        assert_eq!(c.len(), 1);
        assert!(c[0].text.contains("bottleneck ended · lasted 20s · peak avg 6.0 sessions"), "{}", c[0].text);
        // a second lock incident 10 minutes later: held back (30 min), and its close is not sent
        assert!(m.decide(&[Change::Opened(inc(600_000, "lock", 4.0, None))], 600_000, "db1").is_empty());
        assert_eq!(m.log.back().unwrap().outcome, "suppressed_repeat");
        assert!(m.decide(&[Change::Closed(inc(600_000, "lock", 4.0, Some(620_000)))], 640_000, "db1").is_empty());
        // another class is not held back by the lock alert
        assert_eq!(m.decide(&[Change::Opened(inc(700_000, "io", 4.0, None))], 700_000, "db1").len(), 1);
        // 31 minutes after the first lock alert: alerts again
        assert_eq!(m.decide(&[Change::Opened(inc(1_861_000, "lock", 4.0, None))], 1_861_000, "db1").len(), 1);
    }

    #[test]
    fn threshold_and_class_filter() {
        let mut m = AlertManager::with_config(cfg(
            r#"{"channels":[{"name":"s","kind":"slack","url":"https://x"}],"rules":{"classes":["lock"],"min_peak_aas":5}}"#,
        ));
        assert!(m.decide(&[Change::Opened(inc(1, "io", 9.0, None))], 1, "d").is_empty(), "class not chosen");
        assert!(m.decide(&[Change::Opened(inc(2, "lock", 3.0, None))], 2, "d").is_empty(), "below the threshold");
        assert_eq!(m.decide(&[Change::Worse(inc(2, "lock", 5.5, None))], 3, "d").len(), 1, "alerts once it reaches it");
    }

    #[test]
    fn silences_once_and_weekly_across_midnight() {
        let once = Silence {
            from: "2026-12-06T02:00:00+09:00".into(),
            to: "2026-12-06T04:00:00+09:00".into(),
            days: vec![],
            utc_offset: default_offset(),
            reason: "점검".into(),
        };
        let ms = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis();
        assert!(once.covers(ms("2026-12-06T03:00:00+09:00")));
        assert!(!once.covers(ms("2026-12-06T04:00:00+09:00")));
        // Saturday 23:00 – Sunday 02:00 in Seoul. 2026-12-05 is a Saturday.
        let weekly = Silence {
            from: "23:00".into(),
            to: "02:00".into(),
            days: vec!["sat".into()],
            utc_offset: "+09:00".into(),
            reason: String::new(),
        };
        assert!(weekly.covers(ms("2026-12-05T23:30:00+09:00")));
        assert!(weekly.covers(ms("2026-12-06T01:59:00+09:00")));
        assert!(!weekly.covers(ms("2026-12-06T02:00:00+09:00")));
        assert!(!weekly.covers(ms("2026-12-05T22:59:00+09:00")));
        assert!(!weekly.covers(ms("2026-12-06T23:30:00+09:00")), "Sunday evening is not in it");

        let mut m = AlertManager::with_config(AlertConfig {
            channels: vec![Channel { name: "s".into(), kind: ChannelKind::Slack { url: "https://x".into() } }],
            silences: vec![once],
            ..Default::default()
        });
        assert!(m.decide(&[Change::Opened(inc(1, "lock", 4.0, None))], ms("2026-12-06T03:00:00+09:00"), "d").is_empty());
        assert_eq!(m.log.back().unwrap().outcome, "silenced");
        assert_eq!(m.log.back().unwrap().detail, "점검");
    }

    #[test]
    fn health_warnings_alert_once_escalate_remind_and_resolve() {
        let hw = |level: &str| xray_protocol::HealthWarning {
            key: "slot:old".into(),
            level: level.into(),
            title: "Replication slot holding WAL · old".into(),
            detail: "3.0 GiB".into(),
        };
        let mut m = AlertManager::with_config(cfg(r#"{"channels":[{"name":"s","kind":"slack","url":"https://x"}]}"#));
        let a = m.decide_health(&[hw("warn")], 0, "db1");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].text, "[db1] Warning: Replication slot holding WAL · old — 3.0 GiB");
        assert!(m.decide_health(&[hw("warn")], 10_000, "db1").is_empty(), "ongoing: no repeat");
        assert!(m.decide_health(&[hw("critical")], 20_000, "db1")[0].text.contains("Critical:"), "became critical");
        let r = m.decide_health(&[hw("critical")], 20_000 + 6 * 3_600_000, "db1");
        assert!(r[0].text.contains("Critical (ongoing)"), "reminder after 6 h");
        // one read without it is not yet resolved; three are
        let t = 7 * 3_600_000;
        assert!(m.decide_health(&[], t, "db1").is_empty());
        assert!(m.decide_health(&[hw("critical")], t + 10_000, "db1").is_empty(), "came back: still the same warning");
        assert!(m.decide_health(&[], t + 20_000, "db1").is_empty());
        assert!(m.decide_health(&[], t + 30_000, "db1").is_empty());
        let r = m.decide_health(&[], t + 40_000, "db1");
        assert_eq!(r[0].event, "health_resolved");
        assert_eq!(r[0].text, "[db1] Resolved: Replication slot holding WAL · old");
        // health off: nothing
        m.cfg.rules.health = false;
        assert!(m.decide_health(&[hw("warn")], t + 50_000, "db1").is_empty());
    }

    #[test]
    fn database_down_alerts_after_grace_once_and_reports_return() {
        let mut m = AlertManager::with_config(cfg(r#"{"channels":[{"name":"s","kind":"slack","url":"https://x"}],"utc_offset":"+09:00"}"#));
        assert!(m.decide_availability(true, 0, "db1").is_empty(), "up: nothing");
        // a restart of a few seconds: no alert, and no return either
        assert!(m.decide_availability(false, 1_000, "db1").is_empty());
        assert!(m.decide_availability(false, 10_000, "db1").is_empty());
        assert!(m.decide_availability(true, 11_000, "db1").is_empty());
        // down for 15 s: one alert, not repeated while it stays down
        let t = 100_000;
        assert!(m.decide_availability(false, t, "db1").is_empty());
        assert!(m.decide_availability(false, t + 14_000, "db1").is_empty());
        let a = m.decide_availability(false, t + 15_000, "db1");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].event, "down");
        assert!(a[0].incident.is_none());
        assert!(a[0].text.starts_with("[db1] PostgreSQL unreachable"), "{}", a[0].text);
        assert!(a[0].text.contains("(15s)"), "{}", a[0].text);
        assert!(m.decide_availability(false, t + 60_000, "db1").is_empty(), "no repeat while down");
        let r = m.decide_availability(true, t + 75_000, "db1");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].event, "up");
        assert!(r[0].text.contains("1 min 15 s"), "{}", r[0].text);
        assert!(m.decide_availability(true, t + 80_000, "db1").is_empty());
    }

    #[test]
    fn database_down_follows_rules_and_silences() {
        let ch = r#""channels":[{"name":"s","kind":"slack","url":"https://x"}]"#;
        // off
        let mut m = AlertManager::with_config(cfg(&format!(r#"{{{ch},"rules":{{"availability":false}}}}"#)));
        assert!(m.decide_availability(false, 0, "db1").is_empty());
        assert!(m.decide_availability(false, 60_000, "db1").is_empty());
        // own grace, and no return message without notify_close
        let mut m = AlertManager::with_config(cfg(&format!(r#"{{{ch},"rules":{{"down_after_s":60,"notify_close":false}}}}"#)));
        assert!(m.decide_availability(false, 0, "db1").is_empty());
        assert!(m.decide_availability(false, 59_000, "db1").is_empty());
        assert_eq!(m.decide_availability(false, 60_000, "db1").len(), 1);
        assert!(m.decide_availability(true, 70_000, "db1").is_empty());
        // a silence holds this outage back, recorded once; nothing on return
        let mut m = AlertManager::with_config(cfg(&format!(
            r#"{{{ch},"silences":[{{"from":"1970-01-01T00:00:00Z","to":"1970-01-01T01:00:00Z","reason":"점검"}}]}}"#
        )));
        assert!(m.decide_availability(false, 0, "db1").is_empty());
        assert!(m.decide_availability(false, 20_000, "db1").is_empty());
        assert!(m.decide_availability(false, 30_000, "db1").is_empty());
        assert_eq!(m.log.iter().filter(|d| d.outcome == "silenced").count(), 1);
        assert!(m.decide_availability(true, 40_000, "db1").is_empty());
        // no channels: nothing, but the state still follows
        let mut m = AlertManager::default();
        assert!(m.decide_availability(false, 0, "db1").is_empty());
        assert!(m.decide_availability(false, 60_000, "db1").is_empty());
    }
}
