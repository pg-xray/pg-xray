#!/usr/bin/env bash
# Install test of the release packages on a clean machine, as root (in CI: a systemd container,
# see Dockerfile beside this script). Follows README.md and server/docs/install.md step by step:
# PostgreSQL from PGDG, the extension and server packages, shared_preload_libraries, the
# monitoring role, PG_DSN, systemctl enable --now pg-xray, the first admin, check-config. Then it
# checks that it works: the collector runs, a lock (extension/scripts/load.sh lock) is judged the
# bottleneck with its blocker, the webhook alert fires, and stopping PostgreSQL sends the down and
# up alerts. For each PostgreSQL major given, one after another on the same machine.
#
#   install-test.sh <package dir> <majors, e.g. 15,16,17,18,19> <path of load.sh>
set -euo pipefail
PKGS=$1
MAJORS=$(echo "$2" | tr , ' ')
LOAD=$3
WEB=http://127.0.0.1:8080
PW='xray-Test-pw-1'
HOOKS=/tmp/hooks.jsonl
RESULTS=()
SUDO_NOTE=""

step() { echo; echo "=== $*"; }
fail() { echo "FAIL: $*"; journalctl -u pg-xray --no-pager -n 80 2>/dev/null || true; exit 1; }
# Waits up to $1 seconds for the command after it to succeed.
wait_for() {
    local t=$1; shift
    for _ in $(seq $((t * 4))); do "$@" >/dev/null 2>&1 && return 0; sleep 0.25; done
    return 1
}
json() { python3 -c "import json,sys; d=json.load(sys.stdin); print(eval(sys.argv[1]))" "$1"; }
inst() { curl -sf -b /tmp/jar "$WEB/api/instances" | json "d[0]$1"; }
hook_count() { [ -f $HOOKS ] && python3 -c "import json,sys; print(sum(1 for l in open(sys.argv[2]) if json.loads(l).get('event')==sys.argv[1]))" "$1" $HOOKS || echo 0; }
# Checks for wait_for.
healthz_is() { [ "$(curl -s -o /dev/null -w '%{http_code}' $WEB/healthz)" = "$1" ]; }
live() { [ "$(curl -sf -b /tmp/jar $WEB/api/instances | json 'd[0]["database"], 0 <= d[0]["data_age_ms"] < 3000')" = "('up', True)" ]; }
state_is() { [ "$(curl -sf -b /tmp/jar $WEB/api/instances | json 'd[0]["state"], d[0]["primary_class"], d[0]["database"]')" = "$1" ]; }
names() { curl -sf -b /tmp/jar $WEB/api/instances | grep -q "$1"; }
more_hooks() { [ "$(hook_count "$1")" -gt "$2" ]; }

. /etc/os-release
case " $ID ${ID_LIKE:-} " in
    *" rhel "* | *" fedora "* | *" centos "* | *" rocky "*) KIND=rpm EL=${VERSION_ID%%.*} ;;
    *) KIND=deb ;;
esac
echo "machine: $PRETTY_NAME ($(uname -m)), packages: $KIND, PostgreSQL: $MAJORS"
find "$PKGS" -type f \( -name '*.rpm' -o -name '*.deb' \) | sort

step "PGDG repository"
if [ $KIND = rpm ]; then
    dnf -y -q install dnf-plugins-core
    if [ "$EL" = 8 ]; then dnf -qy module disable postgresql; fi
    dnf -y -q install "https://download.postgresql.org/pub/repos/yum/reporpms/EL-$EL-$(uname -m)/pgdg-redhat-repo-latest.noarch.rpm"
    SRV=$(find "$PKGS" -name 'pg-xray-[0-9]*.rpm' | head -1)
else
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -y -q postgresql-common gnupg
    /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh -y
    SRV=$(find "$PKGS" -name 'pg-xray_[0-9]*.deb' | head -1)
fi
[ -n "$SRV" ] || fail "no server package in $PKGS"

# The webhook the alerts go to: each POST body on one line.
python3 - <<'PY' &
import http.server
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        b = self.rfile.read(int(self.headers.get("content-length", 0)))
        open("/tmp/hooks.jsonl", "ab").write(b.replace(b"\n", b" ") + b"\n")
        self.send_response(200); self.end_headers()
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", 9999), H).serve_forever()
PY

