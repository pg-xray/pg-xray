# Install

PG X-Ray has two parts, each installed from one package (rpm/deb).

1. **Extension package `pg_xray`**: runs inside the PostgreSQL you monitor and gathers wait states and statistics in shared memory. There is one per PostgreSQL major version.
2. **Server package `pg-xray`**: reads the extension, makes the verdicts and serves the web UI. It can run on the database machine or on another one.

## 1. Requirements

| Item | Details |
|---|---|
| PostgreSQL | 15.x to 19.x (see [Troubleshooting › PostgreSQL versions](troubleshooting.md#postgresql-versions)); you must be able to change `shared_preload_libraries` and restart (if you can't, see [Running without the extension](../../README.md#running-without-the-extension-managed-databases-such-as-rds)) |
| Extension install | root on the database server (to install the package) |
| Server | Linux x86_64/arm64, 256 MB of memory or more (more if you raise the memory history) |
| Network | server → PostgreSQL (5432), browser → server (8080 by default) |

## 2. Install the extension (database server)

Install the extension package for your PostgreSQL major version. Its files go into that PostgreSQL's `pkglibdir` and `sharedir/extension`.
The extension is called `pg_xray` whatever the PostgreSQL version.

The install script picks the package for this OS, architecture and PostgreSQL, checks it against the release's `SHA256SUMS` and installs it:

```bash
curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- extension
```

It reads the PostgreSQL major from `pg_config`, or from the server folders of the PostgreSQL packages (`/usr/pgsql-<N>` on RHEL/Rocky, `/usr/lib/postgresql/<N>` on Debian/Ubuntu). When more than one PostgreSQL is installed it stops and asks which; add `--pg-config /usr/pgsql-18/bin/pg_config` (or `--pg 18`).
The packages fit PostgreSQL installed from PGDG on RHEL/Rocky, and from Debian/Ubuntu or apt.postgresql.org. For a PostgreSQL elsewhere (built from source, or the RHEL family's own `postgresql-server`), the script says so and stops; build the extension from source for it ([Extension › Development build](../../extension/README.md#development-build)).

Or install the package by hand from the [releases page](https://github.com/pg-xray/pg-xray/releases):

```bash
sudo dnf install ./<extension package>.rpm      # RHEL/Rocky
```

```bash
sudo apt install ./<extension package>.deb      # Debian/Ubuntu
```

Add to `postgresql.conf`:

```
shared_preload_libraries = 'pg_xray'      # append with a comma if something is already there
xray.database = 'postgres'                  # database the collector connects to
```

Restart PostgreSQL, then create the extension in the database named in `xray.database`.

```bash
sudo systemctl restart postgresql-18          # RHEL/Rocky (PGDG): the service name carries the major version
```

```bash
sudo systemctl restart postgresql@18-main     # Debian/Ubuntu
```

```sql
CREATE EXTENSION pg_xray;
SELECT * FROM xray_status();   -- check that the collector is running
```

### Monitoring account

The extension's functions are open only to the `pg_monitor` role. Create a dedicated account instead of using a superuser.

```sql
CREATE ROLE xray_mon LOGIN PASSWORD 'a long password';
GRANT pg_monitor TO xray_mon;
```

To also change collection settings (intervals, presets) from the UI, grant these too (optional):

```sql
GRANT ALTER SYSTEM ON PARAMETER xray.session_sample_interval_ms, xray.proc_cpu_interval_ms,
  xray.sample_interval_ms, xray.stats_interval_ms, xray.slow_stats_interval_ms,
  xray.cpu_budget_percent, xray.track_planning, xray.track_execution,
  xray.plan_capture, xray.plan_slow_ms, xray.plan_mask_literals TO xray_mon;
GRANT EXECUTE ON FUNCTION pg_reload_conf() TO xray_mon;
```

In `pg_hba.conf`, let the server's address connect as `xray_mon` (preferably `hostssl … scram-sha-256`).

## 3. Install the server

```bash
curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- server
```

The script installs the package for this OS and architecture and then does step 4 for you (enables and starts the service, and prints the web UI's address and the setup code). Add `--no-start` to only install. Or install the package by hand:

```bash
sudo dnf install ./<server package>.rpm      # RHEL/Rocky
```

```bash
sudo apt install ./<server package>.deb      # Debian/Ubuntu
```

This creates the `pg-xray` system account, `/usr/bin/pg-xray`, `/etc/pg-xray/pg-xray.env` (settings), `/var/lib/pg-xray` (data) and the systemd service `pg-xray`. An existing `/etc/pg-xray/pg-xray.env` is not overwritten.

## 4. Start and create the first admin account

```bash
sudo systemctl enable --now pg-xray
```

By default the web UI opens only on this machine (`127.0.0.1:8080`). To reach it from another PC, put `XRAY_LISTEN=0.0.0.0:8080` in `/etc/pg-xray/pg-xray.env` and restart, or first come in through an SSH tunnel (`ssh -L 8080:127.0.0.1:8080 <server>`) and change it in the UI.

With no accounts yet, the browser shows the screen for creating the administrator account (**Create the administrator account**). Find the setup code in one of these:

```bash
sudo cat /var/lib/pg-xray/setup-code.txt
```

```bash
sudo journalctl -u pg-xray | grep "setup code"
```

## 5. Set it up in the UI

After logging in, use **Settings** in the left menu.

1. **Connection**: enter the host, port, database, account (`xray_mon`), password and sslmode of the PostgreSQL to monitor, then **Test connection** → **Save connections**.
2. **Server**: to connect from other PCs, set the address to `0.0.0.0:8080` and enter the HTTPS certificate and key file paths.
3. Press **Restart now** at the top. After a few seconds the UI comes back and sessions should appear on the engine map.

How to read the screens and the common tasks (seeing why it is slow, replaying a past moment, following a session) are in [Reading the screens and verdicts](guide.md#common-tasks).

Values saved in the UI live in `/var/lib/pg-xray/settings.json` (readable only by the server account) and take precedence over the same settings in `pg-xray.env`.
If you prefer environment variables, you can put `PG_DSN`, `XRAY_LISTEN` and `XRAY_TLS_CERT`/`XRAY_TLS_KEY` in `pg-xray.env`. Put the password in `PG_DSN` as `password=` (`.pgpass` and `PGPASSWORD` are not read).

To monitor several servers, see [Operations › Multiple instances](operations.md#multiple-instances).

## 6. Check

You can also check the setup with a command. It looks at the data folder, UI settings, accounts, HTTPS, alerts, and for each PostgreSQL the connection, the `pg_monitor` grant and the extension version.

```bash
sudo -u pg-xray sh -c 'set -a; . /etc/pg-xray/pg-xray.env; set +a; pg-xray check-config'
```

The health address `/healthz` returns 200/503 without login, so load balancers and monitoring tools can use it.

## 7. Upgrade

Running the install script again installs the newest release over the old one (`--version` picks another). The steps after it are the same as below.

1. **Extension**: upgrade to the new extension package (`dnf upgrade` / `apt install`) → restart PostgreSQL → `ALTER EXTENSION pg_xray UPDATE;`
   If the restart has to wait, you can upgrade the server first. Metrics that only the new extension has appear once the extension is upgraded.
2. **Server**: upgrade to the new server package. A running service is restarted on the new version by the package.

## 8. Remove

```bash
sudo dnf remove pg-xray       # RHEL/Rocky: data stays, a changed pg-xray.env is kept as pg-xray.env.rpmsave
```

On RHEL/Rocky, removing renames an edited `/etc/pg-xray/pg-xray.env` to `/etc/pg-xray/pg-xray.env.rpmsave`. After reinstalling, move that file back to `pg-xray.env`. Settings saved in the UI (`/var/lib/pg-xray/settings.json`) and accounts stay as they are.

```bash
sudo apt remove pg-xray       # Debian/Ubuntu: data and settings stay (purge removes them too)
```

For the extension: `DROP EXTENSION pg_xray;`, take it out of `shared_preload_libraries`, restart, then remove the extension package.
