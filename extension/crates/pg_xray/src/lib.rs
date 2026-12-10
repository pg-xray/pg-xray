//! pg_xray: the PG X-Ray collector for PostgreSQL 16 and 18 (15, 17 and 19 build).
//!
//! A background worker samples engine statistics into a shared-memory ring.
//! The monitoring server drains the ring with `xray_drain(epoch, last_seq)`.
//!
//! Must be loaded through `shared_preload_libraries = 'pg_xray'`.
//!
//! Collection settings are GUCs that take effect on `SELECT pg_reload_conf()`:
//!   xray.sample_interval_ms      session/wait sampling (tier 1), default 250
//!   xray.stats_interval_ms       I/O, WAL, checkpoint, archive, replication (tier 2), default 2000
//!   xray.slow_stats_interval_ms  SLRU, pg_stat_statements (tier 3), default 10000
//!   xray.cpu_budget_percent      the collector's CPU ceiling, % of all CPUs, default 5
//! All load comes from the collector process itself (its SPI queries run in it), so its own
//! CPU time is the cost. When it exceeds the budget, every interval is stretched until it fits;
//! `SELECT * FROM xray_status()` shows the measured share and the stretch factor.
// pgrx table functions declare their columns in the return type.
#![allow(clippy::type_complexity)]

use pgrx::atomics::PgAtomic;
use pgrx::bgworkers::*;
use pgrx::guc::{GucContext, GucFlags, GucRegistry, GucSetting};
use pgrx::lwlock::PgLwLock;
use pgrx::prelude::*;
use pgrx::{pg_shmem_init, PGRXSharedMemory};
use std::ffi::CString;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use metrics::{MetricId, METRIC_DIM};

pgrx::pg_module_magic!();

#[cfg(not(any(feature = "pg15", feature = "pg16", feature = "pg17", feature = "pg18", feature = "pg19")))]
compile_error!("pg_xray supports PostgreSQL 15 to 19: build with one of the features pg15 ... pg19");

mod host;
mod metrics;
mod plans;
mod sessions;

/// 25 min at the default 250 ms; 6 s at the shortest (1 ms), still well above the server's drain interval.
const RING_SLOTS: usize = 6000;
/// How often the collector re-measures its own CPU share.
const BUDGET_WINDOW_MS: i64 = 10_000;
const MAX_STRETCH: f64 = 20.0;

#[derive(Copy, Clone)]
#[repr(C)]
pub struct ShmemSlot {
    pub seq_id: u64,
    pub ts_ms: i64,
    /// Highest tier refreshed in this frame (1, 2 or 3). Tier 3 frames also refresh tier 2.
    pub tier: u8,
    /// Cumulative counters are kept in f64: f32 loses whole megabytes on large WAL/IO counters.
    pub values: [f64; METRIC_DIM],
}

impl Default for ShmemSlot {
    fn default() -> Self {
        Self { seq_id: 0, ts_ms: 0, tier: 1, values: [0.0; METRIC_DIM] }
    }
}

#[derive(Copy, Clone)]
#[repr(C)]
pub struct XrayRingBuffer {
    /// Set when shared memory is created, i.e. once per postmaster start.
    /// Lets the reader notice a restart, where `next_seq_id` starts again from 1.
    pub epoch_ms: i64,
    pub next_seq_id: u64,
    pub write_idx: usize,
    pub count: usize,
    pub overwritten: u64,
    /// Written by the collector for xray_status().
    pub status: CollectorStatus,
}

/// The frame slots live in their own shared memory region, guarded by `XRAY_RING`'s lock.
/// Kept out of the lock-guarded struct because pgrx builds that struct's initial value on
/// the stack and passes it by value: megabytes of slots overflowed the postmaster's stack.
static mut RING_SLOTS_PTR: *mut ShmemSlot = std::ptr::null_mut();
static mut PREV_SHMEM_REQUEST: pg_sys::shmem_request_hook_type = None;
static mut PREV_SHMEM_STARTUP: pg_sys::shmem_startup_hook_type = None;
const RING_SLOTS_NAME: &std::ffi::CStr = c"pg_xray_ring_slots";

#[pg_guard]
unsafe extern "C-unwind" fn ring_slots_request() {
    unsafe {
        if let Some(prev) = PREV_SHMEM_REQUEST {
            prev();
        }
        pg_sys::RequestAddinShmemSpace(size_of::<ShmemSlot>() * RING_SLOTS);
        pg_sys::RequestAddinShmemSpace(plans::SHM_SIZE);
    }
}

#[pg_guard]
unsafe extern "C-unwind" fn ring_slots_startup() {
    unsafe {
        if let Some(prev) = PREV_SHMEM_STARTUP {
            prev();
        }
        let init_lock = &raw mut (*pg_sys::MainLWLockArray.add(21)).lock; // AddinShmemInitLock
        pg_sys::LWLockAcquire(init_lock, pg_sys::LWLockMode::LW_EXCLUSIVE);
        let mut found = false;
        let p = pg_sys::ShmemInitStruct(RING_SLOTS_NAME.as_ptr(), size_of::<ShmemSlot>() * RING_SLOTS, &mut found).cast::<ShmemSlot>();
        if !found {
            for i in 0..RING_SLOTS {
                p.add(i).write(ShmemSlot::default());
            }
        }
        RING_SLOTS_PTR = p;
        let mut found_plans = false;
        let pp = pg_sys::ShmemInitStruct(c"pg_xray_plan_slots".as_ptr(), plans::SHM_SIZE, &mut found_plans).cast::<u8>();
        plans::attach(pp, found_plans);
        pg_sys::LWLockRelease(init_lock);
    }
}

/// The frame slots. Call only while holding `XRAY_RING`'s lock (shared to read, exclusive to write).
#[allow(clippy::mut_from_ref)]
fn ring_slots<T>(_held: &T) -> &mut [ShmemSlot] {
    unsafe {
        assert!(!RING_SLOTS_PTR.is_null(), "pg_xray ring slots not attached");
        std::slice::from_raw_parts_mut(RING_SLOTS_PTR, RING_SLOTS)
    }
}

unsafe impl PGRXSharedMemory for XrayRingBuffer {}

#[derive(Copy, Clone, Default)]
#[repr(C)]
pub struct CollectorStatus {
    pub sample_ms: i32,
    pub stats_ms: i32,
    pub slow_stats_ms: i32,
    pub budget_pct: f64,
    /// Collector CPU time over the last window, as % of all CPUs and of one CPU.
    pub cpu_pct_total: f64,
    pub cpu_pct_one_core: f64,
    pub ncpu: i32,
    /// Factor applied to every interval to stay within the budget (1 = as configured).
    pub stretch: f64,
    pub measured_at_ms: i64,
    pub session_ms: i32,
    pub proc_cpu_ms: i32,
    /// Latest wall-clock time this cluster has seen (kept across restarts in $PGDATA/pg_xray.clock).
    /// A clock set back below it does not move it back, so readers that need time never to run
    /// backwards (expiry dates, say) can use it.
    pub clock_hwm_ms: i64,
}

impl Default for XrayRingBuffer {
    fn default() -> Self {
        Self { epoch_ms: current_unix_ms(), next_seq_id: 1, write_idx: 0, count: 0, overwritten: 0, status: CollectorStatus::default() }
    }
}

