# Reading the screens and verdicts

## Screen layout

| Area | Contents |
|---|---|
| Top bar | Server chips (with several servers, **All** and one chip per server; the chip color is the current state), search (`Ctrl+K`), map view (**Areas · Graph**), the time you are looking at (**Live** · viewed in session analysis), user menu (sign out) |
| Left menu | **Dashboard · Session analysis · Nodes · Health · Databases · Settings** |
| Dashboard top | Verdict card, DB load gauge, wait mix bar, nodes under load now |
| Dashboard center | Engine map |
| Dashboard right | CPU, memory and disk of the database host, and below them the active session list (press one for session details) |
| Bottom | Timeline (active sessions and incidents), play button, the moment you are looking at, **Live** |

Drag the borders between panes to resize them; double-click to return to the default size. Sizes are saved on the server per account.

## Common tasks

**See why it is slow right now**

1. Look at the verdict card at the top of the dashboard. Its title says where the time goes (such as "Lock waits are the bottleneck") and its color says how serious it is ([Verdicts](#verdicts)).
2. Press a tile under **Nodes under load now** to see that node's reasoning and sessions.
3. For locks, the verdict names the session blocking at the front ([When locks are the bottleneck](#when-locks-are-the-bottleneck)).

**Look again at a moment that just passed**

1. Press that moment on the timeline at the bottom. Red bands are incidents; pressing near one jumps to its start.
2. The map and session list go back to that moment and replay. `Space` pauses, `←`/`→` move 1 second, and `Shift+←`/`→` move to the selected session's previous or next state (10 seconds if no session is selected).
3. Press **Live** (or `Esc`) to come back to now.

You can look back as far as the history the server keeps in memory (5 minutes by default). To look further, raise the memory history under [Settings › Collection](#settings).

**Follow one session from the start**

1. Drag over a stretch of the timeline to open **Session analysis** on it. You can also open it from Session analysis in the left menu or **Follow from the start** in session details.
2. Press a session in the list to see its queries, waits and the sessions that held it up, from connect to now, on one line ([Session analysis](#session-analysis)).

**See several servers at a glance**

Press **All** in the top bar. You get a load graph and a card per server, an engine map of all servers overlaid, and the replication between servers ([Operations › Multiple instances](operations.md#multiple-instances)).

**Find anything**

Open search with `Ctrl+K` (`⌘K` on a Mac) or `/` and type a PID, application name, node name or incident. Choose with `↑`/`↓` and go with `Enter`.

## Key idea: DB time

PG X-Ray looks less at "what percent is the CPU" and more at **where sessions are spending their time**.

- **DB time** is the average number of working (active) sessions. Its unit is sessions. It is a 10-second average, so it has decimals.
- Sessions waiting for the client's next request are not counted in DB time, because then the app is slow, not the database.
- DB time is split by **wait class**.

| Wait class | Meaning | Common causes |
|---|---|---|
| CPU execution | Computing | Large sorts or aggregates, inefficient queries, too few cores |
| Data file I/O | Reading and writing tables and indexes on disk | Too little cache, missing indexes, slow disks |
| WAL | Writing and syncing commit records | Many small commits, a slow WAL disk |
| Sync replication | Waiting for a standby's reply | Standby lag, network |
| Locks | Rows or tables held by another transaction | Long transactions, batch jobs clashing with online work |
| LWLock | Contention on PostgreSQL internal structures | Very high concurrency, buffer mapping, SLRU |
| Buffer pins | Another session holding the same page | VACUUM and long cursors |
| Temp file I/O | Sorts and hashes that overflowed work_mem | Too little work_mem, large queries |
| Other waits | Waits not listed above | Extensions, IPC and so on |

## Verdicts

The colored card in the state area at the top of the screen is the verdict. The card's title says where the time goes (such as "Mostly WAL commits"), and its color says whether that is a problem.

| Color | Condition |
|---|---|
| Blue, quiet | Almost no load |
| Green, OK | Even if one wait class takes most of the time, load stays within the CPU count and close to usual |
| Orange, warning | Load above 100% of the CPU count, an evidence metric at 2× usual or more, or a health warning |
| Red, critical | Warning for over 30 seconds while above the CPU count or at 2.5× usual or more, a critical warning, or disconnected |

So the card doesn't flicker, a change for the worse must last 3 seconds, and a change for the better or to another wait class must last 15 seconds. Warning starts at 100% of the CPU count or 2× usual and clears only below 85% or 1.6×. Gauges, bars and tile numbers are live.
For a warning or critical state with no particular wait class, the title gives the reason (load above the CPU count, higher than usual, health warning).
Beside it are the DB load gauge (vs CPUs; the middle line is 100%), the wait mix bar and the tiles of nodes under load now. Pressing a tile opens that node's **Why** panel.

- **Idle / OK**: DB time is small compared with the CPU count.
- **High load**: load is high but not concentrated in one wait class.
- **Bottleneck**: one wait class is 40% or more of DB time and load is high enough. For example: `Bottleneck: lock waits are 100% of DB time (3.0 sessions).`
- **No data**: collection stopped. It is shown separately so it is not mistaken for quiet.

The **Evidence** under the verdict lists metrics well above the usual values learned on this server (buffer evictions, temp files, checkpoints, replication lag, OS run queue and so on).
Evidence does not change the verdict; it explains why. Usual values are learned during about 10 minutes after start.

### When locks are the bottleneck

The verdict follows the wait chain to the end and shows **the session blocking at the front** (such as `PID 4251 (batch) · 5 waiting`).
Check that session's query and transaction start time, and if needed, after talking to the app's owner, use `SELECT pg_cancel_backend(4251);` (cancel the statement) or
`pg_terminate_backend` (close the connection). PG X-Ray never ends sessions for you.

## Engine map

- From left to right: client → query processing → concurrency, memory, storage, WAL, replication; background processes are below.
- A node's number is how many sessions are in that state **right now**; each dot is one session. Red dots are sessions idle with a transaction open (they may hold locks).
- Press a node to see the sessions in that state, their queries, and how it is collected (measured, estimated, not collected).
- `Ctrl+K` (`⌘K` on a Mac) finds sessions, nodes, incidents and commands.

### Views: Areas and Graph

**Areas | Graph** at the top right changes the map's shape. The browser remembers the view you choose.

- **Areas**: a column per area, laid out left to right. Positions never change, so you always know where things are.
- **Graph**: nodes as circles and links as straight lines; linked nodes pull each other together so areas cluster. A circle's size is the number of sessions in that state now.
  - Hovering a node highlights only the nodes linked directly to it.
  - Dragging a node pins it there and the rest follow. Pressing **Graph** again releases the pins.
  - Pressing nodes, choosing sessions and replay work as in the Areas view.

### What nodes show and don't show

The engine map draws **where sessions' time goes** (wait events and states). Every wait event this server reports lands in some node, and when an event not on the map appears, a node for it is created in its area automatically. Other information lives elsewhere.

| Information | Where to look |
|---|---|
| Transaction ID age, sessions holding xmin, replication slots, replication and standbys, SLRU | **Health** in the left menu |
| Throughput, cache, rollbacks and deadlocks per database, table and index statistics | **Databases** in the left menu |
| Queries, blocking and OS CPU per session | The session list on the right of the dashboard |
| Host CPU, memory and disk, database and WAL size | Top right of the dashboard |

Per-query cumulative statistics (pg_stat_statements) and a settings review are not in the UI yet.

## Nodes

**Nodes** in the left menu lists every node by area and shows, on the right, the chosen node's description, how it is collected (measured, estimated, not collected) and its current sessions.

### Your own nodes

**New node** (admins) on the **Nodes** screen adds your own node to the map. You can make up to 3.

- **Session condition**: counts sessions in the chosen nodes or wait events (`Lock:transactionid`, or `Lock:` for the whole class). You can narrow it by application name and state (active · idle in transaction · blocked by another session).
- **Metric**: shows one of active sessions, idle in transaction, blocked sessions, buffer evictions (per second), WAL waiting to be archived, or the CPU run queue.
- **Section**: put it in an existing area or make a new section (column). A section with no nodes disappears on save.
- With **warning and critical thresholds**, it turns orange or red at or above those values. Left empty, it is judged against usual like other nodes.
- It only combines session states and metrics the extension already sends. No queries are sent to the database.
- Every user sees the same nodes. They are saved in `board.json` in the data folder.

## Host (CPU · memory · disk)

The top right of the dashboard is the state of the database server itself: the host PostgreSQL runs on, not the monitoring server.

| Item | Value | Source · interval |
|---|---|---|
| CPU | Use of all CPUs over the last 5 seconds; the small line is the last 5 minutes. I/O wait, run queue (processes waiting for a CPU besides those running) | `/proc/stat`, read by the extension |
| Memory | Used = total − available (MemAvailable). Page cache, shared_buffers, swap used. With a container or systemd memory limit, measured against that limit | `xray_host()`, 5 seconds |
| Disk | File systems holding the data directory, `pg_wal` and tablespaces. One file system is one entry (`data·wal`) | `xray_host()`, 5 seconds |
| Size | Total size of all databases, WAL size | `pg_database_size`, `pg_ls_waldir()`, 60 seconds |

Bars turn red above 85% (disk, CPU) or 90% (memory). Hover an item to see its path and free space. Without the `pg_xray` extension only CPU is shown, with a note where memory and disk would be.

## Timeline and replay

- The timeline at the bottom shows active sessions and incidents over the recent history the server keeps in memory (5 minutes by default). Lengthen it with the memory history under **Settings › Collection** (minutes `XRAY_MEMORY_MINUTES`, or size `XRAY_MEMORY_MB`). History is not kept on disk and builds up again after a server restart.
- **Press**: replay from that moment. **Drag**: open session analysis on that stretch. **Shift+drag**: replay that stretch in a loop. While looping, speed buttons (0.5× to 8×) work, and pressing **Live** ends the loop.
- ▶/❚❚ (`Space`) plays and pauses; **Live** (`Esc`) comes back to now.
- An **incident** opens when the same kind of bottleneck lasts over 5 seconds and closes after 15 seconds without it.
  Verdicts use a 10-second average, so starts and ends are recorded a few seconds later than they really happened.

## Session analysis

**Session analysis** in the left menu (address `?instance=<server>&view=sess`) moves through time to the second and follows one session from start to end. It works within the history the server keeps in memory (5 minutes by default).

- **Timeline**: zoom with the wheel, pan by dragging, and choose a stretch by dragging the band at the bottom or with Shift+drag. The **1 min · 5 min** buttons above pick a recent stretch at once (buttons longer than the memory history are disabled). Clicking moves the playhead to that moment. Start, end and playhead can be typed to the millisecond. Red bands are incidents.
- **Session list**: the sessions present in the chosen stretch, with an activity band for the stretch, running and idle-in-transaction time, main wait, query count, and time spent blocking or blocked by locks. Filter by PID, application or SQL and sort by the column headers. X-Ray's own connections are left out.
- **Session trace**: pressing a session shows, on one line, its state band, query blocks and the sessions that waited on it, from connect to disconnect (or now). For each item (one query run, idle, an idle-in-transaction stretch) you see the SQL, how the time was spent, wait events, and the sessions it waited on or made wait (press one to go to it).
- **Replay**: ▶ (`Space`) plays at 0.25× to 60×. `↑`/`↓` go to the previous or next item, `←`/`→` move 1 second (`Shift` 10 seconds, `Alt` 0.1 second), and `Home`/`End` go to the session's start or end. **On the engine map at this moment** opens the engine map at that moment with the session selected.
- States are kept only when they changed between samples (250 ms by default). Shorter queries can be missed, and the same SQL repeating without pause shows as one item.

## Health

**Health** in the left menu shows replication (primary and standbys, replay lag per standby), replication slots, transaction ID age and what holds xmin. When there is a warning, a dot appears beside the menu item.
Every 10 seconds it looks for slow-moving risks: things that can lead to an outage whatever the wait times are.

| Warning | Meaning | What to do |
|---|---|---|
| Transaction ID exhaustion | Old rows can't be frozen and IDs are running out | Clear the blocking transactions or slots and run VACUUM FREEZE |
| Transaction blocking cleanup | A long-open transaction holds VACUUM back | Check and end that session |
| Replication slot | An unused slot holds WAL and fills the disk | Check the slot's peer; if not needed, `pg_drop_replication_slot` |
| Replication lag | A standby is falling behind | Check standby load and the network |
| Standby not receiving | A standby can't receive WAL from the primary | Check `primary_conninfo`, the network and the primary |
| SLRU misses | An internal cache is too small and reads from disk | Raise the `*_buffers` setting it names (PG 17+) |

## Databases

**Databases** in the left menu shows per-database statistics of the server. One connection visits every database in turn each interval (60 seconds by default) and keeps recent changes (5 minutes by default) in memory.

- **Database table**: per database, connections, TPS, rollback ratio, cache hit ratio, temp files, deadlocks, recovery conflicts. Rates appear after the first round.
- **Things that stand out**: checksum failures, deadlocks, a high rollback ratio, a low cache hit ratio, temp files, time idle with a transaction open, sessions ended by errors or killed, and many sequential scans, in plain sentences.
- **Tables**: press a database in the table above to see only that database: live and dead rows per table, sequential scans, changes, last vacuum, and indexes never used. Sizes are estimates as of the last vacuum/analyze.
- Change the interval, how long it is kept and the memory cap under **Settings › Collection** (`XRAY_DBSTATS_SECS`, `XRAY_DBSTATS_KEEP_SECS`, `XRAY_DBSTATS_MAX_KB`).

## Settings

**Settings** in the left menu holds every setting. Only admins can change them.

| Tab | Contents | Takes effect |
|---|---|---|
| Collection | The extension's collection intervals (preset or per item), the server's screen refresh and session info intervals, memory history (minutes, MB), database statistics interval, collection method per node | Extension settings at once, server values after restart |
| Criteria | Warning and critical thresholds and sensitivity ([below](#criteria-and-sensitivity)) | At once |
| Connection | The PostgreSQL to monitor (host, port, database, account, password, sslmode). Check beforehand with **Test connection**. Add instance (with two or more, under All › Manage servers) | After restart |
| Server | Web UI address (`127.0.0.1:8080`, `0.0.0.0:8080`), HTTPS certificate and key files | After restart |
| Security | Masking SQL values, hiding addresses, idle logout, trusted proxies ([Operations › Data protection](operations.md#data-protection)) | At once |
| Accounts | Add accounts, roles, delete, your own password | At once |
| Display | Language, color theme, and in the graph view node spacing, link length, area cohesion and flow | At once |

Saving a setting that needs a restart shows a **Restart now** button at the top. After a few seconds the UI comes back and you stay logged in.
Values saved in the UI live in `settings.json` in the data folder and take precedence over environment variables of the same name. Clearing one in the UI (saving it empty) goes back to the environment variable or the default.

### Collection intervals

Admins can change them by preset (Light · Default · Detailed · Maximum) or per item. The monitoring account needs the optional grants from [Install](install.md#monitoring-account) (`ALTER SYSTEM`, `pg_reload_conf`).
The collector keeps its own CPU use under a cap (5% of all CPUs by default) by itself, so Detailed or Maximum won't hurt a production database.
Measured (4 cores, pgbench about 4,000 tps): Default 0.26%, Maximum 1.16%.

### Criteria and sensitivity

Settings → **Criteria** shows the thresholds that screen colors and incident records follow (admins can edit them).

- Only **CPU saturation** is compared with the CPU count (sessions running on or waiting for a CPU ÷ CPU count, warning 100% · critical 150%).
- **Wait classes** (locks, I/O, WAL, LWLock and so on) must pass both a *session count* and a *multiple of usual* for that class (warning 1.5 sessions and 2×, critical 2.5 sessions and 3×). Usual values are learned over the last 30 minutes, and learning pauses while a bottleneck lasts. Learned values are saved every 5 minutes in the data directory (`baseline/`) and carry over a restart.
- **Buffer evictions** use a multiple of usual (ignored under 500/s, warning only), **archiving** the number of waiting files (failures are always critical).
- **Replication slot and standby backlog** is a ratio of the space WAL can use, not an absolute size (`max_slot_wal_keep_size`, or free space on the WAL disk without it).
- **XID wraparound** is a limit of PostgreSQL itself, so it is fixed.

Applied value = (per-item value, or the default) × sensitivity multiplier. Very low ×2 · Low ×1.5 · Normal ×1 · High ×0.75 · Very high ×0.5. The multiplier also applies to hold times (critical hold, incident start and end). Saved criteria apply only to later verdicts; incidents already recorded are not judged again. Values are saved in `criteria.json` (data directory).

### Language and color theme

Choose them under **Settings › Display**. The screens and alerts are in English until an admin picks another language (한국어 is there too); the choice applies to the whole server at once. The theme is saved in this browser and applies to the login screen too.

| Theme | Feel |
|---|---|
| System | Neutral gray following the OS light or dark setting |
| Graphite | Calm dark gray with blue accents |
| Mocha | Warm dark brown |
| Peri | Dark tones with a blue-violet tint |
| Cloud (light) | Warm light off-white, for bright offices and printing |

In every theme, color carries meaning only: red is a bottleneck, yellow is rising, blue (accent) is the session you follow, green is OK.

### Replication layout (All view)

The bottom of the All view shows replication between registered servers as a tree. A standby's WAL source address (`sender_host:port`) and a subscription's publisher address are matched with the connection addresses of registered servers. Physical replication is a solid line, logical replication a dashed line, and cascades (a standby under a standby) are drawn as they are. Standbys and subscribers that aren't registered show as "Not monitored" leaves. A subscription's publisher address can be known only with permission to read `pg_subscription.subconninfo` (superuser).

## Shortcuts

| Key | Dashboard | Session analysis |
|---|---|---|
| `Ctrl+K` / `⌘K`, `/` | Search | |
| `Space` | Play · pause | Play · pause |
| `←` `→` | 1 second back or forward | 1 second back or forward (`Shift` 10 seconds, `Alt` 0.1 second) |
| `Shift+←` `Shift+→` | Selected session's previous or next state (10 seconds if none is selected) | |
| `↑` `↓` | | Previous or next item |
| `Home` `End` | | Session start or end |
| `Esc` | Back to live | |
