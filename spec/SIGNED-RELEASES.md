# Signed GitHub releases

Releases include Linux/macOS CLI archives and Python wheels. Windows wheels
contain the SDK client only. Cosign signs the checksum manifest through GitHub
Actions and Sigstore.

## Install a published signed CLI

```sh
curl -fsSL https://blob.locker/install.sh | sh
```

Setup verifies the exact release workflow identity and archive hash before
installing to `~/.local/bin`. It uses Cosign 3+ if available; otherwise it
downloads a pinned verifier, checks its embedded SHA-256 digest and removes it
after installation. No separate dependencies to install on macOS.

The hosted script is trusted through HTTPS. You can also run
`sh scripts/install-github-release.sh` from a trusted checkout. Use `--no-setup` for
installation only and `--no-modify-path` to leave shell files unchanged.
For upgrades, restart the daemon and clients when idle; keep the existing locker.

## Verify a downloaded artifact

Download an artifact, `SHA256SUMS` and `SHA256SUMS.sigstore.json` from the same
[release](https://github.com/tarnover/bloblocker/releases), keeping them together.
With [Cosign 3+](https://docs.sigstore.dev/cosign/system_config/installation/),
run the verifier from a trusted checkout:

```sh
sh scripts/verify-release.sh v0.1.0-rc.2 downloads/blob-x86_64-unknown-linux-gnu.tar.gz
```

The verifier authenticates the manifest and checks the artifact hash. A checksum
alone does not authenticate a release. For manual manifest verification:

```sh
version=v0.1.0-rc.2
cosign verify-blob --bundle SHA256SUMS.sigstore.json \
  --certificate-identity "https://github.com/tarnover/bloblocker/.github/workflows/release.yml@refs/tags/$version" \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS
```

Then check the artifact's checksum against that manifest. Keep the exact tag
identity and transparency-log checks. For offline installation after verification,
place the archive's matching `.sha256` sidecar beside it and run
`sh scripts/install.sh /path/to/blob-TARGET.tar.gz`.

## Run the workflow

To validate a build without publishing:

```sh
gh workflow run release.yml --repo tarnover/bloblocker --ref main
```

To prepare a release, push a new `vMAJOR.MINOR.PATCH` tag (optionally `-rc.N`). Its base
version must match `Cargo.toml` and `pyproject.toml`, and its commit must be in
`main` history. The workflow tests native CLI archives, wheels, ARM macOS SDK
integration and formal checks, then signs and creates a draft. Review the draft
before publishing. Never move a published tag.

`release.json` records the source commit and workflow. Manual builds use the
`@refs/heads/main` identity; tagged builds use `@refs/tags/VERSION`. This workflow
does not publish to PyPI/crates.io or provide Apple notarization.

## Validation

```sh
python3 scripts/test-signed-release.py
python3 scripts/test-setup.py
shellcheck scripts/install-github-release.sh scripts/verify-release.sh
actionlint .github/workflows/release.yml .github/workflows/setup.yml
```

See the [verification record](VERIFICATION.md#native-artifacts-and-signing)
for published artifact checks.
