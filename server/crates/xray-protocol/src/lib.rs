use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edition {
    Free,
    Pro,
}

impl Edition {
    pub fn allows_storage(&self) -> bool {
        matches!(self, Edition::Pro)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PollIntervalsConfig {
    pub tier1_ms: u64,
    pub tier2_ms: u64,
    pub tier3_ms: u64,
}

impl Default for PollIntervalsConfig {
    fn default() -> Self {
        Self { tier1_ms: 250, tier2_ms: 2000, tier3_ms: 10000 }
    }
}

impl PollIntervalsConfig {
    pub fn sanitized(&self) -> Self {
        Self {
            tier1_ms: self.tier1_ms.clamp(100, 10_000),
            tier2_ms: self.tier2_ms.clamp(500, 60_000),
            tier3_ms: self.tier3_ms.clamp(1_000, 300_000),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneId {
    Ingress,
    Compute,
    Memory,
    StorageIo,
    DurabilityHa,
    Concurrency,
    Maintenance,
}

/// The positions of the values `xray_drain()` returns. Defined by the extension
/// (extension/crates/pg_xray/src/metrics.rs, published as open source); this copy must list the
/// same names at the same positions (a test compares them when the extension tree is present).
#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MetricId {
    // Zone 1: Ingress
    ConnTotal = 0,
    ConnActive = 1,
    ConnIdleInTx = 2,
    WaitClient = 3,

    // Zone 2: Compute
    CpuActiveRunning = 4,
    ParallelWorkersActive = 5,
    /// Planning time from the extension's planner hook (all statements, no track_planning needed).
    PlanTimeMs = 6,
    PgssExecTimeMs = 7,
    PgssJitTimeMs = 8,
    PgssCalls = 9,

    // Zone 3: Memory
    BufferHits = 10,
    BufferEvictions = 11,
    TempBytes = 12,
    SlruMiss = 13,

    // Zone 4: I/O & Storage (PG 18)
    AioInflight = 14,
    IoReadBytes = 15,
    IoWriteBytes = 16,
    WaitDataFileIo = 17,

    // Zone 5: Durability & HA
    WalBytes = 18,
    WalFpi = 19,
    WalBuffersFull = 20,
    WaitWalSync = 21,
    WaitSyncRep = 22,
    ArchiveReadyCount = 23,
    ArchiveFailedCount = 24,
    ReplLagBytes = 25,

    // Zone 6: Concurrency
    WaitLock = 26,
    WaitLwLock = 27,
    WaitBufferPin = 28,

    // Zone 7: Maintenance
    CheckpointReq = 29,
    CheckpointTimed = 30,
    BgwriterMaxWritten = 31,
    AutovacuumWorkers = 32,
    /// Cluster-wide: milliseconds spent by running VACUUMs (manual and auto), summed over processes.
    VacuumTimeMs = 33,

    /// VACUUM processes running now, every database (pg_stat_progress_vacuum).
    VacuumRunning = 34,
    /// Bytes in temporary files that exist now (spilling sorts/hashes still running).
    TempFilesBytes = 35,
    /// Statements planned, from the planner hook.
    PlanCount = 36,

    // The database host, from /proc/stat (Linux).
    /// Runnable threads right now, the collector itself excluded. Above the CPU count = CPU queueing.
    OsRunQueue = 37,
    /// Threads blocked in uninterruptible I/O right now.
    OsBlocked = 38,
    /// CPU time spent busy (user, system, irq, steal), all CPUs, ms.
    OsCpuBusyMs = 39,
    /// CPU time idle while waiting for I/O, all CPUs, ms.
    OsCpuIowaitMs = 40,

    // Per-process CPU time from /proc/<pid>/stat and schedstat, summed over all
    // PostgreSQL processes (the collector excluded).
    /// CPU time used by PostgreSQL processes, ms. Rate / 1000 = cores busy with the database.
    ProcCpuMs = 41,
    /// Time PostgreSQL processes were runnable but waiting for a CPU, ms (0 when the kernel keeps
    /// no scheduler statistics). Rate / 1000 = sessions queueing for a CPU, measured.
    ProcCpuWaitMs = 42,

    // The rest of DB time.
    /// Processes waiting on temporary files (sorts and hashes spilled past work_mem).
    WaitTempIo = 43,
    /// Working sessions in any other wait (other I/O, IPC except sync replication and parallel
    /// coordination, extensions). Timeouts such as pg_sleep are not counted.
    WaitOther = 44,

    // The execution stage, from the extension's executor hooks.
    /// Time in top-level ExecutorRun, ms (statements inside functions are part of their caller).
    ExecTimeMs = 45,
    /// Top-level statement executions started.
    ExecCount = 46,

    // The parse stage, from the extension's post-parse-analysis hook.
    /// Time from receiving a statement to the end of its parse analysis, ms.
    ParseTimeMs = 47,
    /// Messages whose parse was timed.
    ParseCount = 48,

    Count = 49,
}

pub const METRIC_DIM: usize = MetricId::Count as usize;

/// Column names for exports, in MetricId order. Counters are stored and exported per second.
pub const METRIC_NAMES: [&str; METRIC_DIM] = [
    "conn_total",
    "conn_active",
    "conn_idle_in_tx",
    "wait_client",
    "cpu_active_running",
    "parallel_workers_active",
    "plan_time_ms",
    "pgss_exec_time_ms",
    "pgss_jit_time_ms",
    "pgss_calls",
    "buffer_hits",
    "buffer_evictions",
    "temp_bytes",
    "slru_miss",
    "aio_inflight",
    "io_read_bytes",
    "io_write_bytes",
    "wait_data_file_io",
    "wal_bytes",
    "wal_fpi",
    "wal_buffers_full",
    "wait_wal_sync",
    "wait_sync_rep",
    "archive_ready_count",
    "archive_failed_count",
    "repl_lag_bytes",
    "wait_lock",
    "wait_lwlock",
    "wait_buffer_pin",
    "checkpoint_req",
    "checkpoint_timed",
    "bgwriter_max_written",
    "autovacuum_workers",
    "vacuum_time_ms",
    "vacuum_running",
    "temp_files_bytes",
    "plan_count",
    "os_run_queue",
    "os_blocked",
    "os_cpu_busy_ms",
    "os_cpu_iowait_ms",
    "proc_cpu_ms",
    "proc_cpu_wait_ms",
    "wait_temp_io",
    "wait_other",
    "exec_time_ms",
    "exec_count",
    "parse_time_ms",
    "parse_count",
];

pub const IS_COUNTER: [bool; METRIC_DIM] = [
    false, false, false, false, false, false, true, true, true, true, true, true, true, true, false, true, true, false, true, true, true,
    false, false, false, true, false, false, false, false, true, true, true, false, true, false, false, true, false, false, true, true,
    true, true, false, false, true, true, true, true,
];

pub const METRIC_TIER: [u8; METRIC_DIM] = [
    1, 1, 1, 1, 1, 1, 1, 3, 3, 3, 2, 2, 2, 3, 1, 2, 2, 1, 2, 2, 2, 1, 1, 2, 2, 2, 1, 1, 1, 2, 2, 2, 1, 1, 1, 2, 1, 1, 1, 1, 1, 2, 2, 1, 1,
    1, 1, 1, 1,
];

/// One collector sample. `tier` is the highest refresh tier in this frame:
/// counters whose METRIC_TIER is above it were carried forward, not re-read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricFrame {
    pub epoch_ms: i64,
    pub seq_id: u64,
    pub ts_ms: i64,
    pub tier: u8,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PgCaps {
    pub pg_version: String,
    pub instance_name: String,
    pub max_connections: f32,
    pub vcpu_cores: f32,
    pub shared_buffers_bytes: f64,
    pub work_mem_bytes: f64,
    pub max_wal_size_bytes: f32,
    pub autovacuum_max_workers: f32,
    pub io_method: String,
    pub io_workers: f32,
    pub archive_mode: bool,
    pub archive_command: String,
    pub sync_replication: bool,
    pub synchronous_standby_names: String,
    pub has_pg_stat_statements: bool,
}

impl Default for PgCaps {
    fn default() -> Self {
        Self {
            pg_version: "18.0".into(),
            instance_name: "pg18-primary".into(),
            max_connections: 200.0,
            vcpu_cores: 8.0,
            shared_buffers_bytes: 8.0 * 1024.0 * 1024.0 * 1024.0,
            work_mem_bytes: 16.0 * 1024.0 * 1024.0,
            max_wal_size_bytes: 4.0 * 1024.0 * 1024.0 * 1024.0,
            autovacuum_max_workers: 3.0,
            io_method: "worker".into(),
            io_workers: 3.0,
            archive_mode: true,
            archive_command: "pgbackrest --stanza=main archive-push %p".into(),
            sync_replication: false,
            synchronous_standby_names: "".into(),
            has_pg_stat_statements: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeSpec {
    pub id: String,
    pub parent_id: Option<String>,
    pub zone: ZoneId,
    pub label: String,
    pub subtitle: String,
    pub tier: u8,
    pub required_views: Vec<String>,
    pub expandable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeSpec {
    pub from: String,
    pub to: String,
    pub label: String,
    pub sync_path: bool,
    pub flow_metric: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologyGraph {
    pub edition: Edition,
    pub intervals: PollIntervalsConfig,
    pub caps: PgCaps,
    pub nodes: Vec<NodeSpec>,
    pub edges: Vec<EdgeSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeScore {
    pub node_id: String,
    pub parent_id: Option<String>,
    pub zone: ZoneId,
    pub avg_score: f32,
    pub peak_score: f32,
    pub metrics: HashMap<String, f32>,
}

/// How a node of the engine map gets its values on this server.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    /// Read per session from the extension's shared-memory sampler (or pg_stat_activity).
    Sampled,
    /// Read from statistics views or the OS as measured values.
    Measured,
    /// Only a cluster-wide total is collected, not per session.
    TotalsOnly,
    /// Derived from other signals.
    Estimated,
    /// Nothing is collected for it on this server (feature off, version too old, not configured).
    NotCollected,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogRegion {
    pub id: String,
    pub label: String,
}

/// A wait event this server knows (pg_wait_events, PG 17+), as mapped to a node.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogEvent {
    /// "Type:Name", spelled as this server spells it.
    pub ev: String,
    pub desc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogNode {
    pub id: String,
    pub region: String,
    /// Position within its region.
    pub row: u32,
    pub label: String,
    pub short: String,
    /// wait | hook | os | rate | proc | auto
    pub kind: String,
    /// What feeds it: wait events, views, hooks, OS files.
    pub sources: Vec<String>,
    pub coverage: Coverage,
    pub coverage_note: String,
    pub desc: String,
    /// Wait events of this server that map here (empty when the server cannot list them).
    pub events: Vec<CatalogEvent>,
    /// Created for a wait event the catalog has no rule for.
    pub auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogEdge {
    pub a: String,
    pub b: String,
}

/// The engine map for this server: regions, nodes, edges, how each node is collected, and
/// which wait events go where. Built by the server from its rules, the PostgreSQL version and
/// extension features; nodes for unknown wait events are added when they are first seen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Catalog {
    /// Bumped on every change, so clients can tell a newer catalog.
    pub rev: u64,
    pub pg_version: String,
    pub extension_version: String,
    pub regions: Vec<CatalogRegion>,
    pub nodes: Vec<CatalogNode>,
    pub edges: Vec<CatalogEdge>,
    /// Version and configuration notes worth showing (e.g. renamed wait events).
    pub notes: Vec<String>,
    /// Wait events of this server that no rule maps; they get an auto node when seen.
    pub unmapped: Vec<CatalogEvent>,
}

/// One SLRU cache (pg_stat_slru), per second over the last health interval.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SlruStat {
    pub name: String,
    pub hit_per_s: f64,
    pub read_per_s: f64,
    pub written_per_s: f64,
    pub zeroed_per_s: f64,
    pub flushes_per_s: f64,
    pub truncates_per_s: f64,
    /// hits / (hits + reads) in the interval; None without access.
    pub hit_ratio: Option<f64>,
}

/// A replication slot and the WAL and xmin it holds back.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SlotStat {
    pub name: String,
    /// physical | logical
    pub kind: String,
    pub database: Option<String>,
    pub active: bool,
    pub active_pid: Option<i32>,
    /// reserved | extended | unreserved | lost
    pub wal_status: Option<String>,
    pub retained_bytes: Option<i64>,
    pub safe_wal_size: Option<i64>,
    pub xmin_age: Option<i64>,
    pub catalog_xmin_age: Option<i64>,
    /// PG 17+
    pub inactive_since_ms: Option<i64>,
    pub conflicting: Option<bool>,
    pub invalidation_reason: Option<String>,
}

/// A standby (or logical receiver) this server sends WAL to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ReplicaStat {
    pub pid: i32,
    pub application_name: String,
    pub client_addr: String,
    pub state: String,
    pub sync_state: String,
    pub sent_lag_bytes: Option<i64>,
    pub replay_lag_bytes: Option<i64>,
    pub write_lag_ms: Option<i64>,
    pub flush_lag_ms: Option<i64>,
    pub replay_lag_ms: Option<i64>,
    /// physical | logical (from the slot the sender uses; physical without one).
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub slot_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct XidStat {
    pub database: String,
    pub xid_age: i64,
    pub mxid_age: i64,
}

/// Something that keeps the xmin horizon back: vacuum cannot remove rows newer than it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct XminHolder {
    /// backend | prepared | slot
    pub kind: String,
    pub who: String,
    pub xid_age: i64,
    /// When its transaction started (backend, prepared); None for slots.
    pub since_ms: Option<i64>,
    pub pid: Option<i32>,
}

/// This server as a standby.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct RecoveryStat {
    /// streaming | waiting | stopping | … ; "none" without a WAL receiver.
    pub receiver_status: String,
    pub sender_host: String,
    /// Received but not yet replayed.
    pub replay_backlog_bytes: Option<i64>,
    /// Since the last replayed transaction committed on the primary.
    pub last_replay_age_ms: Option<i64>,
    pub replay_paused: bool,
    /// primary_conninfo is set: this standby is meant to stream.
    #[serde(default)]
    pub streams: bool,
    #[serde(default)]
    pub sender_port: Option<i32>,
}

/// A logical replication subscription on this server (pg_stat_subscription, one row per apply worker).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SubStat {
    pub name: String,
    pub enabled: bool,
    /// The publisher, from the subscription's conninfo (empty when it cannot be read).
    pub host: String,
    pub port: Option<i32>,
    pub pid: Option<i32>,
    /// Since the last message from the publisher.
    pub last_msg_age_ms: Option<i64>,
    /// apply_error_count + sync_error_count (PG 15+).
    pub errors: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HealthWarning {
    /// Stable per subject, e.g. "slot:standby1" or "xid_age": alerts and dedup use it.
    pub key: String,
    /// warn | critical
    pub level: String,
    pub title: String,
    pub detail: String,
}

/// Slow-moving server state read every 10 s: wraparound, slots, replication, SLRU.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Health {
    pub ts_ms: i64,
    pub in_recovery: bool,
    pub freeze_max_age: i64,
    pub mxid_freeze_max_age: i64,
    pub databases: Vec<XidStat>,
    pub xmin_holders: Vec<XminHolder>,
    pub slots: Vec<SlotStat>,
    pub replicas: Vec<ReplicaStat>,
    pub recovery: Option<RecoveryStat>,
    pub slru: Vec<SlruStat>,
    #[serde(default)]
    pub subscriptions: Vec<SubStat>,
    /// max_slot_wal_keep_size in bytes; None when unlimited (-1).
    #[serde(default)]
    pub max_slot_wal_keep_bytes: Option<i64>,
    /// pg_stat_archiver; None when it could not be read.
    #[serde(default)]
    pub archiver: Option<ArchStat>,
    /// From the per-database round: the tables whose freeze age is highest, across databases.
    #[serde(default)]
    pub old_tables: Vec<FreezeTable>,
    /// Indexes left invalid (a failed or running CREATE INDEX CONCURRENTLY).
    #[serde(default)]
    pub invalid_indexes: Vec<ObjRef>,
    /// The sequences closest to their limit (non-cycling), most used first.
    #[serde(default)]
    pub sequences: Vec<SeqStat>,
    /// When the per-database round these lists come from ran; None before the first.
    #[serde(default)]
    pub objects_ms: Option<i64>,
    /// Lists above that could not be read, so their emptiness is no answer.
    #[serde(default)]
    pub objects_errors: Vec<ObjError>,
    /// Sequences the monitoring account may not read (no USAGE or SELECT): not checked.
    #[serde(default)]
    pub seq_unreadable: i64,
    pub warnings: Vec<HealthWarning>,
    /// Parts that could not be read (permissions, version), e.g. "slots: permission denied".
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ArchStat {
    /// archive_mode: off, on, always.
    pub mode: String,
    pub archived_count: i64,
    pub failed_count: i64,
    pub last_archived_ms: Option<i64>,
    pub last_failed_ms: Option<i64>,
    pub last_failed_wal: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FreezeTable {
    pub database: String,
    /// schema.table (its TOAST table counted in).
    pub name: String,
    pub xid_age: i64,
    pub mxid_age: i64,
    pub bytes: i64,
    pub last_vacuum_ms: Option<i64>,
}

/// A per-database object list that could not be read: kind is freeze, invalid, seqs, or db
/// (the database itself could not be visited).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ObjError {
    pub database: String,
    pub kind: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ObjRef {
    pub database: String,
    pub name: String,
    pub table: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SeqStat {
    pub database: String,
    pub name: String,
    pub data_type: String,
    pub last_value: i64,
    pub max_value: i64,
    /// Share of the range used, 0..1.
    pub used: f64,
}

/// A period in which one wait class was the bottleneck, as the server's judge saw it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Incident {
    /// Unique: the start time.
    pub id: i64,
    /// When the bottleneck was first judged (10 s window, so it began up to 10 s earlier).
    pub start_ms: i64,
    /// When it was last judged; the end once closed.
    pub last_ms: i64,
    /// Set once closed (15 s without this bottleneck); None while ongoing.
    pub end_ms: Option<i64>,
    /// Wait class: cpu, io, wal, sync_rep, lock, lwlock, buffer_pin, temp, other.
    pub class: String,
    pub label: String,
    pub headline: String,
    /// At the worst moment: DB time, the class's sessions and share of DB time.
    pub peak_ms: i64,
    pub peak_db_time: f32,
    pub peak_class_aas: f32,
    pub peak_share: f32,
    pub cpu_cores: f32,
    /// Supporting signals at the worst moment.
    pub evidence: Vec<String>,
    /// Lock incidents: the session at the head of the waits, e.g. "PID 4251 (batch) · 5 waiting" (in the server language).
    pub blocker: Option<String>,
}

/// Sessions in one node, from the session sampler.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeAgg {
    pub id: String,
    /// Active sessions in the node at the latest sample (an integer: sessions are counted).
    pub now: u32,
    /// Time-weighted average over the window: 0.2 = one session for a fifth of the time.
    pub avg: f32,
    /// Most sessions seen in the node at one sample in the window.
    pub peak: u32,
}

/// Sessions moving from node `a` to node `b` within the window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeMove {
    pub a: String,
    pub b: String,
    pub count: u32,
    pub per_s: f32,
}

/// Per-node aggregates over the last 10 s (shorter right after sampling starts or resumes).
/// Nodes and moves that are all zero are left out.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct NodeFlow {
    pub ts_ms: i64,
    pub window_ms: i64,
    pub nodes: Vec<NodeAgg>,
    pub moves: Vec<NodeMove>,
}

/// One stretch of a session's path: in `node` from `ts_ms` for `dur_ms`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PathStep {
    pub ts_ms: i64,
    pub node: String,
    pub ev: String,
    pub act: bool,
    pub dur_ms: i64,
    /// The stretch began before the path window; `ts_ms` is the window's start.
    pub since_before: bool,
}

/// One process as the session sampler sees it, already mapped to a node of the engine map.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SessionState {
    pub pid: i32,
    /// application_name, or the backend type for processes without one.
    pub app: String,
    /// "client" for client backends, otherwise the backend type (checkpointer, io worker, ...).
    pub kind: String,
    /// Engine-map node id (cl.read, q.exec, c.row, s.read, d.wsync, b.ckpt, ...).
    pub node: String,
    /// Wait event as Type:Name, or a description when not waiting.
    pub ev: String,
    /// Doing database work (not idle).
    pub act: bool,
    /// Idle inside an open transaction.
    pub itx: bool,
    /// Sessions this one waits for (lock waits only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blk: Vec<i32>,
    /// Current or last statement (active and idle-in-transaction sessions only), truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    /// Database, role and client address (pg_stat_activity); empty for background processes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub db: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub usr: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub addr: String,
}

/// Session changes at one sampling instant: new or changed sessions, and those that ended.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionFrame {
    pub ts_ms: i64,
    pub upsert: Vec<SessionState>,
    pub gone: Vec<i32>,
    /// Buffer evictions per second and WAL segments waiting for archive.
    pub evict_s: f32,
    pub archive_ready: f32,
    /// Runnable threads on the database host (0 when unknown). Above the vCPU count, the
    /// excess of sessions running on CPU are queueing for it.
    #[serde(default)]
    pub run_queue: f32,
    /// Per-process CPU since the previous reading (extension 0.7+, about once a second).
    /// Present: a complete reading, processes not listed used no CPU. Absent: no new reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<Vec<ProcCpu>>,
}

/// One process's CPU use over the last reading interval, from the operating system.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcCpu {
    pub pid: i32,
    /// On a CPU, % of one core.
    pub cpu: f32,
    /// Runnable but waiting for a CPU, % of the time. None when the kernel keeps no scheduler statistics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<f32>,
}