static XRAY_RING: PgLwLock<XrayRingBuffer> = unsafe { PgLwLock::new(c"pg_xray_ring") };
/// Planning time (microseconds) and count of every backend, accumulated by the planner hook.
static PLAN_US: PgAtomic<AtomicU64> = unsafe { PgAtomic::new(c"pg_xray_plan_us") };
static PLAN_COUNT: PgAtomic<AtomicU64> = unsafe { PgAtomic::new(c"pg_xray_plan_count") };
/// Execution stage: time in top-level ExecutorRun, and top-level executor starts.
static EXEC_US: PgAtomic<AtomicU64> = unsafe { PgAtomic::new(c"pg_xray_exec_us") };
static EXEC_COUNT: PgAtomic<AtomicU64> = unsafe { PgAtomic::new(c"pg_xray_exec_count") };
/// Parse stage: from receiving a statement to the end of its parse analysis.
static PARSE_US: PgAtomic<AtomicU64> = unsafe { PgAtomic::new(c"pg_xray_parse_us") };
static PARSE_COUNT: PgAtomic<AtomicU64> = unsafe { PgAtomic::new(c"pg_xray_parse_count") };

static XRAY_DATABASE: GucSetting<Option<CString>> = GucSetting::<Option<CString>>::new(Some(c"postgres"));
static SAMPLE_MS: GucSetting<i32> = GucSetting::<i32>::new(250);
static STATS_MS: GucSetting<i32> = GucSetting::<i32>::new(2_000);
static SLOW_STATS_MS: GucSetting<i32> = GucSetting::<i32>::new(10_000);
static CPU_BUDGET_PCT: GucSetting<f64> = GucSetting::<f64>::new(5.0);
/// Planning time measured by the planner hook (two clock reads per statement).
/// High-frequency session sampler (PGPROC reads, no SQL). 0 = off.
static SESSION_MS: GucSetting<i32> = GucSetting::<i32>::new(50);
/// Per-process CPU time from /proc. 0 = off.
static PROC_CPU_MS: GucSetting<i32> = GucSetting::<i32>::new(1_000);
static TRACK_PLANNING: GucSetting<bool> = GucSetting::<bool>::new(true);
static TRACK_EXECUTION: GucSetting<bool> = GucSetting::<bool>::new(true);
/// Test hook: adds a query that always fails to every sample, to exercise error isolation.
static DEBUG_FAIL_QUERY: GucSetting<bool> = GucSetting::<bool>::new(false);

