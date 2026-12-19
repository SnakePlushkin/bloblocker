#!/usr/bin/env sh
set -eu
version=${1:?Usage: verify-release.sh VERSION ARTIFACT}
artifact=${2:?Usage: verify-release.sh VERSION ARTIFACT}
case "$version" in v*) ;; *) version="v$version" ;; esac
printf '%s\n' "$version" | LC_ALL=C grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$' || {
  echo 'Expected a semantic version tag.' >&2; exit 1;
}
command -v cosign >/dev/null 2>&1 || { echo 'Install Cosign 3 or newer before verifying a release.' >&2; exit 1; }
[ -f "$artifact" ] || { echo 'Artifact does not exist.' >&2; exit 1; }
directory=$(dirname "$artifact")
name=$(basename "$artifact")
case "$name" in ''|*[!A-Za-z0-9._-]*) echo 'Invalid artifact filename.' >&2; exit 1 ;; esac
cosign verify-blob \
  --bundle "$directory/SHA256SUMS.sigstore.json" \
  --certificate-identity "https://github.com/tarnover/bloblocker/.github/workflows/release.yml@refs/tags/$version" \
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com' \
  "$directory/SHA256SUMS"
expected=$(awk -v name="$name" '$2 == name {print $1; count++} END {if (count != 1) exit 1}' "$directory/SHA256SUMS") || {
  echo 'Artifact must appear exactly once in the signed manifest.' >&2; exit 1;
}
case "$expected" in *[!0-9a-f]*) echo 'Invalid checksum in signed manifest.' >&2; exit 1 ;; esac
[ "${#expected}" -eq 64 ] || { echo 'Invalid checksum length.' >&2; exit 1; }
if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$artifact" | awk '{print $1}');
else actual=$(shasum -a 256 "$artifact" | awk '{print $1}'); fi
[ "$actual" = "$expected" ] || { echo 'Checksum mismatch; refusing artifact.' >&2; exit 1; }
printf 'Verified %s from the %s release workflow.\n' "$name" "$version"
