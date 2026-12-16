#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")/.."
export BLOB_BINARY="${BLOB_BINARY:-$PWD/target/debug/blob}"
exec python3 demo/e2e.py
