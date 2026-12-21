#!/bin/sh
# PG X-Ray installer. Installs the release packages that fit this machine, from GitHub.
#
#   curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- server
#   curl -fsSL https://raw.githubusercontent.com/pg-xray/pg-xray/main/install.sh | sudo sh -s -- extension
#
# server     the monitoring server pg-xray: installs the package, then enables and starts the
#            systemd service and prints where to open the web UI and the setup code.
# extension  the collector extension pg_xray for the PostgreSQL on this machine. The PostgreSQL
#            major comes from pg_config (or the server folders of the PostgreSQL packages).
#
# It reads /etc/os-release and uname -m, downloads the packages for that OS and architecture
# from the GitHub release, checks them against the release's SHA256SUMS and installs them with
# dnf or apt. Run with --help for the options. POSIX sh; needs curl or wget and sha256sum.
#
# Everything is inside main(), so a download cut off halfway runs nothing.

REPO=pg-xray/pg-xray
OS_LIST="el8 el9 el10 debian12 debian13 ubuntu22.04 ubuntu24.04"

usage() {
    cat <<'EOF'
Usage: install.sh <server|extension> [options]

  server                 install the monitoring server pg-xray and start its service
  extension              install the collector extension pg_xray for the PostgreSQL here

Options:
  --version VERSION      release to install, such as 0.1.0 (default: the newest release)
  --pg-config PATH       extension: the pg_config of the PostgreSQL to install for
  --pg MAJOR             extension: the PostgreSQL major (15 to 19), skipping the search
  --os OS                use the packages of this OS instead of the detected one:
                         el8 el9 el10 debian12 debian13 ubuntu22.04 ubuntu24.04
  --no-start             server: install only; do not enable or start the service
  --base-url URL         download from URL/<file> (a mirror of the release files)
                         instead of the GitHub release
  --dry-run              show what would be downloaded and installed, change nothing
  -h, --help             this help

With sudo: curl -fsSL <url of install.sh> | sudo sh -s -- extension --pg-config /usr/pgsql-18/bin/pg_config
EOF
}

say() { printf '%s\n' "$*"; }
info() { printf '==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# fetch <url> <file>: download with curl or wget, failing on HTTP errors.
fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 3 -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        die "neither curl nor wget is installed"
    fi
}

# api <url>: print the body of a GitHub API call, or nothing if it fails. GITHUB_TOKEN, when set,
# is sent along (anonymous calls are limited to 60 an hour for each address).
api() {
    if command -v curl >/dev/null 2>&1; then
        if [ -n "${GITHUB_TOKEN:-}" ]; then
            curl -fsSL --retry 2 -H 'Accept: application/vnd.github+json' -H "Authorization: Bearer $GITHUB_TOKEN" "$1" 2>/dev/null || true
        else
            curl -fsSL --retry 2 -H 'Accept: application/vnd.github+json' "$1" 2>/dev/null || true
        fi
    elif command -v wget >/dev/null 2>&1; then
        if [ -n "${GITHUB_TOKEN:-}" ]; then
            wget -q -O - --header "Authorization: Bearer $GITHUB_TOKEN" "$1" 2>/dev/null || true
        else
            wget -q -O - "$1" 2>/dev/null || true
        fi
    fi
}

# The newest release, prereleases included (GitHub's "latest" leaves prereleases out).
latest_version() {
    tag=$(api "https://api.github.com/repos/$REPO/releases?per_page=20" |
        sed -n 's/^ *"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
    if [ -z "$tag" ] && command -v curl >/dev/null 2>&1; then
        # The API can refuse anonymous callers for a while (rate limit); fall back to the
        # redirect of the latest stable release.
        tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest" 2>/dev/null |
            sed -n 's#.*/releases/tag/\(v[^/]*\)$#\1#p')
    fi
    [ -n "$tag" ] || die "could not find the newest release on GitHub; give one with --version"
    printf '%s\n' "${tag#v}"
}

