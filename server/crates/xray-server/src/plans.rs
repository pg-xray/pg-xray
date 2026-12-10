//! Execution plans of long-running statements (Pro).
//!
//! The extension fingerprints the plan of every running top-level statement
//! (xray_plan_current) and publishes the text of each distinct plan once (xray_plan_drain),
//! again with actual rows when a query ran slow. Here, once a second:
//! - texts are kept by plan hash (one row per distinct plan, so the same plan run a million times
//!   is stored once);
//! - a statement running longer than the `long_query` criterion becomes a run: (pid, statement
//!   start) → plan hash, which the session inspection looks up, live or for a past moment.
//! Free does not read plans: the extension's ring overwrites itself.

use std::collections::{HashMap, VecDeque};

const KEEP_TEXTS: usize = 2_000;
const KEEP_RUNS: usize = 2_000;
/// A long run whose plan text never arrived (the server restarted after the backend published
/// it): ask backends to publish again, at most this often.
const FORGET_EVERY_MS: i64 = 300_000;
const MISSING_MS: i64 = 20_000;

#[derive(Debug, Clone, serde::Serialize)]
pub struct PlanInfo {
    pub hash: i64,
    pub query_id: i64,
    pub text: String,
    /// The plan with actual rows from a slow run (rows per node, no timing).
    pub analyzed: Option<String>,
    pub analyzed_ms: Option<i64>,
    pub analyzed_dur_ms: Option<f64>,
    pub first_ms: i64,
    pub last_ms: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Run {
    pub pid: i32,
    pub start_ms: i64,
    /// None while it runs.
    pub end_ms: Option<i64>,
    pub hash: i64,
    pub query_id: i64,
}

/// One row of xray_plan_current().
pub struct Cur {
    pub pid: i32,
    pub hash: i64,
    pub query_id: i64,
    pub start_ms: i64,
}

/// One row of xray_plan_drain().
pub struct Text {
    pub ts_ms: i64,
    pub hash: i64,
    pub query_id: i64,
    pub analyzed: bool,
    pub duration_ms: f64,
    pub text: String,
}

#[derive(Default)]
pub struct PlanTracker {
    pub epoch_ms: i64,
    pub last_seq: i64,
    texts: HashMap<i64, PlanInfo>,
    cur: HashMap<i32, (i64, i64, i64)>,
    open: HashMap<(i32, i64), Run>,
    recent: VecDeque<Run>,
    missing_since: HashMap<i64, i64>,
    last_forget_ms: Option<i64>,
}

/// What to store after a poll.
#[derive(Default)]
pub struct Changes {
    pub plans: Vec<PlanInfo>,
    pub runs: Vec<Run>,
    /// Ask the extension to publish its plans again (xray_plan_forget).
    pub forget: bool,
}

impl PlanTracker {
    pub fn ingest(&mut self, now_ms: i64, long_ms: i64, cur: Vec<Cur>, texts: Vec<Text>) -> Changes {
        let mut ch = Changes::default();
        for t in texts {
            let e = self.texts.entry(t.hash).or_insert_with(|| PlanInfo {
                hash: t.hash,
                query_id: t.query_id,
                text: String::new(),
                analyzed: None,
                analyzed_ms: None,
                analyzed_dur_ms: None,
                first_ms: t.ts_ms,
                last_ms: t.ts_ms,
            });
            if t.analyzed {
                e.analyzed = Some(t.text);
                e.analyzed_ms = Some(t.ts_ms);
                e.analyzed_dur_ms = Some(t.duration_ms);
            } else {
                e.text = t.text;
            }
            if e.query_id == 0 {
                e.query_id = t.query_id;
            }
            e.last_ms = e.last_ms.max(t.ts_ms);
            self.missing_since.remove(&t.hash);
            ch.plans.push(e.clone());
        }

        self.cur = cur.iter().map(|c| (c.pid, (c.hash, c.query_id, c.start_ms))).collect();
        for c in &cur {
            if now_ms - c.start_ms < long_ms {
                continue;
            }
            self.open.entry((c.pid, c.start_ms)).or_insert_with(|| Run {
                pid: c.pid,
                start_ms: c.start_ms,
                end_ms: None,
                hash: c.hash,
                query_id: c.query_id,
            });
            match self.texts.get_mut(&c.hash) {
                Some(p) => {
                    if now_ms - p.last_ms > 60_000 {
                        p.last_ms = now_ms;
                        ch.plans.push(p.clone());
                    }
                }
                None => {
                    self.missing_since.entry(c.hash).or_insert(now_ms);
                }
            }
        }
        // Runs no longer current have ended (seen last a poll ago).
        let gone: Vec<(i32, i64)> = self
            .open
            .keys()
            .filter(|(pid, start)| self.cur.get(pid).is_none_or(|(_, _, s)| s != start))
            .copied()
            .collect();
        for k in gone {
            let mut r = self.open.remove(&k).unwrap();
            r.end_ms = Some(now_ms);
            ch.runs.push(r.clone());
            self.recent.push_back(r);
            while self.recent.len() > KEEP_RUNS {
                self.recent.pop_front();
            }
        }
        if self.texts.len() > KEEP_TEXTS {
            let mut by_age: Vec<(i64, i64)> = self.texts.values().map(|p| (p.last_ms, p.hash)).collect();
            by_age.sort();
            for (_, h) in by_age.into_iter().take(self.texts.len() - KEEP_TEXTS) {
                self.texts.remove(&h);
            }
        }
        if self.missing_since.values().any(|s| now_ms - s >= MISSING_MS) && self.last_forget_ms.is_none_or(|l| now_ms - l >= FORGET_EVERY_MS) {
            self.last_forget_ms = Some(now_ms);
            self.missing_since.clear();
            ch.forget = true;
        }
        ch
    }

