//! High-frequency session sampler.
//!
//! Every `xray.session_sample_interval_ms` (default 50 ms) the collector reads each process's
//! PGPROC directly from shared memory: pid, wait_event_info and whether a transaction is open.
//! No SQL, no snapshot copy: about a microsecond per process. Only changes are recorded, as
//! events in a shared-memory ring; `xray_session_drain()` returns the events after a sequence
//! number, or, when the reader fell behind or is new, the full current state first.
//!
//! Every `xray.proc_cpu_interval_ms` (default 1 s) it also reads each process's CPU time from
//! the operating system: /proc/<pid>/stat (user + system time) and, when the kernel keeps
//! scheduler statistics, /proc/<pid>/schedstat (time spent runnable but waiting for a CPU).
//! Processes idle on their client since the previous read are skipped: they use no CPU.
//!
//! Names, queries and blocking pids are not here: the monitoring server reads them from
//! pg_stat_activity once a second and joins them by pid.

use pgrx::lwlock::PgLwLock;
use pgrx::prelude::*;
use pgrx::PGRXSharedMemory;
use std::ffi::CStr;

/// Process slots tracked. allProcCount = max_connections + autovacuum + background workers +
/// wal senders + auxiliary processes + prepared transactions; beyond this, slots are ignored.
pub const MAX_PROCS: usize = 16_384;
/// Change events kept. At 20,000 changes/s this is 1.6 s; the server drains every 250 ms and
/// resynchronises from the full state when it falls further behind.
pub const EVENT_SLOTS: usize = 32_768;

/// A client backend (pg_stat_activity.backend_type = 'client backend').
pub const F_CLIENT: u8 = 1;
/// A transaction is open (the virtual transaction id is set).
pub const F_IN_TX: u8 = 2;
/// The process exited; pid is the one that left.
pub const F_GONE: u8 = 4;
/// Row of a full-state resynchronisation, not a change.
pub const F_SNAPSHOT: u8 = 8;
/// Last row of every drain: no process, ts = time of the latest sample (the database host's clock).
pub const F_HEARTBEAT: u8 = 16;

#[derive(Copy, Clone, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ProcState {
    pub pid: i32,
    pub wait: u32,
    pub flags: u8,
    pub since_ms: i64,
}

#[derive(Copy, Clone, Default)]
#[repr(C)]
pub struct SessEvent {
    pub seq: u64,
    pub ts_ms: i64,
    pub pid: i32,
    pub wait: u32,
    pub flags: u8,
}

/// A process's CPU time as of `read_ms`, cumulative since it started.
#[derive(Copy, Clone, Default)]
#[repr(C)]
pub struct ProcCpu {
    pub pid: i32,
    pub cpu_ms: f64,
    /// Time runnable but waiting for a CPU (schedstat); negative when unknown.
    pub wait_ms: f64,
    pub read_ms: i64,
}

/// wait_event_info of a backend waiting for its client's next statement.
const WAIT_CLIENT_READ: u32 = 0x0600_0000;

#[repr(C)]
pub struct XraySessions {
    pub epoch_ms: i64,
    pub next_seq: u64,
    pub write_idx: usize,
    pub count: usize,
    pub last_sample_ms: i64,
    /// Samples taken and slots beyond MAX_PROCS (for xray_status).
    pub samples: u64,
    pub untracked: u32,
    /// Reads of /proc done, and whether the kernel keeps scheduler statistics (-1 unknown, 0 no, 1 yes).
    pub cpu_reads: u64,
    pub schedstat: i8,
    /// CPU and CPU-wait time of all processes, accumulated from each read's increase (ms).
    pub cpu_total_ms: f64,
    pub cpu_wait_total_ms: f64,
    /// A read pass has happened since the start (new processes after it count from zero).
    pub cpu_primed: bool,
    pub cur: [ProcState; MAX_PROCS],
    pub cpu: [ProcCpu; MAX_PROCS],
    pub events: [SessEvent; EVENT_SLOTS],
}

impl Default for XraySessions {
    fn default() -> Self {
        Self {
            epoch_ms: crate::current_unix_ms(),
            next_seq: 1,
            write_idx: 0,
            count: 0,
            last_sample_ms: 0,
            samples: 0,
            untracked: 0,
            cpu_reads: 0,
            schedstat: -1,
            cpu_total_ms: 0.0,
            cpu_wait_total_ms: 0.0,
            cpu_primed: false,
            cpu: [ProcCpu { pid: 0, cpu_ms: 0.0, wait_ms: -1.0, read_ms: 0 }; MAX_PROCS],
            cur: [ProcState { pid: 0, wait: 0, flags: 0, since_ms: 0 }; MAX_PROCS],
            events: [SessEvent { seq: 0, ts_ms: 0, pid: 0, wait: 0, flags: 0 }; EVENT_SLOTS],
        }
    }
}

