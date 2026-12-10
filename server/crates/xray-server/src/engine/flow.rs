//! Per-node aggregates from the session sampler's full states (every 50 ms with the extension):
//! sessions in each node now (an integer), the time-weighted average and peak over the last
//! 10 s, moves between nodes per second, and each session's path over the last 30 s.
//!
//! Occupancy is integrated over time: a session that sat in a node for 2 s of the last 10 s
//! adds 0.2 to its average, however many samples saw it there. Time is kept in 250 ms buckets:
//! window edges, peaks and move counts are exact to a bucket.

use std::collections::{HashMap, VecDeque};
use xray_protocol::{NodeAgg, NodeFlow, NodeMove, PathStep, SessionState};

const BUCKET_MS: i64 = 250;
pub const WINDOW_MS: i64 = 10_000;
const BUCKETS: usize = (WINDOW_MS / BUCKET_MS) as usize + 1;
pub const PATH_MS: i64 = 30_000;
/// A gap longer than this between samples is not integrated (collector stalled, PG down).
const MAX_GAP_MS: i64 = 5_000;

#[derive(Default)]
struct Bucket {
    start: i64,
    occ_ms: HashMap<String, f64>,
    peak: HashMap<String, u32>,
    moves: HashMap<(String, String), u32>,
}

#[derive(Clone)]
struct Cur {
    node: String,
    act: bool,
}

#[derive(Clone)]
struct Step {
    ts: i64,
    node: String,
    ev: String,
    act: bool,
}

#[derive(Default)]
pub struct FlowAgg {
    cur: HashMap<i32, Cur>,
    last_ts: i64,
    first_ts: i64,
    buckets: VecDeque<Bucket>,
    paths: HashMap<i32, VecDeque<Step>>,
    /// When a process ended; its path is kept for PATH_MS after.
    ended: HashMap<i32, i64>,
}

impl FlowAgg {
    pub fn new() -> Self {
        Self::default()
    }

    fn bucket(&mut self, ts: i64) -> &mut Bucket {
        let start = ts - ts.rem_euclid(BUCKET_MS);
        if self.buckets.back().is_none_or(|b| b.start < start) {
            self.buckets.push_back(Bucket { start, ..Default::default() });
            while self.buckets.len() > BUCKETS {
                self.buckets.pop_front();
            }
        }
        // Timestamps only move forward; an older one lands in the newest bucket.
        self.buckets.back_mut().unwrap()
    }

    /// The full state of every process at `ts` (the sampler's moment), oldest first.
    pub fn apply(&mut self, ts: i64, states: &[SessionState]) {
        if self.first_ts == 0 {
            self.first_ts = ts;
        }
        // 1. The previous state held from last_ts to ts: integrate it, bucket by bucket.
        let dt = ts - self.last_ts;
        if self.last_ts > 0 && dt > 0 && dt <= MAX_GAP_MS {
            let mut occ: HashMap<&str, u32> = HashMap::new();
            for c in self.cur.values().filter(|c| c.act) {
                *occ.entry(c.node.as_str()).or_insert(0) += 1;
            }
            let occ: Vec<(String, u32)> = occ.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            let mut t = self.last_ts;
            while t < ts {
                let end = (t - t.rem_euclid(BUCKET_MS) + BUCKET_MS).min(ts);
                let b = self.bucket(t);
                for (n, k) in &occ {
                    *b.occ_ms.entry(n.clone()).or_insert(0.0) += *k as f64 * (end - t) as f64;
                }
                t = end;
            }
        } else if self.last_ts > 0 && dt > MAX_GAP_MS {
            self.first_ts = ts; // averages restart after a gap
        }
        if ts >= self.last_ts {
            self.last_ts = ts;
        }

        // 2. Changes at ts: moves between nodes, path steps, ended processes.
        let mut next: HashMap<i32, Cur> = HashMap::with_capacity(states.len());
        let mut moves: Vec<(String, String)> = Vec::new();
        for s in states {
            let c = Cur { node: s.node.clone(), act: s.act };
            match self.cur.get(&s.pid) {
                Some(old) if old.node == c.node && old.act == c.act => {}
                old => {
                    if let Some(o) = old {
                        if o.node != c.node {
                            moves.push((o.node.clone(), c.node.clone()));
                        }
                    }
                    let ev = if s.itx { "idle in transaction".to_string() } else { s.ev.clone() };
                    self.paths.entry(s.pid).or_default().push_back(Step { ts, node: c.node.clone(), ev, act: c.act });
                    self.ended.remove(&s.pid);
                }
            }
            next.insert(s.pid, c);
        }
        for pid in self.cur.keys() {
            if !next.contains_key(pid) {
                self.ended.entry(*pid).or_insert(ts);
            }
        }
        self.cur = next;

        let mut now: HashMap<&str, u32> = HashMap::new();
        for c in self.cur.values().filter(|c| c.act) {
            *now.entry(c.node.as_str()).or_insert(0) += 1;
        }
        let now: Vec<(String, u32)> = now.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let b = self.bucket(ts);
        for m in moves {
            *b.moves.entry(m).or_insert(0) += 1;
        }
        for (n, k) in now {
            let p = b.peak.entry(n).or_insert(0);
            *p = (*p).max(k);
        }

        // 3. Paths: drop steps that ended before the path window; keep the step in effect then.
        let cut = ts - PATH_MS;
        for p in self.paths.values_mut() {
            while p.len() > 1 && p[1].ts <= cut {
                p.pop_front();
            }
        }
        let ended = &mut self.ended;
        self.paths.retain(|pid, _| ended.get(pid).is_none_or(|&t| t > cut));
        ended.retain(|_, t| *t > cut);
    }