    /// The run of `pid` at `at_ms` (running or ended), from memory.
    pub fn run_at(&self, pid: i32, at_ms: i64) -> Option<Run> {
        let covers = |r: &Run| r.pid == pid && r.start_ms <= at_ms + 1_000 && r.end_ms.is_none_or(|e| at_ms <= e + 1_000);
        self.open.values().find(|r| covers(r)).or_else(|| self.recent.iter().rev().find(|r| covers(r))).cloned()
    }

    /// Runs (open or recent) overlapping [from, to), of one pid or all.
    pub fn runs_between(&self, pid: Option<i32>, from: i64, to: i64) -> Vec<Run> {
        let hit = |r: &&Run| pid.is_none_or(|p| r.pid == p) && r.start_ms < to && r.end_ms.is_none_or(|e| e > from);
        self.open.values().filter(hit).chain(self.recent.iter().filter(hit)).cloned().collect()
    }

    /// What `pid` runs now: (hash, query_id, start_ms).
    pub fn current(&self, pid: i32) -> Option<(i64, i64, i64)> {
        self.cur.get(&pid).copied()
    }

    pub fn plan(&self, hash: i64) -> Option<PlanInfo> {
        self.texts.get(&hash).cloned()
    }

    /// Plans of the same query seen in memory: (hash, first_ms, last_ms).
    pub fn plans_of_query(&self, query_id: i64) -> Vec<(i64, i64, i64)> {
        if query_id == 0 {
            return vec![];
        }
        self.texts.values().filter(|p| p.query_id == query_id).map(|p| (p.hash, p.first_ms, p.last_ms)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cur(pid: i32, hash: i64, start: i64) -> Cur {
        Cur { pid, hash, query_id: 7, start_ms: start }
    }

    #[test]
    fn long_statements_become_runs_and_plans_are_kept_once() {
        let mut t = PlanTracker::default();
        let text = |h| Text { ts_ms: 1_000, hash: h, query_id: 7, analyzed: false, duration_ms: 0.0, text: "Seq Scan".into() };
        let ch = t.ingest(1_000, 5_000, vec![cur(10, 1, 0)], vec![text(1)]);
        assert_eq!(ch.plans.len(), 1);
        assert!(ch.runs.is_empty());
        assert!(t.run_at(10, 1_000).is_none(), "under the threshold: no run yet");
        t.ingest(6_000, 5_000, vec![cur(10, 1, 0)], vec![]);
        assert_eq!(t.run_at(10, 3_000).map(|r| r.hash), Some(1), "the run covers its start");
        // Ended: stored once, still found for a past moment.
        let ch = t.ingest(7_000, 5_000, vec![], vec![]);
        assert_eq!(ch.runs.len(), 1);
        assert_eq!(ch.runs[0].end_ms, Some(7_000));
        assert_eq!(t.run_at(10, 6_500).map(|r| r.hash), Some(1));
        // Another plan of the same query.
        t.ingest(8_000, 5_000, vec![], vec![text(2)]);
        assert_eq!(t.plans_of_query(7).len(), 2);
        // The analyzed text joins the same plan.
        t.ingest(9_000, 5_000, vec![], vec![Text { analyzed: true, duration_ms: 6_000.0, text: "Seq Scan (actual rows=3)".into(), ..text(1) }]);
        let p = t.plan(1).unwrap();
        assert_eq!(p.text, "Seq Scan");
        assert!(p.analyzed.unwrap().contains("actual"));
    }

    #[test]
    fn missing_text_asks_to_publish_again() {
        let mut t = PlanTracker::default();
        assert!(!t.ingest(10_000, 1_000, vec![cur(1, 9, 0)], vec![]).forget);
        assert!(t.ingest(31_000, 1_000, vec![cur(1, 9, 0)], vec![]).forget);
        assert!(!t.ingest(40_000, 1_000, vec![cur(1, 9, 0)], vec![]).forget, "not again so soon");
    }
}