# Prints the OS id (el9, debian12, ubuntu24.04, ...) from /etc/os-release, or nothing.
# Runs in a subshell: os-release sets VERSION, ID and more.
os_from_release() (
    # shellcheck disable=SC1091
    . /etc/os-release
    case " ${ID:-} ${ID_LIKE:-} " in
        *" ubuntu "*)
            case "${UBUNTU_CODENAME:-${VERSION_CODENAME:-}}" in
                jammy) echo ubuntu22.04 ;;
                noble) echo ubuntu24.04 ;;
                *) [ "${ID:-}" != ubuntu ] || echo "ubuntu${VERSION_ID:-}" ;;
            esac ;;
        *" debian "*)
            case "${VERSION_CODENAME:-}" in
                bookworm) echo debian12 ;;
                trixie) echo debian13 ;;
                *) [ "${ID:-}" != debian ] || echo "debian${VERSION_ID%%.*}" ;;
            esac ;;
        *" fedora "*)
            # Fedora itself and Amazon Linux are not Enterprise Linux.
            case "${ID:-}" in
                fedora | amzn) ;;
                *) echo "el${VERSION_ID%%.*}" ;;
            esac ;;
        *" rhel "* | *" centos "*) echo "el${VERSION_ID%%.*}" ;;
    esac
)

# Sets OS from /etc/os-release, or stops on an OS without packages.
detect_os() {
    [ -r /etc/os-release ] || die "no /etc/os-release; give the OS with --os"
    OS=$(os_from_release)
    case " $OS_LIST " in
        *" $OS "*) ;;
        *) die "$(sed -n 's/^PRETTY_NAME="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p' /etc/os-release | head -n 1) has no PG X-Ray packages (supported: $OS_LIST). On a compatible OS, choose one with --os; otherwise build from source, see https://github.com/$REPO#building-packages" ;;
    esac
}

kind_of() { case "$1" in el*) echo rpm ;; *) echo deb ;; esac; }

# Sets ARCH_RPM and ARCH_DEB from uname -m.
detect_arch() {
    case "$(uname -m)" in
        x86_64 | amd64) ARCH_RPM=x86_64 ARCH_DEB=amd64 ;;
        aarch64 | arm64) ARCH_RPM=aarch64 ARCH_DEB=arm64 ;;
        *) die "architecture $(uname -m) has no PG X-Ray packages (x86_64 and aarch64 only)" ;;
    esac
}

# pkg_pattern <server|extension> [major]: a regular expression (grep -E) for the package's
# name in SHA256SUMS. deb names there carry '~' before the OS, which GitHub turns into '.'
# in the downloadable file name; both are accepted.
pkg_pattern() {
    v=$(printf '%s' "$XV" | sed 's/\./\\./g')
    if [ "$KIND" = rpm ]; then
        el=${OS#el}
        case "$1" in
            server) echo "^pg-xray-$v-[0-9][^ ]*\\.el$el\\.$ARCH_RPM\\.rpm\$" ;;
            extension) echo "^pg_xray_$2-$v-[0-9][^ ]*\\.el$el\\.$ARCH_RPM\\.rpm\$" ;;
        esac
    else
        o=$(printf '%s' "$OS" | sed 's/\./\\./g')
        case "$1" in
            server) echo "^pg-xray_$v-[0-9]+[~.]${o}_$ARCH_DEB\\.deb\$" ;;
            extension) echo "^postgresql-$2-pg-xray_$v-[0-9]+[~.]${o}_$ARCH_DEB\\.deb\$" ;;
        esac
    fi
}

# get_sums: downloads SHA256SUMS of the release into $TMP.
get_sums() {
    fetch "$BASE_URL/SHA256SUMS" "$TMP/SHA256SUMS" ||
        die "could not download $BASE_URL/SHA256SUMS (is $XV a published release?)"
}

