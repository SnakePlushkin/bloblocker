#!/usr/bin/env sh
set -eu
# Offline installer for an already downloaded release archive; no unverified remote scripts.
archive=${1:?Usage: install.sh ARCHIVE [PREFIX]}
prefix=${2:-"$HOME/.local"}
case "$archive" in /*) ;; *) archive="$PWD/$archive" ;; esac
name=$(basename "$archive")
case "$name" in
  blob-x86_64-unknown-linux-gnu.tar.gz|blob-aarch64-unknown-linux-gnu.tar.gz|blob-x86_64-apple-darwin.tar.gz|blob-aarch64-apple-darwin.tar.gz) ;;
  *) echo 'Unrecognized release archive name.' >&2; exit 1 ;;
esac
work=$(mktemp -d)
staged=
trap 'rm -rf "$work"; if [ -n "$staged" ]; then rm -f "$staged"; fi' EXIT HUP INT TERM
if [ -f "$archive.sha256" ]; then
  expected=$(awk 'NR == 1 { print $1 }' "$archive.sha256")
  case "$expected" in *[!0-9a-fA-F]*) echo 'Invalid checksum.' >&2; exit 1 ;; esac
  [ "${#expected}" -eq 64 ] || { echo 'Invalid checksum.' >&2; exit 1; }
  if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$archive" | awk '{print $1}');
  else actual=$(shasum -a 256 "$archive" | awk '{print $1}'); fi
  [ "$actual" = "$expected" ] || { echo 'Checksum mismatch; refusing installation.' >&2; exit 1; }
else
  echo 'Missing checksum sidecar; refusing installation.' >&2; exit 1
fi
tar -xzOf "$archive" "${name%.tar.gz}/blob" > "$work/blob"
chmod 755 "$work/blob"
"$work/blob" --version
mkdir -p "$prefix/bin"
# Replace the directory entry atomically so an existing running executable is
# neither truncated nor rejected with ETXTBSY. Stage on the destination filesystem.
[ ! -d "$prefix/bin/blob" ] || { echo 'Install destination is a directory.' >&2; exit 1; }
staged=$(mktemp "$prefix/bin/.blob-install.XXXXXX")
install -m 755 "$work/blob" "$staged"
mv -f "$staged" "$prefix/bin/blob"
staged=
printf 'Installed in %s/bin. Add that directory to PATH, then run: blob init\n' "$prefix"
printf 'For an existing locker, restart its daemon when idle to use the new version.\n'
