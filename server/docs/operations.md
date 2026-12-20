# Operations

Most settings are made under **Settings** in the left menu ([Reading the screens › Settings](guide.md#settings)). Values saved in the UI live in `settings.json` in the data folder (`/var/lib/pg-xray`) and take precedence over environment variables.
Account and alert files are **read again as soon as they change**, so no server restart is needed. After changing environment variables (`pg-xray.env`), run `sudo systemctl restart pg-xray`.

## Accounts

Login is always on. With no accounts at all, the login screen turns into a form for creating the administrator account.
The **setup code** it asks for is in the server log (`journalctl -u pg-xray | grep "setup code"`) and in `setup-code.txt` in the data folder. This makes sure only someone who can see the server can create the first admin.

After that, accounts are added, given roles and deleted under **Settings › Accounts**, and everyone changes their own password. The same can be done with commands (below).
The accounts file is `XRAY_USERS_FILE`, or `users.txt` in the data folder if that is not set.

| Role | Can do |
|---|---|
| `viewer` | Screens, replay, incidents, session analysis, viewing settings, own password |
| `admin` | All of the above + changing every setting and restarting, managing accounts, testing alerts, viewing the audit log |

Run the commands as the server account (they use `users.txt` in the data folder).

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user list
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user add kim viewer
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user passwd kim
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user role kim admin
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user del kim
```

- Add `--file <path>` to use another file.
- Passwords are at least 10 characters and are typed without being shown. The file keeps only argon2 hashes.
- The last admin cannot be deleted or made a viewer.
- Changing someone's role or password ends their existing logins within 2 seconds.
- A login lasts at most 12 hours and ends after the idle logout time (30 minutes by default) without keyboard or mouse input. The login cookie goes away when the browser closes.
- 5 wrong tries from one address lock it for 1 minute, growing up to 15 minutes if it keeps failing. 10 wrong tries on one account from several addresses combined lock that account the same way. While locked, even the right password is refused.

## Data protection

Changed under **Settings › Security** (admins); applies to the whole server at once. Values are saved in `settings.json`.

| Item | Default | Details |
|---|---|---|
| SQL text (`show_sql`) | Mask values | String and number values (`'…'`, `$$…$$`, `42`) in running SQL are replaced with `?` at collection. Only the masked text reaches the UI and live connections. Showing the original applies to statements collected after it is turned on. |
| Addresses (`show_addr`) | Hide | Session client addresses are not collected. Addresses of replication peers (standbys, upstream servers, subscriptions) are replaced with `host-…` aliases in the API and live connections too. Aliases are chosen anew for each server process, and the same address gets the same alias, so the replication diagram still draws correctly. Health messages show "(address hidden)" instead of the address. |
| Idle logout (`idle_minutes`) | 30 minutes | Logs out when no tab has input. The server also ends logins whose screen was closed after this time. 0 turns it off (for a wall display). 5–720 minutes. |
| Trusted proxies (`trusted_proxies`) | None | A list of addresses or CIDRs. Only requests from these addresses have `X-Forwarded-For` (the real client address) and `X-Forwarded-Proto` (HTTPS) trusted. Login lockout and the audit log then work with the real user address, and with HTTPS the cookie gets `Secure` and HSTS is sent. When empty, the environment variable `XRAY_TRUSTED_PROXIES` is used. |

Every response forbids embedding in other sites' iframes (`X-Frame-Options`, CSP `frame-ancestors`), forbids external scripts (CSP), and carries `nosniff` and `Referrer-Policy: no-referrer`. API responses are not cached by browsers (`no-store`). With HTTPS, HSTS is sent too.

nginx example:

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
}
```

## Alerts

Alerts turn on when `/var/lib/pg-xray/alerts.json` (or `XRAY_ALERTS_FILE`) exists. Slack example:

```json
{
  "utc_offset": "+09:00",
  "public_url": "https://xray.example.com:8080",
  "channels": [
    {"name": "ops", "kind": "slack", "url": "https://hooks.slack.com/services/..."}
  ],
  "rules": {"classes": [], "min_peak_aas": 1, "notify_close": true, "repeat_after_min": 30, "down_after_s": 15},
  "silences": [
    {"days": ["sun"], "from": "02:00", "to": "04:00", "utc_offset": "+09:00", "reason": "maintenance window"}
  ]
}
```

- Channel kinds: `slack`, `webhook` (JSON POST, auth headers in `headers`), `email` (SMTP; the password is read from the environment variable named in `password_env`).
- What is sent: the start and end of incidents, health warnings (new, turned critical, still there after 6 hours, cleared), and PostgreSQL disconnected and reconnected.
- A disconnect alert goes out once when the server cannot connect for `down_after_s` (15 seconds by default). Short drops such as a restart send nothing. On reconnect, with `notify_close`, it says how long the connection was down. To turn it off: `"availability": false`. The webhook body's `event` is `down` or `up`.
- Empty `classes` means every kind; `min_peak_aas` sends only when that kind reaches this many sessions; within `repeat_after_min` the same kind is not sent again.
- Keep the file at `chmod 600` (owned by the server account). Webhook addresses are secrets too.
- Admins can send a test message from the UI or with `POST /api/alerts/test`.

## Multiple instances

In the UI: with one server, use **Settings › Connection › Add instance**; with two or more, **All › Manage servers › Add server**. Name each one, save and restart (up to 5).

With a file: create `/etc/pg-xray/targets.json` and put `XRAY_TARGETS=/etc/pg-xray/targets.json` in `pg-xray.env` (remove `PG_DSN`).

```json
{"instances": [
  {"name": "orders",  "dsn_env": "ORDERS_DSN"},
  {"name": "billing", "dsn_env": "BILLING_DSN"}
]}
```

Put `ORDERS_DSN=...` and `BILLING_DSN=...` in `pg-xray.env`. Keeping connection strings out of the file leaves passwords in one place only.
Up to 5 instances are monitored. If you list more, only the first 5 are monitored, and the log and the UI say the rest are not.

With two or more servers, server chips appear at the top of the screen. Each chip carries the server's color and its current state color (blue idle, green OK, orange warning, red critical; criteria in [Reading the screens › Verdicts](guide.md#verdicts)), and pressing it goes to that server's engine map (address `?instance=billing`).
The **All** chip (`?view=all`) shows every server on one screen: a graph of database load (% of CPU, last 5 minutes) overlaid in server colors at the top, and a card per server (verdict, load gauge, incident and warning counts, a small trend) below.
Several servers are managed in one place under **Manage servers** (admins) in the All view.
- For each server you can change the display name and color (applied on save, no restart) and the connection details (host, port, database, account, password, sslmode), and run **Test connection**.
- **Add server**, **Remove** and connection changes take effect after saving and pressing **Restart now** at the top.
- Each server's **Settings › Connection** shows only that server's connection.

## Backup

Data lives in `/var/lib/pg-xray`.

- `settings.json`, `criteria.json`, `layout.json` and so on: settings, verdict criteria and screen layout saved in the UI.
- `audit.log`: the audit log. Deleting or editing it shows up in verification.
- `/etc/pg-xray/`: settings and accounts.

```bash
sudo systemctl stop pg-xray && sudo tar czf pg-xray-backup.tgz /var/lib/pg-xray /etc/pg-xray && sudo systemctl start pg-xray
```

## Audit log

Logins, logouts and failures, setting changes, account changes and unauthorized attempts are written to `/var/lib/pg-xray/audit.log`.
Each line holds the hash of the line before it, so a deleted or edited line shows up in verification.

```bash
sudo pg-xray verify-audit /var/lib/pg-xray/audit.log
```

## Logs

```bash
journalctl -u pg-xray -f
```

For detailed logs, put `RUST_LOG=debug` in `pg-xray.env` and restart (normally `info`).
