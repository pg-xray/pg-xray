//! Execution plans of running statements.
//!
//! When a top-level statement starts, its backend fingerprints the plan (node types, relations,
//! indexes, join types and strategies; not constants, costs or row estimates) and writes
//! (pid, plan hash, query id, start) to its slot in shared memory, without a lock. The monitoring
//! server reads the slots with xray_plan_current() and maps long-running sessions to a plan.
//!
//! The plan text is made once per plan: the first backend to start a plan no one has published
//! yet writes EXPLAIN (costs, no ANALYZE) to a ring the server drains with xray_plan_drain(). A
//! statement that runs longer than xray.plan_slow_ms marks its query id as slow; the next runs of
//! that query count rows per node, and at their end (if again slow) the plan with actual rows
//! is published too (at most once per 5 minutes per plan in a backend). String literals are
//! masked unless xray.plan_mask_literals is off. xray_plan_forget() makes backends publish their
//! plans again (a monitoring server that lost what it had kept).

use pgrx::lwlock::PgLwLock;
use pgrx::memcxt::PgMemoryContexts;
use pgrx::pg_shmem_init;
use pgrx::prelude::*;
use pgrx::guc::{GucContext, GucFlags, GucRegistry, GucSetting};
use pgrx::PGRXSharedMemory;
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::sync::atomic::{AtomicI32, AtomicI64, AtomicU32, AtomicU64, Ordering};

pub static PLAN_CAPTURE: GucSetting<bool> = GucSetting::<bool>::new(true);
pub static PLAN_SLOW_MS: GucSetting<i32> = GucSetting::<i32>::new(1_000);
pub static PLAN_MASK: GucSetting<bool> = GucSetting::<bool>::new(true);

const MAX_PROCS: usize = crate::sessions::MAX_PROCS;
const KNOWN_SLOTS: usize = 16_384;
const SLOW_SLOTS: usize = 4_096;
const TEXT_SLOTS: usize = 64;
const TEXT_MAX: usize = 16_384;
const ANALYZED_EVERY_MS: u128 = 300_000;

#[repr(C)]
pub struct CurPlan {
    pid: AtomicI32,
    hash: AtomicU64,
    query_id: AtomicI64,
    start_ms: AtomicI64,
}

/// Lock-free part: written by every backend at every top-level statement.
#[repr(C)]
pub struct PlanShm {
    generation: AtomicU64,
    known_n: AtomicU32,
    cur: [CurPlan; MAX_PROCS],
    /// Plan hashes whose text was published (open addressing; 0 = empty).
    known: [AtomicU64; KNOWN_SLOTS],
    /// Query ids that ran longer than xray.plan_slow_ms.
    slow: [AtomicI64; SLOW_SLOTS],
}

static mut SHM: *mut PlanShm = std::ptr::null_mut();
pub const SHM_SIZE: usize = size_of::<PlanShm>();

/// Called from the shared-memory startup hook with the zeroed (or existing) area.
pub unsafe fn attach(p: *mut u8, found: bool) {
    unsafe {
        if !found {
            std::ptr::write_bytes(p, 0, SHM_SIZE);
        }
        SHM = p.cast();
    }
}

fn shm() -> Option<&'static PlanShm> {
    unsafe { SHM.as_ref() }
}

#[derive(Copy, Clone)]
#[repr(C)]
pub struct PlanText {
    seq: u64,
    ts_ms: i64,
    hash: u64,
    query_id: i64,
    analyzed: bool,
    duration_ms: f64,
    len: u32,
    text: [u8; TEXT_MAX],
}

#[repr(C)]
pub struct PlanTexts {
    epoch_ms: i64,
    next_seq: u64,
    write_idx: usize,
    count: usize,
    ents: [PlanText; TEXT_SLOTS],
}

impl Default for PlanTexts {
    fn default() -> Self {
        Self {
            epoch_ms: crate::current_unix_ms(),
            next_seq: 1,
            write_idx: 0,
            count: 0,
            ents: [PlanText { seq: 0, ts_ms: 0, hash: 0, query_id: 0, analyzed: false, duration_ms: 0.0, len: 0, text: [0; TEXT_MAX] }; TEXT_SLOTS],
        }
    }
}

