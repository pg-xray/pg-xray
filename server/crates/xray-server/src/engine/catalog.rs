//! The engine map's catalog: regions, nodes and edges, which wait events go to which node,
//! and how each node is collected on this server.
//!
//! Everything about the map lives here, so the session mapper, the browser and the docs
//! agree. Wait events are matched case-insensitively: PostgreSQL 17 respelled many of them
//! (WALSync → WalSync, BufFileRead → BuffileRead in 18), and one rule covers every spelling.
//! A wait event no rule covers gets a node of its own (`auto.<Type>.<Name>`) in the region
//! of its type the first time a session is seen in it.

use crate::lang::t;
use crate::tf;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use xray_protocol::{Catalog, CatalogEdge, CatalogEvent, CatalogNode, CatalogRegion, Coverage, PgCaps};

/// Labels come from lang: region.<id>.
pub const REGIONS: &[&str] = &["cl", "q", "c", "m", "s", "d", "b"];

/// How a node is fed, before this server's features are applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Wait,
    Hook,
    Os,
    Rate,
    Proc,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Wait => "wait",
            Kind::Hook => "hook",
            Kind::Os => "os",
            Kind::Rate => "rate",
            Kind::Proc => "proc",
        }
    }
}

/// Names and descriptions come from lang: node.<id>.label / .short / .desc. A source starting
/// with '@' is a lang key too (a description rather than a wait event name).
pub struct NodeDef {
    pub id: &'static str,
    pub region: &'static str,
    pub kind: Kind,
    pub sources: &'static [&'static str],
}

const fn n(id: &'static str, region: &'static str, kind: Kind, sources: &'static [&'static str]) -> NodeDef {
    NodeDef { id, region, kind, sources }
}

use Kind::*;

/// The fixed nodes, in region order; a node's row is its position within its region.
pub const NODES: &[NodeDef] = &[
    n("cl.auth", "cl", Wait, &["Client:SslOpenServer", "Client:GssOpenServer"]),
    n("cl.read", "cl", Wait, &["Client:ClientRead"]),
    n("cl.write", "cl", Wait, &["Client:ClientWrite"]),
    n("q.plan", "q", Hook, &["planner_hook"]),
    n("q.exec", "q", Wait, &["@src.q_exec_0"]),
    n("q.cpuq", "q", Os, &["/proc/<pid>/schedstat", "/proc/stat procs_running"]),
    n("q.par", "q", Wait, &["IPC:ParallelFinish", "IPC:ExecuteGather", "IPC:MessageQueue*", "IPC:Hash*", "IPC:BgWorkerStartup"]),
    n("q.temp", "q", Wait, &["IO:BufFileRead", "IO:BufFileWrite", "IO:BufFileTruncate"]),
    n("c.row", "c", Wait, &["Lock:transactionid", "Lock:tuple"]),
    n("c.rel", "c", Wait, &["Lock:relation", "Lock:advisory", "@src.c_rel_1"]),
    n("c.lw", "c", Wait, &["LWLock:LockManager", "LWLock:ProcArray", "@src.c_lw_2"]),
    n("m.buf", "m", Wait, &["LWLock:BufferMapping", "LWLock:BufferContent", "BufferPin:BufferPin"]),
    n("m.evict", "m", Rate, &["pg_stat_io evictions"]),
    n("m.slru", "m", Wait, &["LWLock:*SLRU"]),
    n("m.walbuf", "m", Wait, &["LWLock:WALInsert", "LWLock:WALBufMapping"]),
    n("s.aio", "s", Wait, &["IO:AioIoCompletion", "IO:AioIoUringSubmit", "IO:AioIoUringExecution"]),
    n("s.read", "s", Wait, &["IO:DataFileRead", "IO:DataFilePrefetch"]),
    n("s.write", "s", Wait, &["IO:DataFileWrite", "IO:DataFileExtend", "Lock:extend"]),
    n("s.sync", "s", Wait, &["IO:DataFileSync", "IO:DataFileFlush"]),
    n("d.wwrite", "d", Wait, &["IO:WalWrite", "LWLock:WALWrite"]),
    n("d.wsync", "d", Wait, &["IO:WalSync"]),
    n("d.rep", "d", Wait, &["IPC:SyncRep"]),
    n("d.arch", "d", Rate, &["pg_stat_archiver", "archive_status/*.ready"]),
    n("b.av", "b", Proc, &["backend_type = autovacuum worker"]),
    n("b.bgw", "b", Proc, &["backend_type = background writer"]),
    n("b.ckpt", "b", Proc, &["backend_type = checkpointer"]),
    n("b.iow", "b", Proc, &["backend_type = io worker (PG 18)"]),
    n("b.walw", "b", Proc, &["backend_type = walwriter"]),
    n("b.wsnd", "b", Proc, &["backend_type = walsender"]),
    n("b.wrcv", "b", Proc, &["backend_type = walreceiver"]),
];

