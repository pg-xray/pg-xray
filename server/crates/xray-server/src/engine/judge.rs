//! Judgment engine: which part of PostgreSQL the time goes to.
//!
//! The previous score model weighted absolute metric values. A busy but healthy metric (full page
//! writes right after a checkpoint) could outrank the place sessions actually waited. Here the
//! ranking comes from where sessions spend their time:
//!
//! 1. DB time = average active sessions (AAS) over the window, split by wait class:
//!    on CPU, data file I/O, temporary files, WAL, synchronous replication, heavyweight locks,
//!    LWLocks, buffer pins, and every other wait of a working session (with the extension).
//!    Sessions waiting for their client, and deliberate pauses (pg_sleep), are not DB time.
//! 2. The class with the largest share is the bottleneck, if the database is loaded enough for it
//!    to matter (DB time ≥ half the cores, or one wait class ≥ 1 session) and the share is ≥ 40 %.
//! 3. Other metrics do not rank zones. They are evidence: compared with a baseline learned from
//!    this server (exponentially weighted mean and variance, ~30 min memory), the unusual ones
//!    explain why (evictions and temp files behind I/O waits, checkpoints behind WAL waits).
//!
//! Zone scores for the screen: the zone's AAS relative to the cores (100 = one session per core
//! waiting there). Memory scores from temporary-file waits and its evidence; maintenance and
//! ingress have no wait class of their own and score from evidence, capped at half the top
//! wait-backed zone.

use crate::lang::t;
use crate::tf;
use crate::criteria::Eff;
use serde::{Deserialize, Serialize};
use xray_protocol::{ClassShare, Evidence, MetricId, PgCaps, Reason, Verdict, ZoneId, METRIC_DIM};

/// Baseline memory (time constant) and how long to learn before using it.
const TAU_MS: f64 = 30.0 * 60_000.0;
const WARMUP_MS: i64 = 10 * 60_000;
const Z_EVIDENCE: f32 = 3.0;

/// Labels come from lang: class.<key>.
struct Class {
    key: &'static str,
    zone: ZoneId,
    metric: MetricId,
}

const CLASSES: [Class; 9] = [
    Class { key: "cpu", zone: ZoneId::Compute, metric: MetricId::CpuActiveRunning },
    Class { key: "io", zone: ZoneId::StorageIo, metric: MetricId::WaitDataFileIo },
    Class { key: "temp", zone: ZoneId::Memory, metric: MetricId::WaitTempIo },
    Class { key: "wal", zone: ZoneId::DurabilityHa, metric: MetricId::WaitWalSync },
    Class { key: "sync_rep", zone: ZoneId::DurabilityHa, metric: MetricId::WaitSyncRep },
    Class { key: "lock", zone: ZoneId::Concurrency, metric: MetricId::WaitLock },
    Class { key: "lwlock", zone: ZoneId::Concurrency, metric: MetricId::WaitLwLock },
    Class { key: "buffer_pin", zone: ZoneId::Concurrency, metric: MetricId::WaitBufferPin },
    Class { key: "other", zone: ZoneId::Compute, metric: MetricId::WaitOther },
];

/// Signals checked against the baseline. `floor` is the smallest value worth mentioning, so a
/// quiet server's noise (2 evictions/s against a baseline of 0) is not reported.
/// Labels come from lang: signal.<key>.
struct Signal {
    metric: MetricId,
    key: &'static str,
    zone: ZoneId,
    floor: f32,
    unit: &'static str,
}

