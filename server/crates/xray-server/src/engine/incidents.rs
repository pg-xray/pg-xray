//! Incidents: periods in which one wait class was the bottleneck.
//!
//! The server judges the last 10 s every second. An incident opens once the same class has
//! been the bottleneck for 5 s (its start is the first of those judgments) and closes after
//! 15 s without it (its end is the last judgment that still saw it). Another class taking over
//! for 5 s closes the open incident and opens one for the new class. The 10 s window means a
//! judgment trails the waits it describes by a few seconds.

use std::collections::VecDeque;
use xray_protocol::{Incident, Verdict};

pub const OPEN_MS: i64 = 5_000;
pub const CLOSE_MS: i64 = 15_000;
const KEEP: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Opened(Incident),
    /// The open incident got worse (a new peak).
    Worse(Incident),
    Closed(Incident),
}

impl Change {
    pub fn incident(&self) -> &Incident {
        match self {
            Change::Opened(i) | Change::Worse(i) | Change::Closed(i) => i,
        }
    }
}

pub struct IncidentTracker {
    /// From the criteria (incident_open / incident_close), scaled by the sensitivity.
    open_ms: i64,
    close_ms: i64,
    open: Option<Incident>,
    /// A class judged the bottleneck since this time, not yet an incident.
    pending: Option<(String, i64)>,
    /// Newest last; the open one is not in here.
    closed: VecDeque<Incident>,
}

fn class_of(v: &Verdict) -> Option<&str> {
    (v.state == "bottleneck").then_some(v.primary_class.as_deref()).flatten()
}

fn new_incident(start: i64, ts: i64, v: &Verdict, class: &str) -> Incident {
    let c = v.classes.iter().find(|c| c.class == class);
    Incident {
        id: start,
        start_ms: start,
        last_ms: ts,
        end_ms: None,
        class: class.to_string(),
        label: c.map(|c| c.label.clone()).unwrap_or_else(|| class.to_string()),
        headline: v.headline.clone(),
        peak_ms: ts,
        peak_db_time: v.db_time_aas,
        peak_class_aas: c.map(|c| c.aas).unwrap_or(0.0),
        peak_share: c.map(|c| c.share).unwrap_or(0.0),
        cpu_cores: v.cpu_cores,
        evidence: v.evidence.iter().take(3).map(|e| e.note.clone()).collect(),
        blocker: None,
    }
}

impl Default for IncidentTracker {
    fn default() -> Self {
        Self { open_ms: OPEN_MS, close_ms: CLOSE_MS, open: None, pending: None, closed: VecDeque::new() }
    }
}

impl IncidentTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_times(&mut self, open_ms: i64, close_ms: i64) {
        self.open_ms = open_ms.max(1_000);
        self.close_ms = close_ms.max(1_000);
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// One judgment at `ts`. `blocker` is asked only when a lock incident opens or peaks.
    pub fn observe(&mut self, ts: i64, v: &Verdict, blocker: impl Fn() -> Option<String>) -> Vec<Change> {
        let mut out = Vec::new();
        let cls = class_of(v);

        // The open incident: still seen, or gone long enough to close.
        if let Some(o) = &mut self.open {
            if cls == Some(o.class.as_str()) {
                o.last_ms = ts;
                let aas = v.classes.iter().find(|c| c.class == o.class).map(|c| c.aas).unwrap_or(0.0);
                if aas > o.peak_class_aas {
                    let fresh = new_incident(o.start_ms, ts, v, &o.class.clone());
                    o.peak_ms = ts;
                    o.peak_db_time = fresh.peak_db_time;
                    o.peak_class_aas = fresh.peak_class_aas;
                    o.peak_share = fresh.peak_share;
                    o.headline = fresh.headline;
                    o.evidence = fresh.evidence;
                    if o.class == "lock" {
                        o.blocker = blocker().or(o.blocker.take());
                    }
                    out.push(Change::Worse(o.clone()));
                }
            } else if ts - o.last_ms >= self.close_ms {
                out.push(Change::Closed(self.close()));
            }
        }

        // A class that is the bottleneck but not the open incident's: open after OPEN_MS.
        match cls {
            Some(c) if self.open.as_ref().is_none_or(|o| o.class != c) => {
                let since = match &self.pending {
                    Some((p, since)) if p == c => *since,
                    _ => ts,
                };
                self.pending = Some((c.to_string(), since));
                if ts - since >= self.open_ms {
                    if self.open.is_some() {
                        out.push(Change::Closed(self.close()));
                    }
                    let mut i = new_incident(since, ts, v, c);
                    if c == "lock" {
                        i.blocker = blocker();
                    }
                    self.open = Some(i.clone());
                    self.pending = None;
                    out.push(Change::Opened(i));
                }
            }
            _ => self.pending = None,
        }
        out
    }

