#!/usr/bin/env bash
# PG X-Ray package builds in Docker: the server package pg-xray and the extension package per
# PostgreSQL major (from ../extension), as rpm or deb, for each OS and architecture. With --pro,
# the pg-xray-pro server package instead (from ../pro-server, with a licence key). The image
# definitions and the in-container script are in packaging/.
#
# Build images hold only the tools (Rust, cargo-pgrx, PostgreSQL headers) and do not depend on
# the PG X-Ray version. Each version comes in as a source bundle (with every crate vendored, so
# packaging needs no network) and is built inside a fresh container.
#
#   server/build.sh images   [--os LIST] [--arch LIST] [--pg LIST]   build the images (once)
#   server/build.sh bundle   [--out DIR] [--pro]                     source bundle of HEAD
#   server/build.sh package  --out DIR [--src BUNDLE] [--os LIST] [--arch LIST] [--pg LIST] [--jobs N]
#   server/build.sh package  --pro --out DIR (--pubkey HEX | --pubkey-file F | --dev-key) [...]
#   server/build.sh save-images DIR [--os LIST] [--arch LIST]       images to tar files
#   server/build.sh load-images DIR                                  tar files to images
#   server/build.sh list                                             OS ids and images
#   server/build.sh --out DIR ...                                    same as package
#
# LIST is comma-separated. --arch takes amd64 and arm64 and is passed to docker as
# --platform linux/<arch> (another architecture runs emulated, much slower).
# The plain bundle leaves pro-server/ out; --pro adds it (pg-xray-pro-<v>-src.tar.gz).
# Packages land in DIR/<arch>/<os>/, with SHA256SUMS. --jobs limits parallel compiles (DuckDB
# needs about 1 GB of memory per job).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)/packaging"
ROOT="$(cd "$HERE/../.." && pwd)"
IMAGE="${XRAY_BUILD_IMAGE:-pg-xray-build}"
DEV_KEY=7a50cf8e42ca8c6f7a50dfc7051b324a83ffba672ca7222f6f98f6d8ac060570

die() { echo "error: $*" >&2; exit 1; }
say() { echo "== $*"; }

all_os() { awk '!/^#/ && NF {print $1}' "$HERE/os.list"; }
os_field() { awk -v o="$1" -v f="$2" '!/^#/ && $1 == o {print $f}' "$HERE/os.list"; }

OSES="" ARCHES="" PGS="" OUT="" SRC="" PUBKEY="" DEV=0 JOBS="" PRO=0
CMD="${1:-}"
case "$CMD" in -*) CMD=package ;; *) [ $# -gt 0 ] && shift ;; esac
POS=()
while [ $# -gt 0 ]; do
    case "$1" in
        --os) OSES="$(echo "$2" | tr , ' ')"; shift 2 ;;
        --arch) ARCHES="$(echo "$2" | tr , ' ')"; shift 2 ;;
        --pg) PGS="$(echo "$2" | tr , ' ')"; shift 2 ;;
        --out) OUT="$2"; shift 2 ;;
        --src) SRC="$2"; shift 2 ;;
        --pubkey) PUBKEY="$2"; shift 2 ;;
        --pubkey-file) PUBKEY="$(tr -d ' \n\r\t' < "$2")"; shift 2 ;;
        --dev-key) DEV=1; shift ;;
        --pro) PRO=1; shift ;;
        --jobs) JOBS="$2"; shift 2 ;;
        -h | --help) sed -n '2,24p' "$0"; exit 0 ;;
        -*) die "unknown option $1" ;;
        *) POS+=("$1"); shift ;;
    esac
done
[ -n "$OSES" ] || OSES="$(all_os | tr '\n' ' ')"
[ -n "$ARCHES" ] || ARCHES="amd64 arm64"
for o in $OSES; do [ -n "$(os_field "$o" 1)" ] || die "unknown OS '$o' (see server/packaging/os.list)"; done
for a in $ARCHES; do case "$a" in amd64 | arm64) ;; *) die "unknown architecture '$a' (amd64, arm64)" ;; esac; done
command -v docker >/dev/null || die "docker is missing"

tag() { echo "$IMAGE:$1-$2"; }

build_images() {
    local pg="${PGS:-16 18}" o a file kv
    for o in $OSES; do
        file="$HERE/images/$(os_field "$o" 2).Dockerfile"
        local args=()
        for kv in $(os_field "$o" 3 | tr , ' '); do args+=(--build-arg "$kv"); done
        for a in $ARCHES; do
            say "image $(tag "$o" "$a") (PostgreSQL $pg)"
            docker build --platform "linux/$a" "${args[@]}" --build-arg "PG_MAJORS=$pg" \
                -f "$file" -t "$(tag "$o" "$a")" "$HERE/images"
        done
    done
}

need_image() {
    docker image inspect "$(tag "$1" "$2")" >/dev/null 2>&1 ||
        die "image $(tag "$1" "$2") is missing: bash server/build.sh images --os $1 --arch $2"
}

version() { sed -n 's/^version = "\(.*\)"/\1/p' "$1" | head -1; }