first=1 prev_unit=""
for v in $MAJORS; do
    step "PostgreSQL $v"
    [ -z "$prev_unit" ] || systemctl stop "$prev_unit"
    if [ $KIND = rpm ]; then
        EXT=$(find "$PKGS" -name "pg_xray_$v-[0-9]*.rpm" | head -1)
        if [ -z "$EXT" ] && ! dnf -q list --available "postgresql$v-server" >/dev/null 2>&1; then
            echo "note: PGDG has no PostgreSQL $v for EL $EL, so there is no extension package for it"
            RESULTS+=("PostgreSQL $v: not tested (PGDG has no PostgreSQL $v for this OS)"); continue
        fi
        [ -n "$EXT" ] || fail "no extension package for PostgreSQL $v"
        dnf -y -q install "postgresql$v-server"
        # README: sudo dnf install ./pg_xray_18-….rpm ./pg-xray-….rpm
        if [ $first = 1 ]; then dnf -y install "$EXT" "$SRV"; else dnf -y install "$EXT"; fi
        "/usr/pgsql-$v/bin/postgresql-$v-setup" initdb
        CONF=/var/lib/pgsql/$v/data/postgresql.conf UNIT=postgresql-$v BIN=/usr/pgsql-$v/bin PORT=5432
        systemctl enable "$UNIT"
    else
        EXT=$(find "$PKGS" -name "postgresql-$v-pg-xray_[0-9]*.deb" | head -1)
        if [ -z "$EXT" ] && ! apt-cache show "postgresql-$v" >/dev/null 2>&1; then
            echo "note: the PostgreSQL apt repository has no PostgreSQL $v for this OS, so there is no extension package for it"
            RESULTS+=("PostgreSQL $v: not tested (no PostgreSQL $v for this OS)"); continue
        fi
        [ -n "$EXT" ] || fail "no extension package for PostgreSQL $v"
        apt-get install -y -q "postgresql-$v"
        if [ $first = 1 ]; then apt-get install -y "$EXT" "$SRV"; else apt-get install -y "$EXT"; fi
        # The package makes the cluster v/main; when other clusters already exist, newer
        # postgresql-common may leave that to you (pg_createcluster), as on this test machine.
        if ! pg_lsclusters -h | awk -v v="$v" '$1 == v && $2 == "main" {f = 1} END {exit !f}'; then
            echo "note: no $v/main cluster after installing postgresql-$v; pg_createcluster $v main"
            pg_createcluster "$v" main
        fi
        PORT=$(pg_lsclusters -h | awk -v v="$v" '$1 == v && $2 == "main" {print $3}')
        CONF=/etc/postgresql/$v/main/postgresql.conf UNIT=postgresql@$v-main BIN=/usr/lib/postgresql/$v/bin
    fi
    prev_unit=$UNIT
    # install.md 2: shared_preload_libraries, xray.database, restart, CREATE EXTENSION
    printf "\nshared_preload_libraries = 'pg_xray'\nxray.database = 'postgres'\n" >> "$CONF"
    systemctl restart "$UNIT"
    wait_for 30 runuser -u postgres -- "$BIN/pg_isready" -q -p "$PORT" || fail "PostgreSQL $v did not start"
    psql() { runuser -u postgres -- "$BIN/psql" -p "$PORT" -XqAt "$@"; }
    psql -c "CREATE EXTENSION pg_xray"
    psql -c "SELECT * FROM xray_status()"
    [ "$(psql -c "SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'pg_xray collector'")" = 1 ] || fail "collector not running on $v"
    psql -c "CREATE ROLE xray_mon LOGIN PASSWORD '$PW'; GRANT pg_monitor TO xray_mon;"

    # install.md 5: PG_DSN in pg-xray.env
    sed -i '/^PG_DSN=/d' /etc/pg-xray/pg-xray.env
    echo "PG_DSN=\"host=127.0.0.1 port=$PORT user=xray_mon password=$PW dbname=postgres sslmode=prefer\"" >> /etc/pg-xray/pg-xray.env
    if [ $first = 1 ]; then
        step "server: alerts, systemctl enable --now pg-xray, first admin"
        echo '{"channels":[{"name":"hook","kind":"webhook","url":"http://127.0.0.1:9999/"}],"rules":{"repeat_after_min":0}}' > /tmp/alerts.json
        install -o pg-xray -g pg-xray -m 600 /tmp/alerts.json /var/lib/pg-xray/alerts.json
        systemctl enable --now pg-xray
    else
        systemctl restart pg-xray
    fi
    systemctl is-active --quiet pg-xray || fail "pg-xray service not active"
    wait_for 60 healthz_is 200 || fail "/healthz not 200 within 60 s ($(curl -s $WEB/healthz))"
    # Login sessions live in the server's memory: log in again after each restart.
    if [ $first = 0 ]; then
        curl -sf -c /tmp/jar -H 'content-type: application/json' -H "origin: $WEB" \
            -d '{"user":"admin","password":"Admin-test-pw-12"}' "$WEB/api/login" >/dev/null || fail "login after restart"
    fi
    if [ $first = 1 ]; then
        code=$(cat /var/lib/pg-xray/setup-code.txt)
        journalctl -u pg-xray --no-pager | grep -q "setup code" || fail "setup code not in the journal"
        curl -sf -c /tmp/jar -H 'content-type: application/json' -H "origin: $WEB" \
            -d "{\"code\":\"$code\",\"user\":\"admin\",\"password\":\"Admin-test-pw-12\"}" "$WEB/api/setup" >/dev/null || fail "first admin"
    fi
    # install.md 6: check-config, exactly as written there
    cc=$(sudo -u pg-xray sh -c 'set -a; . /etc/pg-xray/pg-xray.env; set +a; pg-xray check-config' 2>&1 || true)
    case "$cc" in *"PAM account management error"*)
        # The Rocky container image's PAM refuses sudo for root here (an installed system does not);
        # the same command through runuser checks the same thing.
        echo "note: sudo refused by this container's PAM; running the same check-config with runuser"
        cc=$(runuser -u pg-xray -- sh -c 'set -a; . /etc/pg-xray/pg-xray.env; set +a; pg-xray check-config' 2>&1 || true)
        SUDO_NOTE=" (check-config through runuser: sudo refused by the container's PAM)" ;;
    esac
    echo "$cc"
    echo "$cc" | grep -q "OK .*extension pg_xray 0" || fail "check-config does not see the extension"
    wait_for 20 live || fail "no live data for PostgreSQL $v"

    step "PostgreSQL $v: lock"
    opened0=$(hook_count opened)
    install -m 755 "$LOAD" /tmp/load.sh
    runuser -u postgres -- env PATH="$BIN:$PATH" PGPORT="$PORT" sh /tmp/load.sh lock >/dev/null &
    load=$!
    t0=$(date +%s.%N)
    wait_for 20 state_is "('bottleneck', 'lock', 'up')" ||
        fail "lock not judged the bottleneck on $v (state $(inst '["state"]'))"
    verdict_s=$(python3 -c "print(round($(date +%s.%N) - $t0 - 1, 1))")  # the waiters start 1 s in
    wait_for 20 names load-blocker || fail "blocker load-blocker not named on $v"
    wait_for 20 more_hooks opened "$opened0" || fail "no opened alert on $v"
    wait $load || true

    step "PostgreSQL $v: stopped and started"
    down0=$(hook_count down) up0=$(hook_count up)
    systemctl stop "$UNIT"
    wait_for 5 names '"database":"down"' || fail "instance not shown down on $v"
    healthz_is 503 || fail "/healthz not 503 while PostgreSQL $v is down"
    wait_for 40 more_hooks down "$down0" || fail "no down alert on $v"
    systemctl start "$UNIT"
    wait_for 30 more_hooks up "$up0" || fail "no up alert on $v"
    RESULTS+=("PostgreSQL $v: OK (lock judged ${verdict_s} s after the waiters started, opened/down/up alerts sent)")
    first=0
done
[ $first = 0 ] || fail "no PostgreSQL version was tested"

step "install.md 8: remove the server package; data and settings stay"
if [ $KIND = rpm ]; then dnf -y -q remove pg-xray; else apt-get remove -y -q pg-xray; fi
! systemctl is-active --quiet pg-xray || fail "service still running after removal"
ls -l /etc/pg-xray /var/lib/pg-xray
[ -f /var/lib/pg-xray/users.txt ] || fail "data removed with the package"
# rpm saves a changed %config file as .rpmsave when the package is removed (install.md says so).
if [ $KIND = rpm ]; then ENV=/etc/pg-xray/pg-xray.env.rpmsave; else ENV=/etc/pg-xray/pg-xray.env; fi
grep -q '^PG_DSN=' "$ENV" || fail "settings not kept in $ENV"

step "summary ($PRETTY_NAME, $(uname -m))"
printf '%s\n' "${RESULTS[@]}"
echo "install test passed$SUDO_NOTE"
