#!/bin/sh
# Test workloads, on the database server:  sudo -u postgres sh load.sh <scenario>
# (libpq variables PGHOST/PGPORT/PGUSER/PGDATABASE, PGPASSWORD if needed)
#   lock   one session holds a row for 30 s while 4 others wait on it      -> lock bottleneck, blocker "load-blocker"
#   cpu    CPU-heavy queries, two per core, for 30 s                       -> CPU bottleneck
#   temp   sorts that spill past work_mem, for about 30 s                  -> temp file I/O (or CPU on fast disks)
#   idle   a long open transaction doing nothing (health: xmin holder after an hour)
#   all    lock, cpu, temp one after another
set -eu
# PGHOST unset: the local PostgreSQL through its Unix socket
export PGUSER="${PGUSER:-postgres}" PGDATABASE="${PGDATABASE:-postgres}"
psql -qAtX -c "CREATE TABLE IF NOT EXISTS demo_t (id int PRIMARY KEY, v int NOT NULL DEFAULT 0);
  INSERT INTO demo_t SELECT g, 0 FROM generate_series(1, 1000) g ON CONFLICT DO NOTHING" >/dev/null
q() { PGAPPNAME="$1" psql -qAtX -c "$2" >/dev/null 2>&1 || true; }
cores=$(nproc 2>/dev/null || echo 2)
run() {
  case "$1" in
    lock)
      echo "lock: 30 s"
      q load-blocker "BEGIN; UPDATE demo_t SET v = v + 1 WHERE id = 1; SELECT pg_sleep(30); COMMIT" &
      sleep 1
      for i in 1 2 3 4; do q "load-waiter$i" "UPDATE demo_t SET v = v + 1 WHERE id = 1" & done
      wait ;;
    cpu)
      echo "cpu: 30 s, $((cores * 2)) sessions"
      i=0; while [ $i -lt $((cores * 2)) ]; do
        q "load-cpu$i" "SET statement_timeout = '30s'; SELECT count(*) FROM (SELECT generate_series(1, 2000000000) AS g) s WHERE g % 7 = 3" &
        i=$((i + 1)); done
      wait ;;
    temp)
      echo "temp: about 30 s"
      i=0; while [ $i -lt "$cores" ]; do
        q "load-sort$i" "SET work_mem = '64kB'; SET statement_timeout = '30s'; SELECT count(*) FROM (SELECT g, md5(g::text) m FROM generate_series(1, 3000000) g ORDER BY m) s; SELECT count(*) FROM (SELECT g, md5(g::text) m FROM generate_series(1, 3000000) g ORDER BY m) s; SELECT count(*) FROM (SELECT g, md5(g::text) m FROM generate_series(1, 3000000) g ORDER BY m) s" &
        i=$((i + 1)); done
      wait ;;
    idle)
      echo "idle in transaction: 120 s"
      q load-idle "BEGIN; SELECT txid_current(); SELECT pg_sleep(120); COMMIT" ;;
    all) run lock; sleep 20; run cpu; sleep 20; run temp ;;
    *) echo "scenarios: lock cpu temp idle all"; exit 2 ;;
  esac
}
run "${1:-all}"
echo "done. The incident closes about 30 s after the load stops (10 s judging window + 15 s quiet)."