unsafe impl PGRXSharedMemory for PlanTexts {}

pub static XRAY_PLANS: PgLwLock<PlanTexts> = unsafe { PgLwLock::new(c"pg_xray_plan_texts") };

pub fn init() {
    GucRegistry::define_bool_guc(
        c"xray.plan_capture",
        c"Fingerprint the plan of every top-level statement and publish each new plan's text.",
        c"The text is made once per distinct plan (EXPLAIN without ANALYZE). Applied on reload.",
        &PLAN_CAPTURE,
        GucContext::Sighup,
        GucFlags::default(),
    );
    GucRegistry::define_int_guc(
        c"xray.plan_slow_ms",
        c"Statements running longer than this get their plan with actual rows.",
        c"The next runs of such a query count rows per node, and a slow one publishes the plan at its end.",
        &PLAN_SLOW_MS,
        10,
        86_400_000,
        GucContext::Sighup,
        GucFlags::UNIT_MS,
    );
    GucRegistry::define_bool_guc(
        c"xray.plan_mask_literals",
        c"Replace string literals in published plans with '…'.",
        c"Plans show filter conditions with their constants; masking keeps values out of the monitor.",
        &PLAN_MASK,
        GucContext::Sighup,
        GucFlags::default(),
    );
    pg_shmem_init!(XRAY_PLANS);
    // Query ids (as with compute_query_id = on): slow queries are remembered by them.
    unsafe { pg_sys::EnableQueryId() };
}

// ---- backend-local state
static mut TOP_QD: *mut pg_sys::QueryDesc = std::ptr::null_mut();
static mut TOP_START: Option<std::time::Instant> = None;
static mut TOP_HASH: u64 = 0;
static mut TOP_QID: i64 = 0;
/// The top-level plan has a foreign or custom scan (see EXT_NODE).
static mut TOP_EXT: bool = false;
/// The text published for such a plan.
const SKIPPED_TEXT: &str = "(plan text not captured: the plan has a foreign or custom scan, whose EXPLAIN runs extension code)";
static mut LOCAL_GEN: u64 = 0;
static mut LOCAL_KNOWN: Option<HashSet<u64>> = None;
static mut LOCAL_ANALYZED: Option<HashMap<u64, std::time::Instant>> = None;

fn my_slot() -> Option<&'static CurPlan> {
    unsafe {
        let hdr = pg_sys::ProcGlobal;
        if pg_sys::MyProc.is_null() || hdr.is_null() {
            return None;
        }
        let i = pg_sys::MyProc.offset_from((*hdr).allProcs);
        let s = shm()?;
        (0..MAX_PROCS as isize).contains(&i).then(|| &s.cur[i as usize])
    }
}

fn is_top(eflags: std::ffi::c_int, exec_depth: u32) -> bool {
    unsafe {
        exec_depth == 0
            && TOP_QD.is_null()
            && PLAN_CAPTURE.get()
            && eflags & pg_sys::EXEC_FLAG_EXPLAIN_ONLY as std::ffi::c_int == 0
            && pg_sys::MyBackendType == pg_sys::BackendType::B_BACKEND
            && shm().is_some()
            && !is_monitor()
    }
}

/// The monitoring server's own connections (application_name pg_xray…).
unsafe fn is_monitor() -> bool {
    unsafe { !pg_sys::application_name.is_null() && CStr::from_ptr(pg_sys::application_name).to_bytes().starts_with(b"pg_xray") }
}

/// Before standard_ExecutorStart: rows are counted for queries that were slow before.
pub unsafe fn before_start(qd: *mut pg_sys::QueryDesc, eflags: std::ffi::c_int, exec_depth: u32) {
    unsafe {
        if !is_top(eflags, exec_depth) || (*qd).plannedstmt.is_null() {
            return;
        }
        let qid = (*(*qd).plannedstmt).queryId as i64;
        if qid != 0 && set_has(&shm().unwrap().slow, qid as u64) {
            (*qd).instrument_options |= pg_sys::InstrumentOption::INSTRUMENT_ROWS as std::ffi::c_int;
        }
    }
}

