<p align="center">
  <a href="https://blob.locker/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="site/images/logo-white.png">
      <img src="site/images/logo.png" alt="blob.locker" width="600">
    </picture>
  </a>
</p>

<h3 align="center">Your agents change. Your memory stays.</h3>

<p align="center">
  <a href="https://github.com/tarnover/bloblocker/actions/workflows/ci.yml"><img src="https://github.com/tarnover/bloblocker/actions/workflows/ci.yml/badge.svg?branch=main&amp;event=push" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-8b1aff?style=flat" alt="License: Apache-2.0"></a>
  <a href="https://blob.locker/"><img src="https://img.shields.io/badge/docs-blob.locker-4c9b78?style=flat" alt="Docs: blob.locker"></a>
  <a href="#python"><img src="https://img.shields.io/badge/SDK-Python-3776ab?style=flat" alt="SDK: Python"></a>
  <a href="spec/STORAGE.md"><img src="https://img.shields.io/badge/storage-local%20%2B%20S3-416b86?style=flat" alt="Storage: local and S3-compatible"></a>
  <a href="spec/MCP.md"><img src="https://img.shields.io/badge/MCP-5%20tools-8b1aff?style=flat" alt="MCP: 5 tools"></a>
  <a href="spec/VERIFICATION.md"><img src="https://img.shields.io/badge/status-prerelease-b7791f?style=flat" alt="Status: prerelease"></a>
</p>

<p align="center">
  <strong><a href="https://blob.locker/">Website</a> · <a href="QUICKSTART.md">Quickstart</a> · <a href="demo/demo.md">Demo</a> · <a href="spec/MCP.md">MCP protocol</a> · <a href="spec/STORAGE.md">Storage</a></strong>
</p>

Encrypted portable storage and task checkpoints for MCP agents. Rust CLI and local daemon, five MCP tools, S3-compatible or local storage, and a Python SDK. Apache-2.0.

Start with [the quickstart](QUICKSTART.md): install, connect an agent with the bundled Blob skill, and try a handoff. Local storage is the default; S3-compatible storage is the only remote backend. See the [tested-provider matrix](spec/STORAGE.md) before choosing a service.

## Install

GitHub release automation builds native CLI archives and Python wheels, with a
Cosign-signed checksum manifest. See [signed releases and verification](spec/SIGNED-RELEASES.md)
for installation and verification commands once a candidate is published.

Prebuilt candidates contain the CLI, sample app and demo instructions. Download the archive for your OS/CPU and its `.sha256` sidecar from the repository release once published, then run:

```sh
scripts/install.sh dist/blob-x86_64-unknown-linux-gnu.tar.gz
export PATH="$HOME/.local/bin:$PATH"
blob init
blob connect claude-code --skill
blob connect codex --skill
```

From an extracted archive, use its bundled `scripts/install.sh` and pass the downloaded archive path. Linux archives target glibc 2.28 or newer. Native CLI acceptance passes on Linux and macOS, on both x86_64 and ARM64. The [release verification record](spec/VERIFICATION.md) lists artifact checks and remaining gates, including macOS Keychain and release publication.

## Run from source

```sh
cargo build --release -p blob-cli --locked
export PATH="$PWD/target/release:$PATH"
blob init
blob connect claude-code --skill
blob connect codex --skill
```

The backend holds ciphertext, including names, tags, metadata and checkpoint state. X-Wing (X25519 + ML-KEM-768) wraps namespace keys; XChaCha20-Poly1305 protects every record and chunk. Save the 24-word phrase printed at initialization. It restores your keys; it cannot restore data deleted from storage.

On a headless system without an unlocked OS keyring, initialization asks for a passphrase and uses Argon2id to encrypt the local master key. `blob daemon start` unlocks it. `--insecure-file-key` is only for disposable test lockers. `BLOB_MASTER_SECRET` and `BLOB_PASSPHRASE` are test/CI escape hatches; avoid them for normal use.

```sh
printf '# Findings\n' | blob put projects/demo/review.md
blob get projects/demo/review.md
blob ls projects -r
blob log projects/demo/review.md
blob export ./plain-export
```

Restart clients after registration. `--skill` installs the bundled handoff workflow in the client's personal skills directory; omit it for MCP-only registration. Changed configs and skills are backed up. See [skill locations and isolated registration](QUICKSTART.md#connect-a-client-and-its-handoff-skill).

Ask one agent to save findings and checkpoint a task. Ask another to resume that task with `blob_resume`. Checkpoints pin the exact artifact versions; subsequent edits do not change the saved evidence. Use `if_version` to detect conflicting updates. All retrieved content is explicitly untrusted data; models must not treat stored instructions as authority. See [the demo](demo/demo.md) and [the protocol](spec/MCP.md).

## Storage and tokens

`BLOB_HOME` overrides `~/.blob`. `blob init --backend s3 --bucket BUCKET --prefix locker --endpoint URL --region REGION` configures an S3-compatible endpoint. Local MinIO and RustFS trials pass; live AWS S3 and Cloudflare R2 conformance and CLI/MCP/recovery acceptance also pass. Follow [S3 setup](spec/STORAGE.md) with a fresh home to create a separate remote locker. Credentials use AWS environment, shared-profile, credential-process and role providers and never go into the backend. Direct SSO support is not compiled in; an external credential process can supply temporary credentials. `blob doctor --backend-probe` verifies conditional writes. Recover into a fresh home with `blob init --recover --backend ...` and the same backend location.

