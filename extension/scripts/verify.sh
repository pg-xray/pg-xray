#!/usr/bin/env bash
# Checks the pg_xray extension on a real PostgreSQL server (15 to 19; written for 18).
#
# Prerequisites (run once, as the OS user that owns PostgreSQL):
#   cargo install --locked cargo-pgrx --version 0.19.5
#   cargo pgrx init --pg18 "$(which pg_config)"
#   cd crates/pg_xray && cargo pgrx install --release --pg-config "$(which pg_config)"
#   postgresql.conf:  shared_preload_libraries = 'pg_xray'   (add pg_stat_statements too if you use it)
#   restart PostgreSQL
#
# Usage: PGURI=postgres://user@host/postgres scripts/verify.sh
set -euo pipefail
PSQL=(psql "${PGURI:-postgres:///postgres}" -X -v ON_ERROR_STOP=1 -qAt)
pass=0; fail=0
ok()  { echo "  OK   $1"; pass=$((pass+1)); }
bad() { echo "  FAIL $1"; fail=$((fail+1)); }

echo "1. Server and library"
v=$("${PSQL[@]}" -c "SHOW server_version_num")
[[ $v -ge 150000 && $v -lt 200000 ]] && ok "PostgreSQL ${v:0:2} ($v)" || bad "server_version_num=$v, expected 15.x-19.x"
"${PSQL[@]}" -c "SHOW shared_preload_libraries" | grep -q pg_xray && ok "pg_xray preloaded" || bad "pg_xray not in shared_preload_libraries"
"${PSQL[@]}" -c "CREATE EXTENSION IF NOT EXISTS pg_xray" && ok "CREATE EXTENSION"

echo "2. Collector process"
n=$("${PSQL[@]}" -c "SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'pg_xray collector'")
[[ $n -eq 1 ]] && ok "collector running" || bad "collector processes: $n (check the server log for 'pg_xray')"

echo "3. Ring buffer"
sleep 3
read -r frames tiers <<<"$("${PSQL[@]}" -F' ' -c "SELECT count(*), count(DISTINCT tier) FROM xray_drain(0, 0)")"
[[ $frames -ge 8 ]] && ok "$frames frames after 3 s" || bad "only $frames frames after 3 s (expected ~12)"
dim=$("${PSQL[@]}" -c "SELECT cardinality(vals) FROM xray_drain(0, 0) LIMIT 1")
[[ $dim -eq 49 ]] && ok "49 metrics per frame" || bad "frame has $dim metrics"
gaps=$("${PSQL[@]}" -c "SELECT count(*) FROM (SELECT seq_id - lag(seq_id) OVER (ORDER BY seq_id) d FROM xray_drain(0,0)) s WHERE d <> 1")
[[ $gaps -eq 0 ]] && ok "sequence has no gaps" || bad "$gaps gaps in seq_id"
ep=$("${PSQL[@]}" -c "SELECT epoch_ms FROM xray_drain(0, 0) LIMIT 1")
last=$("${PSQL[@]}" -c "SELECT max(seq_id) FROM xray_drain($ep, 0)")
newer=$("${PSQL[@]}" -c "SELECT count(*) FROM xray_drain($ep, $last)")
[[ $newer -le 2 ]] && ok "drain after last seq returns only new frames ($newer)" || bad "drain returned $newer old frames"
all=$("${PSQL[@]}" -c "SELECT count(*) FROM xray_drain(1, $last)")
[[ $all -ge $frames ]] && ok "wrong epoch returns the whole ring" || bad "wrong epoch returned $all frames"

