# pg_xray

An extension that collects, at short intervals inside PostgreSQL, what sessions are waiting on, CPU per process, and engine statistics. The values pile up in a ring in shared memory, and readers take them with SQL functions. The PG X-Ray monitoring server judges the current bottleneck from this extension's data.

- Version: **0.1.0** (first public version)
- PostgreSQL: **15**, **16**, **17**, **18**, **19**. The name is `pg_xray` in every version; it is built separately for each PostgreSQL major.
- Operating system: Linux (host CPU, memory and disks, and CPU per process, come from `/proc`)
- License: Apache License 2.0

## What it collects

| Function | Contents |
|---|---|
| `xray_drain(epoch, last_seq)` | The metric array (connections, sessions per wait class, I/O, WAL, checkpoints, replication, SLRU, host CPU, planning, parse and execution time, and more). Returns only what came after `last_seq` |
| `xray_session_drain(epoch, last_seq)` | The moments each process's wait event changed (read from shared memory every 50 ms by default; changes only) |
| `xray_session_cpu()` | CPU time and CPU wait per process (`/proc/<pid>/stat`, `schedstat`) |
| `xray_host()` | Host memory, cgroup limits, swap, file systems |
| `xray_plan_current()`, `xray_plan_drain(...)`, `xray_plan_forget()` | Plan fingerprints and plans of long-running top-level statements |
| `xray_status()` | Collector status: intervals in force, the collector's share of CPU, how far it stretched the intervals, sample counts |

- The order of the metric array is `MetricId` in [`src/metrics.rs`](crates/pg_xray/src/metrics.rs). That order is the contract with readers, so new metrics only ever go at the end.
- Every function has PUBLIC revoked and is granted to the `pg_monitor` role only.
- One background worker does the collecting. When its CPU use passes `xray.cpu_budget_percent` (default: 5% of all CPUs), it stretches every interval to fit.

## Settings

Put them in `postgresql.conf`. All but `xray.database` apply at once with `SELECT pg_reload_conf();`.

| Setting | Default | Meaning |
|---|---|---|
| `xray.database` | `postgres` | The database the collector connects to (restart needed) |
| `xray.sample_interval_ms` | 250 | Interval of the session and wait metrics |
| `xray.session_sample_interval_ms` | 50 | Interval for reading each process's wait event (0: off) |
| `xray.stats_interval_ms` | 2000 | Interval of I/O, WAL, checkpoint, archive and replication |
| `xray.slow_stats_interval_ms` | 10000 | Interval of SLRU and `pg_stat_statements` |
| `xray.proc_cpu_interval_ms` | 1000 | Interval for reading CPU per process |
| `xray.cpu_budget_percent` | 5 | The collector's CPU limit (% of all CPUs) |
| `xray.track_planning`, `xray.track_execution` | on | Measure planning and parse time, and execution time |
| `xray.plan_capture` | on | Plan fingerprints of long-running statements |
| `xray.plan_slow_ms` | 1000 | How long a statement runs before its plan is kept |
| `xray.plan_mask_literals` | on | Hide constant values inside plans |

## Install

On production servers install the **extension package** (rpm or deb). There is one package per PostgreSQL major, and that version's PostgreSQL server must be installed first (from the PGDG repositories).

The install script finds the PostgreSQL major (from `pg_config`, or the PostgreSQL server folders), downloads the matching package for this OS and architecture, checks it against `SHA256SUMS` and installs it. With more than one PostgreSQL installed, add `--pg-config <path>` or `--pg <major>`.

```bash
curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- extension
```