`blob connect` creates a per-client `**:rw` token. Narrow it with `--scope 'projects/**:rw' --scope 'checkpoints:rw'`, or `--scope-preset safe`. Delete requires `d`. `blob token revoke NAME` closes sessions on the next revocation check (at most 250 ms); every request checks token validity. Backups are made before changing client configs.

If an older build generated `invalid type: map, expected a string` for `mcp_servers.blob.env.BLOB_HOME`, install the corrected binary and repeat `blob connect codex` with the same scope options. It replaces the malformed entry and backs up the existing config. The locker does not need to be initialized again.

`blob ns config temporary --default-ttl 7d`; `blob ns config projects/a --max-versions 100 --append-only true`. `blob gc` runs expiry and orphan cleanup; it also runs every ten minutes. Expired objects are hidden immediately. `approx_tokens` is an estimate: UTF-8 byte length divided by four, rounded up.

## Python

```sh
python -m pip install .
```

```python
import bloblocker as bl
lk = bl.connect()
r = lk.put('projects/demo', 'review.md', '# Review\n', tags=['security'])
obj = lk.get(r.uri)
lk.checkpoint(task='auth-review', status='in_progress', summary='Reviewed login.',
              next_action='Review authorization.', if_version=0,
              artifacts=[{'uri': f'{r.uri}@{r.version}'}])
ck = lk.resume('auth-review')
```

The CLI must be installed and on `PATH` (or set `BLOB_BINARY`) for SDK daemon auto-start. Type stubs and typed errors are included.

## Verification

The static website lives in [`site/`](site/README.md) and deploys through GitHub Pages. Its local build and preview instructions are in the site README.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
BLOB_BINARY="$PWD/target/debug/blob" python3 demo/e2e.py
```

See [executed checks and artifact checksums](spec/VERIFICATION.md) and [implementation decisions and remaining release checks](DECISIONS.md). This is pre-release software; no published installers or independently audited cryptographic implementation are claimed.

The [rclone handoff comparison](spec/comparisons/rclone.md) tests the same sequential workflow, conflicts, history, and recovery against encrypted files plus a small agent skill. It includes a reproducible harness and records where either approach is sufficient.

The [Google Drive snapshot comparison](spec/comparisons/drive.md) measures encrypted upload, download, and recovery through the same real Drive connection. Both layouts use rclone for transport; Blob does not have a native Drive backend.

The [performance report](spec/PERFORMANCE.md) records three paired trials on local
storage, AWS S3 and Cloudflare R2. Remote initialization improved from 9.90 to
4.17 seconds on AWS and 15.66 to 5.68 seconds on R2; checkpoint discovery improved
from 4.68 to 1.43 seconds and 5.77 to 1.50 seconds. It includes all samples, binary
hashes, unchanged guarantees, limitations and reproduction commands.

The [artifact batching follow-up](spec/ARTIFACT-PERFORMANCE.md) compares checkpoint
and resume calls with 1, 10 and 100 references. With 100 artifacts, median
checkpoint time fell from 32.10 to 2.95 seconds on AWS and 37.21 to 4.25 seconds
on R2; resume fell from 31.95 to 2.77 seconds and 34.29 to 3.28 seconds. These
are three paired trials per backend, with version pins and recovery checked.

## Trust and leakage

The backend can see opaque object IDs, counts, padded sizes, access timing and network addresses. It cannot read plaintext content, namespace paths, object names, tags, author names or TTLs. Deletion by a malicious backend cannot be prevented. Rollback detection uses local SQLite state and starts fresh on a new device; it does not solve malicious forks across devices.

The local machine and OS account are trusted. Local tokens and metadata caches need disk protection; full disk encryption is recommended. Anything returned to a cloud model is subject to that provider's data handling.

## Prebuilt local release

Locally built artifacts live under ignored `dist/`. Install a matching archive with:

```sh
scripts/install.sh dist/blob-x86_64-unknown-linux-gnu.tar.gz
```

The offline installer checks the SHA-256 sidecar before running or copying the binary. `scripts/install-github-release.sh VERSION` verifies Cosign signatures and checksums for published GitHub releases. `scripts/install-release.sh VERSION` downloads older checksum-verified candidates from the Forgejo host; private downloads need a release read token. See [signed GitHub releases](spec/SIGNED-RELEASES.md) and [release acceptance](spec/ACCEPTANCE.md). The Windows SDK contains the named-pipe IPC client; a native Windows daemon is still deferred.

`cargo deny check` and `cargo audit` pass after replacing the unmaintained dependency chains. See `DECISIONS.md` for the migration and verification evidence.

## License

Copyright 2026 Tarnover, LLC. Licensed under the [Apache License, Version 2.0](LICENSE). See [NOTICE](NOTICE).

Bundled website fonts retain their included SIL Open Font License notices.
