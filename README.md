# PG X-Ray: find what is blocking PostgreSQL, in seconds

[![Release](https://img.shields.io/github/v/release/pg-xray/pg-xray?include_prereleases&sort=semver)](https://github.com/pg-xray/pg-xray/releases)
[![ci](https://github.com/pg-xray/pg-xray/actions/workflows/ci.yml/badge.svg)](https://github.com/pg-xray/pg-xray/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
![PostgreSQL 15 to 19](https://img.shields.io/badge/PostgreSQL-15%20to%2019-336791)

**Website:** [pg-xray.github.io/pg-xray](https://pg-xray.github.io/pg-xray/) (English, [한국어](https://pg-xray.github.io/pg-xray/ko/))

![PG X-Ray: the dashboard, nodes and session analysis while pgbench and a lock scenario run](server/docs/images/demo.gif)

PG X-Ray is a self-hosted PostgreSQL monitor for the moment the database is slow and you need to know why. It samples what every session is waiting on (CPU, I/O, locks, WAL and more), names the bottleneck right now, and for lock waits follows the chain to the session at the front that is blocking the rest.

- **Lock waits and blocking sessions:** the chain of lock waits followed to the session that blocks the rest, with its PID and application, a few seconds after the waits start.
- **Wait events and active session history:** every session's state and wait event sampled every 50 ms, drawn over a map of the engine, with a verdict such as "lock waits are 88% of DB time".
- **Replay:** go back over the last minutes (5 by default, longer in settings) and follow one session from connect to disconnect.
- **Incidents and alerts:** each bottleneck becomes an incident on the timeline, and alerts go to Slack, a webhook or email when it opens and closes, and when the database stops answering.
- **Managed databases:** on Amazon RDS, Aurora or Cloud SQL it runs without the extension, from `pg_stat_activity` every 0.25 s.
- **Private:** one binary with the web UI built in, no internet connection needed, and the data never leaves your servers.

It answers questions like "which query is blocking the others?", "what is PostgreSQL waiting on right now?" and "what happened in the slowdown a few minutes ago?".

Version **0.1.0** is the first release. Apache License 2.0.

| Folder | What | Where it runs |
|---|---|---|
| [`extension/`](extension/) | The collector extension `pg_xray` (PostgreSQL 15 to 19). Managed databases where it cannot be installed: see [Running without the extension](#running-without-the-extension-managed-databases-such-as-rds) | The **database server** you monitor |
| [`server/`](server/) | The monitoring server `pg-xray` (package and binary share the name; one binary with the web UI built in; up to 5 instances) | Any Linux machine (the database server is fine too) |

## Try it in one minute with Docker

PostgreSQL 18 with the extension and the monitoring server, from the released packages ([`docker/`](docker/)):

```bash
git clone https://github.com/pg-xray/pg-xray && cd pg-xray
docker compose -f docker/compose.yaml up -d --wait
docker compose -f docker/compose.yaml logs pg-xray | grep "setup code"
```

Open http://localhost:8080, create the first admin with the setup code, then put a lock on the database and watch the verdict and the blocking session appear:

```bash
docker compose -f docker/compose.yaml exec db pg-xray-load lock
```

## Install

One command for each part. It finds your OS and architecture, downloads the matching package from the newest [release](https://github.com/pg-xray/pg-xray/releases), checks it against the release's `SHA256SUMS` and installs it with dnf or apt.

**Extension**, on the database server you monitor. PostgreSQL 15 to 19 must already be installed from its packages (PGDG on RHEL/Rocky; Debian/Ubuntu's own or apt.postgresql.org). The script reads the PostgreSQL major from `pg_config`, or from the PostgreSQL server folders when `pg_config` is not installed.

```bash
curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- extension
```

With more than one PostgreSQL on the machine it asks which; name it by its `pg_config` (or `--pg 18`):

```bash
curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- extension --pg-config /usr/pgsql-18/bin/pg_config
```

**Server**, on any Linux machine (the database server is fine too). It installs the package, enables and starts the `pg-xray` service, and prints the address of the web UI and the setup code for the first admin account.

```bash
curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- server
```

| Option | What it does |
|---|---|
| `--version 0.1.0` | Install that release instead of the newest |
| `--pg-config PATH`, `--pg 18` | Extension: the PostgreSQL to install for |
| `--os el9` | Use another OS's packages (a compatible derivative the script does not recognise) |
| `--no-start` | Server: install only, do not enable or start the service |
| `--dry-run` | Show which package it would download and install, change nothing |
| `--base-url URL` | Download from a mirror of the release files instead of GitHub |

Running the same command again upgrades to the newest release. To read the script before running it: `curl -fsSLO https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh`, then `sudo sh install.sh server`.
Packages exist for EL 8, 9 and 10 (RHEL, Rocky, Alma, Oracle), Debian 12 and 13 and Ubuntu 22.04 and 24.04, on x86_64 and arm64; EL 8 has no PostgreSQL 19 package.

The package only puts the extension's files in place. Then add it to `shared_preload_libraries`, restart PostgreSQL, run `CREATE EXTENSION pg_xray` and create the monitoring role (the script prints these steps); see the [installation guide](server/docs/install.md). For reading the screens, see [Reading the screens and verdicts](server/docs/guide.md).

### Installing the packages by hand

The same two packages (rpm or deb) are on the [releases page](https://github.com/pg-xray/pg-xray/releases). For a combination the release does not have, build them yourself ([Building packages](#building-packages)).

| Package | Contents |
|---|---|
| Extension package | One per PostgreSQL major version: `pg_xray.so` and the `.control` and `.sql` files |
| Server package `pg-xray` | `/usr/bin/pg-xray`, the systemd service `pg-xray`, `/etc/pg-xray/pg-xray.env`, data in `/var/lib/pg-xray` |

Check what you downloaded against `SHA256SUMS`. In 0.1.0 it names the deb files with `~` where the download has `.`, so map them:

```bash
sed 's/~/./' SHA256SUMS | sha256sum -c --ignore-missing
```

```bash
sudo dnf install ./pg_xray_18-0.1.0-1.el9.x86_64.rpm ./pg-xray-0.1.0-1.el9.x86_64.rpm
```

```bash
sudo systemctl enable --now pg-xray
```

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
