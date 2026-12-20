# PG X-Ray

![PG X-Ray: the dashboard, nodes and session analysis while pgbench and a lock scenario run](server/docs/images/demo.gif)

A monitor that shows where PostgreSQL spends its DB time (CPU, I/O, locks, WAL and more) and names the bottleneck right now.
It draws what sessions spend their time on over a map of the engine, and for a lock it follows the chain to the session blocking at the front. You can replay a past moment and follow one session from connect to disconnect.

Version **0.1.0** is the first release. It works without an internet connection, and the data it collects never leaves your servers.

| Folder | What | Where it runs |
|---|---|---|
| [`extension/`](extension/) | The collector extension `pg_xray` (PostgreSQL 15 to 19). Managed databases where it cannot be installed: see [Running without the extension](#running-without-the-extension-managed-databases-such-as-rds) | The **database server** you monitor |
| [`server/`](server/) | The monitoring server `pg-xray` (package and binary share the name; one binary with the web UI built in; up to 5 instances) | Any Linux machine (the database server is fine too) |

## Install

Install two packages (rpm or deb). Download the ones for your OS and architecture from the [releases page](https://github.com/pg-xray/pg-xray/releases) and check them against `SHA256SUMS`. For a combination the release does not have, build the packages yourself ([Building packages](#building-packages)).

| Package | Contents |
|---|---|
| Extension package | One per PostgreSQL major version: `pg_xray.so` and the `.control` and `.sql` files |
| Server package `pg-xray` | `/usr/bin/pg-xray`, the systemd service `pg-xray`, `/etc/pg-xray/pg-xray.env`, data in `/var/lib/pg-xray` |

```bash
sudo dnf install ./pg_xray_18-0.1.0-1.el9.x86_64.rpm ./pg-xray-0.1.0-1.el9.x86_64.rpm
```

```bash
sudo systemctl enable --now pg-xray
```

For the setup after installing (`shared_preload_libraries`, the monitoring role, the first admin) see the [installation guide](server/docs/install.md); for reading the screens, see [Reading the screens and verdicts](server/docs/guide.md).

## Running without the extension (managed databases such as RDS)

Where extensions cannot be installed, such as Amazon RDS, Aurora or Cloud SQL, install only the server package and point it at the database with `PG_DSN`. The monitoring role needs only `pg_monitor`.
The server notices that the extension is missing and reads, at the same intervals, everything the extension collects that SQL can reach: session states and waits, I/O, WAL, checkpoint, archive and replication statistics, and `pg_stat_statements`.

| | With the extension | Without it |
|---|---|---|
| Sessions, engine map, blocking session | 50 ms samples | `pg_stat_activity` every 0.25 s |
| Bottleneck verdict, incidents, alerts | Yes | Yes |
| Planning, parse and execution time, per-session CPU | Yes | No |
| CPU, memory and disk of the database host | Yes | No (the CPU verdict assumes 8 CPUs) |
| Execution plans (Pro) | Yes | No |

## Documentation

| Document | Contents |
|---|---|
| [Installation](server/docs/install.md) | Installing the extension and the server, the monitoring role, the first admin, upgrading and removing |
| [Reading the screens and verdicts](server/docs/guide.md) | Screen layout, common tasks, verdicts, the engine map, replay, session analysis, settings, shortcuts |
| [Operations](server/docs/operations.md) | Accounts, data protection, alerts, several instances, backups, the audit log |
| [Troubleshooting](server/docs/troubleshooting.md) | Causes and fixes by symptom, frequently asked questions |
| [Extension](extension/README.md) | How it collects, SQL functions, settings, building from source |

## Building packages

You need only Docker (with buildx) and git. The extension packages are built too. Packages land in `<out>/<arch>/<OS>/`, per OS (el8, el9, el10, Debian 12 and 13, Ubuntu 22.04 and 24.04) and architecture (amd64, arm64).
Without options it builds all 7 OSes for both architectures, and an architecture other than the host's runs emulated and is very slow. Start with one.

```bash
bash ./server/build.sh images --os el9 --arch amd64 --pg 15,16,17,18,19
```

```bash
bash ./server/build.sh package --out dist --os el9 --arch amd64
```

Release packages are built by GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)) with the same script. Pushing a `v<version>` tag (or the **tag** workflow's button in Actions) builds packages for every OS, architecture and PostgreSQL 15 to 19, installs and tests them on clean machines, and attaches them to a **draft** release that a maintainer reviews and publishes.

All options are in [server/packaging/README.md](server/packaging/README.md).

## Putting test load on and watching it

Run these where you can connect as a PostgreSQL superuser, and watch the screen meanwhile.

```bash
sudo -u postgres sh ./extension/scripts/load.sh lock
```

| Scenario | What to look for on the screen |
|---|---|
| `lock` | Within 3 to 5 s, lock waits as the bottleneck, with `load-blocker` as the blocking session |
| `cpu` | A "CPU execution" bottleneck |
| `temp` | Temp file I/O (CPU on fast disks) |
| `idle` | A session stopped with its transaction open (red dot) |
| `all` | The three above in turn: three incidents on the timeline |

## License

[Apache License 2.0](LICENSE). Copyright PG X-Ray Community. Provided as is, without warranty or liability of any kind (sections 7 and 8 of the license).
Notices for the open-source components included are in `extension/THIRD_PARTY_NOTICES.txt` and `server/THIRD_PARTY_NOTICES.txt`.

PostgreSQL is a trademark of the PostgreSQL Community Association. PG X-Ray is not made or endorsed by the PostgreSQL project.
