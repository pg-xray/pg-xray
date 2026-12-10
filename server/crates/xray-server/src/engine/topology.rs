use xray_protocol::{EdgeSpec, Edition, MetricId, NodeSpec, PgCaps, PollIntervalsConfig, TopologyGraph, ZoneId};

pub fn build_topology(edition: Edition, intervals: &PollIntervalsConfig, caps: &PgCaps) -> TopologyGraph {
    let mut nodes = vec![
        NodeSpec {
            id: "zone_ingress".into(),
            parent_id: None,
            zone: ZoneId::Ingress,
            label: "Ingress & Sessions".into(),
            subtitle: format!("max_connections: {}", caps.max_connections as u32),
            tier: 1,
            required_views: vec!["pg_stat_activity".into()],
            expandable: true,
        },
        NodeSpec {
            id: "zone_compute".into(),
            parent_id: None,
            zone: ZoneId::Compute,
            label: "Compute / Executor".into(),
            subtitle: crate::tf!("web.cpus", n = caps.vcpu_cores as u32),
            tier: 1,
            required_views: vec!["pg_stat_activity".into()],
            expandable: true,
        },
        NodeSpec {
            id: "zone_concurrency".into(),
            parent_id: None,
            zone: ZoneId::Concurrency,
            label: "Concurrency & Locks".into(),
            subtitle: "Heavyweight / LWLock / BufferPin".into(),
            tier: 1,
            required_views: vec!["pg_locks".into(), "pg_stat_activity".into()],
            expandable: true,
        },
        NodeSpec {
            id: "zone_memory".into(),
            parent_id: None,
            zone: ZoneId::Memory,
            label: "Memory & Buffers".into(),
            subtitle: format!("shared_buffers: {:.1}GB", caps.shared_buffers_bytes / (1024.0 * 1024.0 * 1024.0)),
            tier: 1,
            required_views: vec!["pg_stat_io".into(), "pg_stat_slru".into()],
            expandable: true,
        },
        NodeSpec {
            id: "zone_storage_io".into(),
            parent_id: None,
            zone: ZoneId::StorageIo,
            label: format!("Storage & AIO ({})", caps.io_method),
            subtitle: format!("PG18 io_workers: {}", caps.io_workers as u32),
            tier: 1,
            required_views: vec!["pg_aios".into(), "pg_stat_io".into()],
            expandable: true,
        },
        NodeSpec {
            id: "zone_durability_ha".into(),
            parent_id: None,
            zone: ZoneId::DurabilityHa,
            label: "WAL / Durability & HA".into(),
            subtitle: if caps.sync_replication {
                format!("SyncRep: {}", caps.synchronous_standby_names)
            } else {
                "Async / Local WAL".into()
            },
            tier: 1,
            required_views: vec!["pg_stat_wal".into(), "pg_stat_replication".into()],
            expandable: true,
        },
        NodeSpec {
            id: "zone_maintenance".into(),
            parent_id: None,
            zone: ZoneId::Maintenance,
            label: "Background Maintenance".into(),
            subtitle: format!("autovacuum_max_workers: {}", caps.autovacuum_max_workers as u32),
            tier: 2,
            required_views: vec!["pg_stat_checkpointer".into(), "pg_stat_bgwriter".into(), "pg_stat_progress_vacuum".into()],
            expandable: true,
        },
        NodeSpec {
            id: "child_conn_idle_tx".into(),
            parent_id: Some("zone_ingress".into()),
            zone: ZoneId::Ingress,
            label: "Idle in Transaction".into(),
            subtitle: "XID horizon blocker".into(),
            tier: 1,
            required_views: vec!["pg_stat_activity".into()],
            expandable: false,
        },
        NodeSpec {
            id: "child_lwlock".into(),
            parent_id: Some("zone_concurrency".into()),
            zone: ZoneId::Concurrency,
            label: "LWLock Contention".into(),
            subtitle: "LockManager / BufferMapping / ProcArray".into(),
            tier: 1,
            required_views: vec!["pg_stat_activity".into()],
            expandable: false,
        },
        NodeSpec {
            id: "child_temp_spill".into(),
            parent_id: Some("zone_memory".into()),
            zone: ZoneId::Memory,
            label: "Temp Disk Spill".into(),
            subtitle: format!("work_mem: {:.0}MB", caps.work_mem_bytes / (1024.0 * 1024.0)),
            tier: 2,
            required_views: vec!["pg_stat_database".into()],
            expandable: false,
        },
        NodeSpec {
            id: "child_slru".into(),
            parent_id: Some("zone_memory".into()),
            zone: ZoneId::Memory,
            label: "SLRU Caches".into(),
            subtitle: "Xact / Subtrans / MultiXact".into(),
            tier: 3,
            required_views: vec!["pg_stat_slru".into()],
            expandable: false,
        },
        NodeSpec {
            id: "child_pg18_aios".into(),
            parent_id: Some("zone_storage_io".into()),
            zone: ZoneId::StorageIo,
            label: "PG 18 AIO Queue".into(),
            subtitle: "pg_aios in-flight handles".into(),
            tier: 1,
            required_views: vec!["pg_aios".into()],
            expandable: false,
        },
        NodeSpec {
            id: "child_wal_fpi".into(),
            parent_id: Some("zone_durability_ha".into()),
            zone: ZoneId::DurabilityHa,
            label: "WAL FPI & Buffers".into(),
            subtitle: "Full Page Images / wal_buffers_full".into(),
            tier: 2,
            required_views: vec!["pg_stat_wal".into()],
            expandable: false,
        },
        NodeSpec {
            id: "child_autovacuum".into(),
            parent_id: Some("zone_maintenance".into()),
            zone: ZoneId::Maintenance,
            label: "Autovacuum Workers".into(),
            subtitle: "PG18 total_vacuum_time".into(),
            tier: 2,
            required_views: vec!["pg_stat_progress_vacuum".into(), "pg_stat_all_tables".into()],
            expandable: false,
        },
    ];

    if caps.has_pg_stat_statements {
        nodes.push(NodeSpec {
            id: "child_pgss_planner_jit".into(),
            parent_id: Some("zone_compute".into()),
            zone: ZoneId::Compute,
            label: "Planner & JIT Overhead".into(),
            subtitle: "pg_stat_statements (plan_time / jit_time)".into(),
            tier: 3,
            required_views: vec!["pg_stat_statements".into()],
            expandable: false,
        });
    }

    if caps.archive_mode {
        nodes.push(NodeSpec {
            id: "child_archiver".into(),
            parent_id: Some("zone_durability_ha".into()),
            zone: ZoneId::DurabilityHa,
            label: "WAL Archiver".into(),
            subtitle: caps.archive_command.clone(),
            tier: 2,
            required_views: vec!["pg_stat_archiver".into()],
            expandable: false,
        });
    }

    let edges = vec![
        EdgeSpec {
            from: "zone_ingress".into(),
            to: "zone_compute".into(),
            label: "Queries".into(),
            sync_path: true,
            flow_metric: Some(MetricId::ConnActive as usize),
        },
        EdgeSpec {
            from: "zone_compute".into(),
            to: "zone_concurrency".into(),
            label: "Lock/LWLock".into(),
            sync_path: true,
            flow_metric: Some(MetricId::WaitLock as usize),
        },
        EdgeSpec {
            from: "zone_compute".into(),
            to: "zone_memory".into(),
            label: "Buffer Access".into(),
            sync_path: true,
            flow_metric: Some(MetricId::BufferHits as usize),
        },
        EdgeSpec {
            from: "zone_memory".into(),
            to: "zone_storage_io".into(),
            label: "Cache Miss / AIO".into(),
            sync_path: true,
            flow_metric: Some(MetricId::IoReadBytes as usize),
        },
        EdgeSpec {
            from: "zone_memory".into(),
            to: "zone_durability_ha".into(),
            label: "WAL Flush".into(),
            sync_path: caps.sync_replication,
            flow_metric: Some(MetricId::WalBytes as usize),
        },
        EdgeSpec {
            from: "zone_maintenance".into(),
            to: "zone_storage_io".into(),
            label: "Checkpoint / Vacuum".into(),
            sync_path: false,
            flow_metric: Some(MetricId::IoWriteBytes as usize),
        },
    ];

    TopologyGraph { edition, intervals: intervals.clone(), caps: caps.clone(), nodes, edges }
}
