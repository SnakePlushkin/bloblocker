#!/usr/bin/env bash
set -euo pipefail
target="${1:?Usage: scripts/package.sh <target-triple>}"
mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/blob-$target"
cp target/release/blob LICENSE NOTICE README.md "$stage/blob-$target/"
tar -C "$stage" -czf "dist/blob-$target.tar.gz" "blob-$target"
if command -v sha256sum >/dev/null; then
  (cd dist && sha256sum "blob-$target.tar.gz" > "blob-$target.tar.gz.sha256")
else
  (cd dist && shasum -a 256 "blob-$target.tar.gz" > "blob-$target.tar.gz.sha256")
fi