unsafe impl PGRXSharedMemory for XraySessions {}

pub static XRAY_SESS: PgLwLock<XraySessions> = unsafe { PgLwLock::new(c"pg_xray_sessions") };

impl XraySessions {
    fn push(&mut self, ev: SessEvent) {
        let seq = self.next_seq;
        self.events[self.write_idx] = SessEvent { seq, ..ev };
        self.write_idx = (self.write_idx + 1) % EVENT_SLOTS;
        self.count = (self.count + 1).min(EVENT_SLOTS);
        self.next_seq += 1;
    }

    fn oldest_seq(&self) -> u64 {
        self.next_seq - self.count as u64
    }
}

/// One pass over all PGPROCs. Called from the collector's main loop only.
pub fn sample(now_ms: i64) {
    // Read the processes first, then take the lock once to record the changes.
    let mut seen: Vec<(usize, i32, u32, u8)> = Vec::with_capacity(256);
    let mut untracked = 0u32;
    let nslots: usize;
    unsafe {
        let hdr = pg_sys::ProcGlobal;
        if hdr.is_null() {
            return;
        }
        let n = (*hdr).allProcCount as usize;
        nslots = n.min(MAX_PROCS);
        #[cfg(any(feature = "pg17", feature = "pg18", feature = "pg19"))]
        let me = pg_sys::MyProcNumber as usize;
        // PG 15 and 16 have no process number: the position of this backend's PGPROC.
        #[cfg(any(feature = "pg15", feature = "pg16"))]
        let me = if pg_sys::MyProc.is_null() { usize::MAX } else { pg_sys::MyProc.offset_from((*hdr).allProcs) as usize };
        for i in 0..n {
            if i >= MAX_PROCS {
                untracked += 1;
                continue;
            }
            if i == me {
                continue;
            }
            let p = (*hdr).allProcs.add(i);
            // Unlocked reads, as pg_stat_activity's wait_event does: each field is one aligned word.
            let pid = std::ptr::read_volatile(std::ptr::addr_of!((*p).pid));
            // PG 16 leaves pid in a freed PGPROC; the exiting process disowns its latch instead.
            #[cfg(any(feature = "pg15", feature = "pg16"))]
            let pid = if std::ptr::read_volatile(std::ptr::addr_of!((*p).procLatch.owner_pid)) == 0 { 0 } else { pid };
            if pid == 0 {
                continue;
            }
            let wait = std::ptr::read_volatile(std::ptr::addr_of!((*p).wait_event_info));
            // isRegularBackend came in PG 18.
            #[cfg(feature = "pg18")]
            let (lxid, regular) = (
                std::ptr::read_volatile(std::ptr::addr_of!((*p).vxid.lxid)),
                std::ptr::read_volatile(std::ptr::addr_of!((*p).isRegularBackend)),
            );
            // PG 17: vxid.lxid, but no isRegularBackend yet: the same client test as PG 15 and 16 below.
            #[cfg(feature = "pg17")]
            let (lxid, regular) = (
                std::ptr::read_volatile(std::ptr::addr_of!((*p).vxid.lxid)),
                !std::ptr::read_volatile(std::ptr::addr_of!((*p).isBackgroundWorker))
                    && std::ptr::read_volatile(std::ptr::addr_of!((*p).roleId)) != pg_sys::InvalidOid
                    && std::ptr::read_volatile(std::ptr::addr_of!((*p).statusFlags)) as u32 & pg_sys::PROC_IS_AUTOVACUUM == 0,
            );
            // PG 19 replaced isRegularBackend with the process's backendType.
            #[cfg(feature = "pg19")]
            let (lxid, regular) = (
                std::ptr::read_volatile(std::ptr::addr_of!((*p).vxid.lxid)),
                std::ptr::read_volatile(std::ptr::addr_of!((*p).backendType)) == pg_sys::BackendType::B_BACKEND,
            );
            // PG 16: no isRegularBackend. A client has a role and is neither a background worker
            // nor an autovacuum worker (auxiliary processes have no role).
            #[cfg(any(feature = "pg15", feature = "pg16"))]
            let (lxid, regular) = (
                std::ptr::read_volatile(std::ptr::addr_of!((*p).lxid)),
                !std::ptr::read_volatile(std::ptr::addr_of!((*p).isBackgroundWorker))
                    && std::ptr::read_volatile(std::ptr::addr_of!((*p).roleId)) != pg_sys::InvalidOid
                    && std::ptr::read_volatile(std::ptr::addr_of!((*p).statusFlags)) as u32 & pg_sys::PROC_IS_AUTOVACUUM == 0,
            );
            let mut flags = 0u8;
            if regular {
                flags |= F_CLIENT;
            }
            if lxid != 0 {
                flags |= F_IN_TX;
            }
            seen.push((i, pid, wait, flags));
        }
    }

    let mut s = XRAY_SESS.exclusive();
    s.samples += 1;
    s.untracked = untracked;
    s.last_sample_ms = now_ms;
    let mut k = 0;
    for slot in 0..nslots {
        let cur = s.cur[slot];
        let next = if k < seen.len() && seen[k].0 == slot {
            let (_, pid, wait, flags) = seen[k];
            k += 1;
            Some((pid, wait, flags))
        } else {
            None
        };
        match next {
            None => {
                if cur.pid != 0 {
                    s.push(SessEvent { seq: 0, ts_ms: now_ms, pid: cur.pid, wait: 0, flags: F_GONE });
                    s.cur[slot] = ProcState::default();
                }
            }
            Some((pid, wait, flags)) => {
                if cur.pid != 0 && cur.pid != pid {
                    // The slot was reused by another process between two samples.
                    s.push(SessEvent { seq: 0, ts_ms: now_ms, pid: cur.pid, wait: 0, flags: F_GONE });
                }
                if cur.pid != pid || cur.wait != wait || cur.flags != flags {
                    s.push(SessEvent { seq: 0, ts_ms: now_ms, pid, wait, flags });
                    s.cur[slot] = ProcState { pid, wait, flags, since_ms: now_ms };
                }
            }
        }
    }
}

