#!/usr/bin/env sh
set -eu
version=${1:?Usage: install-github-release.sh VERSION [PREFIX]}
prefix=${2:-"$HOME/.local"}
case "$version" in v*) ;; *) version="v$version" ;; esac
printf '%s\n' "$version" | LC_ALL=C grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$' || {
  echo 'Expected a semantic version tag.' >&2; exit 1;
}
command -v cosign >/dev/null 2>&1 || { echo 'Install Cosign 3 or newer before installing a signed release.' >&2; exit 1; }
case "$(uname -s)" in Linux) platform=unknown-linux-gnu ;; Darwin) platform=apple-darwin ;;
  *) echo 'Supported CLI platforms: Linux and macOS.' >&2; exit 1 ;; esac
case "$(uname -m)" in x86_64|amd64) arch=x86_64 ;; aarch64|arm64) arch=aarch64 ;;
  *) echo 'Supported architectures: x86_64 and ARM64.' >&2; exit 1 ;; esac
base=https://github.com/tarnover/bloblocker/releases/download
work=$(mktemp -d)
staged=
trap 'rm -rf "$work"; if [ -n "$staged" ]; then rm -f "$staged"; fi' EXIT HUP INT TERM
archive="blob-$arch-$platform.tar.gz"
for name in "$archive" SHA256SUMS SHA256SUMS.sigstore.json verify-release.sh; do
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    "$base/$version/$name" --output "$work/$name"
done
# Authenticate the manifest before trusting or running any downloaded script.
cosign verify-blob \
  --bundle "$work/SHA256SUMS.sigstore.json" \
  --certificate-identity "https://github.com/tarnover/bloblocker/.github/workflows/release.yml@refs/tags/$version" \
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com' \
  "$work/SHA256SUMS"
expected=$(awk '$2 == "verify-release.sh" {print $1; count++} END {if (count != 1) exit 1}' "$work/SHA256SUMS") || {
  echo 'Verifier must appear exactly once in the signed manifest.' >&2; exit 1;
}
case "$expected" in *[!0-9a-f]*) echo 'Invalid verifier checksum.' >&2; exit 1 ;; esac
[ "${#expected}" -eq 64 ] || { echo 'Invalid verifier checksum length.' >&2; exit 1; }
if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$work/verify-release.sh" | awk '{print $1}');
else actual=$(shasum -a 256 "$work/verify-release.sh" | awk '{print $1}'); fi
[ "$actual" = "$expected" ] || { echo 'Verifier checksum mismatch; refusing installation.' >&2; exit 1; }
sh "$work/verify-release.sh" "$version" "$work/$archive"
tar -xzOf "$work/$archive" "blob-$arch-$platform/blob" > "$work/blob"
chmod 755 "$work/blob"
"$work/blob" --version
mkdir -p "$prefix/bin"
[ ! -d "$prefix/bin/blob" ] || { echo 'Install destination is a directory.' >&2; exit 1; }
staged=$(mktemp "$prefix/bin/.blob-install.XXXXXX")
install -m 755 "$work/blob" "$staged"
mv -f "$staged" "$prefix/bin/blob"
staged=
printf 'Installed signed %s in %s/bin. Add it to PATH, then run: blob init\n' "$version" "$prefix"
printf 'For an existing locker, restart its daemon when idle to use the new version.\n'