    /// Aggregates over the last 10 s (or since sampling began, if shorter).
    pub fn snapshot(&self) -> NodeFlow {
        let ts = self.last_ts;
        let from = (ts - WINDOW_MS).max(self.first_ts);
        let span = (ts - from).max(1) as f64;
        let mut occ: HashMap<&str, f64> = HashMap::new();
        let mut peak: HashMap<&str, u32> = HashMap::new();
        let mut moves: HashMap<(&str, &str), u32> = HashMap::new();
        for b in self.buckets.iter().filter(|b| b.start + BUCKET_MS > from) {
            // The oldest bucket can reach back before the window: count its share in it.
            let f = if b.start < from { ((b.start + BUCKET_MS - from) as f64 / BUCKET_MS as f64).clamp(0.0, 1.0) } else { 1.0 };
            for (n, v) in &b.occ_ms {
                *occ.entry(n).or_insert(0.0) += v * f;
            }
            for (n, v) in &b.peak {
                let p = peak.entry(n).or_insert(0);
                *p = (*p).max(*v);
            }
            if b.start >= from {
                for ((a, c), k) in &b.moves {
                    *moves.entry((a, c)).or_insert(0) += k;
                }
            }
        }
        let mut now: HashMap<&str, u32> = HashMap::new();
        for c in self.cur.values().filter(|c| c.act) {
            *now.entry(c.node.as_str()).or_insert(0) += 1;
        }
        let mut ids: Vec<&str> = occ.keys().chain(peak.keys()).chain(now.keys()).copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let nodes = ids
            .into_iter()
            .map(|id| NodeAgg {
                id: id.to_string(),
                now: now.get(id).copied().unwrap_or(0),
                avg: round2(occ.get(id).copied().unwrap_or(0.0) / span),
                peak: peak.get(id).copied().unwrap_or(0).max(now.get(id).copied().unwrap_or(0)),
            })
            .filter(|n| n.now > 0 || n.peak > 0 || n.avg > 0.0)
            .collect();
        let secs = span / 1000.0;
        let mut moves: Vec<NodeMove> = moves
            .into_iter()
            .map(|((a, b), k)| NodeMove { a: a.to_string(), b: b.to_string(), count: k, per_s: round2(k as f64 / secs) })
            .collect();
        moves.sort_by(|x, y| y.count.cmp(&x.count).then_with(|| x.a.cmp(&y.a)).then_with(|| x.b.cmp(&y.b)));
        NodeFlow { ts_ms: ts, window_ms: (ts - from).max(0), nodes, moves }
    }

    /// One session's path over the last 30 s, oldest first; empty if unknown.
    pub fn path(&self, pid: i32) -> Vec<PathStep> {
        let Some(p) = self.paths.get(&pid) else { return vec![] };
        let cut = self.last_ts - PATH_MS;
        let end = self.ended.get(&pid).copied().unwrap_or(self.last_ts);
        p.iter()
            .enumerate()
            .map(|(i, s)| {
                let until = p.get(i + 1).map(|n| n.ts).unwrap_or(end);
                let from = s.ts.max(cut);
                PathStep {
                    ts_ms: from,
                    node: s.node.clone(),
                    ev: s.ev.clone(),
                    act: s.act,
                    dur_ms: (until - from).max(0),
                    since_before: s.ts < cut,
                }
            })
            .collect()
    }
}