pub const EDGES: &[(&str, &str)] = &[
    ("cl.auth", "cl.read"),
    ("cl.read", "q.plan"),
    ("q.plan", "q.exec"),
    ("q.exec", "q.cpuq"),
    ("q.exec", "q.par"),
    ("q.exec", "q.temp"),
    ("q.exec", "c.row"),
    ("q.exec", "c.rel"),
    ("q.exec", "c.lw"),
    ("q.exec", "m.buf"),
    ("q.exec", "m.slru"),
    ("q.exec", "m.walbuf"),
    ("m.buf", "m.evict"),
    ("m.buf", "s.aio"),
    ("m.buf", "s.read"),
    ("s.aio", "s.read"),
    ("m.evict", "s.write"),
    ("s.write", "s.sync"),
    ("m.walbuf", "d.wwrite"),
    ("d.wwrite", "d.wsync"),
    ("d.wsync", "d.rep"),
    ("d.wsync", "d.arch"),
    ("q.temp", "s.write"),
    ("q.exec", "cl.write"),
    ("d.rep", "cl.write"),
    ("cl.write", "cl.read"),
    ("b.av", "m.buf"),
    ("b.bgw", "s.write"),
    ("b.ckpt", "s.write"),
    ("b.ckpt", "s.sync"),
    ("b.iow", "s.aio"),
    ("b.walw", "d.wwrite"),
    ("b.wsnd", "d.rep"),
    ("b.wrcv", "d.wwrite"),
];