# find_pkg <pattern>: prints "<sha256> <name in SHA256SUMS>" of the one package that matches.
find_pkg() {
    awk '{print $1, $2}' "$TMP/SHA256SUMS" | while read -r sum name; do
        name=${name#\*}
        if printf '%s\n' "$name" | grep -Eq "$1"; then printf '%s %s\n' "$sum" "$name"; fi
    done | head -n 1
}

# download <sha256> <name>: downloads the package, checks it and prints its local path.
download() {
    file=$(printf '%s' "$2" | tr '~' '.')   # GitHub's asset name
    info "downloading $file" >&2
    fetch "$BASE_URL/$file" "$TMP/$file" || die "could not download $BASE_URL/$file"
    got=$(sha256sum "$TMP/$file" | awk '{print $1}')
    [ "$got" = "$1" ] || die "$file does not match SHA256SUMS (expected $1, got $got); nothing was installed"
    info "checksum OK ($file)" >&2
    # apt reads local packages as the unprivileged _apt user.
    chmod 0644 "$TMP/$file"
    printf '%s\n' "$TMP/$file"
}

as_root() {
    if [ "$(id -u)" = 0 ]; then "$@"; else $SUDO "$@"; fi
}

# install_pkgs <file>...: installs local package files with the OS's package manager.
install_pkgs() {
    if [ "$KIND" = rpm ]; then
        if command -v dnf >/dev/null 2>&1; then as_root dnf -y install "$@"
        else as_root yum -y install "$@"; fi
    else
        # Dependencies (adduser, postgresql-N) may need fresh package lists.
        as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y "$@" ||
            { as_root apt-get update -q && as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y "$@"; }
    fi
}

installed() { # <package name>
    if [ "$KIND" = rpm ]; then rpm -q "$1" >/dev/null 2>&1
    else dpkg-query -W -f='${Status}' "$1" 2>/dev/null | grep -q '^install ok installed'; fi
}

# ---- extension: which PostgreSQL --------------------------------------------------------

# major_of <pg_config>: the major version (15, 16, ...) it reports, or nothing.
major_of() {
    "$1" --version 2>/dev/null | sed -n 's/^PostgreSQL \([0-9][0-9]*\).*/\1/p'
}

# The folders the package puts the extension in, for a major.
pkg_libdir() {
    if [ "$KIND" = rpm ]; then echo "/usr/pgsql-$1/lib"; else echo "/usr/lib/postgresql/$1/lib"; fi
}
pkg_bindir() {
    if [ "$KIND" = rpm ]; then echo "/usr/pgsql-$1/bin"; else echo "/usr/lib/postgresql/$1/bin"; fi
}

# check_pg_config <pg_config>: sets PG from it, or stops when the package can't serve it.
check_pg_config() {
    [ -x "$1" ] || die "$1 is not an executable pg_config"
    PG=$(major_of "$1")
    [ -n "$PG" ] || die "could not read a PostgreSQL version from $1 --version"
    libdir=$("$1" --pkglibdir 2>/dev/null || true)
    want=$(pkg_libdir "$PG")
    if [ "$libdir" != "$want" ]; then
        die "$1 is PostgreSQL $PG with its libraries in $libdir, but the $OS package installs into $want (the layout of the $(layout_name) PostgreSQL packages). For this PostgreSQL, build the extension from source: https://github.com/$REPO/tree/main/extension#development-build"
    fi
}

layout_name() { if [ "$KIND" = rpm ]; then echo "PGDG (yum.postgresql.org)"; else echo "Debian/Ubuntu or apt.postgresql.org"; fi; }

# find_pg: sets PG to the one PostgreSQL server installed from packages, or stops.
find_pg() {
    found="" other=""
    # Server folders of the PostgreSQL packages: a server binary is what counts. pg_config may
    # be in a -devel/-dev package that is not installed.
    if [ "$KIND" = rpm ]; then dirs=$(ls -d /usr/pgsql-[0-9]* 2>/dev/null || true)
    else dirs=$(ls -d /usr/lib/postgresql/[0-9]* 2>/dev/null || true); fi
    for d in $dirs; do
        m=${d##*[-/]}
        [ -x "$d/bin/postgres" ] && found="$found $m"
    done
    # pg_config on PATH: a PostgreSQL elsewhere (a source build, the OS's own packages) is noted.
    if command -v pg_config >/dev/null 2>&1; then
        p=$(command -v pg_config)
        m=$(major_of "$p")
        if [ -n "$m" ] && [ -x "$("$p" --bindir 2>/dev/null)/postgres" ]; then
            if [ "$("$p" --pkglibdir 2>/dev/null)" = "$(pkg_libdir "$m")" ]; then found="$found $m"
            else other="$other $p (PostgreSQL $m, $("$p" --pkglibdir))"; fi
        fi
    fi
    # shellcheck disable=SC2086 # split on purpose
    found=$(printf '%s\n' $found | sort -un | tr '\n' ' ' | sed 's/ *$//')
    case "$found" in
        "")
            [ -z "$other" ] || die "found$other, which the $OS package cannot install into (it uses the $(layout_name) layout). Build the extension from source for it: https://github.com/$REPO/tree/main/extension#development-build"
            die "no PostgreSQL server found ($(pkg_bindir N)/postgres). Install PostgreSQL 15 to 19 from $(layout_name) first, or name it with --pg-config PATH or --pg MAJOR" ;;
        *" "*)
            die "more than one PostgreSQL is installed ($found). Choose one: --pg-config $(pkg_bindir "${found%% *}")/pg_config or --pg ${found%% *}" ;;
    esac
    PG=$found
    [ -z "$other" ] || warn "also found$other; it is not the one installed for"
}

