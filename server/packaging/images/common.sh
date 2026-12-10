#!/usr/bin/env bash
# Shared part of every build image: Rust, cargo-pgrx, and pgrx pointed at each installed
# PostgreSQL. Writes /etc/xray-build.info (what this image is), read by server/packaging/inside/package.sh.
#   common.sh <os> <rpm|deb> <rust version> <pgrx version> <pg majors...>
set -euxo pipefail
OS=$1 KIND=$2 RUST=$3 PGRX=$4
shift 4
export RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PGRX_HOME=/opt/pgrx PATH=/opt/cargo/bin:$PATH
. /etc/xray-build.env
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RUST" --no-modify-path
cargo install --locked cargo-pgrx --version "$PGRX"
rm -rf /opt/cargo/registry /opt/cargo/git

pgc() { [ "$KIND" = rpm ] && echo "/usr/pgsql-$1/bin/pg_config" || echo "/usr/lib/postgresql/$1/bin/pg_config"; }
args=()
for v in "$@"; do args+=("--pg$v" "$(pgc "$v")"); done
cargo pgrx init "${args[@]}"

{
    echo "XRAY_OS=$OS"
    echo "XRAY_PKG=$KIND"
    echo "XRAY_PG_MAJORS=\"$*\""
    echo "XRAY_RUST=$RUST"
    echo "XRAY_PGRX=$PGRX"
} > /etc/xray-build.info
