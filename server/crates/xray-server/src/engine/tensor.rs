use super::judge::{judge, Baseline};
use ndarray::{Array1, Array2};
use std::collections::HashMap;
use xray_protocol::{MetricId, NodeScore, PgCaps, Verdict, ZoneId, IS_COUNTER, METRIC_DIM, METRIC_TIER};


struct NodeRowMeta {
    id: String,
    parent_id: Option<String>,
    zone: ZoneId,
    primary_metrics: Vec<(String, MetricId)>,
}

/// Turns cumulative counters into per-second rates.
///
/// The collector refreshes each counter only on frames whose tier is at least the counter's
/// METRIC_TIER; on other frames the value is carried forward. A rate is therefore computed per
/// counter, from its own previous refresh, and held until the next refresh. A refresh with an
/// unchanged value is a true zero rate.
struct DeltaTracker {
    prev: Vec<Option<(i64, f64)>>,
    held: Vec<f32>,
}

impl DeltaTracker {
    fn new() -> Self {
        Self { prev: vec![None; METRIC_DIM], held: vec![0.0; METRIC_DIM] }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn compute_rates(&mut self, ts_ms: i64, tier: u8, raw: &[f64]) -> Vec<f32> {
        let mut out = vec![0.0f32; METRIC_DIM];
        for i in 0..METRIC_DIM.min(raw.len()) {
            if !IS_COUNTER[i] {
                out[i] = raw[i] as f32;
                continue;
            }
            if METRIC_TIER[i] <= tier.max(1) {
                if let Some((pts, pval)) = self.prev[i] {
                    let dt = (ts_ms - pts) as f64 / 1000.0;
                    if dt > 0.0 {
                        let diff = raw[i] - pval;
                        // A decrease means the statistics were reset: no rate for this interval.
                        self.held[i] = if diff >= 0.0 { (diff / dt) as f32 } else { 0.0 };
                    }
                }
                self.prev[i] = Some((ts_ms, raw[i]));
            }
            out[i] = self.held[i];
        }
        out
    }
}

pub struct TensorEngine {
    ring: Array2<f32>,
    timestamps: Vec<i64>,
    write_idx: usize,
    filled: usize,
    /// Frames the ring holds.
    cap: usize,

    delta_tracker: DeltaTracker,
    weight_matrix: Array2<f32>,
    node_meta: Vec<NodeRowMeta>,
    norm_caps: Array1<f32>,
    caps: PgCaps,
    baseline: Baseline,
    /// The criteria this server judges by.
    criteria: crate::criteria::Eff,
    /// False during an incident: the bottleneck must not become the usual.
    learning: bool,
}

impl TensorEngine {
    /// A ring as long as the memory history (`state::memory`).
    pub fn new(caps: &PgCaps) -> Self {
        let cap = crate::state::memory().frames;
        let (node_meta, weight_matrix) = Self::build_default_weights();
        let norm_caps = Self::build_norm_caps(caps);

        Self {
            ring: Array2::<f32>::zeros((cap, METRIC_DIM)),
            timestamps: vec![0; cap],
            cap,
            write_idx: 0,
            filled: 0,
            delta_tracker: DeltaTracker::new(),
            weight_matrix,
            node_meta,
            norm_caps,
            caps: caps.clone(),
            baseline: Baseline::default(),
            criteria: crate::criteria::Eff::default(),
            learning: true,
        }
    }

    pub fn update_caps(&mut self, caps: &PgCaps) {
        self.norm_caps = Self::build_norm_caps(caps);
        self.caps = caps.clone();
    }

    pub fn set_criteria(&mut self, eff: crate::criteria::Eff) {
        self.criteria = eff;
    }

    pub fn set_learning(&mut self, on: bool) {
        self.learning = on;
    }

    pub fn baseline(&self) -> &Baseline {
        &self.baseline
    }

    /// A saved baseline from before a restart (ignored when it does not fit this build).
    pub fn restore_baseline(&mut self, b: Baseline) {
        if b.valid() {
            self.baseline = b;
        }
    }

    /// Forget counter baselines, e.g. after the collector's epoch changed (PostgreSQL restart).
    pub fn reset_counters(&mut self) {
        self.delta_tracker.reset();
    }