/// How a rule matches an event name (always case-insensitive).
#[derive(Clone, Copy)]
enum M {
    Is(&'static str),
    Prefix(&'static str),
    Has(&'static str),
    /// Prefix and containing, e.g. Wal…Sync.
    PrefixHas(&'static str, &'static str),
    Any,
}

/// Ordered: the first match wins. `Any` rows make a whole wait type a family node on purpose
/// (every heavyweight lock is a table lock unless said otherwise; every LWLock is internal).
const RULES: &[(&str, M, &str)] = &[
    ("Client", M::Has("ssl"), "cl.auth"),
    ("Client", M::Has("gss"), "cl.auth"),
    ("Client", M::Has("auth"), "cl.auth"),
    ("Client", M::Is("ClientWrite"), "cl.write"),
    ("Client", M::Any, "cl.read"),
    ("IPC", M::Is("SyncRep"), "d.rep"),
    ("IPC", M::Prefix("Parallel"), "q.par"),
    ("IPC", M::Has("Gather"), "q.par"),
    ("IPC", M::Prefix("MessageQueue"), "q.par"),
    ("IPC", M::Prefix("Hash"), "q.par"),
    ("IPC", M::Prefix("BgWorker"), "q.par"),
    ("IO", M::Prefix("BufFile"), "q.temp"),
    ("IO", M::Prefix("AioIo"), "s.aio"),
    ("IO", M::Is("DataFileRead"), "s.read"),
    ("IO", M::Is("DataFilePrefetch"), "s.read"),
    ("IO", M::Is("DataFileWrite"), "s.write"),
    ("IO", M::Is("DataFileExtend"), "s.write"),
    ("IO", M::Is("DataFileTruncate"), "s.write"),
    ("IO", M::Is("DataFileSync"), "s.sync"),
    ("IO", M::Is("DataFileFlush"), "s.sync"),
    ("IO", M::Is("DataFileImmediateSync"), "s.sync"),
    ("IO", M::PrefixHas("Wal", "Sync"), "d.wsync"),
    ("IO", M::Is("WalWrite"), "d.wwrite"),
    ("IO", M::Is("WalInitWrite"), "d.wwrite"),
    ("Lock", M::Is("transactionid"), "c.row"),
    ("Lock", M::Is("tuple"), "c.row"),
    ("Lock", M::Is("extend"), "s.write"),
    ("Lock", M::Any, "c.rel"),
    ("LWLock", M::Is("WALInsert"), "m.walbuf"),
    ("LWLock", M::Is("WALBufMapping"), "m.walbuf"),
    ("LWLock", M::Is("WALWrite"), "d.wwrite"),
    ("LWLock", M::Is("BufferMapping"), "m.buf"),
    ("LWLock", M::Is("BufferContent"), "m.buf"),
    ("LWLock", M::Has("SLRU"), "m.slru"),
    ("LWLock", M::Any, "c.lw"),
    ("BufferPin", M::Any, "m.buf"),
];

fn matches(m: M, we: &str) -> bool {
    let l = we.to_ascii_lowercase();
    match m {
        M::Is(s) => l == s.to_ascii_lowercase(),
        M::Prefix(s) => l.starts_with(&s.to_ascii_lowercase()),
        M::Has(s) => l.contains(&s.to_ascii_lowercase()),
        M::PrefixHas(p, h) => l.starts_with(&p.to_ascii_lowercase()) && l.contains(&h.to_ascii_lowercase()),
        M::Any => true,
    }
}

/// The catalog node for a wait event, or None when no rule covers it.
pub fn node_for_wait(wt: &str, we: &str) -> Option<&'static str> {
    RULES.iter().find(|(t, m, _)| t.eq_ignore_ascii_case(wt) && matches(*m, we)).map(|r| r.2)
}

pub const AUTO_PREFIX: &str = "auto.";

pub fn auto_id(wt: &str, we: &str) -> String {
    format!("{AUTO_PREFIX}{wt}.{we}")
}

/// (wait type, event) of an auto node id. Types have no dots; event names may.
pub fn parse_auto(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix(AUTO_PREFIX)?.split_once('.').filter(|(t, e)| !t.is_empty() && !e.is_empty())
}

/// Region an unknown wait event of this type is placed in.
pub fn auto_region(wt: &str) -> &'static str {
    match wt {
        "IO" => "s",
        "Lock" | "LWLock" => "c",
        "BufferPin" => "m",
        "Client" => "cl",
        "Activity" => "b",
        _ => "q", // IPC, Timeout, Extension, InjectionPoint
    }
}

/// What this server can collect: read from the extension and its settings.
#[derive(Clone, Debug, Default)]
pub struct Features {
    /// Installed pg_xray version (major, minor), if any. (major, minor), if any.
    pub ext: Option<(u32, u32)>,
    /// Per-process scheduler statistics available (CPU wait measured).
    pub schedstat: Option<bool>,
    pub track_planning: Option<bool>,
    /// xray.track_execution.
    pub track_execution: Option<bool>,
    /// xray.session_sample_interval_ms (0 = sampler off).
    pub session_ms: Option<i64>,
    /// The server's poll interval when the extension's sampler is not used.
    pub poll_ms: i64,
    /// pg_wait_events (PG 17+): (type, name, description).
    pub waits: Vec<(String, String, String)>,
}

impl Features {
    /// The pg_xray extension is installed (every feature here comes with it).
    fn has_ext(&self) -> bool {
        self.ext.is_some()
    }
}

pub fn parse_version(v: &str) -> Option<(u32, u32)> {
    let mut it = v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty());
    Some((it.next()?.parse().ok()?, it.next().and_then(|s| s.parse().ok()).unwrap_or(0)))
}