echo "4. Metrics react to load"
"${PSQL[@]}" -c "CREATE TABLE IF NOT EXISTS xray_verify(id int primary key, v int); INSERT INTO xray_verify VALUES (1,0) ON CONFLICT DO NOTHING"
# hold a row lock for 4 s in the background, and wait on it from a second session
("${PSQL[@]}" -c "BEGIN; UPDATE xray_verify SET v = v + 1 WHERE id = 1; SELECT pg_sleep(4); COMMIT" >/dev/null &)
sleep 0.5
("${PSQL[@]}" -c "UPDATE xray_verify SET v = v + 1 WHERE id = 1" >/dev/null &)
sleep 2
lock=$("${PSQL[@]}" -c "SELECT max(vals[27]) FROM xray_drain(0, 0) WHERE ts_ms > (extract(epoch FROM now()) * 1000)::bigint - 2000")
[[ ${lock%.*} -ge 1 ]] && ok "WaitLock saw the blocked UPDATE ($lock)" || bad "WaitLock stayed $lock during a lock wait"
idle=$("${PSQL[@]}" -c "SELECT max(vals[3]) FROM xray_drain(0, 0) WHERE ts_ms > (extract(epoch FROM now()) * 1000)::bigint - 2000")
[[ ${idle%.*} -ge 0 ]] && ok "idle-in-transaction gauge readable ($idle)"
sleep 3
"${PSQL[@]}" -c "SELECT pg_switch_wal()" >/dev/null
wal=$("${PSQL[@]}" -c "SELECT max(vals[19]) - min(vals[19]) FROM xray_drain(0, 0)")
awk "BEGIN{exit !($wal > 0)}" && ok "WAL bytes counter advances ($wal)" || bad "WAL bytes did not change"
"${PSQL[@]}" -c "DROP TABLE xray_verify"
# planner hook: planning time and count grow without pg_stat_statements.track_planning
p0=$("${PSQL[@]}" -c "SELECT vals[37] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")
for i in $(seq 1 50); do echo "SELECT count(*) FROM pg_class WHERE relname = 'x$i';"; done | "${PSQL[@]}" >/dev/null
sleep 1
p1=$("${PSQL[@]}" -c "SELECT vals[37] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")
awk "BEGIN{exit !($p1 - $p0 >= 50)}" && ok "planner hook counted plans ($p0 -> $p1)" || bad "planner hook: plan count $p0 -> $p1"
# temp files in progress and cluster-wide vacuum gauges are readable
tf=$("${PSQL[@]}" -c "SELECT vals[36] >= 0 AND vals[35] >= 0 FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")
[[ $tf == t ]] && ok "temp-file and vacuum gauges present" || bad "temp-file/vacuum gauges missing"

os=$("${PSQL[@]}" -c "SELECT vals[40] > 0 FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")
[[ $os == t ]] && ok "host CPU time from /proc/stat" || bad "OsCpuBusyMs is 0 (no /proc/stat?)"

echo "5. Session sampler (50 ms, shared memory)"
read -r sms hwm <<<"$("${PSQL[@]}" -F' ' -c "SELECT session_sample_interval_ms, clock_high_water_ms FROM xray_status()")"
[[ $sms -eq 50 ]] && ok "session sampler at $sms ms" || bad "session_sample_interval_ms=$sms"
now=$("${PSQL[@]}" -c "SELECT (extract(epoch FROM now()) * 1000)::bigint")
(( hwm >= now - 120000 )) && ok "clock high-water mark kept ($hwm)" || bad "clock_high_water_ms=$hwm, now $now"
read -r ep last <<<"$("${PSQL[@]}" -F' ' -c "SELECT max(epoch_ms), max(seq) FROM xray_session_drain(0, 0)")"
snap=$("${PSQL[@]}" -c "SELECT count(*) FROM xray_session_drain(0, 0) WHERE flags & 8 = 8 AND pid > 0")
[[ $snap -ge 3 ]] && ok "first drain returns every process as a snapshot ($snap)" || bad "snapshot rows: $snap"
"${PSQL[@]}" -c "CREATE TABLE IF NOT EXISTS xray_verify(id int primary key, v int); INSERT INTO xray_verify VALUES (1,0) ON CONFLICT DO NOTHING"
("${PSQL[@]}" -c "BEGIN; UPDATE xray_verify SET v = v + 1 WHERE id = 1; SELECT pg_sleep(0.6); COMMIT" >/dev/null &)
sleep 0.2
"${PSQL[@]}" -c "UPDATE xray_verify SET v = v + 1 WHERE id = 1" >/dev/null
lk=$("${PSQL[@]}" -c "SELECT count(*) FROM xray_session_drain($ep, $last) WHERE wait_event_type = 'Lock'")
[[ $lk -ge 1 ]] && ok "lock wait recorded as a change event" || bad "no Lock event after a 0.4 s lock wait"
# A backend leaves its PGPROC a moment after its client disconnects: give the exits up to 2 s.
for _ in 1 2 3 4 5 6 7 8 9 10; do
    gone=$("${PSQL[@]}" -c "SELECT count(*) FROM xray_session_drain($ep, $last) WHERE flags & 4 = 4")
    [[ $gone -ge 1 ]] && break
    sleep 0.2