    pub fn push_raw_tick(&mut self, ts_ms: i64, tier: u8, raw_values: &[f64]) {
        debug_assert_eq!(raw_values.len(), METRIC_DIM);
        let rates = self.delta_tracker.compute_rates(ts_ms, tier, raw_values);
        let mut row = self.ring.row_mut(self.write_idx);
        for (dst, &src) in row.iter_mut().zip(rates.iter()) {
            *dst = src;
        }
        if self.learning {
            self.baseline.update(ts_ms, &rates);
        } else {
            self.baseline.skip(ts_ms);
        }
        self.timestamps[self.write_idx] = ts_ms;
        self.write_idx = (self.write_idx + 1) % self.cap;
        if self.filled < self.cap {
            self.filled += 1;
        }
    }

    /// Scores over the frames of the last `window_ms`, measured back from the newest frame.
    /// Windows are in time, not in frame counts: the collector's frame interval is its own.
    pub fn evaluate_ram_window(&self, window_ms: i64) -> (Vec<NodeScore>, Verdict) {
        let (avg_vec, max_vec, n) = self.reduce_window(window_ms);
        self.score_vectors(&avg_vec, &max_vec, n)
    }

    /// Scores over [end_ms - window_ms, end_ms] from memory, if memory still covers the start.
    pub fn evaluate_ram_at(&self, end_ms: i64, window_ms: i64) -> Option<(Vec<NodeScore>, Verdict)> {
        let start = end_ms - window_ms.max(1);
        if self.oldest_ts()? > start || self.newest_ts()? < end_ms - 5_000 {
            return None;
        }
        let (avg, max, n) = self.reduce_between(start, end_ms);
        (n > 0).then(|| self.score_vectors(&avg, &max, n))
    }

    fn oldest_ts(&self) -> Option<i64> {
        (self.filled > 0).then(|| self.timestamps[(self.write_idx + self.cap - self.filled) % self.cap])
    }

    /// Average and peak of the frames in the last `window_ms`, or None when there are none.
    pub fn build_rollup_pair(&self, window_ms: i64) -> Option<(Array1<f32>, Array1<f32>)> {
        let (a, m, n) = self.reduce_window(window_ms);
        (n > 0).then_some((a, m))
    }

    /// The newest frame's value (rate for counters) of one metric.
    pub fn latest(&self, m: MetricId) -> f32 {
        if self.filled == 0 {
            return 0.0;
        }
        self.ring[[(self.write_idx + self.cap - 1) % self.cap, m as usize]]
    }

    /// Mean of one metric over the frames of the last `window_ms` (None without frames).
    pub fn mean_recent(&self, m: MetricId, window_ms: i64) -> Option<f32> {
        let (avg, _, n) = self.reduce_window(window_ms);
        (n > 0).then(|| avg[m as usize])
    }

    pub fn newest_ts(&self) -> Option<i64> {
        (self.filled > 0).then(|| self.timestamps[(self.write_idx + self.cap - 1) % self.cap])
    }

    fn reduce_window(&self, window_ms: i64) -> (Array1<f32>, Array1<f32>, usize) {
        match self.newest_ts() {
            Some(newest) => self.reduce_between(newest - window_ms.max(1), newest),
            None => (Array1::<f32>::zeros(METRIC_DIM), Array1::<f32>::zeros(METRIC_DIM), 0),
        }
    }

    /// Average and peak of the frames with start < ts <= end.
    fn reduce_between(&self, start: i64, end: i64) -> (Array1<f32>, Array1<f32>, usize) {
        let mut avg_vec = Array1::<f32>::zeros(METRIC_DIM);
        let mut max_vec = Array1::<f32>::zeros(METRIC_DIM);
        let mut n = 0usize;
        for i in 0..self.filled {
            let idx = (self.write_idx + self.cap - 1 - i) % self.cap;
            let ts = self.timestamps[idx];
            if ts <= start {
                break;
            }
            if ts > end {
                continue;
            }
            n += 1;
            let row = self.ring.row(idx);
            avg_vec += &row;
            ndarray::Zip::from(&mut max_vec).and(&row).for_each(|m, &v| {
                if v > *m {
                    *m = v;
                }
            });
        }
        if n > 0 {
            avg_vec /= n as f32;
        }
        (avg_vec, max_vec, n)
    }