// Reading the ring is for monitoring roles only.
pgrx::extension_sql!(
    r#"
REVOKE ALL ON FUNCTION xray_drain(bigint, bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION xray_status() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION xray_drain(bigint, bigint) TO pg_monitor;
GRANT EXECUTE ON FUNCTION xray_status() TO pg_monitor;
REVOKE ALL ON FUNCTION xray_session_drain(bigint, bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION xray_session_drain(bigint, bigint) TO pg_monitor;
REVOKE ALL ON FUNCTION xray_session_cpu() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION xray_session_cpu() TO pg_monitor;
REVOKE ALL ON FUNCTION xray_host() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION xray_host() TO pg_monitor;
REVOKE ALL ON FUNCTION xray_plan_current() FROM PUBLIC;
REVOKE ALL ON FUNCTION xray_plan_drain(bigint, bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION xray_plan_forget() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION xray_plan_current() TO pg_monitor;
GRANT EXECUTE ON FUNCTION xray_plan_drain(bigint, bigint) TO pg_monitor;
GRANT EXECUTE ON FUNCTION xray_plan_forget() TO pg_monitor;
"#,
    name = "xray_grants",
    finalize
);

#[pg_guard]
pub extern "C-unwind" fn _PG_init() {
    if !unsafe { pg_sys::process_shared_preload_libraries_in_progress } {
        error!("pg_xray must be loaded via shared_preload_libraries");
    }

    GucRegistry::define_string_guc(
        c"xray.database",
        c"Database the pg_xray collector connects to.",
        c"Cluster-wide views are read from here. pg_stat_statements is used only if it is installed in this database.",
        &XRAY_DATABASE,
        GucContext::Postmaster,
        GucFlags::default(),
    );
    GucRegistry::define_int_guc(
        c"xray.sample_interval_ms",
        c"Interval of session and wait-event sampling.",
        c"Tier 1: pg_stat_activity, pg_aios. Applied on reload.",
        &SAMPLE_MS,
        1,
        10_000,
        GucContext::Sighup,
        GucFlags::UNIT_MS,
    );
    GucRegistry::define_int_guc(
        c"xray.stats_interval_ms",
        c"Interval of I/O, WAL, checkpoint, archive and replication statistics.",
        c"Tier 2. Never shorter than xray.sample_interval_ms. Applied on reload.",
        &STATS_MS,
        1,
        600_000,
        GucContext::Sighup,
        GucFlags::UNIT_MS,
    );
    GucRegistry::define_int_guc(
        c"xray.slow_stats_interval_ms",
        c"Interval of SLRU, vacuum and pg_stat_statements statistics.",
        c"Tier 3. Never shorter than xray.stats_interval_ms. Applied on reload.",
        &SLOW_STATS_MS,
        1,
        3_600_000,
        GucContext::Sighup,
        GucFlags::UNIT_MS,
    );
    GucRegistry::define_float_guc(
        c"xray.cpu_budget_percent",
        c"CPU the collector may use, in percent of all CPUs.",
        c"Measured every 10 s from the collector's own CPU time. Above it, all intervals are stretched (up to 20x) until it fits. Applied on reload.",
        &CPU_BUDGET_PCT,
        0.1,
        100.0,
        GucContext::Sighup,
        GucFlags::default(),
    );

    GucRegistry::define_int_guc(
        c"xray.session_sample_interval_ms",
        c"Interval of the per-process session sampler (0 = off).",
        c"Reads each process's wait event from shared memory, without SQL. Only changes are recorded. Down to 1 ms (the latch timer's unit); short intervals cost CPU, bounded by xray.cpu_budget_percent. Applied on reload.",
        &SESSION_MS,
        0,
        10_000,
        GucContext::Sighup,
        GucFlags::UNIT_MS,
    );
    GucRegistry::define_int_guc(
        c"xray.proc_cpu_interval_ms",
        c"Interval of per-process CPU time reads from the operating system (0 = off).",
        c"Reads /proc/<pid>/stat and /proc/<pid>/schedstat of each non-idle process (Linux). Down to 1 ms. Needs the session sampler. Applied on reload.",
        &PROC_CPU_MS,
        0,
        60_000,
        GucContext::Sighup,
        GucFlags::UNIT_MS,
    );
    GucRegistry::define_bool_guc(
        c"xray.track_planning",
        c"Measure parse and planning time of every statement.",
        c"Two clock reads per planned statement and one per parsed message in each backend. Applied on reload.",
        &TRACK_PLANNING,
        GucContext::Sighup,
        GucFlags::default(),
    );

    GucRegistry::define_bool_guc(
        c"xray.track_execution",
        c"Measure execution time of every top-level statement.",
        c"Two clock reads per executor run in each backend. Applied on reload.",
        &TRACK_EXECUTION,
        GucContext::Sighup,
        GucFlags::default(),
    );

    GucRegistry::define_bool_guc(
        c"xray.debug_fail_query",
        c"Test only: run a failing query in every sample.",
        c"Used by the test suite to check that one failing query does not stop collection.",
        &DEBUG_FAIL_QUERY,
        GucContext::Sighup,
        GucFlags::NO_SHOW_ALL,
    );

    pg_shmem_init!(XRAY_RING);
    unsafe {
        PREV_SHMEM_REQUEST = pg_sys::shmem_request_hook;
        pg_sys::shmem_request_hook = Some(ring_slots_request);
        PREV_SHMEM_STARTUP = pg_sys::shmem_startup_hook;
        pg_sys::shmem_startup_hook = Some(ring_slots_startup);
    }
    {
        use sessions::XRAY_SESS;
        pg_shmem_init!(XRAY_SESS);
    }
    plans::init();
    {
        pg_shmem_init!(PLAN_US = AtomicU64::new(0));
    }
    {
        pg_shmem_init!(PLAN_COUNT = AtomicU64::new(0));
    }
    {
        pg_shmem_init!(EXEC_US = AtomicU64::new(0));
    }
    {
        pg_shmem_init!(EXEC_COUNT = AtomicU64::new(0));
    }
    {
        pg_shmem_init!(PARSE_US = AtomicU64::new(0));
    }
    {
        pg_shmem_init!(PARSE_COUNT = AtomicU64::new(0));
    }
    unsafe {
        PREV_PLANNER = pg_sys::planner_hook;
        pg_sys::planner_hook = Some(xray_planner);
        PREV_PARSE = pg_sys::post_parse_analyze_hook;
        pg_sys::post_parse_analyze_hook = Some(xray_post_parse);
        PREV_EXEC_START = pg_sys::ExecutorStart_hook;
        pg_sys::ExecutorStart_hook = Some(xray_executor_start);
        PREV_EXEC_RUN = pg_sys::ExecutorRun_hook;
        pg_sys::ExecutorRun_hook = Some(xray_executor_run);
        PREV_EXEC_END = pg_sys::ExecutorEnd_hook;
        pg_sys::ExecutorEnd_hook = Some(xray_executor_end);
        pg_sys::RegisterXactCallback(Some(xray_xact_cb), std::ptr::null_mut());
        pg_sys::RegisterSubXactCallback(Some(xray_subxact_cb), std::ptr::null_mut());
    }

    BackgroundWorkerBuilder::new("pg_xray collector")
        .set_type("pg_xray collector")
        .set_function("xray_bgworker_main")
        .set_library("pg_xray")
        .enable_spi_access()
        .set_start_time(BgWorkerStartTime::ConsistentState)
        .set_restart_time(Some(Duration::from_secs(5)))
        .load();
}

static mut PREV_PLANNER: pg_sys::planner_hook_type = None;
/// Nesting depth of planner calls in this backend: only the outermost call is timed,
/// so planning of a function's statements inside planning is not counted twice.
static mut PLAN_DEPTH: u32 = 0;

/// Times every planning in every backend. Kept cheap: no PG_TRY block (the nesting depth is
/// reset by transaction-abort callbacks instead), and times are summed per backend and added
/// to shared memory at most every 100 ms (and when the backend exits), so backends do not
/// contend on one cache line. A busy-then-idle backend reports its last 100 ms at its next
/// statement or at exit.
/// Gives planning time without pg_stat_statements.track_planning (off by default).
#[pg_guard]
#[cfg(not(feature = "pg19"))]
unsafe extern "C-unwind" fn xray_planner(
    parse: *mut pg_sys::Query,
    query_string: *const std::ffi::c_char,
    cursor_options: std::ffi::c_int,
    bound_params: pg_sys::ParamListInfo,
) -> *mut pg_sys::PlannedStmt {
    unsafe {
        timed_plan(|| match PREV_PLANNER {
            Some(prev) => prev(parse, query_string, cursor_options, bound_params),
            None => pg_sys::standard_planner(parse, query_string, cursor_options, bound_params),
        })
    }
}

/// PG 19 passes the EXPLAIN state to the planner as well.
#[pg_guard]
#[cfg(feature = "pg19")]
unsafe extern "C-unwind" fn xray_planner(
    parse: *mut pg_sys::Query,
    query_string: *const std::ffi::c_char,
    cursor_options: std::ffi::c_int,
    bound_params: pg_sys::ParamListInfo,
    es: *mut pg_sys::ExplainState,
) -> *mut pg_sys::PlannedStmt {
    unsafe {
        timed_plan(|| match PREV_PLANNER {
            Some(prev) => prev(parse, query_string, cursor_options, bound_params, es),
            None => pg_sys::standard_planner(parse, query_string, cursor_options, bound_params, es),
        })
    }
}

unsafe fn timed_plan(call: impl Fn() -> *mut pg_sys::PlannedStmt) -> *mut pg_sys::PlannedStmt {
    unsafe {
        if PLAN_DEPTH > 0 || !TRACK_PLANNING.get() {
            return call();
        }
        let start = std::time::Instant::now();
        PLAN_DEPTH = 1;
        let result = call(); // an ERROR leaves through longjmp; the abort callbacks reset PLAN_DEPTH
        PLAN_DEPTH = 0;
        let now = std::time::Instant::now();
        LOCAL_PLAN_US += (now - start).as_micros() as u64;
        LOCAL_PLAN_N += 1;
        maybe_flush(now);
        result
    }
}

/// Adds this backend's sums to shared memory at most every 100 ms (and at exit).
unsafe fn maybe_flush(now: std::time::Instant) {
    unsafe {
        match LOCAL_FLUSHED {
            None => {
                // First plan in this backend: make sure the remainder is added when it exits.
                pg_sys::before_shmem_exit(Some(flush_plan_stats_at_exit), pg_sys::Datum::from(0usize));
                flush_plan_stats();
                LOCAL_FLUSHED = Some(now);
            }
            Some(t) if now.duration_since(t).as_millis() >= 100 => {
                flush_plan_stats();
                LOCAL_FLUSHED = Some(now);
            }
            _ => {}
        }
    }
}

static mut PREV_PARSE: pg_sys::post_parse_analyze_hook_type = None;
/// PG 19 made the jumble state a const pointer.
#[cfg(not(feature = "pg19"))]
type JumblePtr = *mut pg_sys::JumbleState;
#[cfg(feature = "pg19")]
type JumblePtr = *const pg_sys::JumbleState;
/// statement_timestamp() of the message whose parse was last timed: one measurement per
/// protocol message (Query, Parse or Bind).
static mut PARSE_STMT_TS: pg_sys::TimestampTz = 0;
static mut LOCAL_PARSE_US: u64 = 0;
static mut LOCAL_PARSE_N: u64 = 0;

/// Times the parse stage: PostgreSQL stamps each protocol message when it starts processing it
/// (statement_timestamp), and this hook runs right after parse analysis. The difference is the
/// raw parse plus the analysis of the message's first statement (a multi-statement Query string
/// is parsed at once; the analysis of its later statements is not counted). Parse analysis
/// inside planning or execution (SQL in functions, plan revalidation of nested statements) is
/// part of that stage and skipped. Client backends only; tied to xray.track_planning.
#[pg_guard]
unsafe extern "C-unwind" fn xray_post_parse(pstate: *mut pg_sys::ParseState, query: *mut pg_sys::Query, jstate: JumblePtr) {
    unsafe {
        if let Some(prev) = PREV_PARSE {
            prev(pstate, query, jstate);
        }
        if PLAN_DEPTH > 0 || EXEC_DEPTH > 0 || !TRACK_PLANNING.get() || pg_sys::MyBackendType != pg_sys::BackendType::B_BACKEND {
            return;
        }
        let ts = pg_sys::GetCurrentStatementStartTimestamp();
        if ts == PARSE_STMT_TS {
            return;
        }
        PARSE_STMT_TS = ts;
        let us = pg_sys::GetCurrentTimestamp() - ts;
        // A clock step, or a statement that waited (a lock in analysis) far beyond parsing.
        if !(0..600_000_000).contains(&us) {
            return;
        }
        LOCAL_PARSE_US += us as u64;
        LOCAL_PARSE_N += 1;
        maybe_flush(std::time::Instant::now());
    }
}

static mut PREV_EXEC_START: pg_sys::ExecutorStart_hook_type = None;
static mut PREV_EXEC_RUN: pg_sys::ExecutorRun_hook_type = None;
static mut PREV_EXEC_END: pg_sys::ExecutorEnd_hook_type = None;

/// The plan of a slow top-level statement, with actual rows (plans.rs), before the executor ends.
#[pg_guard]
unsafe extern "C-unwind" fn xray_executor_end(query_desc: *mut pg_sys::QueryDesc) {
    unsafe {
        plans::before_end(query_desc);
        match PREV_EXEC_END {
            Some(prev) => prev(query_desc),
            None => pg_sys::standard_ExecutorEnd(query_desc),
        }
    }
}
/// Nesting depth of ExecutorRun in this backend: statements run inside a function called by
/// a query are part of that query's execution, not counted again.
static mut EXEC_DEPTH: u32 = 0;
static mut LOCAL_EXEC_US: u64 = 0;
static mut LOCAL_EXEC_N: u64 = 0;

/// Counts top-level statement executions (a statement started while none is running).
#[pg_guard]
unsafe extern "C-unwind" fn xray_executor_start(query_desc: *mut pg_sys::QueryDesc, eflags: std::ffi::c_int) {
    unsafe {
        plans::before_start(query_desc, eflags, EXEC_DEPTH);
        match PREV_EXEC_START {
            Some(prev) => prev(query_desc, eflags),
            None => pg_sys::standard_ExecutorStart(query_desc, eflags),
        }
        plans::after_start(query_desc, eflags, EXEC_DEPTH);
        // EXPLAIN without ANALYZE starts an executor but never runs it.
        if EXEC_DEPTH == 0 && TRACK_EXECUTION.get() && eflags & pg_sys::EXEC_FLAG_EXPLAIN_ONLY as std::ffi::c_int == 0 {
            LOCAL_EXEC_N += 1;
        }
    }
}

/// Times top-level ExecutorRun: the execution stage of DB time. A cursor fetched in steps is
/// timed per fetch, so the time between fetches is not counted. An ERROR inside loses that run's
/// time (the abort callbacks reset the depth).
#[pg_guard]
#[cfg(any(feature = "pg18", feature = "pg19"))]
unsafe extern "C-unwind" fn xray_executor_run(query_desc: *mut pg_sys::QueryDesc, direction: pg_sys::ScanDirection::Type, count: u64) {
    unsafe {
        timed_run(|| match PREV_EXEC_RUN {
            Some(prev) => prev(query_desc, direction, count),
            None => pg_sys::standard_ExecutorRun(query_desc, direction, count),
        })
    }
}

/// PG 15 to 17 pass `execute_once` as well.
#[pg_guard]
#[cfg(any(feature = "pg15", feature = "pg16", feature = "pg17"))]
unsafe extern "C-unwind" fn xray_executor_run(
    query_desc: *mut pg_sys::QueryDesc,
    direction: pg_sys::ScanDirection::Type,
    count: u64,
    execute_once: bool,
) {
    unsafe {
        timed_run(|| match PREV_EXEC_RUN {
            Some(prev) => prev(query_desc, direction, count, execute_once),
            None => pg_sys::standard_ExecutorRun(query_desc, direction, count, execute_once),
        })
    }
}

unsafe fn timed_run(call: impl Fn()) {
    unsafe {
        if EXEC_DEPTH > 0 || !TRACK_EXECUTION.get() {
            EXEC_DEPTH += 1;
            call();
            EXEC_DEPTH -= 1;
            return;
        }
        let start = std::time::Instant::now();
        EXEC_DEPTH = 1;
        call();
        EXEC_DEPTH = 0;
        let now = std::time::Instant::now();
        LOCAL_EXEC_US += (now - start).as_micros() as u64;
        maybe_flush(now);
    }
}

unsafe fn flush_plan_stats() {
    unsafe {
        if LOCAL_PLAN_N > 0 {
            PLAN_US.get().fetch_add(LOCAL_PLAN_US, Ordering::Relaxed);
            PLAN_COUNT.get().fetch_add(LOCAL_PLAN_N, Ordering::Relaxed);
            LOCAL_PLAN_US = 0;
            LOCAL_PLAN_N = 0;
        }
        if LOCAL_PARSE_N > 0 {
            PARSE_US.get().fetch_add(LOCAL_PARSE_US, Ordering::Relaxed);
            PARSE_COUNT.get().fetch_add(LOCAL_PARSE_N, Ordering::Relaxed);
            LOCAL_PARSE_US = 0;
            LOCAL_PARSE_N = 0;
        }
        if LOCAL_EXEC_US > 0 || LOCAL_EXEC_N > 0 {
            EXEC_US.get().fetch_add(LOCAL_EXEC_US, Ordering::Relaxed);
            EXEC_COUNT.get().fetch_add(LOCAL_EXEC_N, Ordering::Relaxed);
            LOCAL_EXEC_US = 0;
            LOCAL_EXEC_N = 0;
        }
    }
}

#[pg_guard]
unsafe extern "C-unwind" fn flush_plan_stats_at_exit(_code: std::ffi::c_int, _arg: pg_sys::Datum) {
    unsafe { flush_plan_stats() };
}

static mut LOCAL_PLAN_US: u64 = 0;
static mut LOCAL_PLAN_N: u64 = 0;
static mut LOCAL_FLUSHED: Option<std::time::Instant> = None;

#[pg_guard]
unsafe extern "C-unwind" fn xray_xact_cb(event: pg_sys::XactEvent::Type, _arg: *mut std::ffi::c_void) {
    if event == pg_sys::XactEvent::XACT_EVENT_ABORT || event == pg_sys::XactEvent::XACT_EVENT_PARALLEL_ABORT {
        unsafe {
            PLAN_DEPTH = 0;
            EXEC_DEPTH = 0;
        }
        plans::reset();
    }
}

#[pg_guard]
unsafe extern "C-unwind" fn xray_subxact_cb(
    event: pg_sys::SubXactEvent::Type,
    _my: pg_sys::SubTransactionId,
    _parent: pg_sys::SubTransactionId,
    _arg: *mut std::ffi::c_void,
) {
    if event == pg_sys::SubXactEvent::SUBXACT_EVENT_ABORT_SUB {
        // Only planning is reset here: an executor run that caught the error inside a function
        // is still running, and its top-level call restores the depth when it returns.
        unsafe { PLAN_DEPTH = 0 };
    }
}

/// Bytes in temporary files that exist now, in every tablespace. Walked on disk because
/// pg_ls_tmpdir() does not descend into the per-query directories of parallel hash joins and
/// sorts, and pg_stat_database.temp_bytes only counts a file once it is closed.
fn temp_files_bytes() -> f64 {
    fn walk(dir: &std::path::Path, depth: u32) -> u64 {
        let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
        let mut n = 0;
        for e in rd.flatten() {
            let Ok(md) = e.metadata() else { continue };
            if md.is_dir() {
                if depth < 4 {
                    n += walk(&e.path(), depth + 1);
                }
            } else {
                n += md.len();
            }
        }
        n
    }
    // The worker's working directory is the data directory.
    let mut total = walk(std::path::Path::new("base/pgsql_tmp"), 0);
    if let Ok(ts) = std::fs::read_dir("pg_tblspc") {
        for t in ts.flatten() {
            if let Ok(versions) = std::fs::read_dir(t.path()) {
                for v in versions.flatten() {
                    total += walk(&v.path().join("pgsql_tmp"), 0);
                }
            }
        }
    }
    total as f64
}

/// What the collector may query, decided once at worker start.
struct Probe {
    /// Schema-qualified, quoted name of pg_stat_statements, when it is usable.
    pgss: Option<String>,
}

fn run_probe() -> Probe {
    let pgss = BackgroundWorker::transaction(|| {
        Spi::connect(|client| {
            // Querying pg_stat_statements raises an ERROR when the library is not preloaded,
            // and an ERROR in this worker aborts the transaction and restarts the worker.
            // Check both conditions instead of trying.
            let q = "SELECT quote_ident(n.nspname) || '.pg_stat_statements'
                     FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace
                     WHERE e.extname = 'pg_stat_statements'
                       AND current_setting('shared_preload_libraries') ~ '(^|[ ,])pg_stat_statements($|[ ,])'";
            client.select(q, None, &[]).ok().and_then(|t| t.first().get_one::<String>().ok().flatten())
        })
    });
    Probe { pgss }
}

#[pg_guard]
#[no_mangle]
pub extern "C-unwind" fn xray_bgworker_main(_arg: pg_sys::Datum) {
    BackgroundWorker::attach_signal_handlers(SignalWakeFlags::SIGHUP | SignalWakeFlags::SIGTERM);
    let db = XRAY_DATABASE.get().and_then(|c| c.into_string().ok()).unwrap_or_else(|| "postgres".into());
    BackgroundWorker::connect_worker_to_spi(Some(&db), None);

    let mut probe = run_probe();
    let mut last_probe_ms = mono_ms();
    let mut cfg = Intervals::read();
    let mut budget = Budget::new(mono_ms());
    log!(
        "pg_xray collector started (db={db}, sessions={}ms, proc_cpu={}ms, sample={}ms, stats={}ms, slow_stats={}ms, cpu_budget={}%, pg_stat_statements={})",
        cfg.session, cfg.cpu, cfg.sample, cfg.stats, cfg.slow, cfg.budget_pct,
        if probe.pgss.is_some() { "on" } else { "off" }
    );
    publish_status(&cfg, &budget);

    let mut clock = Clock::load(current_unix_ms());
    // Intervals are measured on the monotonic clock (`mono`): a wall clock set back would
    // otherwise stop every sampler until it caught up. Frames keep wall-clock timestamps.
    const NEVER: i64 = i64::MIN / 4;
    let mut last_session_ms: i64 = NEVER;
    let mut last_cpu_ms: i64 = NEVER;
    let mut last_tier1_ms: i64 = NEVER;
    let mut last_tier2_ms: i64 = NEVER;
    let mut last_tier3_ms: i64 = NEVER;
    let mut values = [0.0f64; METRIC_DIM];
    let mut last_sample_ms: Option<i64> = None;

    loop {
        // Sleep until the next sample is due. The latch also wakes us on SIGHUP and SIGTERM.
        let mono = mono_ms();
        let mut due = last_tier1_ms + cfg.eff(cfg.sample, &budget);
        if cfg.session > 0 {
            due = due.min(last_session_ms + cfg.eff(cfg.session, &budget));
        }
        if cfg.cpu > 0 {
            due = due.min(last_cpu_ms + cfg.eff(cfg.cpu, &budget));
        }
        let wait = (due - mono).clamp(0, 60_000);
        if !BackgroundWorker::wait_latch(Some(Duration::from_millis(wait as u64))) {
            break; // postmaster died or SIGTERM
        }
        if BackgroundWorker::sighup_received() {
            unsafe { pg_sys::ProcessConfigFile(pg_sys::GucContext::PGC_SIGHUP) };
            let next = Intervals::read();
            if next != cfg {
                log!(
                    "pg_xray: settings reloaded (sessions={}ms, proc_cpu={}ms, sample={}ms, stats={}ms, slow_stats={}ms, cpu_budget={}%)",
                    next.session,
                    next.cpu,
                    next.sample,
                    next.stats,
                    next.slow,
                    next.budget_pct
                );
                cfg = next;
                budget.stretch = 1.0; // re-evaluate against the new budget
                publish_status(&cfg, &budget);
            }
        }
        let mono = mono_ms();
        let now_ms = current_unix_ms();
        if cfg.session > 0 && mono - last_session_ms >= cfg.eff(cfg.session, &budget) {
            last_session_ms = mono;
            sessions::sample(now_ms);
        }
        // Each on its own interval: CPU may be read more often than session states, or less.
        // Idleness used to skip processes comes from the latest session sample.
        if cfg.cpu > 0 && mono - last_cpu_ms >= cfg.eff(cfg.cpu, &budget) {
            last_cpu_ms = mono;
            sessions::sample_cpu(now_ms);
        }
        if clock.tick(now_ms) {
            XRAY_RING.exclusive().status.clock_hwm_ms = clock.hwm_ms;
        }
        if mono - last_tier1_ms < cfg.eff(cfg.sample, &budget) {
            continue; // session sample only, or woken early by a signal
        }
        last_tier1_ms = mono;

        // pg_stat_statements may be created after the collector started (or dropped).
        if mono - last_probe_ms >= 60_000 {
            last_probe_ms = mono;
            let next = run_probe();
            if next.pgss != probe.pgss {
                log!("pg_xray: pg_stat_statements {}", if next.pgss.is_some() { "found" } else { "gone" });
            }
            probe = next;
        }

        let due_tier3 = mono - last_tier3_ms >= cfg.eff(cfg.slow, &budget);
        let due_tier2 = due_tier3 || mono - last_tier2_ms >= cfg.eff(cfg.stats, &budget);
        if due_tier2 {
            last_tier2_ms = mono;
        }
        if due_tier3 {
            last_tier3_ms = mono;
        }
        let tier: u8 = if due_tier3 {
            3
        } else if due_tier2 {
            2
        } else {
            1
        };

        // Metrics of a tier that is not due keep their previous value; the reader uses `tier`
        // to know which counters are fresh in this frame.
        let running_before = values[MetricId::VacuumRunning as usize];
        values = collect(&probe, due_tier2, due_tier3, values);
        // Vacuum work time, all databases: processes running VACUUM x elapsed time
        // (trapezoid between this sample and the previous one).
        if let Some(last) = last_sample_ms {
            let dt = (mono - last) as f64;
            values[MetricId::VacuumTimeMs as usize] += dt * (running_before + values[MetricId::VacuumRunning as usize]) / 2.0;
        }
        last_sample_ms = Some(mono);
        values[MetricId::PlanTimeMs as usize] = PLAN_US.get().load(Ordering::Relaxed) as f64 / 1000.0;
        values[MetricId::PlanCount as usize] = PLAN_COUNT.get().load(Ordering::Relaxed) as f64;
        values[MetricId::ExecTimeMs as usize] = EXEC_US.get().load(Ordering::Relaxed) as f64 / 1000.0;
        values[MetricId::ExecCount as usize] = EXEC_COUNT.get().load(Ordering::Relaxed) as f64;
        values[MetricId::ParseTimeMs as usize] = PARSE_US.get().load(Ordering::Relaxed) as f64 / 1000.0;
        values[MetricId::ParseCount as usize] = PARSE_COUNT.get().load(Ordering::Relaxed) as f64;
        if due_tier2 {
            values[MetricId::TempFilesBytes as usize] = temp_files_bytes();
        }
        os_stats(&mut values);
        {
            let ss = sessions::XRAY_SESS.share();
            values[MetricId::ProcCpuMs as usize] = ss.cpu_total_ms;
            values[MetricId::ProcCpuWaitMs as usize] = ss.cpu_wait_total_ms;
        }

        {
            let mut ring = XRAY_RING.exclusive();
            let seq = ring.next_seq_id;
            let idx = ring.write_idx;
            if ring.count == RING_SLOTS {
                ring.overwritten += 1;
            } else {
                ring.count += 1;
            }
            ring_slots(&ring)[idx] = ShmemSlot { seq_id: seq, ts_ms: now_ms, tier, values };
            ring.write_idx = (idx + 1) % RING_SLOTS;
            ring.next_seq_id += 1;
        }

        if budget.update(mono_ms(), cfg.budget_pct) {
            publish_status(&cfg, &budget);
        }
    }
}

/// Interval settings as configured (GUCs), kept consistent: each tier at least as long as the one below.
#[derive(Clone, Copy, PartialEq)]
struct Intervals {
    session: i64,
    /// Per-process CPU reads; 0 when off (also when the session sampler is off).
    cpu: i64,
    sample: i64,
    stats: i64,
    slow: i64,
    budget_pct: f64,
}

impl Intervals {
    fn read() -> Self {
        let sample = SAMPLE_MS.get() as i64;
        let stats = (STATS_MS.get() as i64).max(sample);
        let slow = (SLOW_STATS_MS.get() as i64).max(stats);
        let session = SESSION_MS.get() as i64;
        let cpu = match PROC_CPU_MS.get() as i64 {
            0 => 0,
            _ if session == 0 => 0,
            v => v,
        };
        Self { session, cpu, sample, stats, slow, budget_pct: CPU_BUDGET_PCT.get() }
    }

    /// An interval after the CPU budget's stretch.
    fn eff(&self, ms: i64, b: &Budget) -> i64 {
        (ms as f64 * b.stretch).round() as i64
    }
}

/// Keeps the collector within xray.cpu_budget_percent by measuring its own CPU time.
struct Budget {
    ncpu: f64,
    win_start_ms: i64,
    win_start_cpu_ms: f64,
    stretch: f64,
    pct_total: f64,
    pct_one: f64,
}

impl Budget {
    fn new(now_ms: i64) -> Self {
        let ncpu = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }.max(1) as f64;
        Self { ncpu, win_start_ms: now_ms, win_start_cpu_ms: self_cpu_ms(), stretch: 1.0, pct_total: 0.0, pct_one: 0.0 }
    }

    /// Closes a measurement window when it is due. Returns true when it did.
    fn update(&mut self, now_ms: i64, budget_pct: f64) -> bool {
        let wall = (now_ms - self.win_start_ms) as f64;
        if wall < BUDGET_WINDOW_MS as f64 {
            return false;
        }
        let cpu = self_cpu_ms();
        let used = (cpu - self.win_start_cpu_ms).max(0.0);
        self.pct_one = used / wall * 100.0;
        self.pct_total = self.pct_one / self.ncpu;
        self.stretch = next_stretch(self.stretch, self.pct_total, budget_pct);
        self.win_start_ms = now_ms;
        self.win_start_cpu_ms = cpu;
        true
    }
}

/// Over budget: stretch by the overshoot (at least 1.25x). Well under: relax by 1.25x.
fn next_stretch(cur: f64, used_pct: f64, budget_pct: f64) -> f64 {
    let next = if used_pct > budget_pct {
        cur * (used_pct / budget_pct).max(1.25)
    } else if used_pct < budget_pct * 0.5 {
        cur / 1.25
    } else {
        cur
    };
    next.clamp(1.0, MAX_STRETCH)
}

/// CPU time (user + system) this process has used, in ms.
/// The host's run queue and CPU time, from /proc/stat (Linux; zeros elsewhere).
fn os_stats(v: &mut [f64; METRIC_DIM]) {
    let Ok(text) = std::fs::read_to_string("/proc/stat") else { return };
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    for line in text.lines() {
        let mut it = line.split_ascii_whitespace();
        match it.next() {
            Some("cpu") => {
                // user nice system idle iowait irq softirq steal (guest is inside user)
                let f: Vec<f64> = it.take(8).map(|x| x.parse().unwrap_or(0.0)).collect();
                if f.len() == 8 {
                    let busy = f[0] + f[1] + f[2] + f[5] + f[6] + f[7];
                    v[MetricId::OsCpuBusyMs as usize] = busy * 1000.0 / hz;
                    v[MetricId::OsCpuIowaitMs as usize] = f[4] * 1000.0 / hz;
                }
            }
            // The collector itself is running while it reads this.
            Some("procs_running") => {
                v[MetricId::OsRunQueue as usize] = (it.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(1.0) - 1.0).max(0.0)
            }
            Some("procs_blocked") => v[MetricId::OsBlocked as usize] = it.next().and_then(|x| x.parse().ok()).unwrap_or(0.0),
            _ => {}
        }
    }
}

/// The latest time the cluster has seen, persisted in $PGDATA (the worker's working directory).
struct Clock {
    hwm_ms: i64,
    saved_ms: i64,
    warned_ms: i64,
}

const CLOCK_FILE: &str = "pg_xray.clock";

impl Clock {
    fn load(now_ms: i64) -> Self {
        let file = std::fs::read_to_string(CLOCK_FILE).ok().and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
        let mut c = Self { hwm_ms: file.max(now_ms), saved_ms: 0, warned_ms: 0 };
        c.warn_if_behind(now_ms);
        c.save(now_ms);
        XRAY_RING.exclusive().status.clock_hwm_ms = c.hwm_ms;
        c
    }

    /// Moves forward with the clock (never back); saved once a minute. True when it moved.
    fn tick(&mut self, now_ms: i64) -> bool {
        self.warn_if_behind(now_ms);
        if now_ms <= self.hwm_ms {
            return false;
        }
        self.hwm_ms = now_ms;
        if now_ms - self.saved_ms >= 60_000 {
            self.save(now_ms);
        }
        true
    }

    fn warn_if_behind(&mut self, now_ms: i64) {
        if self.hwm_ms - now_ms > 86_400_000 && now_ms - self.warned_ms >= 3_600_000 {
            self.warned_ms = now_ms;
            warning!(
                "pg_xray: the system clock is {} h behind the latest time this cluster has seen; xray_status() reports the latest time",
                (self.hwm_ms - now_ms) / 3_600_000
            );
        }
    }

    fn save(&mut self, now_ms: i64) {
        self.saved_ms = now_ms;
        let tmp = format!("{CLOCK_FILE}.tmp");
        if std::fs::write(&tmp, format!("{}\n", self.hwm_ms)).is_ok() {
            let _ = std::fs::rename(&tmp, CLOCK_FILE);
        }
    }
}

fn self_cpu_ms() -> f64 {
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } != 0 {
        return 0.0;
    }
    let ms = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + t.tv_usec as f64 / 1000.0;
    ms(ru.ru_utime) + ms(ru.ru_stime)
}

fn publish_status(cfg: &Intervals, b: &Budget) {
    let mut ring = XRAY_RING.exclusive();
    ring.status = CollectorStatus {
        sample_ms: cfg.eff(cfg.sample, b) as i32,
        stats_ms: cfg.eff(cfg.stats, b) as i32,
        slow_stats_ms: cfg.eff(cfg.slow, b) as i32,
        budget_pct: cfg.budget_pct,
        cpu_pct_total: b.pct_total,
        cpu_pct_one_core: b.pct_one,
        ncpu: b.ncpu as i32,
        stretch: b.stretch,
        measured_at_ms: current_unix_ms(),
        session_ms: if cfg.session > 0 { cfg.eff(cfg.session, b) as i32 } else { 0 },
        proc_cpu_ms: if cfg.cpu > 0 { cfg.eff(cfg.cpu, b) as i32 } else { 0 },
        clock_hwm_ms: ring.status.clock_hwm_ms,
    };
}

/// The collector's current effective intervals and its measured CPU use.
#[pg_extern]
fn xray_status() -> TableIterator<
    'static,
    (
        name!(sample_interval_ms, i32),
        name!(stats_interval_ms, i32),
        name!(slow_stats_interval_ms, i32),
        name!(cpu_budget_percent, f64),
        name!(cpu_percent_of_all_cpus, f64),
        name!(cpu_percent_of_one_cpu, f64),
        name!(ncpu, i32),
        name!(stretch, f64),
        name!(measured_at, i64),
        name!(session_sample_interval_ms, i32),
        name!(clock_high_water_ms, i64),
        name!(session_samples, i64),
        name!(untracked_procs, i32),
        name!(proc_cpu_interval_ms, i32),
        name!(proc_cpu_reads, i64),
        name!(schedstat, Option<bool>),
    ),
> {
    let s = XRAY_RING.share().status;
    let (samples, untracked, reads, sched) = {
        let ss = sessions::XRAY_SESS.share();
        (ss.samples as i64, ss.untracked as i32, ss.cpu_reads as i64, (ss.schedstat >= 0).then_some(ss.schedstat == 1))
    };
    TableIterator::once((
        s.sample_ms,
        s.stats_ms,
        s.slow_stats_ms,
        s.budget_pct,
        s.cpu_pct_total,
        s.cpu_pct_one_core,
        s.ncpu,
        s.stretch,
        s.measured_at_ms,
        s.session_ms,
        s.clock_hwm_ms,
        samples,
        untracked,
        s.proc_cpu_ms,
        reads,
        sched,
    ))
}

#[cfg(test)]
mod budget_tests {
    use super::next_stretch;

    #[test]
    fn stretches_by_overshoot_and_relaxes_slowly() {
        assert_eq!(next_stretch(1.0, 10.0, 5.0), 2.0);
        assert_eq!(next_stretch(1.0, 5.5, 5.0), 1.25);
        assert_eq!(next_stretch(2.0, 1.0, 5.0), 1.6);
        assert_eq!(next_stretch(2.0, 4.0, 5.0), 2.0);
        assert_eq!(next_stretch(1.0, 1.0, 5.0), 1.0);
        assert_eq!(next_stretch(10.0, 500.0, 5.0), 20.0);
    }
}

/// Runs `sql` and copies its single row into `v` at `targets` (column i+1 -> targets[i]).
///
/// Each query runs in its own subtransaction: an ERROR (a missing privilege, a view changed
/// by an upgrade, a cancelled query) costs only that query's values for this sample, instead
/// of aborting the sample and restarting the collector. The values keep their last reading.
fn read_row(sql: &str, targets: &[MetricId], v: &mut [f64; METRIC_DIM]) {
    let mut out: Vec<f64> = Vec::new();
    let ok = guarded(sql, || {
        Spi::connect(|client| {
            if let Ok(tup) = client.select(sql, Some(1), &[]) {
                let row = tup.first();
                out = (1..=targets.len()).map(|i| row.get::<f64>(i).ok().flatten().unwrap_or(0.0)).collect();
            }
        })
    });
    if ok {
        for (m, val) in targets.iter().zip(out) {
            v[*m as usize] = val;
        }
    }
}

static LAST_ERROR_LOG_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static ERRORS_SINCE_LOG: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Runs `f` in an internal subtransaction (as PL/pgSQL's EXCEPTION blocks do). On ERROR the
/// subtransaction is rolled back, the error is logged at most once a minute, and false is returned.
fn guarded(what: &str, f: impl FnOnce()) -> bool {
    use std::panic::AssertUnwindSafe;
    use std::sync::atomic::Ordering;
    unsafe {
        let cxt = pg_sys::CurrentMemoryContext;
        let owner = pg_sys::CurrentResourceOwner;
        pg_sys::BeginInternalSubTransaction(std::ptr::null());
        pg_sys::MemoryContextSwitchTo(cxt);
        let cxt_p = cxt as usize;
        let owner_p = owner as usize;
        PgTryBuilder::new(AssertUnwindSafe(|| {
            f();
            pg_sys::ReleaseCurrentSubTransaction();
            pg_sys::MemoryContextSwitchTo(cxt);
            pg_sys::CurrentResourceOwner = owner;
            true
        }))
        .catch_others(move |e| {
            pg_sys::MemoryContextSwitchTo(cxt_p as pg_sys::MemoryContext);
            pg_sys::RollbackAndReleaseCurrentSubTransaction();
            pg_sys::MemoryContextSwitchTo(cxt_p as pg_sys::MemoryContext);
            pg_sys::CurrentResourceOwner = owner_p as pg_sys::ResourceOwner;
            let n = ERRORS_SINCE_LOG.fetch_add(1, Ordering::Relaxed) + 1;
            let now = current_unix_ms();
            if now - LAST_ERROR_LOG_MS.load(Ordering::Relaxed) >= 60_000 {
                LAST_ERROR_LOG_MS.store(now, Ordering::Relaxed);
                ERRORS_SINCE_LOG.store(0, Ordering::Relaxed);
                let msg = match &e {
                    pg_sys::panic::CaughtError::PostgresError(r)
                    | pg_sys::panic::CaughtError::ErrorReport(r)
                    | pg_sys::panic::CaughtError::RustPanic { ereport: r, .. } => r.message().to_string(),
                };
                let q: String = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
                warning!("pg_xray: collection query failed ({n} failure(s) in the last minute): {msg} [{q}]");
            }
            false
        })
        .execute()
    }
}

// Session states. Connection counts include client backends only; wait counts include every
// process, because background processes (checkpointer, walwriter, io workers) wait too.
//
// PG18 wait event names (see pg_wait_events):
//   IO:     DataFileRead/Write/Extend/Sync..., WalSync, WalWrite, AioIoCompletion, AioIoUring*
//   LWLock: WALWrite, WALInsert, BufferContent, BufferMapping, ...
//   IPC:    SyncRep
const SQL_ACTIVITY: &str = "SELECT
    count(*) FILTER (WHERE backend_type = 'client backend')::float8,
    count(*) FILTER (WHERE backend_type = 'client backend' AND state = 'active')::float8,
    -- Only transactions left idle for 1 s or more: the gap between statements of a busy
    -- multi-statement transaction is also 'idle in transaction', and is not a problem.
    count(*) FILTER (WHERE backend_type = 'client backend' AND state IN ('idle in transaction', 'idle in transaction (aborted)')
                       AND state_change < clock_timestamp() - interval '1 second')::float8,
    count(*) FILTER (WHERE backend_type = 'client backend' AND state = 'active' AND wait_event_type = 'Client')::float8,
    count(*) FILTER (WHERE state = 'active' AND wait_event IS NULL)::float8,
    count(*) FILTER (WHERE backend_type = 'parallel worker' AND state = 'active')::float8,
    count(*) FILTER (WHERE wait_event_type = 'IO' AND (wait_event LIKE 'DataFile%' OR wait_event LIKE 'AioIo%'))::float8,
    count(*) FILTER (WHERE (wait_event_type = 'IO' AND lower(wait_event) IN ('walsync', 'walwrite'))
                        OR (wait_event_type = 'LWLock' AND wait_event IN ('WALWrite', 'WALInsert')))::float8,
    count(*) FILTER (WHERE wait_event_type = 'IPC' AND wait_event = 'SyncRep')::float8,
    count(*) FILTER (WHERE wait_event_type = 'Lock')::float8,
    count(*) FILTER (WHERE wait_event_type = 'LWLock' AND wait_event NOT IN ('WALWrite', 'WALInsert'))::float8,
    count(*) FILTER (WHERE wait_event_type = 'BufferPin')::float8,
    count(*) FILTER (WHERE backend_type = 'autovacuum worker')::float8,
    -- Temporary files of sorts and hashes that spilled past work_mem (BufFileRead/Write;
    -- PG 18 spells them Buffile*).
    count(*) FILTER (WHERE wait_event_type = 'IO' AND lower(wait_event) LIKE 'buffile%')::float8,
    -- Every other wait of a working session, so DB time misses nothing: the remaining I/O
    -- (SLRU, relation map, DSM, control file...), IPC except synchronous replication and the
    -- coordination of parallel query (the participants doing the work are counted already), and
    -- extensions. Timeout waits (pg_sleep, vacuum cost delay) are deliberate pauses, not DB time.
    count(*) FILTER (WHERE state = 'active'
                       AND backend_type IN ('client backend', 'parallel worker', 'autovacuum worker')
                       AND ((wait_event_type = 'IO' AND wait_event NOT LIKE 'DataFile%' AND wait_event NOT LIKE 'AioIo%'
                             AND lower(wait_event) NOT IN ('walsync', 'walwrite') AND lower(wait_event) NOT LIKE 'buffile%')
                         OR (wait_event_type = 'IPC' AND wait_event <> 'SyncRep'
                             AND wait_event NOT LIKE 'Hash%' AND wait_event NOT LIKE 'MessageQueue%' AND wait_event NOT LIKE 'BgWorker%'
                             AND wait_event NOT IN ('ExecuteGather', 'ParallelFinish', 'ParallelBitmapScan', 'ParallelCreateIndexScan'))
                         OR wait_event_type = 'Extension'))::float8
 FROM pg_stat_activity
 WHERE pid <> pg_backend_pid()";

/// pg_stat_io counts bytes from PG 18; before, operations of `op_bytes` each.
#[cfg(any(feature = "pg18", feature = "pg19"))]
const SQL_IO: &str = "SELECT coalesce(sum(hits), 0)::float8, coalesce(sum(evictions), 0)::float8,
        coalesce(sum(read_bytes), 0)::float8, coalesce(sum(write_bytes), 0)::float8
 FROM pg_stat_io";
#[cfg(any(feature = "pg16", feature = "pg17"))]
const SQL_IO: &str = "SELECT coalesce(sum(hits), 0)::float8, coalesce(sum(evictions), 0)::float8,
        coalesce(sum(reads * op_bytes), 0)::float8, coalesce(sum(writes * op_bytes), 0)::float8
 FROM pg_stat_io";
/// PG 15 has no pg_stat_io: hits and reads from pg_stat_database, writes from the background
/// writer and checkpointer totals, and evictions approximated by buffers written by backends
/// (a backend writes a buffer itself only when it must evict a dirty one).
#[cfg(feature = "pg15")]
const SQL_IO: &str = "SELECT (SELECT coalesce(sum(blks_hit), 0) FROM pg_stat_database)::float8,
        (SELECT buffers_backend FROM pg_stat_bgwriter)::float8,
        (SELECT coalesce(sum(blks_read), 0) FROM pg_stat_database)::float8 * current_setting('block_size')::float8,
        (SELECT buffers_checkpoint + buffers_clean + buffers_backend FROM pg_stat_bgwriter)::float8 * current_setting('block_size')::float8";

/// The checkpointer got its own view in PG 17.
#[cfg(any(feature = "pg17", feature = "pg18", feature = "pg19"))]
const SQL_CHECKPOINTS: &str = "SELECT num_requested::float8, num_timed::float8 FROM pg_stat_checkpointer";
#[cfg(any(feature = "pg15", feature = "pg16"))]
const SQL_CHECKPOINTS: &str = "SELECT checkpoints_req::float8, checkpoints_timed::float8 FROM pg_stat_bgwriter";

fn collect(probe: &Probe, due_tier2: bool, due_tier3: bool, prev: [f64; METRIC_DIM]) -> [f64; METRIC_DIM] {
    use MetricId::*;
    BackgroundWorker::transaction(move || {
        let mut v = prev;
        let v = &mut v;
        {
            if DEBUG_FAIL_QUERY.get() {
                read_row("SELECT 1 / 0", &[], v);
            }
            read_row(
                SQL_ACTIVITY,
                &[
                    ConnTotal,
                    ConnActive,
                    ConnIdleInTx,
                    WaitClient,
                    CpuActiveRunning,
                    ParallelWorkersActive,
                    WaitDataFileIo,
                    WaitWalSync,
                    WaitSyncRep,
                    WaitLock,
                    WaitLwLock,
                    WaitBufferPin,
                    AutovacuumWorkers,
                    WaitTempIo,
                    WaitOther,
                ],
                v,
            );
            // Asynchronous I/O exists from PG 18.
            #[cfg(any(feature = "pg18", feature = "pg19"))]
            read_row("SELECT count(*)::float8 FROM pg_aios", &[AioInflight], v);
            // Cluster-wide, unlike pg_stat_all_tables.total_vacuum_time (one database).
            read_row("SELECT count(*)::float8 FROM pg_stat_progress_vacuum", &[VacuumRunning], v);

            if due_tier2 {
                read_row(SQL_IO, &[BufferHits, BufferEvictions, IoReadBytes, IoWriteBytes], v);
                read_row("SELECT coalesce(sum(temp_bytes), 0)::float8 FROM pg_stat_database", &[TempBytes], v);
                read_row(
                    "SELECT wal_bytes::float8, wal_fpi::float8, wal_buffers_full::float8 FROM pg_stat_wal",
                    &[WalBytes, WalFpi, WalBuffersFull],
                    v,
                );
                read_row(SQL_CHECKPOINTS, &[CheckpointReq, CheckpointTimed], v);
                read_row("SELECT maxwritten_clean::float8 FROM pg_stat_bgwriter", &[BgwriterMaxWritten], v);
                read_row(
                    "SELECT failed_count::float8,
                            (SELECT count(*) FROM pg_ls_archive_statusdir() WHERE name LIKE '%.ready')::float8
                     FROM pg_stat_archiver",
                    &[ArchiveFailedCount, ArchiveReadyCount],
                    v,
                );
                read_row(
                    "SELECT coalesce(max(pg_wal_lsn_diff(sent_lsn, replay_lsn)), 0)::float8 FROM pg_stat_replication",
                    &[ReplLagBytes],
                    v,
                );
            }

            if due_tier3 {
                read_row("SELECT coalesce(sum(blks_read), 0)::float8 FROM pg_stat_slru", &[SlruMiss], v);
                if let Some(pgss) = &probe.pgss {
                    let sql = format!(
                        "SELECT coalesce(sum(total_exec_time), 0)::float8,
                                coalesce(sum(jit_generation_time + jit_inlining_time + jit_optimization_time + jit_emission_time), 0)::float8,
                                coalesce(sum(calls), 0)::float8
                         FROM {pgss}"
                    );
                    read_row(&sql, &[PgssExecTimeMs, PgssJitTimeMs, PgssCalls], v);
                }
            }
        }
        *v
    })
}

/// Frames newer than `last_seq_id`.
///
/// Pass the `epoch_ms` the previous call returned. When it differs (the server restarted and
/// the ring started over), every frame in the ring is returned, whatever `last_seq_id` is.
/// A gap between `last_seq_id` and the first returned `seq_id` means frames were overwritten
/// before they were read.
#[pg_extern]
fn xray_drain(
    epoch_ms: i64,
    last_seq_id: i64,
) -> TableIterator<'static, (name!(epoch_ms, i64), name!(seq_id, i64), name!(ts_ms, i64), name!(tier, i16), name!(vals, Vec<f64>))> {
    let ring = XRAY_RING.share();
    let after = if ring.epoch_ms == epoch_ms { last_seq_id.max(0) as u64 } else { 0 };
    let start = if ring.count == RING_SLOTS { ring.write_idx } else { 0 };
    let mut out = Vec::new();
    for i in 0..ring.count {
        let slot = &ring_slots(&ring)[(start + i) % RING_SLOTS];
        if slot.seq_id > after {
            out.push((ring.epoch_ms, slot.seq_id as i64, slot.ts_ms, slot.tier as i16, slot.values.to_vec()));
        }
    }
    drop(ring);
    TableIterator::new(out)
}

/// Milliseconds on a clock that never goes back, for measuring intervals. Timestamps that leave
/// the process use `current_unix_ms`.
fn mono_ms() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as i64
}

pub(crate) fn current_unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
