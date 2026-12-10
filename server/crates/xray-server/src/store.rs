//! Stored history: the Pro edition keeps rollups, session segments, incidents and plans on disk
//! (pro-server). This server only knows the interface; without a store it keeps memory only.

use crate::collector::sessions::Segment;
use anyhow::Result;
use ndarray::Array1;
use xray_protocol::ProcCpu;

/// (ts_ms, avg vector, max vector) of one rollup row.
pub type RollupRow = (i64, Vec<f32>, Vec<f32>);

/// Stored data, finest first: the size limit trims in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Sessions,
    S5,
    M1,
    M10,
}

impl Tier {
    pub const ALL: [Tier; 4] = [Tier::Sessions, Tier::S5, Tier::M1, Tier::M10];

    pub fn key(self) -> &'static str {
        match self {
            Tier::Sessions => "sessions",
            Tier::S5 => "5s",
            Tier::M1 => "1m",
            Tier::M10 => "10m",
        }
    }
}

/// The rollup table a period reads by default: 5 s up to 6 h, 1 min up to 7 days, else 10 min.
pub fn tier_for(start_ms: i64, end_ms: i64) -> &'static str {
    let span_secs = ((end_ms - start_ms).max(1)) as f64 / 1000.0;
    if span_secs <= 6.0 * 3600.0 {
        "rollup_5s"
    } else if span_secs <= 7.0 * 86400.0 {
        "rollup_1m"
    } else {
        "rollup_10m"
    }
}

pub trait Store: Send {
    fn insert_rollup_5s(&self, ts_ms: i64, avg_vec: &Array1<f32>, max_vec: &Array1<f32>) -> Result<()>;

    fn promote_5s_to_1m(&self, now_ms: i64) -> Result<()>;

    fn promote_1m_to_10m(&self, now_ms: i64) -> Result<()>;

    fn insert_segments(&self, segs: &[Segment]) -> Result<()>;

    /// Segments overlapping [start, end), at most `limit`. True when more were there.
    fn segments_between(&self, start_ms: i64, end_ms: i64, limit: usize) -> Result<(Vec<Segment>, bool)>;

    /// Segments overlapping [start, end) of one pid (or all), at most `limit`. True when more
    /// were there.
    fn segments_for(&self, pid: Option<i32>, start_ms: i64, end_ms: i64, limit: usize) -> Result<(Vec<Segment>, bool)>;

    /// Inserts or replaces an incident (kept whole as JSON; times as columns for queries).
    fn save_incident(&self, i: &xray_protocol::Incident) -> Result<()>;

    /// Incidents overlapping [start, end), newest first, at most `limit`.
    fn incidents_between(&self, start_ms: i64, end_ms: i64, limit: usize) -> Result<Vec<xray_protocol::Incident>>;

    /// Inserts or updates plans; a text already stored is kept when the update has none.
    fn save_plans(&self, ps: &[crate::plans::PlanInfo]) -> Result<()>;

    fn save_runs(&self, rs: &[crate::plans::Run]) -> Result<()>;

    fn plan(&self, hash: i64) -> Result<Option<crate::plans::PlanInfo>>;

    /// The stored run of `pid` covering `at_ms`.
    fn run_at(&self, pid: i32, at_ms: i64) -> Result<Option<crate::plans::Run>>;

    /// Long-running statements overlapping [start, end) (of one pid, or all), oldest first.
    fn runs_between(&self, pid: Option<i32>, start_ms: i64, end_ms: i64, limit: usize) -> Result<Vec<crate::plans::Run>>;

    /// Plans of one query: (hash, first_ms, last_ms, long runs).
    fn plans_of_query(&self, query_id: i64) -> Result<Vec<(i64, i64, i64, i64)>>;

    fn delete_segments_before(&self, cutoff_ms: i64) -> Result<usize>;

    fn insert_cpu(&self, readings: &[(i64, Vec<ProcCpu>)]) -> Result<()>;

    /// CPU readings in [start, end), oldest first.
    fn cpu_between(&self, start_ms: i64, end_ms: i64) -> Result<Vec<(i64, Vec<ProcCpu>)>>;

    /// Latest time any stored data refers to (0 when empty). Used as evidence for the licence clock.
    fn latest_ts(&self) -> Result<i64>;

    /// Bytes in use: DuckDB's used blocks (deleted rows give their blocks back at a checkpoint,
    /// while the file itself does not shrink).
    fn used_bytes(&self) -> Result<i64>;

    /// Oldest and newest time of a tier (`Tier`): None when it holds nothing.
    fn tier_span(&self, tier: Tier) -> Result<Option<(i64, i64)>>;

    /// Deletes a tier's data before `cutoff_ms` and checkpoints, so the blocks are free again.
    fn trim_tier(&self, tier: Tier, cutoff_ms: i64) -> Result<usize>;

    /// Deletes rollups older than each table's retention. Returns the number of rows deleted.
    fn apply_retention(&self, now_ms: i64, days_5s: i64, days_1m: i64, days_10m: i64) -> Result<usize>;

    /// Rows of one rollup table in [start, end], oldest first, at most `limit` (true: more were there).
    fn rollup_rows(&self, table: &str, start_ms: i64, end_ms: i64, limit: usize) -> Result<(Vec<RollupRow>, bool)>;

    fn query_range_vectors(&self, start_ms: i64, end_ms: i64) -> Result<(String, Array1<f32>, Array1<f32>, usize)>;
}
