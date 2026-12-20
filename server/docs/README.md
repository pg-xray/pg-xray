# PG X-Ray user documentation

PG X-Ray is a bottleneck monitor that shows, live, **where PostgreSQL's database time goes**.
It judges whether locks, I/O, CPU, WAL or replication is slowing the server right now, and for locks it finds the session doing the blocking.

| Document | Contents |
|---|---|
| [Install](install.md) | Requirements, installing the extension and server packages (rpm/deb), the first account, HTTPS, upgrades |
| [Reading the screens and verdicts](guide.md) | Screen layout, common tasks, verdicts, the engine map, replay, session analysis, health, databases, settings, shortcuts |
| [Operations](operations.md) | Accounts, data protection, alerts, multiple instances, backup, audit log |
| [Troubleshooting](troubleshooting.md) | Common problems and FAQ |

## History and number of instances

- For each instance it monitors, the server keeps recent history in memory. The default is 5 minutes; raise it under **Settings › Collection** in minutes (`XRAY_MEMORY_MINUTES`, up to 180) or in size (`XRAY_MEMORY_MB`). The timeline, replay and session analysis all work within this history.
- History is not saved to disk and builds up again after the server restarts.
- Up to 5 instances are monitored.

## Supported versions

- PostgreSQL **15 to 19** (extension `pg_xray`, a separate build for each version; differences between versions are in [Troubleshooting › PostgreSQL versions](troubleshooting.md#postgresql-versions)). Where the PostgreSQL repository has no build of a major for an OS (PostgreSQL 19 on EL 8, for example), there is no extension package for that pair. Managed databases where the extension cannot be installed connect without it ([README](../../README.md#running-without-the-extension-managed-databases-such-as-rds)).
- Server: Linux x86_64 / arm64 (release packages need glibc 2.31 or newer). Web UI: current Chrome, Edge, Firefox and Safari.

## License

- The PG X-Ray server and extension are under the [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0) (`LICENSE` and `NOTICE` in the release). They are provided as is, without warranty or liability of any kind.
- Copyright notices and full license texts of the bundled open source: `THIRD_PARTY_NOTICES.txt`
