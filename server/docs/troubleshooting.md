# Troubleshooting

Run the check command first. It names most causes in one line.

```bash
sudo -u pg-xray sh -c 'set -a; . /etc/pg-xray/pg-xray.env; set +a; pg-xray check-config'
```

## The server does not start

| Log | Cause and fix |
|---|---|
| `… settings.json …: settings made in the UI are not applied` | `settings.json` in the data folder is broken. Fix it or delete it (UI settings are lost and environment variables apply again) |
| `Address already in use` | Another program uses 8080. Change `XRAY_LISTEN` |
| `sslcert (client certificates) is not supported yet` | PostgreSQL client certificate login is not supported yet. Use password (scram) authentication |

## Login

- **First time, but only the login screen shows**: the accounts file already has an account. The form for creating the administrator account appears only when there are no accounts at all.
- **Setup code unknown**: see the `setup code` line in the server log, or `setup-code.txt` in the data folder. Restarting the server prints a new code.
- **Admin password forgotten**: change it on the server machine with `pg-xray user passwd <user>` ([Operations › Accounts](operations.md#accounts)).
- **The server won't start because of a UI setting** (a wrong address or certificate, say): delete that line from `settings.json` in the data folder and start it.

## The UI shows "Disconnected"

- The server cannot connect to PostgreSQL. It retries every 2 seconds.
- Check the PostgreSQL items of `check-config`, `pg_hba.conf`, the firewall and the password.

## No sessions on screen / "No extension"

Sessions, bottleneck verdicts and alerts work without the extension too ([README › Running without the extension](../../README.md#running-without-the-extension-managed-databases-such-as-rds)). If you want the extension and it isn't picked up:

- Check that `CREATE EXTENSION pg_xray;` was run in the database named in `xray.database`, and that the server's `PG_DSN` points to **that same database**.
- `SHOW shared_preload_libraries;` must include `pg_xray`. After changing it, PostgreSQL needs a **restart**.
- The monitoring account needs `pg_monitor`: `GRANT pg_monitor TO xray_mon;`

## "permission denied for function xray_…"

The monitoring account lacks `pg_monitor`. Grant it as above.

## The verdict is always "OK" but the app is slow

- The database may be waiting on the app rather than the app on the database (client waits are not counted as database time). See whether sessions pile up on the client node of the engine map.
- Short waits (under 50 ms) can slip between samples. Try the **Detailed** preset under **Settings › Collection**.

## Incidents open or close late

Verdicts use a 10-second average, so a few seconds of delay is normal (a 20-second lock, say, is recorded as starting about 2 seconds in and ending 7 seconds after it).

## Alerts don't arrive

- Log in as an admin and open `GET /api/alerts` to see setup problems and recent delivery results (sent, failed, repeat suppressed, silenced).
- Send a test message with `POST /api/alerts/test` and check the result per channel.
- Check that `min_peak_aas`, `classes`, `repeat_after_min` and silences aren't holding it back.
- When PostgreSQL is down, the disconnect alert goes out only after `down_after_s` (15 seconds by default). With `"availability": false` it is not sent.

## Load the collection puts on the database

`SELECT * FROM xray_status();` shows the collector's CPU and the multiplier it raised by itself. Above the cap (`xray.cpu_budget_percent`, 5% by default), the collector lengthens its intervals on its own.
To reduce it further, pick the **Light** preset under **Settings › Collection**.

## PostgreSQL versions

- **18**: the main target.
- **16**: supported. Use the 16 packages (`pg_xray_16-…rpm`, `postgresql-16-pg-xray_…deb`). All 27 verification items and the 5 load regressions pass.
  What only 18 has is missing: the number of async I/Os in progress (`pg_aios`), the time a replication slot went idle, and the wait event description list (`pg_wait_events`, 17+).
  I/O bytes come from `pg_stat_io` counts × block size, and checkpoint counts from `pg_stat_bgwriter`.
- **15, 17 and 19**: supported. The extension verification items (`scripts/verify.sh`) and the verdict, incident and alerts under lock load were checked on real servers. The 5 load regressions ran only on 16 and 18. 15 has no `pg_stat_io`, so I/O is counted from `pg_stat_database` and `pg_stat_bgwriter`.
- CI (`.github/workflows/ci.yml`) builds the extension and runs `verify.sh` on every version from 15 to 19 for each pull request. Release packages are built for 15 to 19 too.

## FAQ

**Can the monitoring server (pg-xray) run on the database server?**
Yes. The server itself uses around 1% of one core as measured. But if the database hangs you may lose the UI with it, so when you watch several servers a separate machine is better.

**Can it attach to a standby?**
Yes. Install the extension the same way (`CREATE EXTENSION` on the primary is replicated) and point the server at the standby; it then also checks replication receive and replay.

**Is query text stored?**
Not on disk. Only recent history (5 minutes by default) stays in the server's memory, and string and number values are replaced with `?` at collection.

**I want to see further back than 5 minutes.**
Raise the memory history under **Settings › Collection** (up to 180 minutes, or in MB). History lives only in memory and starts over when the server restarts.

**Does it need an internet connection?**
No. Everything works offline. Only alerts sent outside (Slack and so on) go out to those addresses.
