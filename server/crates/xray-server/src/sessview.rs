//! Session analysis (the web's Session analysis view): activity on a timeline at any zoom, the
//! sessions of a period, and one session followed from its start to its end with its
//! statements and plans.
//!
//! Pro reads the stored session segments (kept `XRAY_RETENTION_SESSIONS_HOURS`) and, for spans
//! longer than [`SPAN_MAX_MS`], the rollups. Without storage the segments are rebuilt from the memory history it
//! keeps in memory.
//!
//!   GET /api/sessions/timeline?instance&from&to[&n][&bg=1]  activity by class, incidents, runs
//!   GET /api/sessions/list?instance&from&to[&bg=1]          the sessions of [from, to)
//!   GET /api/sessions/track?instance&pid&at                 the whole session of pid around `at`

use crate::collector::sessions::{Segment, SegmentLog};
use crate::state::Shared;
use crate::Inst;
use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Longest span read from session segments (longer ones use the rollups).
pub const SPAN_MAX_MS: i64 = 3 * 3_600_000;
const SEG_LIMIT: usize = 400_000;
/// Two segments of one pid further apart than this belong to different sessions.
const GAP_MS: i64 = 500;
/// How far around `at` a session is looked for.
const TRACK_REACH_MS: i64 = 24 * 3_600_000;
const STRIP: usize = 48;

/// What a process was doing: cpu, a wait type (lock, lwlock, io, ipc, client, …), itx (idle in
/// a transaction) or idle.
pub fn class_of(act: bool, itx: bool, ev: &str) -> &'static str {
    if !act {
        return if itx { "itx" } else { "idle" };
    }
    let Some((wt, _)) = ev.split_once(':') else { return "cpu" };
    match wt {
        "Lock" => "lock",
        "LWLock" => "lwlock",
        "IO" => "io",
        "IPC" => "ipc",
        "Client" => "client",
        "BufferPin" => "pin",
        "Timeout" => "timeout",
        "Activity" => "activity",
        _ => "other",
    }
}

fn err(code: StatusCode, e: impl std::fmt::Display) -> Response {
    (code, Json(json!({ "error": e.to_string() }))).into_response()
}

/// Segments overlapping [from, to) (of one pid, or all), sorted by pid then start. True when
/// the stored ones were cut at the limit.
fn segments(s: &Shared, pid: Option<i32>, from: i64, to: i64, now: i64) -> anyhow::Result<(Vec<Segment>, bool)> {
    let keep = |g: &Segment| pid.is_none_or(|p| g.st.pid == p) && g.start_ms < to && g.end_ms > from;
    let (mut out, more) = match s.pro_store() {
        Some(store) => {
            s.flush_segments()?;
            let (mut v, more) = store.lock().unwrap().segments_for(pid, from, to, SEG_LIMIT)?;
            v.extend(s.seglog.lock().unwrap().open_until(now).into_iter().filter(|g| keep(g)));
            (v, more)
        }
        None => {
            let frames = s.sessions.lock().unwrap().history();
            let mut log = SegmentLog::default();
            for f in &frames {
                log.apply(f);
            }
            let mut v = log.take_closed();
            v.extend(log.open_until(now));
            v.retain(|g| keep(g));
            (v, false)
        }
    };
    out.sort_by_key(|g| (g.st.pid, g.start_ms));
    Ok((out, more))
}

/// Long-running statements (with a plan) overlapping [from, to): (pid, start, end, hash, query_id).
fn runs(s: &Shared, pid: Option<i32>, from: i64, to: i64, now: i64) -> Vec<(i32, i64, i64, i64, i64)> {
    let mut v: Vec<(i32, i64, i64, i64, i64)> =
        s.plans.lock().unwrap().runs_between(pid, from, to).into_iter().map(|r| (r.pid, r.start_ms, r.end_ms.unwrap_or(now), r.hash, r.query_id)).collect();
    if let Some(store) = s.pro_store() {
        if let Ok(stored) = store.lock().unwrap().runs_between(pid, from, to, 5_000) {
            for r in stored {
                if !v.iter().any(|x| x.0 == r.pid && x.1 == r.start_ms) {
                    v.push((r.pid, r.start_ms, r.end_ms.unwrap_or(now), r.hash, r.query_id));
                }
            }
        }
    }
    v.sort_by_key(|r| r.1);
    v
}