    /// Zone scores and the verdict come from the judgment engine (DB time per wait class);
    /// the detail nodes under each zone keep the weighted model of their own metrics.
    pub fn score_vectors(&self, avg_vec: &Array1<f32>, max_vec: &Array1<f32>, frames: usize) -> (Vec<NodeScore>, Verdict) {
        let avg_slice = avg_vec.as_slice().unwrap_or(&[]);
        let max_slice = max_vec.as_slice().unwrap_or(&[]);
        let j_avg = judge(avg_slice, &self.caps, &self.baseline, &self.criteria, frames);
        let j_max = judge(max_slice, &self.caps, &self.baseline, &self.criteria, frames);
        let zone_of = |scores: &[(ZoneId, f32)], z: ZoneId| scores.iter().find(|x| x.0 == z).map(|x| x.1).unwrap_or(0.0);
        let norm_avg = (avg_vec / &self.norm_caps).mapv(|x| x.clamp(0.0, 1.5));
        let norm_max = (max_vec / &self.norm_caps).mapv(|x| x.clamp(0.0, 1.5));

        let avg_scores = self.weight_matrix.dot(&norm_avg);
        let peak_scores = self.weight_matrix.dot(&norm_max);

        let scores = self
            .node_meta
            .iter()
            .enumerate()
            .map(|(i, meta)| {
                let mut metrics = HashMap::new();
                for (name, m_id) in &meta.primary_metrics {
                    metrics.insert(name.clone(), avg_vec[*m_id as usize]);
                }
                let (avg_score, peak_score) = if meta.parent_id.is_none() {
                    (zone_of(&j_avg.zone_scores, meta.zone), zone_of(&j_max.zone_scores, meta.zone))
                } else {
                    ((avg_scores[i] * 100.0).clamp(0.0, 100.0), (peak_scores[i] * 100.0).clamp(0.0, 100.0))
                };
                NodeScore {
                    node_id: meta.id.clone(),
                    parent_id: meta.parent_id.clone(),
                    zone: meta.zone,
                    avg_score,
                    peak_score: peak_score.max(avg_score),
                    metrics,
                }
            })
            .collect();
        (scores, j_avg.verdict)
    }

    fn build_norm_caps(caps: &PgCaps) -> Array1<f32> {
        let mut v = Array1::<f32>::ones(METRIC_DIM);
        v[MetricId::ConnTotal as usize] = caps.max_connections.max(1.0);
        v[MetricId::ConnActive as usize] = (caps.vcpu_cores * 2.0).max(4.0);
        v[MetricId::ConnIdleInTx as usize] = (caps.max_connections * 0.1).max(5.0);
        v[MetricId::WaitClient as usize] = (caps.max_connections * 0.25).max(10.0);
        v[MetricId::CpuActiveRunning as usize] = caps.vcpu_cores.max(1.0);
        v[MetricId::ParallelWorkersActive as usize] = caps.vcpu_cores.max(2.0);
        v[MetricId::PlanTimeMs as usize] = 500.0;
        v[MetricId::PgssJitTimeMs as usize] = 200.0;
        v[MetricId::BufferEvictions as usize] = 10_000.0;
        v[MetricId::TempBytes as usize] = 50_000_000.0;
        v[MetricId::SlruMiss as usize] = 500.0;
        v[MetricId::AioInflight as usize] = (caps.io_workers * 8.0).max(16.0);
        v[MetricId::WaitDataFileIo as usize] = 16.0;
        v[MetricId::WalBytes as usize] = (caps.max_wal_size_bytes * 0.01).max(20_000_000.0);
        v[MetricId::WalFpi as usize] = 1000.0;
        v[MetricId::WalBuffersFull as usize] = 50.0;
        v[MetricId::WaitWalSync as usize] = 10.0;
        v[MetricId::WaitSyncRep as usize] = 10.0;
        v[MetricId::ArchiveReadyCount as usize] = 10.0;
        v[MetricId::ArchiveFailedCount as usize] = 1.0;
        v[MetricId::WaitLock as usize] = 10.0;
        v[MetricId::WaitLwLock as usize] = 10.0;
        v[MetricId::WaitBufferPin as usize] = 8.0;
        v[MetricId::CheckpointReq as usize] = 0.5;
        v[MetricId::AutovacuumWorkers as usize] = caps.autovacuum_max_workers.max(1.0);
        v[MetricId::VacuumTimeMs as usize] = 500.0;
        v
    }