done
[[ $gone -ge 1 ]] && ok "exited sessions recorded ($gone)" || bad "no exit events"
hb=$("${PSQL[@]}" -c "SELECT flags FROM xray_session_drain($ep, $last) ORDER BY seq DESC, flags DESC LIMIT 1")
[[ $hb -eq 16 ]] && ok "drain ends with a heartbeat row" || bad "last row flags $hb"
"${PSQL[@]}" -c "DROP TABLE xray_verify"

echo "5b. Per-process CPU from the OS"
# In the select list the series runs row by row (in FROM it would be stored first); cancelled below.
"${PSQL[@]}" -c "SELECT count(*) FROM (SELECT generate_series(1, 2000000000)) s" >/dev/null 2>&1 &
burn=$!; sleep 2.5
# CPU is read once a second (xray.proc_cpu_interval_ms), and a busy shared machine (CI) gives the
# backend less than one CPU: wait up to 6 s more for 500 ms of it.
for _ in 1 2 3 4 5 6 7 8 9 10 11 12; do
    read -r cpu_ms bpid <<<"$("${PSQL[@]}" -F' ' -c "SELECT round(c.cpu_ms), c.pid FROM xray_session_cpu() c JOIN pg_stat_activity a USING (pid) WHERE a.query LIKE '%generate_series(1, 2000000000)%' AND a.pid <> pg_backend_pid() LIMIT 1")"
    [[ -n "$cpu_ms" ]] && awk "BEGIN{exit !($cpu_ms >= 500)}" && break
    sleep 0.5
done
[[ -n "$cpu_ms" ]] && awk "BEGIN{exit !($cpu_ms >= 500)}" && ok "busy backend $bpid: ${cpu_ms} ms CPU read from /proc" || bad "no CPU time for the busy backend ('$cpu_ms')"
"${PSQL[@]}" -c "SELECT pg_cancel_backend(pid) FROM pg_stat_activity WHERE query LIKE '%generate_series(1, 2000000000)%' AND pid <> pg_backend_pid()" >/dev/null
wait $burn || true
sched=$("${PSQL[@]}" -c "SELECT coalesce(schedstat::text, 'unknown') FROM xray_status()")
echo "       scheduler statistics (CPU wait per process): $sched"
c1=$("${PSQL[@]}" -c "SELECT vals[42] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")
awk "BEGIN{exit !($c1 >= 500)}" && ok "database CPU counter (metric 42) = ${c1} ms" || bad "database CPU counter $c1"

echo "5c. Execution stage"
read -r e0 n0 <<<"$("${PSQL[@]}" -F' ' -c "SELECT vals[46], vals[47] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")"
"${PSQL[@]}" -c "SELECT pg_sleep(2)" >/dev/null; sleep 1.5
read -r e1 n1 <<<"$("${PSQL[@]}" -F' ' -c "SELECT vals[46], vals[47] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")"
awk "BEGIN{exit !($e1 - $e0 >= 1900 && $n1 > $n0)}" && ok "execution time +$(awk "BEGIN{print $e1 - $e0}") ms over a 2 s statement, runs $n0 -> $n1" || bad "execution stage $e0/$n0 -> $e1/$n1"