/// After standard_ExecutorStart: fingerprint, publish to the slot, publish a new plan's text.
pub unsafe fn after_start(qd: *mut pg_sys::QueryDesc, eflags: std::ffi::c_int, exec_depth: u32) {
    unsafe {
        if !is_top(eflags, exec_depth) || (*qd).plannedstmt.is_null() || (*qd).planstate.is_null() {
            return;
        }
        let ps = (*qd).plannedstmt;
        let h = plan_hash(ps);
        let qid = (*ps).queryId as i64;
        TOP_EXT = EXT_NODE;
        TOP_QD = qd;
        TOP_START = Some(std::time::Instant::now());
        TOP_HASH = h;
        TOP_QID = qid;
        if let Some(s) = my_slot() {
            s.hash.store(0, Ordering::Relaxed);
            s.pid.store(pg_sys::MyProcPid, Ordering::Relaxed);
            s.query_id.store(qid, Ordering::Relaxed);
            s.start_ms.store(crate::current_unix_ms(), Ordering::Relaxed);
            s.hash.store(h, Ordering::Release);
        }
        let g = shm().unwrap().generation.load(Ordering::Acquire);
        let known = (*(&raw mut LOCAL_KNOWN)).get_or_insert_with(HashSet::new);
        if LOCAL_GEN != g || known.len() > 50_000 {
            known.clear();
            LOCAL_GEN = g;
        }
        if known.insert(h) && known_insert(h) {
            publish(qd, h, qid, false, 0.0);
        }
    }
}

/// Before standard_ExecutorEnd of the top-level statement: slow runs mark their query and, when
/// rows were counted, publish the plan with actual rows.
pub unsafe fn before_end(qd: *mut pg_sys::QueryDesc) {
    unsafe {
        if qd.is_null() || qd != TOP_QD {
            return;
        }
        let ms = TOP_START.map(|t| t.elapsed().as_secs_f64() * 1000.0).unwrap_or(0.0);
        if PLAN_CAPTURE.get() && ms >= PLAN_SLOW_MS.get() as f64 {
            if TOP_QID != 0 {
                set_insert(&shm().unwrap().slow, TOP_QID as u64);
            }
            let rows = (*qd).instrument_options & pg_sys::InstrumentOption::INSTRUMENT_ROWS as std::ffi::c_int != 0;
            let th = TOP_HASH;
            let last = (*(&raw mut LOCAL_ANALYZED)).get_or_insert_with(HashMap::new);
            let due = last.get(&th).is_none_or(|t| t.elapsed().as_millis() >= ANALYZED_EVERY_MS);
            if rows && due && !TOP_EXT && pg_sys::IsTransactionState() {
                if last.len() > 10_000 {
                    last.clear();
                }
                last.insert(th, std::time::Instant::now());
                publish(qd, th, TOP_QID, true, ms);
            }
        }
        reset();
    }
}

/// The top-level statement is over (or the transaction aborted).
pub fn reset() {
    unsafe {
        TOP_QD = std::ptr::null_mut();
        TOP_START = None;
        if let Some(s) = my_slot() {
            s.hash.store(0, Ordering::Release);
        }
    }
}

fn mix(h: &mut u64, x: u64) {
    // FNV-1a over the 8 bytes of x.
    for b in x.to_le_bytes() {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100_0000_01b3);
    }
}

unsafe fn list_ptrs(l: *mut pg_sys::List) -> Vec<*mut std::ffi::c_void> {
    unsafe {
        if l.is_null() {
            return vec![];
        }
        (0..(*l).length as usize).map(|i| (*(*l).elements.add(i)).ptr_value).collect()
    }
}

/// Set by walk when the plan has a node whose EXPLAIN output runs extension code (a foreign or
/// custom scan): its text is not made inside the executor hooks, where an error there would fail
/// the application's statement.
static mut EXT_NODE: bool = false;