/// An auto node no session has used for this long leaves the map.
pub const AUTO_TTL_MS: i64 = 15 * 60_000;
/// At most this many auto nodes; past it the longest unused go first.
pub const AUTO_MAX: usize = 24;

/// Builds the catalog; keeps auto nodes in use or used recently and bumps the revision on every change.
pub struct CatalogState {
    caps: PgCaps,
    features: Features,
    /// Auto nodes: (wait type, event) → when a session last sat on it.
    seen: BTreeMap<(String, String), i64>,
    /// Auto node ids sessions sit on now (the last full sample).
    in_use: HashSet<String>,
    rev: u64,
    cur: Catalog,
}

impl CatalogState {
    pub fn new(caps: &PgCaps, features: Features) -> Self {
        let mut s = Self { caps: caps.clone(), features, seen: BTreeMap::new(), in_use: HashSet::new(), rev: 0, cur: Catalog::default() };
        s.rebuild();
        s
    }

    pub fn catalog(&self) -> &Catalog {
        &self.cur
    }

    /// New server facts; returns true when the catalog changed.
    pub fn update(&mut self, caps: &PgCaps, features: Features) -> bool {
        self.caps = caps.clone();
        self.features = features;
        self.rebuild()
    }

    /// Notes node ids used by sessions; auto ids not seen before add a node. True if changed.
    pub fn observe<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>, now_ms: i64) -> bool {
        let mut added = false;
        for id in ids {
            if let Some((t, e)) = parse_auto(id) {
                added |= self.seen.insert((t.to_string(), e.to_string()), now_ms).is_none();
            }
        }
        if added {
            self.trim();
        }
        added && self.rebuild()
    }

    /// The auto nodes every session sits on now (a full sample): they stay; the ones unused for
    /// AUTO_TTL_MS leave. True if the catalog changed.
    pub fn sweep<'a>(&mut self, in_use: impl IntoIterator<Item = &'a str>, now_ms: i64) -> bool {
        self.in_use = in_use.into_iter().filter(|id| parse_auto(id).is_some()).map(str::to_string).collect();
        for id in &self.in_use {
            if let Some((t, e)) = parse_auto(id) {
                if let Some(v) = self.seen.get_mut(&(t.to_string(), e.to_string())) {
                    *v = now_ms;
                }
            }
        }
        let before = self.seen.len();
        self.seen.retain(|_, last| now_ms - *last < AUTO_TTL_MS);
        self.trim();
        self.seen.len() != before && self.rebuild()
    }

    /// Labels again in the current language (after a language switch).
    pub fn relabel(&mut self) -> bool {
        self.rebuild()
    }

    /// Removes an auto node by hand. Err when a session sits on it now (it would come back).
    pub fn forget(&mut self, id: &str) -> Result<bool, &'static str> {
        let Some((t, e)) = parse_auto(id) else { return Err("not an auto node") };
        if self.in_use.contains(id) {
            return Err("in use");
        }
        Ok(self.seen.remove(&(t.to_string(), e.to_string())).is_some() && self.rebuild())
    }

    /// Past AUTO_MAX, drops the longest unused nodes no session sits on.
    fn trim(&mut self) {
        while self.seen.len() > AUTO_MAX {
            let oldest = self
                .seen
                .iter()
                .filter(|((t, e), _)| !self.in_use.contains(&auto_id(t, e)))
                .min_by_key(|(_, last)| **last)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.seen.remove(&k);
                }
                None => break,
            }
        }
    }

    fn rebuild(&mut self) -> bool {
        let keys: BTreeSet<(String, String)> = self.seen.keys().cloned().collect();
        let mut next = build(&self.caps, &self.features, &keys);
        next.rev = self.rev;
        if next == self.cur && self.rev > 0 {
            return false;
        }
        self.rev += 1;
        next.rev = self.rev;
        self.cur = next;
        true
    }
}

