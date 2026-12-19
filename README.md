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

Start a task in Claude Code. Continue in Codex or any other MCP-compatible agent.
Blob keeps your files, findings, and next steps together so you can switch agents
or sessions without starting over. Encrypted locally. Stored where you choose.

- **Continue across agents:** five MCP tools and a bundled workflow skill save and resume explicit task state.
- **Work across branches:** MCP checkpoints record the repository, worktree, branch and current commit for the next session.
- **Keep the evidence:** checkpoints reference exact file versions; conditional writes detect conflicting edits.
- **Own your storage:** use a local directory or your own S3-compatible bucket, with no Blob account or subscription.

Blob is prerelease software for Linux and macOS, with a Rust CLI/daemon and a
Python SDK. See [verification](spec/VERIFICATION.md) for tested platforms and
remaining release checks.

## Get started

Prebuilt Linux/macOS binaries are available in [v0.1.0-rc.1](https://github.com/tarnover/bloblocker/releases/tag/v0.1.0-rc.1).
Use the [signed installation guide](spec/SIGNED-RELEASES.md) to verify and install them.

Install Git and Rust 1.100 or newer, then build from source:

```sh
git clone https://github.com/tarnover/bloblocker.git
cd bloblocker
cargo build --release -p blob-cli --locked
export PATH="$PWD/target/release:$PATH"
blob init
blob connect claude-code --skill
blob connect codex --skill
blob connect opencode --skill
```

Connect the clients you use, then restart them. Save the recovery phrase privately;
it restores your keys, not deleted storage. If an OS keyring is unavailable, Blob
asks for a passphrase to protect the local key.

Ask an agent to save its findings and checkpoint a task, then ask another session
to resume it. Follow the [quickstart](QUICKSTART.md) for a complete example or
[try the sample-app demo](demo/demo.md). Agents save state explicitly; Blob does
not automatically record conversations.

## Storage and tokens

Local storage is the default. S3-compatible storage is tested with AWS S3,
Cloudflare R2, DigitalOcean Spaces, Vultr, MinIO and RustFS. See
[storage setup](spec/STORAGE.md) to create or recover a remote locker. `BLOB_HOME` selects a home directory; changing a backend
setting does not migrate an existing locker.

Each client receives its own token. The default scope is `**:rw`; restrict it
with `--scope 'projects/**:rw' --scope 'checkpoints:rw'` or `--scope-preset safe`.
Delete requires `d`. Use `blob token revoke NAME` to revoke a client. Changed
client configurations are backed up.

## Python

Install from the checkout with `python -m pip install .`. The CLI must be on
`PATH`, or selected with `BLOB_BINARY`.

```python
import bloblocker as bl

locker = bl.connect()
artifact = locker.put('projects/demo', 'review.md', '# Review\n')
locker.checkpoint(
    task='review', status='in_progress', summary='Review saved.',
    next_action='Implement the findings.', if_version=0,
    artifacts=[{'uri': f'{artifact.uri}@{artifact.version}'}],
)
state = locker.resume('review')
```

## Documentation

| Topic | Guide |
|---|---|
| Setup and agent handoffs | [Quickstart](QUICKSTART.md) · [Demo](demo/demo.md) |
| Storage and recovery | [Providers and S3 setup](spec/STORAGE.md) |
| Interfaces and design | [MCP protocol](spec/MCP.md) · [Storage format](spec/FORMAT.md) · [Design decisions](DECISIONS.md) |
| Status and speed | [Verification](spec/VERIFICATION.md) · [Benchmarks](spec/PERFORMANCE.md) |
| Releases | [Signed installation](spec/SIGNED-RELEASES.md) · [Acceptance](spec/ACCEPTANCE.md) |

## Contributing

Issues and pull requests are welcome. Include a reproducible example for bugs
and run the checks relevant to your change:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build -p blob-cli --locked
BLOB_BINARY="$PWD/target/debug/blob" python3 demo/e2e.py
```

Use disposable lockers for tests. Do not commit credentials, recovery phrases or
private agent output. See [website development](site/README.md) for site changes
and [release acceptance](spec/ACCEPTANCE.md) for platform and provider checks.

## Trust and leakage

Content and metadata are encrypted before storage. The backend can see opaque
IDs, counts, padded sizes and access patterns, and it can delete data. Rollback
memory is device-local and does not prevent forks across devices. Version pins
do not override retention, deletion or expiry.

The local OS account is trusted. Retrieved content is untrusted data, and any
plaintext sent to a cloud model is subject to that provider's data handling.
The cryptographic implementation has not had an independent audit. Report
vulnerabilities privately through [SECURITY.md](SECURITY.md).

## License

Copyright 2026 Tarnover, LLC. [Apache-2.0](LICENSE). See [NOTICE](NOTICE).
Bundled website fonts retain their SIL Open Font License notices.