next_steps_extension() {
    if [ "$KIND" = rpm ]; then conf="/var/lib/pgsql/$PG/data/postgresql.conf" unit="postgresql-$PG"
    else conf="/etc/postgresql/$PG/main/postgresql.conf" unit="postgresql@$PG-main"; fi
    cat <<EOF

pg_xray is installed for PostgreSQL $PG. To turn it on:

  1. In $conf (or your data folder's postgresql.conf):
       shared_preload_libraries = 'pg_xray'   # append with a comma if something is already there
       xray.database = 'postgres'
  2. sudo systemctl restart $unit
  3. In the database named in xray.database:
       CREATE EXTENSION pg_xray;
       SELECT * FROM xray_status();

Then create the monitoring role: https://github.com/$REPO/blob/main/server/docs/install.md#monitoring-account
EOF
}

next_steps_server() {
    say ""
    say "pg-xray $XV is installed."
    if [ "$STARTED" = 1 ]; then
        say "The web UI is at http://127.0.0.1:8080 on this machine (XRAY_LISTEN in /etc/pg-xray/pg-xray.env changes it)."
        code=""
        for _ in 1 2 3 4 5 6 7 8 9 10; do
            code=$(as_root cat /var/lib/pg-xray/setup-code.txt 2>/dev/null || true)
            [ -n "$code" ] && break
            sleep 1
        done
        if [ -n "$code" ]; then say "Setup code for the first admin account: $code"
        else say "Setup code for the first admin account: sudo cat /var/lib/pg-xray/setup-code.txt (none if accounts already exist)"; fi
    else
        say "Start it with: sudo systemctl enable --now pg-xray"
    fi
    say "Next: connect it to PostgreSQL in Settings > Connection. Guide: https://github.com/$REPO/blob/main/server/docs/install.md#4-start-and-create-the-first-admin-account"
}

# ---- main -------------------------------------------------------------------------------

main() {
    set -eu
    WHAT="" XV="" PGC="" PG="" OS="" START=1 DRY=0 BASE_URL="" STARTED=0 SUDO=""
    while [ $# -gt 0 ]; do
        case "$1" in
            server | extension) [ -z "$WHAT" ] || die "give server or extension once"; WHAT=$1 ;;
            --version) [ $# -ge 2 ] || die "--version needs a value"; XV=${2#v}; shift ;;
            --version=*) XV=${1#*=}; XV=${XV#v} ;;
            --pg-config) [ $# -ge 2 ] || die "--pg-config needs a path"; PGC=$2; shift ;;
            --pg-config=*) PGC=${1#*=} ;;
            --pg) [ $# -ge 2 ] || die "--pg needs a major version"; PG=$2; shift ;;
            --pg=*) PG=${1#*=} ;;
            --os) [ $# -ge 2 ] || die "--os needs a value"; OS=$2; shift ;;
            --os=*) OS=${1#*=} ;;
            --base-url) [ $# -ge 2 ] || die "--base-url needs a URL"; BASE_URL=${2%/}; shift ;;
            --base-url=*) BASE_URL=${1#*=}; BASE_URL=${BASE_URL%/} ;;
            --no-start) START=0 ;;
            --dry-run) DRY=1 ;;
            -h | --help) usage; exit 0 ;;
            *) usage >&2; die "unknown argument: $1" ;;
        esac
        shift
    done
    [ -n "$WHAT" ] || { usage >&2; die "say what to install: server or extension"; }
    [ "$WHAT" = extension ] || [ -z "$PGC$PG" ] || die "--pg-config and --pg are for the extension"
    [ -z "$PGC" ] || [ -z "$PG" ] || die "give --pg-config or --pg, not both"
    case "$PG" in "" | 1[5-9]) ;; *) die "--pg must be a PostgreSQL major from 15 to 19" ;; esac

    if [ -n "$OS" ]; then
        case " $OS_LIST " in *" $OS "*) ;; *) die "unknown --os $OS (one of: $OS_LIST)" ;; esac
    else
        detect_os
    fi
    KIND=$(kind_of "$OS")
    detect_arch

    if [ "$DRY" = 0 ] && [ "$(id -u)" != 0 ]; then
        command -v sudo >/dev/null 2>&1 || die "run as root (curl ... | sudo sh -s -- $WHAT)"
        SUDO=sudo
    fi
    if [ "$DRY" = 1 ]; then :
    elif [ "$KIND" = rpm ]; then command -v rpm >/dev/null 2>&1 || die "this is not an rpm system; check --os"
    else command -v apt-get >/dev/null 2>&1 || die "this is not an apt system; check --os"; fi
    command -v sha256sum >/dev/null 2>&1 || die "sha256sum is not installed"
    command -v curl >/dev/null 2>&1 || command -v wget >/dev/null 2>&1 || die "neither curl nor wget is installed"

    [ -n "$XV" ] || XV=$(latest_version)
    [ -n "$BASE_URL" ] || BASE_URL="https://github.com/$REPO/releases/download/v$XV"
    info "PG X-Ray $XV, $WHAT, for $OS ($ARCH_DEB)"

    TMP=$(mktemp -d "${TMPDIR:-/tmp}/pg-xray-install.XXXXXX")
    trap 'rm -rf "$TMP"' EXIT
    chmod 0755 "$TMP"
    trap 'exit 130' INT TERM
    get_sums

    if [ "$WHAT" = extension ]; then
        if [ -n "$PGC" ]; then check_pg_config "$PGC"
        elif [ -z "$PG" ]; then find_pg; fi
        case "$PG" in
            1[5-9]) ;;
            *) die "PostgreSQL $PG is not supported; pg_xray needs PostgreSQL 15 to 19" ;;
        esac
        info "PostgreSQL $PG"
        line=$(find_pkg "$(pkg_pattern extension "$PG")")
        if [ -z "$line" ]; then
            have=$(awk '{print $2}' "$TMP/SHA256SUMS" | sed 's/^\*//' |
                grep -E "$(pkg_pattern extension '1[0-9]')" | sed -n 's/^\(pg_xray_\|postgresql-\)\([0-9]*\).*/\2/p' | sort -un | tr '\n' ' ' | sed 's/ *$//')
            die "release $XV has no extension package for PostgreSQL $PG on $OS $ARCH_DEB (it has: ${have:-none})"
        fi
    else
        if [ "$KIND" = rpm ] && installed pg-xray-pro; then
            die "pg-xray-pro is installed, and pg-xray replaces it; to switch, see https://github.com/$REPO/blob/main/server/packaging/README.md#pro-package"
        fi
        line=$(find_pkg "$(pkg_pattern server)")
        [ -n "$line" ] || die "release $XV has no server package for $OS $ARCH_DEB"
    fi
    sum=${line%% *} name=${line#* }

    if [ "$DRY" = 1 ]; then
        say "would download: $BASE_URL/$(printf '%s' "$name" | tr '~' '.')"
        say "sha256:         $sum"
        if [ "$KIND" = rpm ]; then say "would run:      dnf -y install <that file>"
        else say "would run:      apt-get install -y <that file>"; fi
        [ "$WHAT" = server ] && [ "$START" = 1 ] && say "would run:      systemctl enable --now pg-xray"
        return 0
    fi

    file=$(download "$sum" "$name")
    info "installing"
    install_pkgs "$file"

    if [ "$WHAT" = extension ]; then
        next_steps_extension
        return 0
    fi
    if [ "$START" = 1 ]; then
        if [ -d /run/systemd/system ]; then
            info "systemctl enable --now pg-xray"
            as_root systemctl enable --now pg-xray
            STARTED=1
        else
            warn "systemd is not running here, so the service was not started"
        fi
    fi
    next_steps_server
}

main "$@"
