#!/usr/bin/env python3
"""Load regression: runs fixed workloads against a PostgreSQL with the xray extension and
checks what PG X-Ray concludes. Each scenario has an expected bottleneck class (or none),
a bound on how late the incident may open, and the whole run a bound on X-Ray's own CPU.

  PGURI=postgres://postgres@localhost:54318/postgres scripts/load_regression.py [scenario ...]

Env: XRAY_BIN (default target/debug/pg-xray), XRAY_PORT (18080), MAX_SERVER_CPU_PCT (25).
Exit 0 when every scenario passed. Results are also written as JSON (--json FILE).
"""
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PGURI = os.environ.get("PGURI", "postgres://postgres@localhost:54318/postgres")
PORT = int(os.environ.get("XRAY_PORT", "18080"))
BIN = os.environ.get("XRAY_BIN", str(ROOT / "target/debug/pg-xray"))
MAX_CPU = float(os.environ.get("MAX_SERVER_CPU_PCT", "25"))
CORES = os.cpu_count() or 2


def psql(sql, app="xray-regress", check=True):
    env = dict(os.environ, PGAPPNAME=app)
    return subprocess.run(["psql", PGURI, "-qAtX", "-v", "ON_ERROR_STOP=1", "-c", sql], env=env, capture_output=True, text=True, check=check).stdout


def bg(sql, app):
    t = threading.Thread(target=lambda: psql(sql, app, check=False), daemon=True)
    t.start()
    return t


def api(path):
    with urllib.request.urlopen(f"http://127.0.0.1:{PORT}{path}", timeout=10) as r:
        return json.loads(r.read() or b"null")


def now_ms():
    return int(time.time() * 1000)


# Each scenario: setup SQL, a function that starts the load (returns threads), its length,
# the class expected to open an incident (None: no incident), and the latest acceptable opening.
def load_idle():
    return []


def load_lock():
    ts = [bg("BEGIN; UPDATE regress_t SET v = v + 1 WHERE id = 1; SELECT pg_sleep(25); COMMIT", "regress-blocker")]
    time.sleep(0.5)
    ts += [bg("UPDATE regress_t SET v = v + 1 WHERE id = 1", f"regress-waiter{i}") for i in range(4)]
    return ts


def load_cpu():
    n = CORES * 2
    # generate_series in the select list runs row by row; in FROM it would be stored first (temp files).
    return [bg("SELECT count(*) FROM (SELECT generate_series(1, 2000000000) AS g) s WHERE g % 7 = 3", f"regress-burn{i}") for i in range(n)]


def load_temp():
    q = "SET work_mem = '64kB'; SELECT count(*) FROM (SELECT g, md5(g::text) m FROM generate_series(1, 3000000) g ORDER BY m) s"
    return [bg(";".join([q] * 30), f"regress-sort{i}") for i in range(max(2, CORES))]


SCENARIOS = {
    # name: (load, seconds, accepted classes (first: the one meant), max opening delay s)
    "idle": (load_idle, 20, None, None),
    "lock": (load_lock, 25, ("lock",), 12),
    "cpu": (load_cpu, 25, ("cpu",), 15),
    # Spilled sorts wait on temp file I/O on slow disks; on fast ones the sort itself is the CPU
    # cost. Either is right; lock, lwlock or other would be wrong.
    "temp": (load_temp, 30, ("temp", "io", "cpu"), 20),
}


def cancel_regress():
    psql("SELECT pg_cancel_backend(pid) FROM pg_stat_activity WHERE application_name LIKE 'regress-%'", check=False)


