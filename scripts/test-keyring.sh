#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")/.."
export BLOB_BINARY="${BLOB_BINARY:-$PWD/target/debug/blob}"
case "$(uname -s)" in
  Darwin) exec python3 demo/keychain.py ;;
  Linux) BLOB_PRIVATE_TEST_BUS=1 exec dbus-run-session -- python3 demo/keyring.py ;;
  *) echo "Native key storage tests require Linux or macOS." >&2; exit 1 ;;
esac
