#!/usr/bin/env sh
set -eu
# Offline installer for an already downloaded release archive; no unverified remote scripts.
archive=${1:?Usage: install.sh ARCHIVE [PREFIX]}
prefix=${2:-"$HOME/.local"}
archive=$(realpath "$archive")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT HUP INT TERM
if [ -f "$archive.sha256" ]; then
  if command -v sha256sum >/dev/null 2>&1; then (cd "$(dirname "$archive")" && sha256sum -c "$(basename "$archive").sha256");
  else (cd "$(dirname "$archive")" && shasum -a 256 -c "$(basename "$archive").sha256"); fi
else
  echo 'Missing checksum sidecar; refusing installation.' >&2; exit 1
fi
tar -xzf "$archive" -C "$work"
mkdir -p "$prefix/bin"
install -m 755 "$work"/blob-*/blob "$prefix/bin/blob"
"$prefix/bin/blob" --version
printf 'Installed in %s/bin. Add that directory to PATH, then run: blob init\n' "$prefix"
