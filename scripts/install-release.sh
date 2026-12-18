#!/usr/bin/env sh
set -eu
# Fetch a versioned release from the configured repository host.
version=${1:?Usage: install-release.sh VERSION [PREFIX]}
prefix=${2:-"$HOME/.local"}
case "$version" in v[0-9]*|[0-9]*) ;; *) echo 'Expected a release version.' >&2; exit 1 ;; esac
case "$version" in *[!A-Za-z0-9._-]*) echo 'Invalid release version.' >&2; exit 1 ;; esac
case "$version" in v*) ;; *) version="v$version" ;; esac
base=${BLOB_RELEASE_BASE_URL:?Set BLOB_RELEASE_BASE_URL for this legacy installer; use install-github-release.sh for signed GitHub releases}
case "$(uname -s)" in
  Linux) platform=unknown-linux-gnu ;;
  Darwin) platform=apple-darwin ;;
  *) echo 'Supported CLI platforms: Linux and macOS.' >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64|amd64) arch=x86_64 ;;
  aarch64|arm64) arch=aarch64 ;;
  *) echo 'Supported architectures: x86_64 and ARM64.' >&2; exit 1 ;;
esac
work=$(mktemp -d)
staged=
trap 'rm -rf "$work"; if [ -n "$staged" ]; then rm -f "$staged"; fi' EXIT HUP INT TERM
archive="blob-$arch-$platform.tar.gz"
download() {
  # A private Forgejo repository requires a read-only release token. Never print it.
  if [ -n "${BLOB_RELEASE_TOKEN:-}" ]; then
    curl --fail --silent --show-error --location --proto '=https' \
      --header "Authorization: token $BLOB_RELEASE_TOKEN" "$1" --output "$2"
  else
    curl --fail --silent --show-error --location --proto '=https' "$1" --output "$2"
  fi
}
download "$base/$version/$archive" "$work/$archive"
download "$base/$version/$archive.sha256" "$work/$archive.sha256"
expected=$(awk 'NR == 1 { print $1 }' "$work/$archive.sha256")
case "$expected" in *[!0-9a-fA-F]*) echo 'Invalid checksum.' >&2; exit 1 ;; esac
[ "${#expected}" -eq 64 ] || { echo 'Invalid checksum.' >&2; exit 1; }
if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$work/$archive" | awk '{print $1}');
else actual=$(shasum -a 256 "$work/$archive" | awk '{print $1}'); fi
[ "$actual" = "$expected" ] || { echo 'Checksum mismatch; refusing installation.' >&2; exit 1; }
tar -xzOf "$work/$archive" "blob-$arch-$platform/blob" > "$work/blob"
chmod 755 "$work/blob"
"$work/blob" --version
mkdir -p "$prefix/bin"
# A running daemon keeps its old executable until restarted. New CLI invocations
# see the fully verified replacement, never a partially copied executable.
[ ! -d "$prefix/bin/blob" ] || { echo 'Install destination is a directory.' >&2; exit 1; }
staged=$(mktemp "$prefix/bin/.blob-install.XXXXXX")
install -m 755 "$work/blob" "$staged"
mv -f "$staged" "$prefix/bin/blob"
staged=
printf 'Installed in %s/bin. Add it to PATH, then run: blob init\n' "$prefix"
printf 'For an existing locker, restart its daemon when idle to use the new version.\n'