const SIGNALS: [Signal; 15] = [
    Signal { metric: MetricId::BufferEvictions, key: "buffer_evictions", zone: ZoneId::Memory, floor: 500.0, unit: "/s" },
    Signal { metric: MetricId::TempBytes, key: "temp_bytes", zone: ZoneId::Memory, floor: 1e6, unit: "B/s" },
    Signal { metric: MetricId::TempFilesBytes, key: "temp_files_now", zone: ZoneId::Memory, floor: 1e7, unit: "B" },
    Signal { metric: MetricId::SlruMiss, key: "slru_miss", zone: ZoneId::Memory, floor: 50.0, unit: "/s" },
    Signal { metric: MetricId::IoReadBytes, key: "io_read", zone: ZoneId::StorageIo, floor: 5e6, unit: "B/s" },
    Signal { metric: MetricId::IoWriteBytes, key: "io_write", zone: ZoneId::StorageIo, floor: 5e6, unit: "B/s" },
    Signal { metric: MetricId::WalBytes, key: "wal_bytes", zone: ZoneId::DurabilityHa, floor: 1e6, unit: "B/s" },
    Signal { metric: MetricId::WalFpi, key: "wal_fpi", zone: ZoneId::DurabilityHa, floor: 50.0, unit: "/s" },
    Signal { metric: MetricId::WalBuffersFull, key: "wal_buffers_full", zone: ZoneId::DurabilityHa, floor: 1.0, unit: "/s" },
    Signal { metric: MetricId::ReplLagBytes, key: "repl_lag", zone: ZoneId::DurabilityHa, floor: 1.6e7, unit: "B" },
    Signal { metric: MetricId::PlanTimeMs, key: "plan_time", zone: ZoneId::Compute, floor: 50.0, unit: "ms/s" },
    Signal { metric: MetricId::ParseTimeMs, key: "parse_time", zone: ZoneId::Compute, floor: 50.0, unit: "ms/s" },
    Signal { metric: MetricId::PgssJitTimeMs, key: "jit_time", zone: ZoneId::Compute, floor: 50.0, unit: "ms/s" },
    Signal { metric: MetricId::VacuumTimeMs, key: "vacuum_time", zone: ZoneId::Maintenance, floor: 500.0, unit: "ms/s" },
    Signal { metric: MetricId::BgwriterMaxWritten, key: "bgwriter_max", zone: ZoneId::Maintenance, floor: 1.0, unit: "/s" },
];

/// A gap longer than this (collector down, learning paused) is skipped, not learned as one step.
const GAP_MS: i64 = 10 * 60_000;
/// The smallest usual level a wait class is compared against, in sessions.
const USUAL_FLOOR: f32 = 0.25;
const EVICT_FLOOR: f32 = 500.0;

/// Exponentially weighted mean and variance of every metric, in time (not frames).
/// Kept on disk (baseline/<instance>.json) so a restart does not forget what is usual.
#[derive(Clone, Serialize, Deserialize)]
pub struct Baseline {
    mean: Vec<f64>,
    var: Vec<f64>,
    first_ms: Option<i64>,
    last_ms: i64,
}

impl Default for Baseline {
    fn default() -> Self {
        Self { mean: vec![0.0; METRIC_DIM], var: vec![0.0; METRIC_DIM], first_ms: None, last_ms: 0 }
    }
}

impl Baseline {
    pub fn update(&mut self, ts_ms: i64, v: &[f32]) {
        let Some(_) = self.first_ms else {
            self.first_ms = Some(ts_ms);
            self.last_ms = ts_ms;
            for (m, &x) in self.mean.iter_mut().zip(v) {
                *m = x as f64;
            }
            return;
        };
        let dt = (ts_ms - self.last_ms).max(0);
        self.last_ms = ts_ms;
        if dt > GAP_MS {
            return;
        }
        let dt = dt as f64;
        let a = 1.0 - (-dt / TAU_MS).exp();
        for (i, x) in v.iter().take(METRIC_DIM).enumerate() {
            let x = *x as f64;
            let d = x - self.mean[i];
            self.mean[i] += a * d;
            self.var[i] = (1.0 - a) * (self.var[i] + a * d * d);
        }
    }

    /// Time passes without learning (an incident: the bottleneck must not become the usual).
    pub fn skip(&mut self, ts_ms: i64) {
        if self.first_ms.is_some() {
            self.last_ms = ts_ms;
        }
    }

    /// A saved baseline, if it fits this build's metrics.
    pub fn valid(&self) -> bool {
        self.mean.len() == METRIC_DIM && self.var.len() == METRIC_DIM
    }

    pub fn last_ms(&self) -> i64 {
        self.last_ms
    }

    pub fn ready(&self) -> bool {
        self.first_ms.is_some_and(|f| self.last_ms - f >= WARMUP_MS)
    }

    /// (mean, std) once learned.
    fn get(&self, m: MetricId) -> Option<(f32, f32)> {
        self.ready().then(|| (self.mean[m as usize] as f32, self.var[m as usize].sqrt() as f32))
    }
}

pub struct Judgment {
    pub verdict: Verdict,
    /// Zone scores 0–100 derived from DB time (and evidence for memory/maintenance).
    pub zone_scores: Vec<(ZoneId, f32)>,
}