# Source bundle: HEAD of this repository (uncommitted changes are not in it), with the crates of
# every workspace vendored. The plain bundle has no pro-server/; the development signing key
# stays out of both.
make_bundle() {
    local out="${OUT:-$ROOT/dist}/src" v commit o a name ws="server extension" skip=":!pro-server"
    v="$(version "$ROOT/server/Cargo.toml")"
    name="pg-xray-$v"
    if [ "$PRO" = 1 ]; then name="pg-xray-pro-$v" ws="server extension pro-server" skip=":!pro-server/dev"; fi
    commit="$(git -C "$ROOT" rev-parse --short=12 HEAD)"
    git -C "$ROOT" diff --quiet HEAD -- || echo "note: uncommitted changes are not in the bundle (built from HEAD $commit)" >&2
    o="$(echo $OSES | awk '{print $1}')"
    a="$(echo $ARCHES | awk '{print $1}')"
    need_image "$o" "$a"
    mkdir -p "$out"
    out="$(cd "$out" && pwd)"
    say "vendoring crates for pg-xray $v ($commit)"
    # Source in on stdin, bundle out on stdout: no host folder is shared with the container.
    git -C "$ROOT" archive --format=tar --prefix="$name/" HEAD -- . "$skip" |
        docker run --rm -i --platform "linux/$a" -e "V=$v" -e "N=$name" -e "WS=$ws" -e "COMMIT=$commit" "$(tag "$o" "$a")" bash -euc '
            {
                cd /build && tar xf - && cd "$N"
                for ws in $WS; do
                    mkdir -p "$ws/.cargo"
                    (cd "$ws" && cargo vendor --locked --versioned-dirs vendor > .cargo/config.toml)
                done
                echo "$V" > VERSION
                echo "$COMMIT" > SOURCE_COMMIT
            } >&2
            cd /build && tar czf - "$N"' > "$out/$name-src.tar.gz.part"
    mv "$out/$name-src.tar.gz.part" "$out/$name-src.tar.gz"
    SRC="$out/$name-src.tar.gz"
    say "bundle: $SRC"
}

package() {
    [ -n "$OUT" ] || die "--out DIR is required"
    if [ "$PRO" = 0 ]; then
        [ -z "$PUBKEY" ] && [ "$DEV" = 0 ] || die "--pubkey and --dev-key are for --pro"
    elif [ "$DEV" = 1 ]; then
        [ -z "$PUBKEY" ] || die "--dev-key and --pubkey together"
        echo "warning: development licence key: anyone can issue licences these packages accept. Internal use only." >&2
    else
        [ -n "$PUBKEY" ] || die "the licence public key is required: --pubkey <64 hex> or --pubkey-file F (--dev-key for internal test builds)"
        [[ "$PUBKEY" =~ ^[0-9a-fA-F]{64}$ ]] || die "--pubkey must be 64 hex characters (xray-license keygen prints it)"
        PUBKEY="$(echo "$PUBKEY" | tr A-F a-f)"
        [ "$PUBKEY" != "$DEV_KEY" ] || die "that is the development key; use --dev-key for internal builds"
    fi
    mkdir -p "$OUT"
    OUT="$(cd "$OUT" && pwd)"
    if [ -z "$SRC" ]; then make_bundle; fi
    [ -f "$SRC" ] || die "no bundle at $SRC"
    SRC="$(cd "$(dirname "$SRC")" && pwd)/$(basename "$SRC")"
    local o a dir failed=()
    for o in $OSES; do for a in $ARCHES; do need_image "$o" "$a"; done; done
    for o in $OSES; do
        for a in $ARCHES; do
            dir="$OUT/$a/$o"
            mkdir -p "$dir"
            say "packages for $o/$a -> $dir"
            # The bundle goes in on stdin and the packages come out with docker cp.
            local cid ok=1
            cid="$(docker create -i --platform "linux/$a" \
                -e "XRAY_EDITION=$([ "$PRO" = 1 ] && echo pro || echo plain)" -e "XRAY_LICENSE_PUBKEY=$PUBKEY" -e "XRAY_DEV_KEY=$DEV" -e "XRAY_PG_SELECT=$PGS" -e "CARGO_BUILD_JOBS=$JOBS" \
                "$(tag "$o" "$a")" bash -euc 'mkdir -p /out && tar xzf - -C /build && exec bash /build/pg-xray-*/server/packaging/inside/package.sh /out')"
            docker start -ai "$cid" < "$SRC" || ok=0
            if [ "$ok" = 1 ]; then docker cp "$cid:/out/." "$dir/" || ok=0; fi
            docker rm -f "$cid" >/dev/null
            [ "$ok" = 1 ] || failed+=("$o/$a")
        done
    done
    [ ${#failed[@]} -eq 0 ] || die "failed: ${failed[*]}"
    say "done: $OUT"
    (cd "$OUT" && find . \( -name '*.rpm' -o -name '*.deb' \) | sort)
}

case "$CMD" in
    images) build_images ;;
    bundle) make_bundle ;;
    package) package ;;
    save-images)
        dir="${POS[0]:-}"; [ -n "$dir" ] || die "save-images DIR"
        mkdir -p "$dir"
        for o in $OSES; do for a in $ARCHES; do
            if docker image inspect "$(tag "$o" "$a")" >/dev/null 2>&1; then
                say "save $(tag "$o" "$a")"
                docker save "$(tag "$o" "$a")" | gzip > "$dir/$IMAGE-$o-$a.tar.gz"
            fi
        done; done ;;
    load-images)
        dir="${POS[0]:-}"; [ -n "$dir" ] || die "load-images DIR"
        for f in "$dir"/*.tar.gz; do say "load $f"; docker load -i "$f"; done ;;
    list)
        printf '%-12s %s\n' OS images
        for o in $(all_os); do
            have=""
            for a in amd64 arm64; do docker image inspect "$(tag "$o" "$a")" >/dev/null 2>&1 && have="$have $a"; done
            printf '%-12s %s\n' "$o" "${have:- -}"
        done ;;
    *) sed -n '2,24p' "$0"; exit 1 ;;
esac
