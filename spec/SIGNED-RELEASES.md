# Signed GitHub releases

The `Signed release` workflow in `.github/workflows/release.yml` builds Linux and
macOS CLI archives for x86_64 and ARM64, plus Linux, macOS universal2, and Windows
Python wheels. Windows wheels contain the SDK client; there is no Windows daemon.

It runs the existing CI suite, installs and exercises each CLI archive on its
native runner, and imports each wheel. The exact universal2 wheel also runs SDK
integration tests with the packaged CLI on ARM macOS. Signing waits for every
job to pass.
`scripts/release-manifest.py` rejects incomplete artifact sets and mismatched
archive checksums, then records the source commit, workflow, and run URL in
`release.json` and hashes all release payloads in `SHA256SUMS`.

Cosign signs that manifest using GitHub Actions OIDC and Sigstore. No persistent
signing key or repository secret is required. `SHA256SUMS.sigstore.json` contains
the signature, certificate, and transparency-log evidence. Verification must
check the exact workflow identity and issuer, then the downloaded artifact's
hash. A checksum alone does not authenticate a release.

## Run the workflow

A manual run builds and signs artifacts without creating a release or tag:

```sh
gh workflow run release.yml --repo tarnover/bloblocker --ref main
```

Its signature identity ends in `@refs/heads/main`, and artifacts are available
from the workflow run. These are validation builds, not versioned release assets.

To prepare a versioned release, push a new `vMAJOR.MINOR.PATCH` tag, optionally
with a prerelease suffix such as `-rc.2`, to the GitHub remote. The base version
must match both `Cargo.toml` and `pyproject.toml`, and the commit must be on the
history of `main`. The workflow creates a **draft** GitHub release only after all
checks and signing succeed. It refuses to overwrite an existing release.
Review the draft notes and assets before publishing through GitHub Releases.
Do not move an existing release tag to different source.

The public release includes CLI archives and sidecars, wheels,
`install-github-release.sh`, `verify-release.sh`, `release.json`, `SHA256SUMS`,
and `SHA256SUMS.sigstore.json`. Signing authenticates the bytes and workflow;
macOS notarization and Apple Developer ID signing are separate and are not
provided by this workflow.

## Verify a downloaded artifact

Install [Cosign 3 or newer](https://docs.sigstore.dev/cosign/system_config/installation/).
Download the desired artifact, `SHA256SUMS`, and `SHA256SUMS.sigstore.json` from
the same [GitHub release](https://github.com/tarnover/bloblocker/releases).
Using the verifier from a trusted source checkout:

```sh
sh scripts/verify-release.sh v0.1.0-rc.1 downloads/blob-x86_64-unknown-linux-gnu.tar.gz
```

Replace the example version with the release you downloaded. The script requires
the manifest and bundle beside the artifact. It accepts only this identity:

```text
https://github.com/tarnover/bloblocker/.github/workflows/release.yml@refs/tags/VERSION
```

The issuer must be `https://token.actions.githubusercontent.com`. Direct Cosign
verification of the manifest is:

```sh
version=v0.1.0-rc.1
cosign verify-blob --bundle SHA256SUMS.sigstore.json \
  --certificate-identity "https://github.com/tarnover/bloblocker/.github/workflows/release.yml@refs/tags/$version" \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS
```

Then verify the artifact's checksum against the authenticated manifest. The
helper performs both steps and rejects absent or duplicate filename entries.
Do not use a broad identity regular expression or skip transparency-log checks.

## Install a published signed CLI

From a trusted source checkout, with Cosign installed:

```sh
sh scripts/install-github-release.sh v0.1.0-rc.1
```

The installer selects the native Linux/macOS archive, verifies the signed
manifest and verifier, checks the archive hash, and only then extracts and runs
the binary. It installs atomically to `~/.local/bin/blob`; a second argument
selects another prefix. It does not modify existing lockers. Restart an existing
daemon when idle to use the new executable.

PyPI and crates.io publishing are separate.

## Validation

```sh
python3 scripts/test-signed-release.py
shellcheck scripts/install-github-release.sh scripts/verify-release.sh
actionlint .github/workflows/release.yml .github/workflows/ci.yml
```

The local tests mock HTTP and Cosign to exercise missing artifacts, tampering,
identity enforcement, and preservation of an existing installation. The real
GitHub signing job verifies its own bundle and checks rejection of a modified
manifest and an incorrect identity using Cosign itself.

References: [Sigstore blob signing](https://docs.sigstore.dev/cosign/signing/signing_with_blobs/)
and [signature verification](https://docs.sigstore.dev/cosign/verifying/verify/).

## Executed validation — 2026-12-18

[Run 50379328942](https://github.com/tarnover/bloblocker/actions/runs/50379328942)
passes at `fb7efd59180fb2b3fd80529e2871c0135f4efa0a`. All four native CLI archives
pass installation and CLI/MCP/recovery acceptance. All four wheels build and
import on their builder platforms (the universal2 wheel imports on Intel macOS).
The full quality suite and actual MinIO/RustFS checks pass before signing.

Cosign 3.1.5 signs and verifies the checksum manifest. The job rejects both a
modified manifest and an incorrect workflow identity using real signature
verification. The `signed-release` artifact was then downloaded independently;
local Cosign verification passed with the exact main-branch workflow identity
and GitHub Actions issuer, and all 15 manifest entries passed SHA-256 checks.
The verified `release.json` names the source commit and run above.

SHA-256 of the verified `SHA256SUMS` file:

```text
3c8fffddeda9e0a2bf6e9c84c27dcf9f1562cffda1e6a187110a8550a5875ba0
```

This was a manual validation run. No tag or public release was created. A tagged
candidate will have its own signature identity and must pass the workflow again.
Subsequent native validation and remaining human acceptance checks are tracked
in [verification](VERIFICATION.md).

## Published prerelease — 2026-12-19

[v0.1.0-rc.1](https://github.com/tarnover/bloblocker/releases/tag/v0.1.0-rc.1) is published from
`d4b484e106ee8014ed0ce03e4dc86d2470e7f5f6`. [Release run 50422030582](https://github.com/tarnover/bloblocker/actions/runs/50422030582)
passes all native archives, wheels, quality checks and bounded formal checks.
The exact universal2 wheel also passes import and SDK integration on ARM macOS
using the packaged CLI.

An independent download verifies the exact tag workflow identity, GitHub Actions
issuer, source commit and all 15 payload hashes. The downloaded Linux x86_64
archive passes installation and full CLI/MCP/recovery acceptance. The release
contains 17 assets: 15 authenticated payloads, the manifest and its Sigstore bundle.

SHA-256 of the verified `SHA256SUMS` file:

```text
2522a308799b0a3941ce02aa7902f475867381b454becfb3388ff6696b9e3590
```

The independent five-minute user trials remain pending. This is a prerelease;
no crates.io or PyPI package was published.
