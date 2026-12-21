#!/usr/bin/env bash
# Checks the Docker demo end to end, as CI does: start it, create the first admin with the setup
# code, run the lock scenario and wait for the lock verdict naming load-blocker. Needs curl and jq.
#   bash docker/smoke-test.sh            (uses the images it finds or builds them)
#   KEEP=1 bash docker/smoke-test.sh     (leaves the demo running afterwards)
set -euo pipefail
cd "$(dirname "$0")"
port="${PG_XRAY_PORT:-8080}"
url="http://127.0.0.1:$port"
dc() { docker compose -f compose.yaml "$@"; }
jar="$(mktemp)"
cleanup() {
    rc=$?
    if [ "$rc" != 0 ]; then dc ps || true; dc logs --tail 80 || true; fi
    [ -n "${KEEP:-}" ] || dc down -v >/dev/null 2>&1 || true
    rm -f "$jar"
}
trap cleanup EXIT

dc up -d --wait

for _ in $(seq 60); do
    [ "$(curl -s -o /dev/null -w '%{http_code}' "$url/healthz")" = 200 ] && break
    sleep 1
done
echo "healthz: $(curl -s -o /dev/null -w '%{http_code}' "$url/healthz")"
dc exec -T db psql -U postgres -AtXc "SELECT extversion FROM pg_extension WHERE extname = 'pg_xray'"
dc exec -T pg-xray pg-xray check-config

code="$(dc exec -T pg-xray cat /var/lib/pg-xray/setup-code.txt | tr -d '[:space:]')"
curl -fsS -c "$jar" -H 'content-type: application/json' -H "origin: $url" \
    -d "{\"code\":\"$code\",\"user\":\"admin\",\"password\":\"Smoke-test-pass-1234\"}" "$url/api/setup" >/dev/null
echo "admin created"

dc exec -T db pg-xray-load lock >/dev/null &
load=$!
verdict="" blocker=""
for _ in $(seq 120); do
    i="$(curl -fsS -b "$jar" "$url/api/instances" | jq -c '.[0]')"
    if [ -z "$verdict" ] && [ "$(jq -r '.primary_class' <<<"$i")" = lock ] && [ "$(jq -r '.state' <<<"$i")" = bottleneck ]; then
        verdict="$(jq -r '.headline' <<<"$i")"
    fi
    b="$(jq -r '.open_incident.blocker // empty | if type == "object" then (.app // .application_name // tostring) else tostring end' <<<"$i")"
    [ -n "$b" ] && blocker="$b"
    [ -n "$verdict" ] && [ -n "$blocker" ] && break
    sleep 0.25
done
wait "$load" || true
echo "verdict: ${verdict:-none}"
echo "blocker: ${blocker:-none}"
[ -n "$verdict" ] || { echo "no lock verdict"; exit 1; }
grep -q load-blocker <<<"$blocker" || { echo "blocker is not load-blocker"; exit 1; }
echo "smoke test passed"