/// One pass over the operating system's CPU accounting of every tracked process.
/// Called from the collector's main loop only, after `sample`.
pub fn sample_cpu(now_ms: i64) {
    let todo: Vec<(usize, i32)> = {
        let s = XRAY_SESS.share();
        s.cur
            .iter()
            .enumerate()
            .filter(|(i, c)| {
                if c.pid == 0 {
                    return false;
                }
                let prev = &s.cpu[*i];
                // Waiting for its client since before the previous read: nothing new to count.
                !(prev.pid == c.pid && c.wait == WAIT_CLIENT_READ && c.since_ms < prev.read_ms)
            })
            .map(|(i, c)| (i, c.pid))
            .collect()
    };
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    let mut buf = String::with_capacity(512);
    let mut got: Vec<(usize, i32, f64, Option<f64>)> = Vec::with_capacity(todo.len());
    let mut sched_seen = None;
    for (slot, pid) in todo {
        let Some(ticks) = read_stat(pid, &mut buf) else { continue };
        let cpu_ms = ticks / hz * 1000.0;
        let wait = read_schedstat(pid, &mut buf);
        if let Some((run_ns, _)) = wait {
            // A kernel without scheduler statistics reports zeros for a process that clearly ran.
            if run_ns > 0.0 {
                sched_seen = Some(true);
            } else if cpu_ms >= 100.0 && sched_seen.is_none() {
                sched_seen = Some(false);
            }
        }
        got.push((slot, pid, cpu_ms, wait.map(|w| w.1 / 1e6)));
    }
    let mut s = XRAY_SESS.exclusive();
    s.cpu_reads += got.len() as u64;
    if let Some(v) = sched_seen {
        if s.schedstat != 1 {
            s.schedstat = v as i8;
        }
    }
    let primed = s.cpu_primed;
    for (slot, pid, cpu_ms, wait_ms) in got {
        if s.cur[slot].pid != pid {
            continue;
        }
        let prev = s.cpu[slot];
        let wait_ms = wait_ms.unwrap_or(-1.0);
        // Same process: its increase. A process that started since the previous pass: all of it.
        let (base_cpu, base_wait) = if prev.pid == pid { (prev.cpu_ms, prev.wait_ms) } else { (0.0, 0.0) };
        if prev.pid == pid || primed {
            s.cpu_total_ms += (cpu_ms - base_cpu).max(0.0);
            if wait_ms >= 0.0 && base_wait >= 0.0 {
                s.cpu_wait_total_ms += (wait_ms - base_wait).max(0.0);
            }
        }
        s.cpu[slot] = ProcCpu { pid, cpu_ms, wait_ms, read_ms: now_ms };
    }
    s.cpu_primed = true;
}

/// utime + stime in clock ticks, from /proc/<pid>/stat.
fn read_stat(pid: i32, buf: &mut String) -> Option<f64> {
    use std::io::Read;
    buf.clear();
    std::fs::File::open(format!("/proc/{pid}/stat")).ok()?.read_to_string(buf).ok()?;
    // The command name is in parentheses and may contain spaces: fields start after the last ')'.
    let rest = &buf[buf.rfind(')')? + 1..];
    let mut f = rest.split_ascii_whitespace().skip(11); // field 3 (state) is index 0; utime is field 14
    let ut: f64 = f.next()?.parse().ok()?;
    let st: f64 = f.next()?.parse().ok()?;
    Some(ut + st)
}

