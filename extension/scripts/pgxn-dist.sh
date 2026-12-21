#!/usr/bin/env bash
# Makes the PGXN source distribution of the extension from the current commit (HEAD):
#   bash extension/scripts/pgxn-dist.sh [out-dir]   ->  <out-dir>/pg_xray-<version>.zip (default dist/)
# The zip holds the extension/ folder under pg_xray-<version>/, with META.json and the Makefile
# that PGXN clients run. Upload it at https://manager.pgxn.org (a PGXN account is needed).
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$here/../dist}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
cd "$here"
cargo_v="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
meta_v="$(python3 -c 'import json; m = json.load(open("META.json")); assert m["provides"]["pg_xray"]["version"] == m["version"]; print(m["version"])')"
[ "$cargo_v" = "$meta_v" ] || { echo "META.json says $meta_v, Cargo.toml says $cargo_v"; exit 1; }
zip="$out/pg_xray-$meta_v.zip"
git -C "$(git rev-parse --show-toplevel)" archive --format zip --prefix "pg_xray-$meta_v/" -o "$zip" HEAD:extension
echo "$zip"