/// The plan's shape: what a DBA reads as "the plan" (not its costs or constants), per query.
/// The query id is part of it: two statements with the same shape but different conditions
/// (WHERE a = … vs WHERE b > …) have different plan texts, so they must not share one.
unsafe fn plan_hash(ps: *mut pg_sys::PlannedStmt) -> u64 {
    unsafe {
        EXT_NODE = false;
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        mix(&mut h, (*ps).queryId as u64);
        mix(&mut h, (*ps).commandType as u64);
        let rtable = list_ptrs((*ps).rtable);
        walk((*ps).planTree, &rtable, &mut h, 0);
        for sp in list_ptrs((*ps).subplans) {
            mix(&mut h, 0x5ab_5ab);
            walk(sp.cast(), &rtable, &mut h, 0);
        }
        if h == 0 {
            1
        } else {
            h
        }
    }
}

unsafe fn walk(p: *mut pg_sys::Plan, rtable: &[*mut std::ffi::c_void], h: &mut u64, depth: u32) {
    use pg_sys::NodeTag as T;
    unsafe {
        if p.is_null() || depth > 200 {
            mix(h, 0);
            return;
        }
        let tag = (*p).type_;
        mix(h, tag as u64 + 1);
        let rel = |scanrelid: pg_sys::Index, h: &mut u64| {
            let i = scanrelid as usize;
            let oid = if i >= 1 && i <= rtable.len() {
                let rte = rtable[i - 1] as *mut pg_sys::RangeTblEntry;
                if rte.is_null() {
                    0
                } else {
                    u32::from((*rte).relid) as u64
                }
            } else {
                0
            };
            mix(h, oid);
        };
        match tag {
            T::T_SeqScan
            | T::T_SampleScan
            | T::T_BitmapHeapScan
            | T::T_TidScan
            | T::T_TidRangeScan
            | T::T_FunctionScan
            | T::T_ValuesScan
            | T::T_TableFuncScan
            | T::T_CteScan
            | T::T_NamedTuplestoreScan
            | T::T_WorkTableScan
            | T::T_ForeignScan => {
                if tag == T::T_ForeignScan {
                    EXT_NODE = true;
                }
                rel((*p.cast::<pg_sys::Scan>()).scanrelid, h)
            }
            T::T_IndexScan => {
                let x = p.cast::<pg_sys::IndexScan>();
                rel((*x).scan.scanrelid, h);
                mix(h, u32::from((*x).indexid) as u64);
            }
            T::T_IndexOnlyScan => {
                let x = p.cast::<pg_sys::IndexOnlyScan>();
                rel((*x).scan.scanrelid, h);
                mix(h, u32::from((*x).indexid) as u64);
            }
            T::T_BitmapIndexScan => {
                let x = p.cast::<pg_sys::BitmapIndexScan>();
                rel((*x).scan.scanrelid, h);
                mix(h, u32::from((*x).indexid) as u64);
            }
            T::T_NestLoop | T::T_MergeJoin | T::T_HashJoin => mix(h, (*p.cast::<pg_sys::Join>()).jointype as u64),
            T::T_Agg => mix(h, (*p.cast::<pg_sys::Agg>()).aggstrategy as u64),
            T::T_ModifyTable => mix(h, (*p.cast::<pg_sys::ModifyTable>()).operation as u64),
            T::T_SubqueryScan => {
                let x = p.cast::<pg_sys::SubqueryScan>();
                rel((*x).scan.scanrelid, h);
                walk((*x).subplan, rtable, h, depth + 1);
            }
            T::T_Append => {
                for c in list_ptrs((*p.cast::<pg_sys::Append>()).appendplans) {
                    walk(c.cast(), rtable, h, depth + 1);
                }
            }
            T::T_MergeAppend => {
                for c in list_ptrs((*p.cast::<pg_sys::MergeAppend>()).mergeplans) {
                    walk(c.cast(), rtable, h, depth + 1);
                }
            }
            T::T_BitmapAnd => {
                for c in list_ptrs((*p.cast::<pg_sys::BitmapAnd>()).bitmapplans) {
                    walk(c.cast(), rtable, h, depth + 1);
                }
            }
            T::T_BitmapOr => {
                for c in list_ptrs((*p.cast::<pg_sys::BitmapOr>()).bitmapplans) {
                    walk(c.cast(), rtable, h, depth + 1);
                }
            }
            T::T_CustomScan => {
                EXT_NODE = true;
                let x = p.cast::<pg_sys::CustomScan>();
                rel((*x).scan.scanrelid, h);
                for c in list_ptrs((*x).custom_plans) {
                    walk(c.cast(), rtable, h, depth + 1);
                }
            }
            _ => {}
        }
        walk((*p).lefttree, rtable, h, depth + 1);
        walk((*p).righttree, rtable, h, depth + 1);
    }
}