fn build(caps: &PgCaps, f: &Features, seen: &BTreeSet<(String, String)>) -> Catalog {
    let major = parse_version(&caps.pg_version).map(|v| v.0).unwrap_or(18);
    let sampler = f.has_ext() && f.session_ms.unwrap_or(50) > 0;
    let wait_note = if sampler { tf!("cov.sampler", ms = f.session_ms.unwrap_or(50)) } else { tf!("cov.polling", ms = f.poll_ms) };

    // Wait events of this server, by the node they map to.
    let mut by_node: std::collections::HashMap<&'static str, Vec<CatalogEvent>> = Default::default();
    let mut unmapped = Vec::new();
    for (t, name, desc) in &f.waits {
        let ev = CatalogEvent { ev: format!("{t}:{name}"), desc: desc.clone() };
        match node_for_wait(t, name) {
            Some(id) => by_node.entry(id).or_default().push(ev),
            // Activity events are background processes resting in their main loop: shown on
            // their process's node, never a node of their own.
            None if t != "Activity" => unmapped.push(ev),
            None => {}
        }
    }

    let mut rows: std::collections::HashMap<&str, u32> = Default::default();
    let mut nodes: Vec<CatalogNode> = NODES
        .iter()
        .map(|d| {
            let row = rows.entry(d.region).or_insert(0);
            let r = *row;
            *row += 1;
            let (coverage, coverage_note) = coverage_of(d, caps, f, major, &wait_note);
            CatalogNode {
                id: d.id.into(),
                region: d.region.into(),
                row: r,
                label: t(&format!("node.{}.label", d.id)).into(),
                short: t(&format!("node.{}.short", d.id)).into(),
                kind: d.kind.as_str().into(),
                sources: d.sources.iter().map(|s| s.strip_prefix('@').map(|k| t(k).to_string()).unwrap_or_else(|| s.to_string())).collect(),
                coverage,
                coverage_note,
                desc: t(&format!("node.{}.desc", d.id)).into(),
                events: by_node.remove(d.id).unwrap_or_default(),
                auto: false,
            }
        })
        .collect();
    let mut edges: Vec<CatalogEdge> = EDGES.iter().map(|(a, b)| CatalogEdge { a: (*a).into(), b: (*b).into() }).collect();

    for (ty, e) in seen {
        let region = auto_region(ty);
        let row = rows.entry(region).or_insert(0);
        let r = *row;
        *row += 1;
        let id = auto_id(ty, e);
        let desc =
            f.waits.iter().find(|w| w.0.eq_ignore_ascii_case(ty) && w.1.eq_ignore_ascii_case(e)).map(|w| w.2.clone()).unwrap_or_default();
        nodes.push(CatalogNode {
            id: id.clone(),
            region: region.into(),
            row: r,
            label: format!("{ty}:{e}"),
            short: e.clone(),
            kind: "auto".into(),
            sources: vec![format!("{ty}:{e}")],
            coverage: Coverage::Sampled,
            coverage_note: tf!("cov.auto_node", wait_note = wait_note),
            desc: if desc.is_empty() { t("cov.auto_no_desc").into() } else { desc.clone() },
            events: vec![CatalogEvent { ev: format!("{ty}:{e}"), desc }],
            auto: true,
        });
        edges.push(CatalogEdge { a: "q.exec".into(), b: id });
    }
    unmapped.retain(|u| !seen.iter().any(|(t, e)| u.ev.eq_ignore_ascii_case(&format!("{t}:{e}"))));

    let mut notes = Vec::new();
    if major >= 17 {
        notes.push(t("catalog_note.pg17_names").into());
    }
    if f.waits.is_empty() {
        notes.push(t("catalog_note.no_wait_list").into());
    } else if !unmapped.is_empty() {
        notes.push(tf!("catalog_note.unmapped", total = f.waits.len(), unmapped = unmapped.len()));
    }
    if f.ext.is_none() {
        notes.push(t("catalog_note.no_extension").into());
    }

    Catalog {
        rev: 0,
        pg_version: caps.pg_version.clone(),
        extension_version: f.ext.map(|(a, b)| format!("{a}.{b}")).unwrap_or_default(),
        regions: REGIONS.iter().map(|id| CatalogRegion { id: (*id).into(), label: t(&format!("region.{id}")).into() }).collect(),
        nodes,
        edges,
        notes,
        unmapped,
    }
}