/// Where the database's time goes, and what it means. Produced by the judgment engine from
/// average active sessions (AAS) per wait class over the viewer's window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Verdict {
    /// idle | ok | busy | bottleneck | no_data
    pub state: String,
    /// The zone holding the largest share of DB time when state is bottleneck or busy.
    pub primary_zone: Option<ZoneId>,
    /// The wait class behind `primary_zone` (cpu, io, wal, sync_rep, lock, lwlock, buffer_pin).
    pub primary_class: Option<String>,
    /// One sentence for the top of the screen.
    pub headline: String,
    /// Average active sessions, excluding sessions waiting on their client.
    pub db_time_aas: f32,
    pub cpu_cores: f32,
    /// db_time_aas as % of the CPU cores.
    pub load_pct: f32,
    pub classes: Vec<ClassShare>,
    /// Supporting signals that are unusual compared with the learned baseline, strongest first.
    pub evidence: Vec<Evidence>,
    /// 0 normal, 1 warn, 2 critical: the highest level among `reasons`.
    #[serde(default)]
    pub level: u8,
    /// Which criteria held (indicator, measured value, the threshold it crossed).
    #[serde(default)]
    pub reasons: Vec<Reason>,
}

/// One criterion that held in a judgment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reason {
    /// The criteria key (cpu_pct, wait_sessions, evict_ratio, archive_ready, …).
    pub key: String,
    /// The wait class it is about, if any.
    #[serde(default)]
    pub class: Option<String>,
    pub level: u8,
    pub value: f32,
    pub limit: f32,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClassShare {
    pub class: String,
    pub label: String,
    pub zone: ZoneId,
    pub aas: f32,
    /// Fraction of db_time_aas, 0–1.
    pub share: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Evidence {
    pub metric: String,
    pub label: String,
    pub zone: ZoneId,
    pub value: f32,
    /// Learned typical value; None while the baseline is still being learned.
    pub baseline: Option<f32>,
    /// How unusual: standard deviations above the baseline (or a fixed severity for rule-based signals).
    pub z: f32,
    pub note: String,
    /// value / max(baseline, the signal's floor): how many times the usual, safe near zero.
    #[serde(default)]
    pub ratio: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionTrace {
    pub pid: i32,
    pub ts_ms: i64,
    pub state: String,
    pub wait_event_type: Option<String>,
    pub wait_event: Option<String>,
    pub active_nodes: Vec<String>,
    pub blocking_pids: Vec<i32>,
    pub backend_read_bytes: f64,
    pub backend_write_bytes: f64,
    pub backend_wal_bytes: f64,
}

/// Memory in bytes. `cache` is the page cache (host only).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MemStat {
    pub total_bytes: i64,
    pub used_bytes: i64,
    pub avail_bytes: i64,
    #[serde(default)]
    pub cache_bytes: i64,
}

/// One filesystem the cluster uses, and what of the cluster is on it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DiskStat {
    /// "data", "wal" or a tablespace name, joined when they share the filesystem.
    pub holds: Vec<String>,
    pub path: Option<String>,
    pub total_bytes: i64,
    pub used_bytes: i64,
    pub avail_bytes: i64,
}

