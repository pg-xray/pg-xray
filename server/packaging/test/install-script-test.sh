#!/usr/bin/env bash
# Test of install.sh (the curl | sh installer at the top of the repository) on a clean machine,
# as root (in CI: the systemd container of the Dockerfile beside this script). install.sh is fed
# through a pipe as the README says, and downloads the packages of a published GitHub release.
#
#   1. PostgreSQL A from PGDG; `install.sh extension` finds it by itself and installs pg_xray,
#      which then loads (shared_preload_libraries, CREATE EXTENSION, the collector runs).
#   2. PostgreSQL B as well; `install.sh extension` now refuses to guess, and installs for B
#      when given B's pg_config (or --pg B where B has no pg_config).
#   3. `install.sh server` installs and starts the service and prints the setup code; with
#      PG_DSN for A the server sees the extension (check-config) and /healthz is 200.
#   4. Running `install.sh server` again leaves a working service.
# The first run looks up the newest release (or uses the version given); later runs name it.
#
#   install-script-test.sh <install.sh> <major A> <major B> [version]
set -euo pipefail
SCRIPT=$1 A=$2 B=$3 REL=${4:-}  # not VERSION: /etc/os-release sets that
WEB=http://127.0.0.1:8080
PW='xray-Test-pw-1'
VER_ARG=()
[ -z "$REL" ] || VER_ARG=(--version "$REL")

step() { echo; echo "=== $*"; }
fail() { echo "FAIL: $*"; journalctl -u pg-xray --no-pager -n 60 2>/dev/null || true; exit 1; }
wait_for() {
    local t=$1; shift
    for _ in $(seq $((t * 4))); do "$@" >/dev/null 2>&1 && return 0; sleep 0.25; done
    return 1
}
# The README's way: the script on standard input. Its progress lines (==>) go to stderr.
run_installer() { sh -s -- "$@" < "$SCRIPT"; }
healthz_is() { [ "$(curl -s -o /dev/null -w '%{http_code}' $WEB/healthz)" = "$1" ]; }
healthz_answers() { case "$(curl -s -o /dev/null -w '%{http_code}' $WEB/healthz)" in 200 | 503) return 0 ;; esac; return 1; }

# shellcheck disable=SC1091
. /etc/os-release
case " $ID ${ID_LIKE:-} " in
    *" rhel "* | *" fedora "* | *" centos "* | *" rocky "*) KIND=rpm EL=${VERSION_ID%%.*} ;;
    *) KIND=deb ;;
esac
echo "machine: $PRETTY_NAME ($(uname -m)), PostgreSQL $A and $B, release ${REL:-newest}"

step "PGDG repository"
if [ $KIND = rpm ]; then
    dnf -y -q install dnf-plugins-core
    if [ "$EL" = 8 ]; then dnf -qy module disable postgresql; fi
    dnf -y -q install "https://download.postgresql.org/pub/repos/yum/reporpms/EL-$EL-$(uname -m)/pgdg-redhat-repo-latest.noarch.rpm"
else
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -y -q postgresql-common gnupg
    /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh -y
fi

step "extension: no PostgreSQL yet"
if out=$(run_installer extension "${VER_ARG[@]}" 2>&1); then fail "installed with no PostgreSQL: $out"; fi
echo "$out"
grep -q "no PostgreSQL server found" <<< "$out" || fail "unexpected message"

step "PostgreSQL $A; install.sh extension finds it"
if [ $KIND = rpm ]; then
    dnf -y -q install "postgresql$A-server"
    "/usr/pgsql-$A/bin/postgresql-$A-setup" initdb
    BIN_A=/usr/pgsql-$A/bin BIN_B=/usr/pgsql-$B/bin
    CONF=/var/lib/pgsql/$A/data/postgresql.conf UNIT=postgresql-$A PORT=5432
    LIB_B=/usr/pgsql-$B/lib
    systemctl enable "$UNIT"
else
    apt-get install -y -q "postgresql-$A"
    pg_lsclusters -h | awk -v v="$A" '$1 == v && $2 == "main" {f = 1} END {exit !f}' || pg_createcluster "$A" main
    BIN_A=/usr/lib/postgresql/$A/bin BIN_B=/usr/lib/postgresql/$B/bin
    CONF=/etc/postgresql/$A/main/postgresql.conf UNIT=postgresql@$A-main
    PORT=$(pg_lsclusters -h | awk -v v="$A" '$1 == v && $2 == "main" {print $3}')
    LIB_B=/usr/lib/postgresql/$B/lib
