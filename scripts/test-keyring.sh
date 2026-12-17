#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")/.."
export BLOB_BINARY="${BLOB_BINARY:-$PWD/target/debug/blob}"
BLOB_PRIVATE_TEST_BUS=1 dbus-run-session -- python3 demo/keyring.py
