#!/usr/bin/env bash
# Development and test build of the pg_xray extension for the PostgreSQL that pg_config names.
# Servers are installed from the extension package (rpm/deb), not from this script.
# Run as a normal user (not root):
#   scripts/build.sh /usr/lib/postgresql/18/bin/pg_config
# The files land in out/pg<N>/ (pg_xray.so -> `pg_config --pkglibdir`,
# pg_xray.control and pg_xray--*.sql -> `pg_config --sharedir`/extension).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -n "${CARGO_TARGET_DIR:-}" ] || unset CARGO_TARGET_DIR
PG_CONFIG="${1:-${PG_CONFIG:-$(command -v pg_config || true)}}"
[ -n "$PG_CONFIG" ] && [ -x "$PG_CONFIG" ] || { echo "usage: bash scripts/build.sh /path/to/pg_config   (PostgreSQL 16 or 18)"; exit 1; }
PGV="$("$PG_CONFIG" --version | grep -oE '[0-9]+' | head -1)"
case "$PGV" in
    16 | 18) ;;
    15 | 17 | 19) echo "note: PostgreSQL $PGV builds but is not verified on a real server yet: run bash scripts/verify.sh after installing" ;;
    *) echo "PostgreSQL $PGV is not supported (15 to 19)"; exit 1 ;;
esac
command -v cargo >/dev/null || { echo "Rust is missing: https://rustup.rs"; exit 1; }
"$PG_CONFIG" --includedir-server >/dev/null && [ -f "$("$PG_CONFIG" --includedir-server)/postgres.h" ] ||
    { echo "PostgreSQL server headers are missing (Debian/Ubuntu: postgresql-server-dev-$PGV, RHEL: postgresql$PGV-devel)"; exit 1; }

if ! cargo pgrx --version 2>/dev/null | grep -q '0\.19\.5'; then
    echo "installing cargo-pgrx 0.19.5 (once, a few minutes)"
    cargo install --locked cargo-pgrx --version 0.19.5
fi
# pgrx keeps the pg_config of each PostgreSQL major in ~/.pgrx/config.toml
if ! grep -q "^pg$PGV = \"$PG_CONFIG\"" ~/.pgrx/config.toml 2>/dev/null; then
    if [ -f ~/.pgrx/config.toml ] && ! grep -q "^pg$PGV = " ~/.pgrx/config.toml; then
        printf 'pg%s = "%s"\n' "$PGV" "$PG_CONFIG" >> ~/.pgrx/config.toml
    else
        cargo pgrx init --pg"$PGV" "$PG_CONFIG"
    fi
fi

OUT="$PWD/out/pg$PGV"
rm -rf "$PWD/target/pkg" "$OUT"
(cd crates/pg_xray && cargo pgrx package --pg-config "$PG_CONFIG" --no-default-features --features "pg$PGV" --out-dir "$PWD/../../target/pkg")
mkdir -p "$OUT"
cp "$(find target/pkg -name 'pg_xray.so' | head -1)" "$OUT/"
cp "$(dirname "$(find target/pkg -name 'pg_xray.control' | head -1)")"/pg_xray* "$OUT/"
echo
echo "built: $OUT"
ls -1 "$OUT"
echo
echo "to try it on a test server: copy pg_xray.so to $("$PG_CONFIG" --pkglibdir), the .control and .sql files to $("$PG_CONFIG" --sharedir)/extension"