Or install the package by hand from the [releases page](https://github.com/pg-xray/pg-xray/releases):

| Distribution | Package name | Installs into |
|---|---|---|
| RHEL/Rocky 8, 9, 10 | `pg_xray_18-0.1.0-1.el9.x86_64.rpm` | `/usr/pgsql-18/` |
| Debian 12 and 13, Ubuntu 22.04 and 24.04 | `postgresql-18-pg-xray_0.1.0-1~debian12_amd64.deb` | `/usr/lib/postgresql/18/`, `/usr/share/postgresql/18/` |

```bash
sudo dnf install ./pg_xray_18-0.1.0-1.el9.x86_64.rpm
```

The package only puts the files in place. The settings below, the restart and `CREATE EXTENSION` are yours to do.

Add to `postgresql.conf` (if `shared_preload_libraries` is already set, append with a comma):

```
shared_preload_libraries = 'pg_xray'
xray.database = 'postgres'
```

Restart (RHEL family with PGDG: `postgresql-18`; Debian/Ubuntu: `postgresql@18-main`):

```bash
sudo systemctl restart postgresql-18
```

In the database named in `xray.database` (default `postgres`), create the extension and the monitoring role as a superuser:

```sql
CREATE EXTENSION pg_xray;
SELECT * FROM xray_status();   -- a result means the collector is running

CREATE ROLE xray_mon LOGIN PASSWORD 'a long password';
GRANT pg_monitor TO xray_mon;
```

To change the collection intervals from the monitoring server's UI too, also grant this (optional):

```sql
GRANT ALTER SYSTEM ON PARAMETER xray.session_sample_interval_ms, xray.proc_cpu_interval_ms,
  xray.sample_interval_ms, xray.stats_interval_ms, xray.slow_stats_interval_ms,
  xray.cpu_budget_percent, xray.track_planning, xray.track_execution,
  xray.plan_capture, xray.plan_slow_ms, xray.plan_mask_literals TO xray_mon;
GRANT EXECUTE ON FUNCTION pg_reload_conf() TO xray_mon;
```

## Checking that it works

After installing, check that the collector and functions work (as a superuser):

```bash
sudo -u postgres PGURI=postgres:///postgres bash scripts/verify.sh
```

`scripts/load.sh` is test load for checking verdicts (`lock`, `cpu`, `temp`, `idle`, `all`). Do not use it on a production database.

```bash
sudo -u postgres sh scripts/load.sh lock
```

## Development build

For development and testing. You need (not necessarily on a database server, as long as the PostgreSQL server headers are there):

- Rust: `curl https://sh.rustup.rs -sSf | sh` (as a normal user)
- A C compiler, clang, pkg-config and the PostgreSQL server headers

  ```bash
  sudo apt install build-essential clang libclang-dev pkg-config postgresql-server-dev-18
  ```

  RHEL family: `sudo dnf install gcc clang clang-devel pkgconf postgresql18-devel` (PGDG repositories)

Pass the target PostgreSQL's `pg_config` (Debian/Ubuntu: `/usr/lib/postgresql/18/bin/pg_config`, PGDG RPM: `/usr/pgsql-18/bin/pg_config`).

```bash
bash scripts/build.sh /usr/lib/postgresql/18/bin/pg_config
```

The first time takes 10 to 15 minutes, installing cargo-pgrx included. The result is in `out/pg18/`. To try it on a test server, copy `pg_xray.so` to `pg_config --pkglibdir`, and the `.control` and `.sql` files to `extension/` under `pg_config --sharedir`.

`make` and `make install` do the same (the `Makefile` calls `scripts/build.sh`, then copies the files):

```bash
make PG_CONFIG=/usr/lib/postgresql/18/bin/pg_config && sudo make install PG_CONFIG=/usr/lib/postgresql/18/bin/pg_config
```

## PGXN

The extension is described for [PGXN](https://pgxn.org/) in [`META.json`](META.json). With the build tools above, `pgxn install --sudo --pg_config <path> pg_xray` downloads the source and builds it with the `Makefile`.

To publish a version (maintainers): `bash extension/scripts/pgxn-dist.sh` makes `dist/pg_xray-<version>.zip` from the current commit, after checking that `META.json` and `Cargo.toml` agree on the version. The **pgxn** workflow ([`.github/workflows/pgxn.yml`](../.github/workflows/pgxn.yml)) validates `META.json`, installs the zip with `pgxn install` and keeps it as an artifact; upload that zip at [manager.pgxn.org](https://manager.pgxn.org/). For a new version, change `version` in `META.json` in both places with `Cargo.toml`.

## When the server is on another machine

Add a line to `pg_hba.conf` that lets `xray_mon` in from the server's address (`host postgres xray_mon <server IP>/32 scram-sha-256`), check `listen_addresses`, then `SELECT pg_reload_conf();`.

## Removing

```sql
DROP EXTENSION pg_xray;
```

Then take it out of `shared_preload_libraries` and restart.

## License

[Apache License 2.0](LICENSE). The copyright notice is in [NOTICE](NOTICE); notices and full license texts of the open-source components linked into `pg_xray.so` are in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
