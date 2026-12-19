#!/usr/bin/env bash
set -euo pipefail
target="${1:?Usage: scripts/package.sh <target-triple>}"
case "$target" in x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|x86_64-apple-darwin|aarch64-apple-darwin) ;;
  *) echo 'Unsupported release target.' >&2; exit 1 ;; esac
binary=${BLOB_PACKAGE_BINARY:-target/$target/release/blob}
if [[ ! -f "$binary" && -z "${BLOB_PACKAGE_BINARY:-}" ]]; then
  native=$(rustc -vV | sed -n 's/^host: //p')
  [[ "$target" == "$native" ]] || { echo 'Build the selected target before packaging.' >&2; exit 1; }
  binary=target/release/blob
fi
mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/blob-$target"
cp "$binary" "$stage/blob-$target/blob"
cp LICENSE NOTICE README.md QUICKSTART.md SECURITY.md DECISIONS.md "$stage/blob-$target/"
mkdir -p "$stage/blob-$target/spec" "$stage/blob-$target/demo"
cp spec/FORMAT.md spec/MCP.md spec/ACCEPTANCE.md spec/RELEASE.md spec/VERIFICATION.md spec/checkpoint.schema.json "$stage/blob-$target/spec/"
cp spec/STORAGE.md "$stage/blob-$target/spec/"
cp spec/SIGNED-RELEASES.md "$stage/blob-$target/spec/"
cp spec/PERFORMANCE.md spec/performance-results.json spec/provider-performance-results.json "$stage/blob-$target/spec/"
cp -R skills "$stage/blob-$target/"
cp -R demo/sample-app "$stage/blob-$target/demo/"
cp demo/demo.md "$stage/blob-$target/demo/"
mkdir -p "$stage/blob-$target/scripts"
cp scripts/install.sh scripts/install-release.sh "$stage/blob-$target/scripts/"
cp scripts/install-github-release.sh scripts/verify-release.sh "$stage/blob-$target/scripts/"
tar -C "$stage" -czf "dist/blob-$target.tar.gz" "blob-$target"
if command -v sha256sum >/dev/null; then
  (cd dist && sha256sum "blob-$target.tar.gz" > "blob-$target.tar.gz.sha256")
else
  (cd dist && shasum -a 256 "blob-$target.tar.gz" > "blob-$target.tar.gz.sha256")
fi