pub fn judge(avg: &[f32], caps: &PgCaps, base: &Baseline, eff: &Eff, frames: usize) -> Judgment {
    let cores = caps.vcpu_cores.max(1.0);
    if frames == 0 {
        return Judgment {
            verdict: Verdict {
                state: "no_data".into(),
                primary_zone: None,
                primary_class: None,
                headline: t("verdict.headline.no_data").into(),
                db_time_aas: 0.0,
                cpu_cores: cores,
                load_pct: 0.0,
                classes: vec![],
                evidence: vec![],
                level: 0,
                reasons: vec![],
            },
            zone_scores: vec![],
        };
    }

    let val = |m: MetricId| avg.get(m as usize).copied().unwrap_or(0.0).max(0.0);
    let db_time: f32 = CLASSES.iter().map(|c| val(c.metric)).sum();
    let mut classes: Vec<ClassShare> = CLASSES
        .iter()
        .map(|c| ClassShare {
            class: c.key.into(),
            label: t(&format!("class.{}", c.key)).into(),
            zone: c.zone,
            aas: val(c.metric),
            share: if db_time > 0.0 { val(c.metric) / db_time } else { 0.0 },
        })
        .collect();
    classes.sort_by(|a, b| b.aas.total_cmp(&a.aas));
    let load_pct = db_time / cores * 100.0;

    // Evidence: unusual against the baseline, plus rule-based signals that need no baseline.
    let mut evidence = Vec::new();
    for s in &SIGNALS {
        let v = val(s.metric);
        if v < s.floor {
            continue;
        }
        if let Some((mean, std)) = base.get(s.metric) {
            let z = (v - mean) / std.max(mean * 0.1).max(s.floor * 0.1);
            if z >= Z_EVIDENCE {
                evidence.push(Evidence {
                    ratio: Some(v / mean.max(s.floor)),
                    metric: s.key.into(),
                    label: t(&format!("signal.{}", s.key)).into(),
                    zone: s.zone,
                    value: v,
                    baseline: Some(mean),
                    z,
                    note: tf!("evidence.vs_usual", what = t(&format!("signal.{}", s.key)), now = fmt(v, s.unit), usual = fmt(mean, s.unit)),
                });
            }
        }
    }
    let idle_tx = val(MetricId::ConnIdleInTx);
    if idle_tx >= 1.0 {
        evidence.push(Evidence {
                ratio: None,
            metric: "idle_in_tx".into(),
            label: t("evidence.idle_in_tx.label").into(),
            zone: ZoneId::Ingress,
            value: idle_tx,
            baseline: base.get(MetricId::ConnIdleInTx).map(|x| x.0),
            z: 3.0 + idle_tx.min(20.0) / 2.0,
            note: tf!("evidence.idle_in_tx.note", n = format!("{idle_tx:.1}")),
        });
    }
    let ckpt_req = val(MetricId::CheckpointReq);
    if ckpt_req > 0.0 {
        evidence.push(Evidence {
                ratio: None,
            metric: "checkpoint_req".into(),
            label: t("evidence.checkpoint_req.label").into(),
            zone: ZoneId::Maintenance,
            value: ckpt_req,
            baseline: None,
            z: 4.0,
            note: t("evidence.checkpoint_req.note").into(),
        });
    }
    if val(MetricId::ArchiveFailedCount) > 0.0 || val(MetricId::ArchiveReadyCount) >= 10.0 {
        evidence.push(Evidence {
                ratio: None,
            metric: "archive".into(),
            label: t("evidence.archive.label").into(),
            zone: ZoneId::DurabilityHa,
            value: val(MetricId::ArchiveReadyCount),
            baseline: None,
            z: 5.0,
            note: tf!(
                "evidence.archive.note",
                ready = format!("{:.0}", val(MetricId::ArchiveReadyCount)),
                failed = format!("{:.2}", val(MetricId::ArchiveFailedCount))
            ),
        });
    }
    // The database host (from the extension; zeros when unknown).
    let runq = val(MetricId::OsRunQueue);
    let busy = val(MetricId::OsCpuBusyMs) / 1000.0 / cores;
    // Measured per process (the extension, on kernels with scheduler statistics): time PostgreSQL
    // processes were runnable but had no CPU, and CPU they used.
    let cpu_wait = val(MetricId::ProcCpuWaitMs) / 1000.0;
    let pg_cpu = val(MetricId::ProcCpuMs) / 1000.0;
    if cpu_wait >= 0.5 && cpu_wait >= 0.1 * cores {
        evidence.push(Evidence {
                ratio: None,
            metric: "cpu_wait".into(),
            label: t("evidence.cpu_wait.label").into(),
            zone: ZoneId::Compute,
            value: cpu_wait,
            baseline: base.get(MetricId::ProcCpuWaitMs).map(|x| x.0 / 1000.0),
            z: 3.5 + (cpu_wait / cores * 2.0).min(4.0),
            note: tf!(
                "evidence.cpu_wait.note",
                wait = format!("{cpu_wait:.1}"),
                used = format!("{pg_cpu:.1}"),
                cores = format!("{cores:.0}")
            ),
        });
    } else if runq > cores && runq >= 1.0 {
        evidence.push(Evidence {
                ratio: None,
            metric: "cpu_queue".into(),
            label: t("evidence.cpu_queue.label").into(),
            zone: ZoneId::Compute,
            value: runq,
            baseline: base.get(MetricId::OsRunQueue).map(|x| x.0),
            z: 3.0 + (runq / cores).min(4.0),
            note: tf!(
                "evidence.cpu_queue.note",
                runq = format!("{runq:.1}"),
                cores = format!("{cores:.0}"),
                busy = format!("{:.0}", busy * 100.0)
            ),
        });
    } else if busy >= 0.9 {
        evidence.push(Evidence {
                ratio: None,
            metric: "cpu_busy".into(),
            label: t("evidence.cpu_busy.label").into(),
            zone: ZoneId::Compute,
            value: busy * 100.0,
            baseline: None,
            z: 3.0,
            note: tf!("evidence.cpu_busy.note", busy = format!("{:.0}", busy * 100.0)),
        });
    }
    let iowait = val(MetricId::OsCpuIowaitMs) / 1000.0 / cores;
    let blocked = val(MetricId::OsBlocked);
    if iowait >= 0.2 || blocked >= cores.max(2.0) {
        evidence.push(Evidence {
                ratio: None,
            metric: "iowait".into(),
            label: t("evidence.iowait.label").into(),
            zone: ZoneId::StorageIo,
            value: iowait * 100.0,
            baseline: None,
            z: 3.0 + (iowait * 10.0).min(4.0),
            note: tf!("evidence.iowait.note", pct = format!("{:.0}", iowait * 100.0), blocked = format!("{blocked:.1}")),
        });
    }
    evidence.sort_by(|a, b| b.z.total_cmp(&a.z));

    // Criteria (criteria.rs): CPU against the vCPUs; every wait class by its own sessions and how
    // many times its usual level; evictions and the archiver against their own measures.
    let mut reasons: Vec<Reason> = Vec::new();
    let lim = |k: &str, l: u8| if l >= 2 { eff.crit(k) } else { eff.warn(k) };
    let cpu_pct = val(MetricId::CpuActiveRunning) / cores * 100.0;
    let l = eff.level("cpu_pct", cpu_pct as f64);
    if l > 0 {
        reasons.push(Reason {
            key: "cpu_pct".into(),
            class: Some("cpu".into()),
            level: l,
            value: cpu_pct,
            limit: lim("cpu_pct", l),
            note: tf!("criteria.r_cpu", pct = format!("{cpu_pct:.0}"), lim = format!("{:.0}", lim("cpu_pct", l)), cores = format!("{cores:.0}")),
        });
    }
    for c in CLASSES.iter().filter(|c| c.key != "cpu") {
        let aas = val(c.metric);
        // How many times the usual (None while the baseline is learned: sessions alone decide).
        let ratio = base.get(c.metric).map(|(mean, _)| aas / mean.max(USUAL_FLOOR));
        let holds = |l: u8| aas >= lim("wait_sessions", l) && ratio.is_none_or(|r| r >= lim("wait_ratio", l));
        let l = if holds(2) { 2 } else if holds(1) { 1 } else { 0 };
        if l > 0 {
            let label = t(&format!("class.{}", c.key));
            reasons.push(Reason {
                key: "wait_sessions".into(),
                class: Some(c.key.into()),
                level: l,
                value: aas,
                limit: lim("wait_sessions", l),
                note: match ratio {
                    Some(r) => tf!("criteria.r_wait", class = label, aas = format!("{aas:.1}"), x = format!("{r:.1}")),
                    None => tf!("criteria.r_wait_new", class = label, aas = format!("{aas:.1}")),
                },
            });
        }
    }
    let ev = val(MetricId::BufferEvictions);
    if let (true, Some((mean, _))) = (ev >= EVICT_FLOOR, base.get(MetricId::BufferEvictions)) {
        let r = ev / mean.max(EVICT_FLOOR);
        // A symptom (memory pressure), never critical on its own.
        let l = eff.level("evict_ratio", r as f64).min(1);
        if l > 0 {
            reasons.push(Reason {
                key: "evict_ratio".into(),
                class: None,
                level: l,
                value: r,
                limit: eff.warn("evict_ratio"),
                note: tf!("criteria.r_evict", n = format!("{ev:.0}"), x = format!("{r:.1}")),
            });
        }
    }
    let (ready, failed) = (val(MetricId::ArchiveReadyCount), val(MetricId::ArchiveFailedCount));
    let l = if failed > 0.0 { 2 } else { eff.level("archive_ready", ready as f64) };
    if l > 0 {
        reasons.push(Reason {
            key: "archive_ready".into(),
            class: None,
            level: l,
            value: ready,
            limit: if failed > 0.0 { 0.0 } else { lim("archive_ready", l) },
            note: if failed > 0.0 { t("criteria.r_archive_failed").into() } else { tf!("criteria.r_archive", n = format!("{ready:.0}")) },
        });
    }
    reasons.sort_by(|a, b| b.level.cmp(&a.level));
    let level = reasons.iter().map(|r| r.level).max().unwrap_or(0);
    let class_level = |c: &ClassShare| reasons.iter().filter(|r| r.class.as_deref() == Some(c.class.as_str())).map(|r| r.level).max().unwrap_or(0);

    // State and headline: the bottleneck is a class over its criteria holding ≥ 40 % of DB time.
    let top = &classes[0];
    let hot = classes.iter().fold(None::<(u8, &ClassShare)>, |m, c| {
        let l = class_level(c);
        if l > 0 && m.is_none_or(|(ml, _)| l > ml) {
            Some((l, c))
        } else {
            m
        }
    });
    let (state, primary) = if db_time < 0.05 {
        ("idle", None)
    } else if class_level(top) > 0 && top.share >= 0.4 {
        ("bottleneck", Some(top))
    } else if let Some((_, c)) = hot {
        ("busy", Some(c))
    } else {
        ("ok", None)
    };
    let headline = match (state, primary) {
        ("idle", _) => t("verdict.headline.idle").to_string(),
        ("ok", _) => {
            tf!("verdict.headline.ok", db_time = format!("{db_time:.1}"), cores = format!("{cores:.0}"), load = format!("{load_pct:.0}"))
        }
        (_, Some(c)) => {
            let why = explain(&c.class, &evidence);
            let what = if c.class == "cpu" {
                tf!(
                    "verdict.what.cpu",
                    share = format!("{:.0}", c.share * 100.0),
                    aas = format!("{:.1}", c.aas),
                    cores = format!("{cores:.0}")
                )
            } else {
                tf!("verdict.what.wait", class = c.label, share = format!("{:.0}", c.share * 100.0), aas = format!("{:.1}", c.aas))
            };
            let lead = t(if state == "bottleneck" { "verdict.lead.bottleneck" } else { "verdict.lead.busy" });
            match why {
                Some(w) => tf!("verdict.headline.with_why", lead = lead, what = what, why = w),
                None => tf!("verdict.headline.plain", lead = lead, what = what),
            }
        }
        _ => String::new(),
    };

    // Zone scores.
    let mut zone_aas: Vec<(ZoneId, f32)> = Vec::new();
    for c in &classes {
        match zone_aas.iter_mut().find(|(z, _)| *z == c.zone) {
            Some((_, a)) => *a += c.aas,
            None => zone_aas.push((c.zone, c.aas)),
        }
    }
    let mut zone_scores: Vec<(ZoneId, f32)> = zone_aas.into_iter().map(|(z, a)| (z, (a / cores * 100.0).min(100.0))).collect();
    // Evidence alone never ranks a zone near the one sessions wait in.
    let cap = (zone_scores.iter().map(|x| x.1).fold(0.0f32, f32::max) * 0.5).max(25.0);
    for z in [ZoneId::Memory, ZoneId::Maintenance, ZoneId::Ingress] {
        let ev = evidence.iter().filter(|e| e.zone == z).map(|e| e.z).fold(0.0f32, f32::max);
        let s = if ev > 0.0 { (ev * 8.0).min(cap) } else { 0.0 };
        match zone_scores.iter_mut().find(|x| x.0 == z) {
            // Memory also has a wait class (temporary files): keep the larger of the two.
            Some(x) => x.1 = x.1.max(s),
            None => zone_scores.push((z, s)),
        }
    }

    Judgment {
        verdict: Verdict {
            state: state.into(),
            primary_zone: primary.map(|c| c.zone),
            primary_class: primary.map(|c| c.class.clone()),
            headline,
            db_time_aas: db_time,
            cpu_cores: cores,
            load_pct,
            classes,
            evidence,
            level,
            reasons,
        },
        zone_scores,
    }
}