def run(name):
    load, secs, want, max_delay = SCENARIOS[name]
    start = now_ms()
    threads = load()
    time.sleep(secs)
    cancel_regress()
    for t in threads:
        t.join(timeout=10)
    # judgments look 10 s back and an incident closes 15 s after the last one that saw it
    time.sleep(30)
    incs = [i for i in api(f"/api/incidents?from={start}") if i["start_ms"] >= start - 2000]
    got = sorted({i["class"] for i in incs})
    r = {"scenario": name, "expected": want, "classes": got, "incidents": len(incs)}
    if want is None:
        r["ok"] = not incs
        r["why"] = "" if r["ok"] else f"unexpected incidents {got}"
        return r
    match = [i for i in incs if i["class"] in want]
    r["expected"] = list(want)
    if not match:
        r["ok"], r["why"] = False, f"no {'/'.join(want)} incident (saw {got or 'none'})"
        return r
    i = min(match, key=lambda i: i["start_ms"])
    delay = (i["start_ms"] - start) / 1000
    r.update(open_delay_s=round(delay, 1), duration_s=round(((i["end_ms"] or i["last_ms"]) - i["start_ms"]) / 1000, 1),
             peak_class_aas=round(i["peak_class_aas"], 2), closed=i["end_ms"] is not None, blocker=i.get("blocker"))
    problems = []
    if delay > max_delay:
        problems.append(f"opened {delay:.1f}s after the load (max {max_delay}s)")
    if not r["closed"]:
        problems.append("still open 30 s after the load stopped")
    if want[0] == "lock" and "regress-blocker" not in (i.get("blocker") or ""):
        problems.append(f"blocker not found: {i.get('blocker')}")
    r["ok"], r["why"] = not problems, "; ".join(problems)
    return r


def cpu_seconds(pid):
    f = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")


def main():
    names = [a for a in sys.argv[1:] if not a.startswith("--") and not a.endswith(".json")] or list(SCENARIOS)
    out_json = next((sys.argv[i + 1] for i, a in enumerate(sys.argv) if a == "--json" and i + 1 < len(sys.argv)), None)
    ver = psql("SELECT extversion FROM pg_extension WHERE extname = 'pg_xray'").strip()
    if not ver:
        sys.exit("the pg_xray extension is not installed in PGURI")
    psql("CREATE TABLE IF NOT EXISTS regress_t (id int PRIMARY KEY, v int); INSERT INTO regress_t VALUES (1, 0) ON CONFLICT DO NOTHING")
    data = tempfile.mkdtemp(prefix="xray-regress-")
    env = dict(os.environ, PG_DSN=PGURI, XRAY_DATA_DIR=data, XRAY_LISTEN=f"127.0.0.1:{PORT}", XRAY_ALLOW_OPEN="1", RUST_LOG="warn")
    srv = subprocess.Popen([BIN], env=env, stdout=subprocess.DEVNULL, stderr=open(Path(data) / "server.log", "w"))
    results = []
    try:
        for _ in range(50):
            try:
                if api("/healthz")["database"] == "up":
                    break
            except Exception:
                pass
            time.sleep(0.2)
        time.sleep(3)
        t0, c0 = time.time(), cpu_seconds(srv.pid)
        for n in names:
            print(f"-- {n} ...", flush=True)
            r = run(n)
            results.append(r)
            print(("PASS " if r["ok"] else "FAIL ") + json.dumps(r, ensure_ascii=False), flush=True)
        cpu_pct = (cpu_seconds(srv.pid) - c0) / (time.time() - t0) * 100
        over = {"scenario": "overhead", "server_cpu_pct_of_one_core": round(cpu_pct, 1), "max": MAX_CPU, "ok": cpu_pct <= MAX_CPU}
        over["why"] = "" if over["ok"] else f"X-Ray server used {cpu_pct:.1f}% of a core"
        results.append(over)
        print(("PASS " if over["ok"] else "FAIL ") + json.dumps(over), flush=True)
    finally:
        cancel_regress()
        srv.terminate()
        srv.wait(timeout=10)
        psql("DROP TABLE IF EXISTS regress_t", check=False)
    if out_json:
        Path(out_json).write_text(json.dumps({"extension": ver, "cores": CORES, "results": results}, ensure_ascii=False, indent=2))
    failed = [r["scenario"] for r in results if not r["ok"]]
    print(f"load regression: {len(results) - len(failed)}/{len(results)} passed" + (f"; failed: {', '.join(failed)}" if failed else ""))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