echo "5e. Parse stage"
read -r p0 c0 <<<"$("${PSQL[@]}" -F' ' -c "SELECT vals[48], vals[49] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")"
# A statement with a 60,000-element IN list: parsing it takes tens of milliseconds.
big="SELECT 1 WHERE 0 IN ($(seq -s, 1 60000))"
# Sent on stdin: one argument is limited to 128 kB.
for _ in 1 2 3; do printf '%s;\n' "$big" | "${PSQL[@]}" >/dev/null; done; sleep 1.5
read -r p1 c1 <<<"$("${PSQL[@]}" -F' ' -c "SELECT vals[48], vals[49] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")"
awk "BEGIN{exit !($p1 - $p0 >= 10 && $c1 - $c0 >= 3)}" && ok "parse time +$(awk "BEGIN{print $p1 - $p0}") ms over 3 large statements, messages $c0 -> $c1" || bad "parse stage $p0/$c0 -> $p1/$c1"

echo "5d. Host memory and filesystems"
read -r mem disk <<<"$("${PSQL[@]}" -F' ' -c "SELECT count(*) FILTER (WHERE kind='memory' AND name='host' AND total_bytes > 0 AND used_bytes > 0), count(*) FILTER (WHERE kind='disk' AND name='data' AND total_bytes > 0) FROM xray_host()")"
[[ "$mem" == 1 && "$disk" == 1 ]] && ok "xray_host(): memory and data-directory filesystem" || bad "xray_host() memory=$mem data disk=$disk"
echo "6. Settings apply on reload"
"${PSQL[@]}" -c "ALTER SYSTEM SET xray.sample_interval_ms = 100" -c "SELECT pg_reload_conf()" >/dev/null; sleep 3
n=$("${PSQL[@]}" -c "SELECT count(*) FROM xray_drain(0, 0) WHERE ts_ms > (extract(epoch FROM clock_timestamp()) * 1000)::bigint - 2000")
[[ $n -ge 15 ]] && ok "sample interval 100 ms after reload ($n frames in 2 s)" || bad "frames in 2 s after reload: $n (expected ~20)"
"${PSQL[@]}" -c "ALTER SYSTEM RESET xray.sample_interval_ms" -c "SELECT pg_reload_conf()" >/dev/null
"${PSQL[@]}" -c "ALTER SYSTEM SET xray.track_planning = off" -c "SELECT pg_reload_conf()" >/dev/null; sleep 1
p0=$("${PSQL[@]}" -c "SELECT vals[37] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")
for i in $(seq 1 30); do echo "SELECT $i;"; done | "${PSQL[@]}" >/dev/null; sleep 1
p1=$("${PSQL[@]}" -c "SELECT vals[37] FROM xray_drain(0, 0) ORDER BY seq_id DESC LIMIT 1")
awk "BEGIN{exit !($p1 - $p0 < 5)}" && ok "xray.track_planning=off stops plan counting on reload" || bad "plans still counted with track_planning off ($p0 -> $p1)"
"${PSQL[@]}" -c "ALTER SYSTEM RESET xray.track_planning" -c "SELECT pg_reload_conf()" >/dev/null

echo "7. CPU budget"
sleep 11
read -r pct stretch <<<"$("${PSQL[@]}" -F' ' -c "SELECT round(cpu_percent_of_all_cpus::numeric, 3), stretch FROM xray_status()")"
awk "BEGIN{exit !($pct < 5)}" && ok "collector CPU $pct% of all CPUs (budget 5%), stretch $stretch" || bad "collector CPU $pct% over budget"

echo; echo "passed $pass, failed $fail"
echo "Restart test (manual): note epoch_ms, restart PostgreSQL, run 'SELECT DISTINCT epoch_ms FROM xray_drain(0,0)'; it must differ."
[[ $fail -eq 0 ]]
