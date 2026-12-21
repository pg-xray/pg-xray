# PG X-Ray server `pg-xray`

The binary that reads the extension (`pg_xray`), judges the bottleneck and serves the web UI (version 0.1.0). It can run on the database server or on another machine.
The web UI is built into the binary.

- The live verdict, engine map, sessions, replay and session analysis work within the recent history the server keeps in memory for each instance (5 minutes by default).
  Lengthen it in minutes (`XRAY_MEMORY_MINUTES`) or by size (`XRAY_MEMORY_MB`). The history is not written to disk.
- It monitors up to 5 instances.

## Install (production)

Install the one server package (rpm or deb). The full steps are in [docs/install.md](docs/install.md). The install script picks the package for this OS and architecture, checks it and installs it, then enables and starts the service:

```bash
curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- server
```

Or by hand, from the [releases page](https://github.com/pg-xray/pg-xray/releases):

```bash
sudo dnf install ./pg-xray-0.1.0-1.el9.x86_64.rpm
```

```bash
sudo systemctl enable --now pg-xray
```

- The package installs the binary (`/usr/bin/pg-xray`), the systemd unit (`pg-xray.service`), the settings file (`/etc/pg-xray/pg-xray.env`), the data folder (`/var/lib/pg-xray`) and the service account `pg-xray`.
- Installing the package does not start the service; `enable --now` (or the install script) does. An upgrade restarts a running service on the new version; removing stops it and leaves the data folder.
- The web UI listens on `127.0.0.1:8080` only by default. The first visit shows **Create the first admin**; the setup code is in the log and in `/var/lib/pg-xray/setup-code.txt`.
- Enter the PostgreSQL connection to monitor under **Settings** in the UI.

### Environment variables (`/etc/pg-xray/pg-xray.env`)

Values saved in the UI win over these. Usually leave them empty and use the UI.

| Variable | Meaning |
|---|---|
| `XRAY_LISTEN` | Web address (default `127.0.0.1:8080`) |
| `XRAY_DATA_DIR` | Data folder (accounts, settings, audit log) |
| `PG_DSN` | The PostgreSQL to monitor (`host=… port=… dbname=… user=… password=…`) |
| `XRAY_TLS_CERT`, `XRAY_TLS_KEY` | HTTPS certificate and key |
| `XRAY_TRUSTED_PROXIES` | Reverse proxy addresses |
| `XRAY_MEMORY_MINUTES` | History kept in memory per instance (minutes, default 5, at most 180) |
| `XRAY_MEMORY_MB` | The memory history as a size instead (MB; 0 means use minutes) |
| `RUST_LOG` | Log level (default `info`) |

## Layout

| Path | Contents |
|---|---|
| `build.sh` | Package builds (Docker): server and extension packages per OS and architecture |
| `packaging/` | Build images, the in-container script, the service and settings files that go into packages, the install test |
| `crates/xray-server` | The server (library `xray_server` and the binary). Extension points: `src/addon.rs`, `src/store.rs` |
| `crates/xray-protocol` | The metric order shared with the extension |
| `crates/xray-langc` | Reads the UI phrases (`lang/*.toml`) at build time |
| `web/`, `lang/` | Web UI, UI phrases |
| `docs/` | User documentation |

## Building packages

You need only Docker. Build images do not depend on the version: make them once per OS and architecture, then build packages from each version's source bundle.

```bash
bash ./build.sh images
```

```bash
bash ./build.sh --out /srv/packages
```

- Results land in `/srv/packages/<arch>/<OS>/`: one server package, one extension package per PostgreSQL major, and `SHA256SUMS`.
- `--os el9,debian12`, `--arch amd64` and `--pg 18` build a subset. Another architecture builds emulated (`--platform`).
- With 8 GB of Docker memory or less, use `--jobs 2` (`--jobs 1` at 4 GB) to compile less at once; otherwise the build can stall.
- Offline machines: make the images with `bash build.sh save-images DIR` and the source bundle with `bash build.sh bundle --out DIR`, carry them over, then use `load-images` and `--src`.

Details are in [packaging/README.md](packaging/README.md).

## UI phrases and languages

Every phrase of the UI and the alerts is in `lang/language.toml`, per language. `languages` at the top lists the languages (the first is the default),
and each phrase has one line per language, such as `key.ko = "…"` and `key.en = "…"`. Rebuild after editing.

- Adding a language: add it to `languages` and give phrases a line for it. A phrase not translated yet shows in the default language.
- Choosing the language: an admin picks it under **Settings › Display**; it applies to the whole server at once (saved in the server settings file).
- Keep placeholders such as `{name}` in every language.

## Data protection

Admins change these under **Settings › Security**; they apply to the whole server at once (saved in the server settings file). Details are in [Operations](docs/operations.md#data-protection).

- **SQL statements**: string and number values in running SQL become `?` when collected. The screen, storage and CSV exports keep only the masked text (`show_sql`).
- **Addresses**: IPs and ports are hidden by default. While hidden, session client addresses are not collected, and replication peers are sent under aliases (`host-…`), in the API too (`show_addr`).
- **Idle logout**: 30 minutes without input logs you out; 0 turns it off (`idle_minutes`).
- **Trusted proxies**: behind a reverse proxy, list its address so the real client address and HTTPS are seen (`trusted_proxies`, or the environment variable `XRAY_TRUSTED_PROXIES`).

## Development

You need Rust.

```bash
cargo build --release -p xray-server
```

```bash
XRAY_DATA_DIR=./data XRAY_LISTEN=127.0.0.1:8080 target/release/pg-xray
```

The first visit shows **Create the first admin**. The setup code is in the log (`setup code …`) and in `data/setup-code.txt`.
Enter the connection and the rest under **Settings** in the UI.

## Tests

```bash
cargo test --workspace
```

Load regression (lock, CPU and temp file verdicts and the server's own CPU; needs a PostgreSQL superuser connection):

```bash
XRAY_BIN=target/release/pg-xray PGURI=postgres://postgres@localhost:5432/postgres python3 scripts/load_regression.py
```

## License

[Apache License 2.0](LICENSE). Copyright PG X-Ray Community; for the open-source components included, see `THIRD_PARTY_NOTICES.txt`.