    fn build_default_weights() -> (Vec<NodeRowMeta>, Array2<f32>) {
        let meta = vec![
            NodeRowMeta {
                id: "zone_ingress".into(),
                parent_id: None,
                zone: ZoneId::Ingress,
                primary_metrics: vec![("conn_total".into(), MetricId::ConnTotal), ("idle_in_tx".into(), MetricId::ConnIdleInTx)],
            },
            NodeRowMeta {
                id: "zone_compute".into(),
                parent_id: None,
                zone: ZoneId::Compute,
                primary_metrics: vec![
                    ("cpu_running".into(), MetricId::CpuActiveRunning),
                    ("parallel_workers".into(), MetricId::ParallelWorkersActive),
                ],
            },
            NodeRowMeta {
                id: "zone_memory".into(),
                parent_id: None,
                zone: ZoneId::Memory,
                primary_metrics: vec![("evictions_s".into(), MetricId::BufferEvictions), ("temp_bytes_s".into(), MetricId::TempBytes)],
            },
            NodeRowMeta {
                id: "zone_storage_io".into(),
                parent_id: None,
                zone: ZoneId::StorageIo,
                primary_metrics: vec![
                    ("aio_inflight".into(), MetricId::AioInflight),
                    ("wait_datafile_io".into(), MetricId::WaitDataFileIo),
                ],
            },
            NodeRowMeta {
                id: "zone_durability_ha".into(),
                parent_id: None,
                zone: ZoneId::DurabilityHa,
                primary_metrics: vec![("wal_bytes_s".into(), MetricId::WalBytes), ("wait_wal_sync".into(), MetricId::WaitWalSync)],
            },
            NodeRowMeta {
                id: "zone_concurrency".into(),
                parent_id: None,
                zone: ZoneId::Concurrency,
                primary_metrics: vec![("wait_lock".into(), MetricId::WaitLock), ("wait_lwlock".into(), MetricId::WaitLwLock)],
            },
            NodeRowMeta {
                id: "zone_maintenance".into(),
                parent_id: None,
                zone: ZoneId::Maintenance,
                primary_metrics: vec![("ckpt_req_s".into(), MetricId::CheckpointReq), ("autovacuum".into(), MetricId::AutovacuumWorkers)],
            },
            NodeRowMeta {
                id: "child_conn_idle_tx".into(),
                parent_id: Some("zone_ingress".into()),
                zone: ZoneId::Ingress,
                primary_metrics: vec![("idle_in_tx".into(), MetricId::ConnIdleInTx)],
            },
            NodeRowMeta {
                id: "child_pgss_planner_jit".into(),
                parent_id: Some("zone_compute".into()),
                zone: ZoneId::Compute,
                primary_metrics: vec![("plan_ms_s".into(), MetricId::PlanTimeMs), ("jit_ms_s".into(), MetricId::PgssJitTimeMs)],
            },
            NodeRowMeta {
                id: "child_lwlock".into(),
                parent_id: Some("zone_concurrency".into()),
                zone: ZoneId::Concurrency,
                primary_metrics: vec![("wait_lwlock".into(), MetricId::WaitLwLock)],
            },
            NodeRowMeta {
                id: "child_temp_spill".into(),
                parent_id: Some("zone_memory".into()),
                zone: ZoneId::Memory,
                primary_metrics: vec![("temp_bytes_s".into(), MetricId::TempBytes)],
            },
            NodeRowMeta {
                id: "child_slru".into(),
                parent_id: Some("zone_memory".into()),
                zone: ZoneId::Memory,
                primary_metrics: vec![("slru_miss_s".into(), MetricId::SlruMiss)],
            },
            NodeRowMeta {
                id: "child_pg18_aios".into(),
                parent_id: Some("zone_storage_io".into()),
                zone: ZoneId::StorageIo,
                primary_metrics: vec![("aio_inflight".into(), MetricId::AioInflight)],
            },
            NodeRowMeta {
                id: "child_wal_fpi".into(),
                parent_id: Some("zone_durability_ha".into()),
                zone: ZoneId::DurabilityHa,
                primary_metrics: vec![("wal_fpi_s".into(), MetricId::WalFpi), ("wal_buf_full_s".into(), MetricId::WalBuffersFull)],
            },
            NodeRowMeta {
                id: "child_archiver".into(),
                parent_id: Some("zone_durability_ha".into()),
                zone: ZoneId::DurabilityHa,
                primary_metrics: vec![
                    ("archive_ready".into(), MetricId::ArchiveReadyCount),
                    ("archive_fail_s".into(), MetricId::ArchiveFailedCount),
                ],
            },
            NodeRowMeta {
                id: "child_autovacuum".into(),
                parent_id: Some("zone_maintenance".into()),
                zone: ZoneId::Maintenance,
                primary_metrics: vec![("autovacuum".into(), MetricId::AutovacuumWorkers), ("vacuum_ms_s".into(), MetricId::VacuumTimeMs)],
            },
        ];

        let mut w = Array2::<f32>::zeros((meta.len(), METRIC_DIM));

        w[[0, MetricId::ConnTotal as usize]] = 0.6;
        w[[0, MetricId::ConnIdleInTx as usize]] = 0.4;
        w[[1, MetricId::CpuActiveRunning as usize]] = 0.75;
        w[[1, MetricId::ParallelWorkersActive as usize]] = 0.15;
        w[[1, MetricId::PlanTimeMs as usize]] = 0.10;
        w[[2, MetricId::BufferEvictions as usize]] = 0.45;
        w[[2, MetricId::TempBytes as usize]] = 0.45;
        w[[2, MetricId::SlruMiss as usize]] = 0.10;
        w[[3, MetricId::AioInflight as usize]] = 0.4;
        w[[3, MetricId::WaitDataFileIo as usize]] = 0.6;
        w[[4, MetricId::WaitWalSync as usize]] = 0.5;
        w[[4, MetricId::WaitSyncRep as usize]] = 0.35;
        w[[4, MetricId::WalBuffersFull as usize]] = 0.15;
        w[[5, MetricId::WaitLock as usize]] = 0.55;
        w[[5, MetricId::WaitLwLock as usize]] = 0.45;
        w[[6, MetricId::CheckpointReq as usize]] = 0.55;
        w[[6, MetricId::AutovacuumWorkers as usize]] = 0.45;

        w[[7, MetricId::ConnIdleInTx as usize]] = 1.0;
        w[[8, MetricId::PlanTimeMs as usize]] = 0.6;
        w[[8, MetricId::PgssJitTimeMs as usize]] = 0.4;
        w[[9, MetricId::WaitLwLock as usize]] = 1.0;
        w[[10, MetricId::TempBytes as usize]] = 1.0;
        w[[11, MetricId::SlruMiss as usize]] = 1.0;
        w[[12, MetricId::AioInflight as usize]] = 1.0;
        w[[13, MetricId::WalFpi as usize]] = 0.6;
        w[[13, MetricId::WalBuffersFull as usize]] = 0.4;
        w[[14, MetricId::ArchiveReadyCount as usize]] = 0.5;
        w[[14, MetricId::ArchiveFailedCount as usize]] = 0.5;
        w[[15, MetricId::AutovacuumWorkers as usize]] = 0.6;
        w[[15, MetricId::VacuumTimeMs as usize]] = 0.4;

        (meta, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WAL: usize = MetricId::WalBytes as usize; // tier 2
    const FPI: usize = MetricId::WalFpi as usize; // tier 2
    const TEMP: usize = MetricId::TempBytes as usize; // tier 2
    const PLAN: usize = MetricId::PlanTimeMs as usize; // tier 3
    const LOCK: usize = MetricId::WaitLock as usize; // gauge

    /// Collector semantics: 250 ms frames, tier 2 every 2 s, tier 3 every 10 s, carried forward otherwise.
    fn run(frames: usize, rates: impl Fn(usize, usize) -> f64) -> Vec<Vec<f32>> {
        let mut t = DeltaTracker::new();
        let mut real = vec![0.0f64; METRIC_DIM];
        let mut raw = vec![0.0f64; METRIC_DIM];
        let mut out = vec![];
        for i in 0..frames {
            let ts = 1_000_000 + (i as i64) * 250;
            for m in 0..METRIC_DIM {
                real[m] += rates(i, m) * 0.25;
            }
            let tier = if i % 40 == 0 {
                3
            } else if i % 8 == 0 {
                2
            } else {
                1
            };
            for m in 0..METRIC_DIM {
                if METRIC_TIER[m] <= tier {
                    raw[m] = real[m];
                }
            }
            raw[LOCK] = 7.0;
            out.push(t.compute_rates(ts, tier, &raw));
        }
        out
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= b.abs() * 0.01 + 1e-3
    }

    #[test]
    fn same_tier_counters_each_get_their_own_rate() {
        let o = run(200, |_, m| {
            if m == WAL {
                1000.0
            } else if m == FPI {
                30.0
            } else {
                0.0
            }
        });
        for f in 100..200 {
            assert!(close(o[f][WAL], 1000.0), "frame {f}: WAL {}", o[f][WAL]);
            assert!(close(o[f][FPI], 30.0), "frame {f}: FPI {}", o[f][FPI]);
        }
    }

    #[test]
    fn counter_that_stops_drops_to_zero_at_next_refresh() {
        // 50 MB/s of temp files for 10 s, then nothing
        let o = run(400, |i, m| {
            if m == TEMP && i < 40 {
                50e6
            } else if m == WAL {
                1000.0
            } else {
                0.0
            }
        });
        assert!(close(o[30][TEMP], 50e6));
        assert_eq!(o[60][TEMP], 0.0, "2 s after the next refresh the rate must be 0");
    }

    #[test]
    fn tier3_counter_rate_and_gauges() {
        let o = run(400, |_, m| if m == PLAN { 120.0 } else { 0.0 });
        assert!(close(o[399][PLAN], 120.0), "{}", o[399][PLAN]);
        assert_eq!(o[399][LOCK], 7.0);
    }

    #[test]
    fn large_counters_keep_precision() {
        // 2 TB of WAL already written; 4 MB/s on top must still read as 4 MB/s
        let mut t = DeltaTracker::new();
        let mut raw = vec![0.0f64; METRIC_DIM];
        raw[WAL] = 2e12;
        t.compute_rates(0, 3, &raw);
        raw[WAL] += 8e6;
        let r = t.compute_rates(2000, 2, &raw);
        assert!(close(r[WAL], 4e6), "{}", r[WAL]);
    }

    #[test]
    fn stats_reset_gives_no_negative_rate() {
        let mut t = DeltaTracker::new();
        let mut raw = vec![0.0f64; METRIC_DIM];
        raw[WAL] = 1e9;
        t.compute_rates(0, 3, &raw);
        raw[WAL] = 10.0;
        assert_eq!(t.compute_rates(2000, 2, &raw)[WAL], 0.0);
        raw[WAL] = 2010.0;
        assert!(close(t.compute_rates(4000, 2, &raw)[WAL], 1000.0));
    }

    #[test]
    fn window_is_measured_in_time() {
        let mut e = TensorEngine::new(&PgCaps::default());
        let mut raw = vec![0.0f64; METRIC_DIM];
        for i in 0..100i64 {
            raw[LOCK] = if i >= 96 { 10.0 } else { 0.0 }; // last second only
            e.push_raw_tick(i * 250, 3, &raw);
        }
        let (a, m, n) = e.reduce_window(1000);
        assert_eq!(n, 4);
        assert_eq!(a[LOCK], 10.0);
        assert_eq!(m[LOCK], 10.0);
        let (a, _, n) = e.reduce_window(10_000);
        assert_eq!(n, 40);
        assert_eq!(a[LOCK], 1.0);
    }

    #[test]
    fn past_moment_is_judged_from_memory() {
        // 60 s of lock waits, then 60 s of quiet, 250 ms frames. Replay at the middle of the
        // lock period must see the lock bottleneck even though the newest frames are quiet.
        let mut caps = PgCaps::default();
        caps.vcpu_cores = 4.0;
        let mut e = TensorEngine::new(&caps);
        for i in 0..480i64 {
            let mut raw = vec![0.0f64; METRIC_DIM];
            raw[LOCK] = if i < 240 { 6.0 } else { 0.0 };
            raw[MetricId::CpuActiveRunning as usize] = 0.5;
            e.push_raw_tick(1_000_000 + i * 250, 1, &raw);
        }
        let (_, live) = e.evaluate_ram_window(10_000);
        assert_eq!(live.state, "ok");
        let (_, past) = e.evaluate_ram_at(1_000_000 + 30_000, 10_000).expect("in memory");
        assert_eq!(past.state, "bottleneck");
        assert_eq!(past.primary_class.as_deref(), Some("lock"));
        assert!(e.evaluate_ram_at(1_000_000 - 1, 10_000).is_none(), "before the oldest frame");
    }
}
