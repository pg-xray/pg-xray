//! The metric vector `xray_drain()` returns: one value per `MetricId`, in this order.
//!
//! This order is the interface between the extension and whatever reads it (the PG X-Ray
//! server reads it by position). Only ever add metrics at the end, before `Count`; never
//! reorder, renumber or remove one. Counters are cumulative; readers turn them into rates.

#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