/// A short cause for the top wait class, from the evidence that usually explains it.
fn explain(class: &str, ev: &[Evidence]) -> Option<String> {
    let has = |k: &str| ev.iter().find(|e| e.metric == k);
    let pick = |keys: &[&str]| keys.iter().find_map(|k| has(k)).map(|e| tf!("verdict.seen_with", note = e.note));
    match class {
        "io" => pick(&["iowait", "buffer_evictions", "temp_files_now", "temp_bytes", "io_read", "io_write"]),
        "temp" => pick(&["temp_files_now", "temp_bytes", "iowait"]),
        "wal" => pick(&["checkpoint_req", "wal_fpi", "wal_buffers_full", "wal_bytes"]),
        "sync_rep" => pick(&["repl_lag", "wal_bytes"]),
        "lock" => pick(&["idle_in_tx"]),
        "lwlock" => pick(&["wal_buffers_full", "slru_miss", "buffer_evictions"]),
        "cpu" => pick(&["cpu_wait", "cpu_queue", "cpu_busy", "plan_time", "parse_time", "jit_time"]),
        _ => None,
    }
}

fn fmt(v: f32, unit: &str) -> String {
    match unit {
        "B/s" | "B" => {
            let suffix = if unit == "B/s" { "/s" } else { "" };
            let (x, u) = if v >= 1e9 {
                (v / 1e9, "GB")
            } else if v >= 1e6 {
                (v / 1e6, "MB")
            } else if v >= 1e3 {
                (v / 1e3, "kB")
            } else {
                (v, "B")
            };
            format!("{x:.1}{u}{suffix}")
        }
        _ => format!("{v:.1}{unit}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(cores: f32) -> PgCaps {
        PgCaps { vcpu_cores: cores, ..PgCaps::default() }
    }

    fn vec_with(pairs: &[(MetricId, f32)]) -> Vec<f32> {
        let mut v = vec![0.0; METRIC_DIM];
        for (m, x) in pairs {
            v[*m as usize] = *x;
        }
        v
    }

    /// A baseline learned from a quiet server: 20 min of `quiet` frames every second.
    fn learned(quiet: &[f32]) -> Baseline {
        let mut b = Baseline::default();
        for i in 0..1200 {
            b.update(i * 1000, quiet);
        }
        b
    }

    fn zone_score(j: &Judgment, z: ZoneId) -> f32 {
        j.zone_scores.iter().find(|x| x.0 == z).map(|x| x.1).unwrap_or(0.0)
    }

    #[test]
    fn wal_waits_win_over_fpi_after_checkpoint() {
        // The case the old model got wrong: write load right after a checkpoint. FPI is huge,
        // but sessions wait on WAL flush; WAL must be the verdict, with the checkpoint as the why.
        let quiet = vec_with(&[(MetricId::CpuActiveRunning, 0.3), (MetricId::WalFpi, 5.0), (MetricId::WalBytes, 2e5)]);
        let base = learned(&quiet);
        let now = vec_with(&[
            (MetricId::CpuActiveRunning, 1.2),
            (MetricId::WaitWalSync, 5.5),
            (MetricId::WaitLwLock, 0.6),
            (MetricId::WalFpi, 4000.0),
            (MetricId::WalBytes, 6e7),
            (MetricId::CheckpointReq, 0.05),
        ]);
        let j = judge(&now, &caps(4.0), &base, &Eff::default(), 40);
        assert_eq!(j.verdict.state, "bottleneck");
        assert_eq!(j.verdict.primary_class.as_deref(), Some("wal"));
        assert_eq!(j.verdict.primary_zone, Some(ZoneId::DurabilityHa));
        assert!(j.verdict.headline.contains("checkpoint"), "{}", j.verdict.headline);
        let top = j.zone_scores.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
        assert_eq!(top, ZoneId::DurabilityHa);
        assert!(zone_score(&j, ZoneId::Maintenance) < zone_score(&j, ZoneId::DurabilityHa));
    }

    #[test]
    fn lock_contention_with_idle_transaction() {
        let base = learned(&vec_with(&[(MetricId::CpuActiveRunning, 0.2)]));
        let now = vec_with(&[(MetricId::WaitLock, 8.0), (MetricId::CpuActiveRunning, 0.5), (MetricId::ConnIdleInTx, 1.0)]);
        let j = judge(&now, &caps(8.0), &base, &Eff::default(), 40);
        assert_eq!(j.verdict.primary_class.as_deref(), Some("lock"));
        assert!(j.verdict.headline.contains("idle in a transaction"), "{}", j.verdict.headline);
    }

    #[test]
    fn io_bottleneck_explained_by_memory() {
        let base = learned(&vec_with(&[(MetricId::BufferEvictions, 100.0), (MetricId::CpuActiveRunning, 0.5)]));
        let now = vec_with(&[(MetricId::WaitDataFileIo, 6.0), (MetricId::CpuActiveRunning, 1.0), (MetricId::BufferEvictions, 20_000.0)]);
        let j = judge(&now, &caps(4.0), &base, &Eff::default(), 40);
        assert_eq!(j.verdict.primary_class.as_deref(), Some("io"));
        assert!(j.verdict.headline.contains("Buffer evictions"), "{}", j.verdict.headline);
        assert!(zone_score(&j, ZoneId::Memory) > 0.0);
        assert!(zone_score(&j, ZoneId::Memory) < zone_score(&j, ZoneId::StorageIo));
    }

    #[test]
    fn cpu_saturation_and_quiet_states() {
        let base = Baseline::default();
        let j = judge(&vec_with(&[(MetricId::CpuActiveRunning, 8.4)]), &caps(8.0), &base, &Eff::default(), 10);
        assert_eq!(j.verdict.state, "bottleneck");
        assert_eq!(j.verdict.primary_class.as_deref(), Some("cpu"));

        let j = judge(&vec_with(&[(MetricId::CpuActiveRunning, 0.8), (MetricId::WaitDataFileIo, 0.3)]), &caps(8.0), &base, &Eff::default(), 10);
        assert_eq!(j.verdict.state, "ok");
        assert!(j.verdict.primary_zone.is_none());

        let j = judge(&vec_with(&[(MetricId::WaitClient, 30.0)]), &caps(8.0), &base, &Eff::default(), 10);
        assert_eq!(j.verdict.state, "idle", "waiting for the client is not DB time");

        assert_eq!(judge(&[], &caps(8.0), &base, &Eff::default(), 0).verdict.state, "no_data");

        // Busy but under the vCPUs: no longer a bottleneck by total DB time alone.
        let j = judge(&vec_with(&[(MetricId::CpuActiveRunning, 6.0)]), &caps(8.0), &base, &Eff::default(), 10);
        assert_eq!(j.verdict.state, "ok");
        assert_eq!(j.verdict.level, 0);
    }

    #[test]
    fn waits_judged_against_their_usual_level() {
        // Lock waits of 3 sessions are this server's usual: not a bottleneck.
        let base = learned(&vec_with(&[(MetricId::WaitLock, 3.0), (MetricId::CpuActiveRunning, 0.5)]));
        let j = judge(&vec_with(&[(MetricId::WaitLock, 3.2), (MetricId::CpuActiveRunning, 0.5)]), &caps(4.0), &base, &Eff::default(), 10);
        assert_eq!(j.verdict.level, 0, "{:?}", j.verdict.reasons);
        // Three times the usual: critical.
        let j = judge(&vec_with(&[(MetricId::WaitLock, 9.5), (MetricId::CpuActiveRunning, 0.5)]), &caps(4.0), &base, &Eff::default(), 10);
        assert_eq!(j.verdict.state, "bottleneck");
        assert_eq!(j.verdict.level, 2);
        // A less sensitive scale (x2) lets the same load pass as a warning only.
        let mut c = crate::criteria::Criteria::default();
        c.global.scale = Some(2.0);
        let j = judge(&vec_with(&[(MetricId::WaitLock, 9.5), (MetricId::CpuActiveRunning, 0.5)]), &caps(4.0), &base, &c.effective("", false), 10);
        assert_eq!(j.verdict.level, 0, "9.5 < 3 x 2 x usual 3.0");
    }

    #[test]
    fn no_evidence_before_baseline_is_learned() {
        let mut b = Baseline::default();
        b.update(0, &vec_with(&[]));
        b.update(60_000, &vec_with(&[]));
        assert!(!b.ready());
        let j = judge(&vec_with(&[(MetricId::BufferEvictions, 1e6), (MetricId::WaitDataFileIo, 3.0)]), &caps(4.0), &b, &Eff::default(), 5);
        assert!(j.verdict.evidence.iter().all(|e| e.metric != "buffer_evictions"));
    }

    #[test]
    fn temp_file_waits_are_db_time() {
        // A sort spilling to disk: these sessions are DB time, or the server would look idle.
        let base = learned(&vec_with(&[(MetricId::CpuActiveRunning, 0.2)]));
        let now = vec_with(&[(MetricId::WaitTempIo, 3.0), (MetricId::CpuActiveRunning, 0.6), (MetricId::TempFilesBytes, 8e8)]);
        let j = judge(&now, &caps(4.0), &base, &Eff::default(), 40);
        assert_eq!(j.verdict.state, "bottleneck");
        assert_eq!(j.verdict.primary_class.as_deref(), Some("temp"));
        assert_eq!(j.verdict.primary_zone, Some(ZoneId::Memory));
        assert!(j.verdict.headline.contains("Temp file"), "{}", j.verdict.headline);
        assert_eq!(j.zone_scores.iter().filter(|x| x.0 == ZoneId::Memory).count(), 1, "one score per zone");
        assert!((j.verdict.db_time_aas - 3.6).abs() < 1e-4);
    }

    #[test]
    fn other_waits_count_without_winning_alone_when_small() {
        let base = Baseline::default();
        let j = judge(&vec_with(&[(MetricId::WaitOther, 0.4), (MetricId::CpuActiveRunning, 4.4)]), &caps(4.0), &base, &Eff::default(), 10);
        assert!((j.verdict.db_time_aas - 4.8).abs() < 1e-4);
        assert_eq!(j.verdict.primary_class.as_deref(), Some("cpu"));
    }

    #[test]
    fn cpu_queue_explains_cpu() {
        let mut caps = PgCaps::default();
        caps.vcpu_cores = 4.0;
        let mut v = vec![0.0f32; METRIC_DIM];
        v[MetricId::CpuActiveRunning as usize] = 9.0;
        v[MetricId::OsRunQueue as usize] = 10.0;
        v[MetricId::OsCpuBusyMs as usize] = 3_950.0;
        let j = judge(&v, &caps, &Baseline::default(), &Eff::default(), 10);
        assert_eq!(j.verdict.primary_class.as_deref(), Some("cpu"));
        assert!(j.verdict.headline.contains("exceed the 4 CPUs"), "{}", j.verdict.headline);
    }

    #[test]
    fn measured_cpu_wait_wins_over_run_queue() {
        let mut caps = PgCaps::default();
        caps.vcpu_cores = 4.0;
        let mut v = vec![0.0f32; METRIC_DIM];
        v[MetricId::CpuActiveRunning as usize] = 6.0;
        v[MetricId::OsRunQueue as usize] = 6.0;
        v[MetricId::ProcCpuMs as usize] = 3_900.0;
        v[MetricId::ProcCpuWaitMs as usize] = 2_000.0;
        let j = judge(&v, &caps, &Baseline::default(), &Eff::default(), 10);
        assert!(j.verdict.headline.contains("2.0 sessions on average"), "{}", j.verdict.headline);
        assert!(j.verdict.evidence.iter().all(|e| e.metric != "cpu_queue"));
    }
}