// ---- lock-free hash sets in shared memory (0 = empty slot)
fn slot_of(x: u64, n: usize) -> usize {
    (x.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20) as usize % n
}

fn set_has<A: AsU64>(t: &[A], x: u64) -> bool {
    let x = x.max(1);
    let n = t.len();
    let s = slot_of(x, n);
    for k in 0..64 {
        match t[(s + k) % n].get() {
            0 => return false,
            v if v == x => return true,
            _ => {}
        }
    }
    false
}

/// true when newly added (false: present, or no room nearby).
fn set_insert<A: AsU64>(t: &[A], x: u64) -> bool {
    let x = x.max(1);
    let n = t.len();
    let s = slot_of(x, n);
    for k in 0..64 {
        let c = &t[(s + k) % n];
        match c.cas0(x) {
            Ok(()) => return true,
            Err(v) if v == x => return false,
            Err(_) => {}
        }
    }
    false
}

trait AsU64 {
    fn get(&self) -> u64;
    fn cas0(&self, x: u64) -> Result<(), u64>;
    fn clear(&self);
}
impl AsU64 for AtomicU64 {
    fn get(&self) -> u64 {
        self.load(Ordering::Acquire)
    }
    fn cas0(&self, x: u64) -> Result<(), u64> {
        self.compare_exchange(0, x, Ordering::AcqRel, Ordering::Acquire).map(|_| ())
    }
    fn clear(&self) {
        self.store(0, Ordering::Release)
    }
}
impl AsU64 for AtomicI64 {
    fn get(&self) -> u64 {
        self.load(Ordering::Acquire) as u64
    }
    fn cas0(&self, x: u64) -> Result<(), u64> {
        self.compare_exchange(0, x as i64, Ordering::AcqRel, Ordering::Acquire).map(|_| ()).map_err(|v| v as u64)
    }
    fn clear(&self) {
        self.store(0, Ordering::Release)
    }
}

/// A plan hash not yet published anywhere: claim it. A full table is emptied (plans are then
/// published again, which the server deduplicates).
fn known_insert(h: u64) -> bool {
    let Some(s) = shm() else { return false };
    if s.known_n.load(Ordering::Relaxed) as usize > KNOWN_SLOTS * 3 / 4 {
        forget();
    }
    let added = set_insert(&s.known, h);
    if added {
        s.known_n.fetch_add(1, Ordering::Relaxed);
    }
    added || !set_has(&s.known, h)
}

fn forget() {
    if let Some(s) = shm() {
        for k in &s.known {
            k.clear();
        }
        s.known_n.store(0, Ordering::Relaxed);
        s.generation.fetch_add(1, Ordering::AcqRel);
    }
}

/// EXPLAIN of the running statement, into the ring.
unsafe fn publish(qd: *mut pg_sys::QueryDesc, h: u64, qid: i64, analyzed: bool, ms: f64) {
    unsafe {
        if !pg_sys::IsTransactionState() {
            return;
        }
        // A foreign or custom scan's EXPLAIN callback is extension code that may raise an error;
        // here that would fail the statement itself, so its plan is published without text.
        let text = if TOP_EXT {
            SKIPPED_TEXT.to_string()
        } else {
            PgMemoryContexts::new("xray plan").switch_to(|_| {
            let es = pg_sys::NewExplainState();
            (*es).format = pg_sys::ExplainFormat::EXPLAIN_FORMAT_TEXT;
            (*es).costs = true;
            (*es).analyze = analyzed;
            (*es).timing = false;
            (*es).summary = false;
            (*es).buffers = false;
            pg_sys::ExplainBeginOutput(es);
            pg_sys::ExplainPrintPlan(es, qd);
            pg_sys::ExplainEndOutput(es);
            CStr::from_ptr((*(*es).str_).data).to_string_lossy().into_owned()
            })
        };
        let text = if PLAN_MASK.get() { mask_literals(&text) } else { text };
        let b = text.as_bytes();
        let mut cut = b.len().min(TEXT_MAX);
        while cut < b.len() && cut > 0 && (b[cut] & 0xC0) == 0x80 {
            cut -= 1;
        }
        let mut t = XRAY_PLANS.exclusive();
        let seq = t.next_seq;
        let i = t.write_idx;
        let e = &mut t.ents[i];
        e.seq = seq;
        e.ts_ms = crate::current_unix_ms();
        e.hash = h;
        e.query_id = qid;
        e.analyzed = analyzed;
        e.duration_ms = ms;
        e.len = cut as u32;
        e.text[..cut].copy_from_slice(&b[..cut]);
        t.write_idx = (i + 1) % TEXT_SLOTS;
        t.count = (t.count + 1).min(TEXT_SLOTS);
        t.next_seq += 1;
    }
}