fn round2(v: f64) -> f32 {
    ((v * 100.0).round() / 100.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(pid: i32, node: &str, act: bool) -> SessionState {
        SessionState {
            pid,
            app: "t".into(),
            kind: "client".into(),
            node: node.into(),
            ev: String::new(),
            act,
            itx: false,
            blk: vec![],
            q: None,
            ..Default::default()
        }
    }

    #[test]
    fn time_weighted_average_counts_and_moves() {
        let mut f = FlowAgg::new();
        // pid 1 on CPU for the whole 10 s; pid 2 waits on a row lock for 2 s, then idles.
        let t0 = 1_000_000;
        f.apply(t0, &[st(1, "q.exec", true), st(2, "cl.read", false)]);
        f.apply(t0 + 3_000, &[st(1, "q.exec", true), st(2, "c.row", true)]);
        f.apply(t0 + 5_000, &[st(1, "q.exec", true), st(2, "cl.read", false)]);
        f.apply(t0 + 10_000, &[st(1, "q.exec", true), st(2, "cl.read", false)]);
        let s = f.snapshot();
        assert_eq!(s.window_ms, 10_000);
        let n = |id: &str| s.nodes.iter().find(|n| n.id == id).cloned();
        let exec = n("q.exec").unwrap();
        assert_eq!((exec.now, exec.avg, exec.peak), (1, 1.0, 1));
        let row = n("c.row").unwrap();
        assert_eq!((row.now, row.avg, row.peak), (0, 0.2, 1));
        assert!(n("cl.read").is_none(), "idle sessions are not occupancy");
        let mv = |a: &str, b: &str| s.moves.iter().find(|m| m.a == a && m.b == b).map(|m| (m.count, m.per_s));
        assert_eq!(mv("cl.read", "c.row"), Some((1, 0.1)));
        assert_eq!(mv("c.row", "cl.read"), Some((1, 0.1)));
    }

    #[test]
    fn window_slides_and_gaps_are_not_integrated() {
        let mut f = FlowAgg::new();
        let t0 = 2_000_000;
        f.apply(t0, &[st(1, "s.read", true)]);
        f.apply(t0 + 4_000, &[st(1, "q.exec", true)]);
        for k in 1..=41 {
            f.apply(t0 + 4_000 + k * 250, &[st(1, "q.exec", true)]);
        }
        // last 10 s: 0 s in s.read (it ended 10.25 s ago), 10 s in q.exec
        let s = f.snapshot();
        assert_eq!(s.nodes.iter().find(|n| n.id == "q.exec").unwrap().avg, 1.0);
        assert!(s.nodes.iter().find(|n| n.id == "s.read").is_none_or(|n| n.avg == 0.0 && n.now == 0));
        assert!(s.moves.is_empty(), "the move happened before the window");
        // a 60 s gap restarts averaging
        f.apply(t0 + 74_000, &[st(1, "c.lw", true)]);
        f.apply(t0 + 75_000, &[st(1, "c.lw", true)]);
        let s = f.snapshot();
        assert_eq!(s.window_ms, 1_000);
        assert_eq!(s.nodes.iter().find(|n| n.id == "c.lw").unwrap().avg, 1.0);
    }

    #[test]
    fn paths_keep_thirty_seconds() {
        let mut f = FlowAgg::new();
        let t0 = 3_000_000;
        f.apply(t0, &[st(7, "cl.read", false)]);
        f.apply(t0 + 10_000, &[st(7, "q.exec", true)]);
        f.apply(t0 + 12_000, &[st(7, "c.row", true)]);
        f.apply(t0 + 40_000, &[st(7, "c.row", true)]);
        let p = f.path(7);
        let nodes: Vec<&str> = p.iter().map(|s| s.node.as_str()).collect();
        // cl.read ended at +10 s, before the window (+10 s .. +40 s): dropped
        assert_eq!(nodes, ["q.exec", "c.row"]);
        assert_eq!((p[0].ts_ms, p[0].dur_ms, p[0].since_before), (t0 + 10_000, 2_000, false));
        assert_eq!(p[1].dur_ms, 28_000);
        // the process ends; its path stays 30 s, then goes
        f.apply(t0 + 41_000, &[]);
        assert_eq!(f.path(7).last().unwrap().dur_ms, 29_000);
        f.apply(t0 + 72_000, &[]);
        assert!(f.path(7).is_empty());
    }
}