/// The oldest time with session detail: Pro the session retention, Free the memory.
fn oldest(s: &Shared, now: i64) -> i64 {
    if let Some(m) = s.pro_store() {
        // The period limit, or later where the size limit trimmed.
        let p = now - crate::config::RET_SESSIONS_HOURS.get() * 3_600_000;
        let first = m.lock().unwrap().tier_span(crate::store::Tier::Sessions).ok().flatten().map(|x| x.0);
        first.map_or(p, |f| p.max(f))
    } else {
        now - crate::state::memory_ms()
    }
}

#[derive(Deserialize)]
pub struct Range {
    from: i64,
    to: i64,
    n: Option<usize>,
    bg: Option<u8>,
}

fn client_only(q: &Range) -> bool {
    q.bg.unwrap_or(0) == 0
}

/// X-Ray's own connections (application_name pg_xray…) are not the customer's sessions.
fn ours(g: &Segment) -> bool {
    g.st.app.starts_with(crate::collector::pgconn::MONITOR_APP)
}

/// Activity over [from, to) in about `n` buckets: average sessions per class, from segments
/// (span up to SPAN_MAX_MS, or Free) or from the rollups (Pro, longer spans).
pub async fn timeline(Inst(s): Inst, Query(q): Query<Range>) -> Response {
    if q.to <= q.from {
        return err(StatusCode::BAD_REQUEST, "empty period");
    }
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let now = crate::current_unix_ms();
        let (from, to) = (q.from, q.to.min(now + 60_000));
        let span = (to - from).max(1);
        let n = q.n.unwrap_or(600).clamp(10, 1_500);
        let incidents: Vec<Value> = s
            .incidents_between(from, to)
            .iter()
            .map(|i| json!({ "start_ms": i.start_ms, "end_ms": i.end_ms.unwrap_or(i.last_ms), "class": i.class, "label": i.label, "open": i.end_ms.is_none() }))
            .collect();
        let base = json!({ "now_ms": now, "oldest_ms": oldest(&s, now), "sample_ms": crate::config::POLL_MS.get(), "pro": s.pro_store().is_some() });
        if span > SPAN_MAX_MS && s.pro_store().is_some() {
            let pts = s.report_timeline(from, to)?;
            let mut series: BTreeMap<String, Vec<f32>> = BTreeMap::new();
            for (i, p) in pts.iter().enumerate() {
                for (c, v) in &p.classes {
                    series.entry(c.clone()).or_insert_with(|| vec![0.0; pts.len()])[i] = *v;
                }
            }
            let ts: Vec<i64> = pts.iter().map(|p| p.ts_ms).collect();
            let mut v = json!({ "res": "rollup", "from": from, "to": to, "ts": ts, "series": series, "incidents": incidents, "runs": [] });
            merge(&mut v, base);
            return Ok(v);
        }
        let step = (span / n as i64).max(50);
        let nb = ((span + step - 1) / step) as usize;
        let (segs, partial) = segments(&s, None, from, to, now)?;
        let mut series: BTreeMap<&'static str, Vec<f32>> = BTreeMap::new();
        for g in &segs {
            if ours(g) || (client_only(&q) && g.st.kind != "client") {
                continue;
            }
            let c = class_of(g.st.act, g.st.itx, &g.st.ev);
            if c == "idle" {
                continue;
            }
            let (a, b) = (g.start_ms.max(from), g.end_ms.min(to));
            if b <= a {
                continue;
            }
            let row = series.entry(c).or_insert_with(|| vec![0.0; nb]);
            let mut i = ((a - from) / step) as usize;
            while i < nb {
                let (ba, bb) = (from + i as i64 * step, from + (i as i64 + 1) * step);
                if ba >= b {
                    break;
                }
                row[i] += (b.min(bb) - a.max(ba)) as f32 / step as f32;
                i += 1;
            }
        }
        let ts: Vec<i64> = (0..nb).map(|i| from + i as i64 * step).collect();
        let runs: Vec<Value> = runs(&s, None, from, to, now).into_iter().take(3_000).map(|r| json!([r.0, r.1, r.2])).collect();
        let mut v = json!({ "res": "seg", "from": from, "to": to, "step_ms": step, "ts": ts, "series": series, "incidents": incidents, "runs": runs, "partial": partial });
        merge(&mut v, base);
        Ok(v)
    })
    .await;
    match out {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn merge(v: &mut Value, extra: Value) {
    if let (Some(o), Value::Object(e)) = (v.as_object_mut(), extra) {
        o.extend(e);
    }
}

/// One session (a pid's contiguous segments) as listed for a period.
#[derive(Default)]
struct Row {
    pid: i32,
    app: String,
    kind: String,
    first_ms: i64,
    last_ms: i64,
    act_ms: i64,
    itx_ms: i64,
    idle_ms: i64,
    blocked_ms: i64,
    waits: BTreeMap<&'static str, i64>,
    queries: usize,
    top_q: Option<(i64, String)>,
    strip_cls: Vec<HashMap<&'static str, i64>>,
}

/// Splits pid-sorted segments into sessions.
fn sessions_of(segs: &[Segment]) -> Vec<&[Segment]> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=segs.len() {
        let split = i == segs.len() || segs[i].st.pid != segs[i - 1].st.pid || segs[i].start_ms > segs[i - 1].end_ms + GAP_MS;
        if split {
            out.push(&segs[start..i]);
            start = i;
        }
    }
    out
}