/// The database host: CPU, memory and storage (every 5 s; sizes every 60 s).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HostStats {
    pub ts_ms: i64,
    pub cpu_cores: f32,
    /// Busy share of all CPUs over the last 5 s, 0-100 (None until two frames arrived).
    pub cpu_busy_pct: Option<f64>,
    pub cpu_iowait_pct: Option<f64>,
    /// Runnable processes waiting beyond the running ones.
    pub run_queue: Option<f64>,
    /// None without xray_host() (no pg_xray extension, or not Linux).
    pub memory: Option<MemStat>,
    /// The cgroup memory limit PostgreSQL runs under, when there is one.
    pub cgroup_memory: Option<MemStat>,
    pub swap: Option<MemStat>,
    pub shared_buffers_bytes: i64,
    pub disks: Vec<DiskStat>,
    /// Sum of pg_database_size over all databases, and the size of pg_wal (0 when unknown).
    pub db_bytes: i64,
    pub wal_bytes: i64,
    /// What could not be read, for the inspector.
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerMessage {
    Topology {
        graph: TopologyGraph,
    },
    /// The engine map of this server; sent on connect and again whenever it changes.
    Catalog {
        catalog: Catalog,
    },
    /// Per-node sessions now, 10 s averages and moves; every collector tick while live.
    NodeFlow {
        flow: NodeFlow,
    },
    /// Incidents, newest first: on connect (recent ones) and in reply to `incidents_range`.
    Incidents {
        incidents: Vec<Incident>,
    },
    /// Wraparound, slots, replication and SLRU state (every 10 s).
    Health {
        health: Health,
    },
    /// The database host's CPU, memory and storage (every 5 s).
    Host {
        host: HostStats,
    },
    /// An incident opened, got worse, or closed.
    IncidentUpdate {
        incident: Incident,
    },
    /// Reply to `session_path`: the session's nodes over the last 30 s (empty if unknown).
    SessionPath {
        pid: i32,
        steps: Vec<PathStep>,
    },
    TickUpdate {
        ts_ms: i64,
        /// Age of the newest collector frame behind these scores; -1 when there is none yet.
        /// Above ~2 s the data is not live (database unreachable or collector stopped).
        data_age_ms: i64,
        window_secs: f64,
        source_tier: String,
        scores: Vec<NodeScore>,
        verdict: Verdict,
        dropped_frames: u64,
    },
    /// First message on a connection: what this server is and who is looking.
    Hello {
        /// "live" (PostgreSQL) or "demo" (no PG_DSN: the browser runs its scenario simulator).
        mode: String,
        edition: Edition,
        user: String,
        role: String,
        login: bool,
        instance: String,
        pg_version: String,
        cores: f32,
        /// How far back session history goes in this edition, seconds.
        history_secs: u32,
        /// The database host's clock as of the newest collector frame (0 when none yet).
        /// Session timestamps are on this clock; history frames can be old when nobody watched.
        #[serde(default)]
        db_now_ms: i64,
    },
    /// The last `history_secs` of session frames, sent once after Hello.
    SessionsHistory {
        frames: Vec<SessionFrame>,
    },
    Sessions {
        frame: SessionFrame,
    },
    /// The judgment at a past moment (replay), from the same engine as the live verdict.
    /// `verdict` is None when that moment is neither in memory nor in storage.
    VerdictAt {
        end_ms: i64,
        window_ms: i64,
        source_tier: String,
        verdict: Option<Verdict>,
    },
    /// Pro: judgment over a stored period.
    RangeResult {
        start_ms: i64,
        end_ms: i64,
        source_tier: String,
        verdict: Verdict,
        scores: Vec<NodeScore>,
    },
    /// Pro: stored session states of a past period, as frames (the first holds the state at start).
    SessionsRange {
        start_ms: i64,
        end_ms: i64,
        frames: Vec<SessionFrame>,
        /// The period held more segments than one reply carries; frames stop early.
        truncated: bool,
    },
    SessionTraceUpdate {
        trace: SessionTrace,
    },
    DrilldownData {
        node_id: String,
        ts_ms: i64,
        rows: serde_json::Value,
    },
    Notice {
        level: String,
        message: String,
    },
    /// Collection settings: the extension's (xray.* in PostgreSQL) and the server's own.
    Settings {
        pg: Vec<PgSetting>,
        server: Vec<ServerSetting>,
        /// This viewer may change the extension's settings from the UI (admin, and the monitoring
        /// role may run ALTER SYSTEM on them and pg_reload_conf()).
        can_apply: bool,
        /// Why not, when it cannot (shown with the SQL to run by hand).
        reason: Option<String>,
    },
}