fn coverage_of(d: &NodeDef, caps: &PgCaps, f: &Features, major: u32, wait_note: &str) -> (Coverage, String) {
    use Coverage::*;
    match d.id {
        "q.plan" => match (f.has_ext(), f.track_planning) {
            (true, Some(true)) => (TotalsOnly, t("cov.plan_parse").into()),
            (true, _) => (NotCollected, t("cov.plan_off").into()),
            _ => (NotCollected, t("cov.plan_no_ext").into()),
        },
        "q.cpuq" => match (f.has_ext(), f.schedstat) {
            (true, Some(true)) => (Measured, t("cov.cpuq_measured").into()),
            _ => (Estimated, t("cov.cpuq_estimated").into()),
        },
        "q.exec" if f.has_ext() && f.track_execution == Some(true) => (Sampled, tf!("cov.exec_hook", wait_note = wait_note)),
        "q.exec" if f.has_ext() => (Sampled, tf!("cov.exec_cpu", wait_note = wait_note)),
        "q.temp" if !f.has_ext() => (Sampled, tf!("cov.temp_no_ext", wait_note = wait_note)),
        "s.aio" if major < 18 => (NotCollected, t("cov.aio_pg18").into()),
        "s.aio" if caps.io_method == "sync" => (NotCollected, t("cov.aio_sync").into()),
        "b.iow" if major < 18 || caps.io_method != "worker" => {
            (NotCollected, tf!("cov.io_workers", now = if major < 18 { t("cov.before_pg18") } else { &caps.io_method }))
        }
        "d.rep" if !caps.sync_replication => (Sampled, tf!("cov.no_sync_rep", wait_note = wait_note)),
        "d.arch" if !caps.archive_mode => (NotCollected, t("cov.archive_off").into()),
        "d.arch" => (Measured, t("cov.archive").into()),
        "m.evict" if major < 16 => (Estimated, t("cov.evict_pg15").into()),
        "m.evict" => (Measured, t("cov.evict").into()),
        "b.wsnd" => (Sampled, tf!("cov.walsender", wait_note = wait_note)),
        _ => match d.kind {
            Kind::Proc => (Sampled, tf!("cov.background", wait_note = wait_note)),
            _ => (Sampled, wait_note.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_cover_both_spellings() {
        assert_eq!(node_for_wait("IO", "WalSync"), Some("d.wsync"));
        assert_eq!(node_for_wait("IO", "WALSync"), Some("d.wsync"));
        assert_eq!(node_for_wait("IO", "BufFileRead"), Some("q.temp"));
        assert_eq!(node_for_wait("IO", "BuffileWrite"), Some("q.temp"));
        assert_eq!(node_for_wait("IPC", "BgworkerStartup"), Some("q.par"));
        assert_eq!(node_for_wait("IPC", "MessageQueueReceive"), Some("q.par"));
        assert_eq!(node_for_wait("Lock", "advisory"), Some("c.rel"));
        assert_eq!(node_for_wait("LWLock", "SubtransSLRU"), Some("m.slru"));
        assert_eq!(node_for_wait("LWLock", "LockManager"), Some("c.lw"));
        assert_eq!(node_for_wait("IO", "ControlFileRead"), None);
        assert_eq!(node_for_wait("Timeout", "PgSleep"), None);
        assert_eq!(node_for_wait("Extension", "Extension"), None);
    }

    #[test]
    fn every_rule_and_edge_names_a_node() {
        let ids: BTreeSet<&str> = NODES.iter().map(|d| d.id).collect();
        assert_eq!(ids.len(), NODES.len(), "duplicate node id");
        for r in RULES {
            assert!(ids.contains(r.2), "rule to unknown node {}", r.2);
        }
        for (a, b) in EDGES {
            assert!(ids.contains(a) && ids.contains(b), "edge {a}-{b}");
        }
        for d in NODES {
            assert!(REGIONS.contains(&d.region), "{} in unknown region", d.id);
        }
    }

    #[test]
    fn auto_nodes_are_added_once_and_bump_the_revision() {
        let f = Features {
            ext: Some((0, 8)),
            session_ms: Some(50),
            waits: vec![
                ("IO".into(), "ControlFileRead".into(), "Waiting for a read from the pg_control file.".into()),
                ("IO".into(), "DataFileRead".into(), "Waiting for a read from a relation data file.".into()),
                ("Activity".into(), "CheckpointerMain".into(), "".into()),
            ],
            ..Default::default()
        };
        let mut s = CatalogState::new(&PgCaps::default(), f);
        let rev = s.catalog().rev;
        assert_eq!(s.catalog().unmapped.len(), 1);
        assert_eq!(s.catalog().nodes.iter().find(|n| n.id == "s.read").unwrap().events.len(), 1);
        assert!(s.observe(["q.exec", "auto.IO.ControlFileRead"], 0));
        assert!(!s.observe(["auto.IO.ControlFileRead"], 0));
        let c = s.catalog();
        assert_eq!(c.rev, rev + 1);
        let a = c.nodes.iter().find(|n| n.id == "auto.IO.ControlFileRead").unwrap();
        assert!(a.auto);
        assert_eq!(a.region, "s");
        assert_eq!(a.row, 4, "after the four storage nodes");
        assert!(a.desc.contains("pg_control"));
        assert!(c.unmapped.is_empty());
        assert!(c.edges.iter().any(|e| e.b == a.id));
    }

    #[test]
    fn auto_nodes_leave_when_unused_and_stay_while_used() {
        let mut s = CatalogState::new(&PgCaps::default(), Features::default());
        let has = |s: &CatalogState, id: &str| s.catalog().nodes.iter().any(|n| n.id == id);
        s.observe(["auto.Timeout.PgSleep", "auto.IPC.Foo"], 0);
        // PgSleep is still in use at the TTL; Foo is not.
        assert!(!s.sweep(["auto.Timeout.PgSleep"], 60_000));
        assert!(s.sweep(["auto.Timeout.PgSleep"], AUTO_TTL_MS + 1));
        assert!(has(&s, "auto.Timeout.PgSleep") && !has(&s, "auto.IPC.Foo"));
        // Removing by hand: refused while in use, done once free.
        assert_eq!(s.forget("auto.Timeout.PgSleep"), Err("in use"));
        s.sweep([], AUTO_TTL_MS + 2);
        assert_eq!(s.forget("auto.Timeout.PgSleep"), Ok(true));
        assert!(!has(&s, "auto.Timeout.PgSleep"));
        assert!(s.forget("q.exec").is_err());
        // The cap drops the longest unused first.
        for i in 0..AUTO_MAX + 3 {
            s.observe([auto_id("IPC", &format!("E{i}")).as_str()], i as i64);
        }
        assert_eq!(s.catalog().nodes.iter().filter(|n| n.auto).count(), AUTO_MAX);
        assert!(!has(&s, "auto.IPC.E0") && has(&s, &auto_id("IPC", &format!("E{}", AUTO_MAX + 2))));
    }

    #[test]
    fn coverage_follows_the_server() {
        let mut caps = PgCaps::default();
        caps.io_method = "sync".into();
        caps.archive_mode = false;
        let f = Features { ext: Some((0, 7)), schedstat: Some(false), track_planning: Some(false), ..Default::default() };
        let c = CatalogState::new(&caps, f).cur;
        let cov = |id: &str| c.nodes.iter().find(|n| n.id == id).unwrap().coverage;
        assert_eq!(cov("s.aio"), Coverage::NotCollected);
        assert_eq!(cov("b.iow"), Coverage::NotCollected);
        assert_eq!(cov("d.arch"), Coverage::NotCollected);
        assert_eq!(cov("q.plan"), Coverage::NotCollected);
        assert_eq!(cov("q.cpuq"), Coverage::Estimated);
        assert_eq!(cov("s.read"), Coverage::Sampled);
    }
}