/// The sessions active, or present, in [from, to): time per state, waits, statements.
pub async fn list(Inst(s): Inst, Query(q): Query<Range>) -> Response {
    if q.to <= q.from {
        return err(StatusCode::BAD_REQUEST, "empty period");
    }
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let now = crate::current_unix_ms();
        let to = q.to.min(now + 60_000);
        let from = q.from.max(to - SPAN_MAX_MS);
        let span = (to - from).max(1);
        let (segs, partial) = segments(&s, None, from, to, now)?;
        let cell = (span as f64 / STRIP as f64).max(1.0);
        // Who blocked whom (lock waits): time others spent waiting for each pid.
        let mut blocking: HashMap<i32, i64> = HashMap::new();
        for g in &segs {
            let d = g.end_ms.min(to) - g.start_ms.max(from);
            for b in &g.st.blk {
                *blocking.entry(*b).or_default() += d.max(0);
            }
        }
        let run_list = runs(&s, None, from, to, now);
        let mut rows: Vec<Value> = Vec::new();
        for ss in sessions_of(&segs) {
            let first = &ss[0];
            if ss.iter().any(ours) || (client_only(&q) && first.st.kind != "client") {
                continue;
            }
            let mut r = Row {
                pid: first.st.pid,
                kind: first.st.kind.clone(),
                first_ms: first.start_ms,
                last_ms: ss[ss.len() - 1].end_ms,
                strip_cls: vec![HashMap::new(); STRIP],
                ..Default::default()
            };
            let mut prev_q: Option<&str> = None;
            let mut cur_q_ms = 0i64;
            for g in ss {
                if !g.st.app.is_empty() {
                    r.app = g.st.app.clone();
                }
                let (a, b) = (g.start_ms.max(from), g.end_ms.min(to));
                let d = (b - a).max(0);
                let c = class_of(g.st.act, g.st.itx, &g.st.ev);
                match c {
                    "idle" => r.idle_ms += d,
                    "itx" => r.itx_ms += d,
                    _ => {
                        r.act_ms += d;
                        *r.waits.entry(c).or_default() += d;
                    }
                }
                if !g.st.blk.is_empty() {
                    r.blocked_ms += d;
                }
                // A statement: active with a new text, or active again after not being.
                let q_now = if g.st.act { g.st.q.as_deref() } else { None };
                if g.st.act && (prev_q.is_none() || q_now != prev_q) {
                    if b > a {
                        r.queries += 1;
                    }
                    cur_q_ms = 0;
                }
                if g.st.act {
                    cur_q_ms += d;
                    if let Some(t) = q_now {
                        if r.top_q.as_ref().is_none_or(|(ms, _)| cur_q_ms > *ms) {
                            r.top_q = Some((cur_q_ms, t.chars().take(300).collect()));
                        }
                    }
                }
                prev_q = if g.st.act { q_now.or(Some("")) } else { None };
                if d > 0 {
                    let mut i = (((a - from) as f64) / cell) as usize;
                    while i < STRIP {
                        let (ca, cb) = (from + (i as f64 * cell) as i64, from + ((i + 1) as f64 * cell) as i64);
                        if ca >= b {
                            break;
                        }
                        *r.strip_cls[i].entry(c).or_default() += b.min(cb) - a.max(ca);
                        i += 1;
                    }
                }
            }
            let strip: String = r
                .strip_cls
                .iter()
                .map(|m| match m.iter().max_by_key(|(_, v)| **v).map(|(k, _)| *k) {
                    None => '.',
                    Some(k) => strip_char(k),
                })
                .collect();
            let plans = run_list.iter().filter(|x| x.0 == r.pid && x.2 >= r.first_ms && x.1 <= r.last_ms).count();
            let top_wait = r.waits.iter().max_by_key(|(_, v)| **v).map(|(k, _)| *k);
            let who = ss.iter().find(|g| !g.st.db.is_empty() || !g.st.usr.is_empty()).map(|g| &g.st);
            rows.push(json!({
                "pid": r.pid, "app": r.app, "kind": r.kind,
                "db": who.map(|w| w.db.as_str()).unwrap_or(""), "usr": who.map(|w| w.usr.as_str()).unwrap_or(""), "addr": who.map(|w| w.addr.as_str()).unwrap_or(""),
                "first_ms": r.first_ms, "last_ms": r.last_ms, "alive": r.last_ms >= now - 2_000,
                "act_ms": r.act_ms, "itx_ms": r.itx_ms, "idle_ms": r.idle_ms, "blocked_ms": r.blocked_ms,
                "blocking_ms": blocking.get(&r.pid).copied().unwrap_or(0),
                "waits": r.waits, "top_wait": top_wait, "queries": r.queries, "plans": plans,
                "q": r.top_q.map(|x| x.1), "strip": strip,
            }));
        }
        rows.sort_by_key(|v| std::cmp::Reverse(v["act_ms"].as_i64().unwrap_or(0) + v["itx_ms"].as_i64().unwrap_or(0) / 4));
        Ok(json!({ "from": from, "to": to, "now_ms": now, "oldest_ms": oldest(&s, now), "partial": partial, "sessions": rows }))
    })
    .await;
    match out {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// One letter per class for the list's activity strip (the web maps them to colours).
fn strip_char(c: &str) -> char {
    match c {
        "idle" => 'i',
        "itx" => 't',
        "cpu" => 'c',
        "io" => 'o',
        "lock" => 'l',
        "lwlock" => 'w',
        "ipc" => 'p',
        "client" => 'n',
        _ => 'x',
    }
}

#[derive(Deserialize)]
pub struct TrackQ {
    pid: i32,
    at: i64,
}

/// The session of `pid` that `at` falls in (or the nearest), from its first segment to its last.
pub async fn track(Inst(s): Inst, Query(q): Query<TrackQ>) -> Response {
    let s: Arc<Shared> = s;
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Option<Value>> {
        let now = crate::current_unix_ms();
        let (segs, truncated) = segments(&s, Some(q.pid), q.at - TRACK_REACH_MS, q.at + TRACK_REACH_MS, now)?;
        let Some(ss) = sessions_of(&segs).into_iter().min_by_key(|ss| {
            let (a, b) = (ss[0].start_ms, ss[ss.len() - 1].end_ms);
            if q.at < a {
                a - q.at
            } else if q.at > b {
                q.at - b
            } else {
                0
            }
        }) else {
            return Ok(None);
        };
        let (start, end) = (ss[0].start_ms, ss[ss.len() - 1].end_ms);
        let mut texts: Vec<String> = Vec::new();
        let mut idx: HashMap<String, usize> = HashMap::new();
        let mut app = String::new();
        let rows: Vec<Value> = ss
            .iter()
            .map(|g| {
                if !g.st.app.is_empty() {
                    app = g.st.app.clone();
                }
                let qi = g.st.q.as_ref().map(|t| {
                    *idx.entry(t.clone()).or_insert_with(|| {
                        texts.push(t.clone());
                        texts.len() - 1
                    })
                });
                json!([g.start_ms, g.end_ms, class_of(g.st.act, g.st.itx, &g.st.ev), g.st.ev, g.st.node, g.st.act, g.st.itx, g.st.blk, qi])
            })
            .collect();
        // Who waited for this session meanwhile.
        let blocked: Vec<Value> = {
            let (others, _) = segments(&s, None, start, end, now)?;
            others
                .iter()
                .filter(|g| g.st.blk.contains(&q.pid))
                .take(2_000)
                .map(|g| json!([g.start_ms.max(start), g.end_ms.min(end), g.st.pid]))
                .collect()
        };
        let runs: Vec<Value> = runs(&s, Some(q.pid), start, end, now)
            .into_iter()
            .map(|r| json!({ "start_ms": r.1, "end_ms": r.2, "hash": r.3.to_string(), "query_id": r.4.to_string() }))
            .collect();
        Ok(Some(json!({
            "pid": q.pid, "app": app, "kind": ss[0].st.kind, "start_ms": start, "end_ms": end,
            "db": ss.iter().find(|g| !g.st.db.is_empty()).map(|g| g.st.db.clone()).unwrap_or_default(),
            "usr": ss.iter().find(|g| !g.st.usr.is_empty()).map(|g| g.st.usr.clone()).unwrap_or_default(),
            "addr": ss.iter().find(|g| !g.st.addr.is_empty()).map(|g| g.st.addr.clone()).unwrap_or_default(),
            "alive": end >= now - 2_000, "truncated": truncated, "now_ms": now,
            "sample_ms": crate::config::POLL_MS.get(), "pro": s.pro_store().is_some(),
            "segs": rows, "texts": texts, "blocked": blocked, "runs": runs,
        })))
    })
    .await;
    match out {
        Ok(Ok(Some(v))) => Json(v).into_response(),
        Ok(Ok(None)) => err(StatusCode::NOT_FOUND, "no such session"),
        Ok(Err(e)) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_protocol::SessionState;

    fn seg(pid: i32, a: i64, b: i64) -> Segment {
        Segment {
            start_ms: a,
            end_ms: b,
            st: SessionState { pid, app: "app".into(), kind: "client".into(), node: "q.exec".into(), ev: String::new(), act: true, itx: false, blk: vec![], q: None, ..Default::default() },
        }
    }

    #[test]
    fn classes_of_states() {
        assert_eq!(class_of(false, false, ""), "idle");
        assert_eq!(class_of(false, true, "Client:ClientRead"), "itx");
        assert_eq!(class_of(true, false, ""), "cpu");
        assert_eq!(class_of(true, false, "parsing"), "cpu");
        assert_eq!(class_of(true, false, "Lock:transactionid"), "lock");
        assert_eq!(class_of(true, false, "IO:DataFileRead"), "io");
    }

    #[test]
    fn a_reused_pid_is_another_session() {
        let segs = vec![seg(1, 0, 100), seg(1, 100, 300), seg(1, 5_000, 6_000), seg(2, 0, 50)];
        let ss = sessions_of(&segs);
        assert_eq!(ss.iter().map(|s| s.len()).collect::<Vec<_>>(), vec![2, 1, 1]);
        assert!(sessions_of(&[]).is_empty());
    }
}