/// '...' (with '' inside) becomes '…'; identifiers in double quotes are kept.
pub fn mask_literals(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    let mut in_ident = false;
    while let Some(c) = it.next() {
        if c == '"' {
            in_ident = !in_ident;
            out.push(c);
        } else if c == '\'' && !in_ident {
            loop {
                match it.next() {
                    None => break,
                    Some('\'') if it.peek() == Some(&'\'') => {
                        it.next();
                    }
                    Some('\'') => break,
                    Some(_) => {}
                }
            }
            out.push_str("'…'");
        } else {
            out.push(c);
        }
    }
    out
}

#[pg_extern]
fn xray_plan_current() -> TableIterator<'static, (name!(pid, i32), name!(plan_hash, i64), name!(query_id, i64), name!(start_ms, i64))> {
    let rows: Vec<_> = match shm() {
        None => vec![],
        Some(s) => s
            .cur
            .iter()
            .filter_map(|c| {
                let h = c.hash.load(Ordering::Acquire);
                let pid = c.pid.load(Ordering::Relaxed);
                (h != 0 && pid != 0).then(|| (pid, h as i64, c.query_id.load(Ordering::Relaxed), c.start_ms.load(Ordering::Relaxed)))
            })
            .collect(),
    };
    TableIterator::new(rows)
}

#[pg_extern]
fn xray_plan_drain(
    epoch_ms: i64,
    last_seq: i64,
) -> TableIterator<
    'static,
    (
        name!(epoch_ms, i64),
        name!(seq, i64),
        name!(ts_ms, i64),
        name!(plan_hash, i64),
        name!(query_id, i64),
        name!(analyzed, bool),
        name!(duration_ms, f64),
        name!(plan, String),
    ),
> {
    let t = XRAY_PLANS.share();
    // Another epoch (PostgreSQL restarted): everything kept is new to the reader.
    let after = if epoch_ms == t.epoch_ms { last_seq.max(0) as u64 } else { 0 };
    let oldest = t.next_seq - t.count as u64;
    let mut rows = Vec::new();
    for k in 0..t.count {
        let seq = oldest + k as u64;
        if seq <= after {
            continue;
        }
        let e = &t.ents[(t.write_idx + TEXT_SLOTS - t.count + k) % TEXT_SLOTS];
        let text = String::from_utf8_lossy(&e.text[..e.len as usize]).into_owned();
        rows.push((t.epoch_ms, e.seq as i64, e.ts_ms, e.hash as i64, e.query_id, e.analyzed, e.duration_ms, text));
    }
    TableIterator::new(rows)
}

/// Backends publish their plans again (the reader lost the texts it had).
#[pg_extern]
fn xray_plan_forget() {
    forget();
}

#[cfg(any(test, feature = "pg_test"))]
#[pg_schema]
mod tests {
    #[test]
    fn masks_string_literals() {
        assert_eq!(
            super::mask_literals(r#"Filter: ((name)::text = 'O''Brien'::text) AND ("a'b" = 1)"#),
            r#"Filter: ((name)::text = '…'::text) AND ("a'b" = 1)"#
        );
    }
}