    fn close(&mut self) -> Incident {
        let mut o = self.open.take().expect("open incident");
        o.end_ms = Some(o.last_ms);
        self.closed.push_back(o.clone());
        while self.closed.len() > KEEP {
            self.closed.pop_front();
        }
        o
    }

    /// The open incident and those that ended after `since_ms`, newest first.
    pub fn recent(&self, since_ms: i64) -> Vec<Incident> {
        self.open.iter().cloned().chain(self.closed.iter().rev().filter(|i| i.end_ms.unwrap_or(i64::MAX) >= since_ms).cloned()).collect()
    }

    /// Incidents overlapping [start, end), newest first.
    pub fn between(&self, start_ms: i64, end_ms: i64) -> Vec<Incident> {
        self.recent(i64::MIN).into_iter().filter(|i| i.start_ms < end_ms && i.end_ms.unwrap_or(i64::MAX) >= start_ms).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_protocol::{ClassShare, ZoneId};

    fn v(class: Option<&str>, aas: f32) -> Verdict {
        Verdict {
            state: if class.is_some() { "bottleneck" } else { "ok" }.into(),
            primary_zone: None,
            primary_class: class.map(|c| c.to_string()),
            headline: format!("{} 병목", class.unwrap_or("-")),
            db_time_aas: aas + 1.0,
            cpu_cores: 4.0,
            load_pct: 0.0,
            classes: class
                .map(|c| {
                    vec![ClassShare {
                        class: c.into(),
                        label: format!("{c} 대기"),
                        zone: ZoneId::Concurrency,
                        aas,
                        share: aas / (aas + 1.0),
                    }]
                })
                .unwrap_or_default(),
            evidence: vec![],
            level: 0,
            reasons: vec![],
        }
    }

    fn run(t: &mut IncidentTracker, from: i64, to: i64, class: Option<&str>, aas: f32) -> Vec<Change> {
        let mut out = vec![];
        let mut ts = from;
        while ts <= to {
            out.extend(t.observe(ts, &v(class, aas), || Some("PID 1 (app) · 3 waiting".into())));
            ts += 1_000;
        }
        out
    }

    #[test]
    fn opens_after_five_seconds_and_closes_after_fifteen_quiet() {
        let mut t = IncidentTracker::new();
        assert!(run(&mut t, 0, 3_000, Some("lock"), 4.0).is_empty(), "4 s is not yet an incident");
        let ch = run(&mut t, 4_000, 5_000, Some("lock"), 4.0);
        assert!(matches!(&ch[..], [Change::Opened(i)] if i.start_ms == 0 && i.class == "lock" && i.blocker.is_some()));
        let ch = run(&mut t, 6_000, 20_000, Some("lock"), 6.0);
        assert!(matches!(&ch[..], [Change::Worse(i)] if i.peak_class_aas == 6.0 && i.peak_ms == 6_000));
        // quiet: closes 15 s after the last lock judgment (20 s), not before
        assert!(run(&mut t, 21_000, 34_000, None, 0.0).is_empty());
        let ch = run(&mut t, 35_000, 35_000, None, 0.0);
        assert!(matches!(&ch[..], [Change::Closed(i)] if i.end_ms == Some(20_000)));
        assert_eq!(t.recent(0).len(), 1);
        assert!(t.recent(20_001).is_empty());
    }

    #[test]
    fn short_blips_and_gaps_inside_an_incident() {
        let mut t = IncidentTracker::new();
        // 3 s of io, a 1 s gap, 3 s of io: never 5 s in a row
        run(&mut t, 0, 2_000, Some("io"), 3.0);
        run(&mut t, 3_000, 3_000, None, 0.0);
        assert!(run(&mut t, 4_000, 6_000, Some("io"), 3.0).is_empty());
        // an incident survives a 10 s pause
        run(&mut t, 7_000, 12_000, Some("io"), 3.0);
        assert!(t.recent(0)[0].end_ms.is_none());
        assert!(run(&mut t, 13_000, 22_000, None, 0.0).is_empty());
        assert!(run(&mut t, 23_000, 30_000, Some("io"), 3.0).is_empty());
        assert_eq!(t.recent(0).len(), 1);
    }

    #[test]
    fn another_class_taking_over_replaces_the_incident() {
        let mut t = IncidentTracker::new();
        run(&mut t, 0, 6_000, Some("io"), 3.0);
        let ch = run(&mut t, 7_000, 12_000, Some("wal"), 3.0);
        assert!(
            matches!(&ch[..], [Change::Closed(a), Change::Opened(b)] if a.class == "io" && a.end_ms == Some(6_000) && b.class == "wal" && b.start_ms == 7_000)
        );
        assert_eq!(t.between(0, 8_000).len(), 2);
        assert_eq!(t.between(13_000, 14_000).len(), 1);
    }
}