/// One xray.* setting as PostgreSQL reports it (pg_settings).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PgSetting {
    pub name: String,
    pub value: String,
    pub unit: Option<String>,
    pub min: Option<String>,
    pub max: Option<String>,
    pub default: String,
    /// sighup (applied on reload) or postmaster (needs a restart).
    pub context: String,
    pub desc: String,
    /// Changed in postgresql.auto.conf but waiting for a restart.
    pub pending_restart: bool,
    /// The monitoring account may ALTER SYSTEM this one.
    #[serde(default)]
    pub can: bool,
}

/// One server setting (environment variable, read at start).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerSetting {
    pub env: String,
    pub value: i64,
    pub default: i64,
    pub min: i64,
    pub max: i64,
    pub unit: String,
    pub desc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMessage {
    SetWindow {
        seconds: f64,
    },
    SetIntervals {
        tier1_ms: u64,
        tier2_ms: u64,
        tier3_ms: u64,
    },
    QueryRange {
        start_ms: i64,
        end_ms: i64,
    },
    /// The verdict over `window_ms` ending at `end_ms`: replay asks this so a past moment is
    /// judged the way it was live. Recent moments come from memory (every edition), older ones
    /// from storage (Pro).
    VerdictAt {
        end_ms: i64,
        window_ms: i64,
    },
    /// Pro: replay sessions of a past period (at most 15 minutes).
    QuerySessions {
        start_ms: i64,
        end_ms: i64,
    },
    RefreshSettings,
    /// Asks for a Settings message.
    GetSettings,
    /// Admin: ALTER SYSTEM SET each xray.* setting, then reload. Values are checked against
    /// PostgreSQL's own range first; nothing is changed when one is out of range.
    SetPgSettings {
        values: Vec<(String, String)>,
    },
    TraceSession {
        pid: Option<i32>,
    },
    /// Ask for stored incidents overlapping a period (Pro; Free answers from memory).
    IncidentsRange {
        start_ms: i64,
        end_ms: i64,
    },
    /// Ask for one session's path over the last 30 s.
    SessionPath {
        pid: i32,
    },
    SubscribeNode {
        node_id: String,
    },
    UnsubscribeNode {
        node_id: String,
    },
}

#[cfg(test)]
mod tests {
    /// `Name = N` pairs of the MetricId enum in a source file.
    fn variants(src: &str) -> Vec<(String, String)> {
        let start = src.find("pub enum MetricId {").expect("MetricId");
        let body = &src[start..start + src[start..].find("\n}").expect("end of MetricId")];
        body.lines()
            .filter_map(|l| {
                let (name, num) = l.trim().trim_end_matches(',').split_once(" = ")?;
                Some((name.to_string(), num.to_string()))
            })
            .collect()
    }

    #[test]
    fn metric_positions_match_the_extension() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../extension/crates/pg_xray/src/metrics.rs");
        let Ok(ext) = std::fs::read_to_string(path) else {
            eprintln!("extension tree not found at {path}: not compared");
            return;
        };
        let ours = variants(include_str!("lib.rs"));
        assert!(ours.len() > 40);
        assert_eq!(variants(&ext), ours, "server MetricId differs from the extension's metrics.rs");
    }
}