/// (time on CPU, time runnable waiting for a CPU) in ns, from /proc/<pid>/schedstat.
fn read_schedstat(pid: i32, buf: &mut String) -> Option<(f64, f64)> {
    use std::io::Read;
    buf.clear();
    std::fs::File::open(format!("/proc/{pid}/schedstat")).ok()?.read_to_string(buf).ok()?;
    let mut f = buf.split_ascii_whitespace();
    Some((f.next()?.parse().ok()?, f.next()?.parse().ok()?))
}

/// CPU time of every tracked process, from the operating system (cumulative since each started).
/// cpu_wait_ms is time spent runnable but waiting for a CPU; NULL when the kernel does not keep
/// scheduler statistics. read_ms is when it was read (database host's clock).
#[pg_extern]
fn xray_session_cpu() -> TableIterator<'static, (name!(pid, i32), name!(cpu_ms, f64), name!(cpu_wait_ms, Option<f64>), name!(read_ms, i64))>
{
    let s = XRAY_SESS.share();
    let sched = s.schedstat != 0;
    let out: Vec<_> = s
        .cur
        .iter()
        .zip(s.cpu.iter())
        .filter(|(c, p)| c.pid != 0 && c.pid == p.pid && p.read_ms > 0)
        .map(|(_, p)| (p.pid, p.cpu_ms, (sched && p.wait_ms >= 0.0).then_some(p.wait_ms), p.read_ms))
        .collect();
    drop(s);
    TableIterator::new(out)
}

fn wait_names(wait: u32) -> (Option<String>, Option<String>) {
    if wait == 0 {
        return (None, None);
    }
    unsafe {
        let t = pg_sys::pgstat_get_wait_event_type(wait);
        let e = pg_sys::pgstat_get_wait_event(wait);
        let s = |p: *const std::ffi::c_char| (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned());
        (s(t), s(e))
    }
}

/// Session changes after `last_seq`.
///
/// When `epoch_ms` is not the current one (PostgreSQL restarted, or first call with 0), or
/// events after `last_seq` were already overwritten, the current state of every process comes
/// first, flagged 8 (snapshot): the reader replaces what it knows with it, then applies the
/// changes that follow. Flags: 1 client backend, 2 transaction open, 4 process exited,
/// 16 heartbeat (always the last row: the time of the latest sample).
#[pg_extern]
fn xray_session_drain(
    epoch_ms: i64,
    last_seq: i64,
) -> TableIterator<
    'static,
    (
        name!(epoch_ms, i64),
        name!(seq, i64),
        name!(ts_ms, i64),
        name!(pid, i32),
        name!(wait_event_type, Option<String>),
        name!(wait_event, Option<String>),
        name!(flags, i16),
        name!(since_ms, i64),
    ),
> {
    let mut raw: Vec<(i64, i64, i32, u32, u8, i64)> = Vec::new();
    let s = XRAY_SESS.share();
    let ep = s.epoch_ms;
    let after = last_seq.max(0) as u64;
    let resync = ep != epoch_ms || after + 1 < s.oldest_seq() || after >= s.next_seq;
    if resync {
        let at = (s.next_seq - 1) as i64;
        for c in s.cur.iter().filter(|c| c.pid != 0) {
            raw.push((at, s.last_sample_ms, c.pid, c.wait, c.flags | F_SNAPSHOT, c.since_ms));
        }
        if raw.is_empty() {
            // Nothing running is still a state: tell the reader to forget everything.
            raw.push((at, s.last_sample_ms, 0, 0, F_SNAPSHOT, 0));
        }
    } else {
        let start = if s.count == EVENT_SLOTS { s.write_idx } else { 0 };
        for i in 0..s.count {
            let e = &s.events[(start + i) % EVENT_SLOTS];
            if e.seq > after {
                raw.push((e.seq as i64, e.ts_ms, e.pid, e.wait, e.flags, e.ts_ms));
            }
        }
    }
    raw.push(((s.next_seq - 1) as i64, s.last_sample_ms, 0, 0, F_HEARTBEAT, 0));
    drop(s);
    let out: Vec<_> = raw
        .into_iter()
        .map(|(seq, ts, pid, wait, flags, since)| {
            let (t, e) = wait_names(wait);
            (ep, seq, ts, pid, t, e, flags as i16, since)
        })
        .collect();
    TableIterator::new(out)
}