fi
if [ -x "$BIN_A/pg_config" ]; then echo "note: $BIN_A/pg_config is installed with the server"
else echo "note: no $BIN_A/pg_config with the server package; found by its server folder"; fi
run_installer extension "${VER_ARG[@]}" 2>&1 | tee /tmp/ext.log
grep -q "checksum OK" /tmp/ext.log || fail "no checksum line"
grep -q "pg_xray is installed for PostgreSQL $A" /tmp/ext.log || fail "not installed for $A"
# The newest release was looked up once; the later runs name it.
v=$(sed -n 's/^==> PG X-Ray \([^,]*\),.*/\1/p' /tmp/ext.log | head -1)
VER_ARG=(--version "$v")
printf "\nshared_preload_libraries = 'pg_xray'\nxray.database = 'postgres'\n" >> "$CONF"
systemctl restart "$UNIT"
wait_for 30 runuser -u postgres -- "$BIN_A/pg_isready" -q -p "$PORT" || fail "PostgreSQL $A did not start"
psql() { runuser -u postgres -- "$BIN_A/psql" -p "$PORT" -XqAt "$@"; }
psql -c "CREATE EXTENSION pg_xray"
[ "$(psql -c "SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'pg_xray collector'")" = 1 ] || fail "collector not running on $A"
psql -c "CREATE ROLE xray_mon LOGIN PASSWORD '$PW'; GRANT pg_monitor TO xray_mon;"
echo "PostgreSQL $A: extension loaded, collector running"

step "PostgreSQL $B as well; install.sh extension asks which"
if [ $KIND = rpm ]; then dnf -y -q install "postgresql$B-server"; else apt-get install -y -q "postgresql-$B"; fi
if out=$(run_installer extension "${VER_ARG[@]}" 2>&1); then fail "guessed between two PostgreSQL: $out"; fi
echo "$out"
grep -q "more than one PostgreSQL is installed" <<< "$out" || fail "unexpected message"
if [ -x "$BIN_B/pg_config" ]; then run_installer extension --pg-config "$BIN_B/pg_config" "${VER_ARG[@]}"
else run_installer extension --pg "$B" "${VER_ARG[@]}"; fi
[ -f "$LIB_B/pg_xray.so" ] || fail "no pg_xray.so in $LIB_B"
echo "PostgreSQL $B: pg_xray.so in $LIB_B"

step "install.sh server"
run_installer server "${VER_ARG[@]}" 2>&1 | tee /tmp/srv.log
systemctl is-enabled --quiet pg-xray || fail "service not enabled"
systemctl is-active --quiet pg-xray || fail "service not active"
code=$(cat /var/lib/pg-xray/setup-code.txt)
grep -q "Setup code for the first admin account: $code" /tmp/srv.log || fail "setup code not printed"
wait_for 60 healthz_answers || fail "/healthz does not answer"
sed -i '/^PG_DSN=/d' /etc/pg-xray/pg-xray.env
echo "PG_DSN=\"host=127.0.0.1 port=$PORT user=xray_mon password=$PW dbname=postgres sslmode=prefer\"" >> /etc/pg-xray/pg-xray.env
systemctl restart pg-xray
wait_for 60 healthz_is 200 || fail "/healthz not 200 with PG_DSN set ($(curl -s $WEB/healthz))"
cc=$(runuser -u pg-xray -- sh -c 'set -a; . /etc/pg-xray/pg-xray.env; set +a; pg-xray check-config' 2>&1 || true)
echo "$cc"
grep -q "OK .*extension pg_xray 0" <<< "$cc" || fail "check-config does not see the extension"

step "install.sh server again"
run_installer server "${VER_ARG[@]}"
systemctl is-active --quiet pg-xray || fail "service not active after running again"
wait_for 60 healthz_is 200 || fail "/healthz not 200 after running again"

step "summary ($PRETTY_NAME, $(uname -m))"
echo "install.sh $v: extension for PostgreSQL $A (found by itself) and $B (chosen), server started, healthz 200, check-config OK"
