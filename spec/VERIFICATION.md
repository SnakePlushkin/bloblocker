# Verification

Updated 2026-12-19 UTC. Runtime checks and signed native artifacts cover
`d4b484e`; local macOS Keychain checks cover `f7a5486`.
[v0.1.0-rc.1](https://github.com/tarnover/bloblocker/releases/tag/v0.1.0-rc.1) is the first GitHub prerelease.
No crates.io or PyPI package has been published, and the cryptographic
implementation has not had an independent audit.

## Runtime checks

[Release quality run 50422030582](https://github.com/tarnover/bloblocker/actions/runs/50422030582)
passes on Linux and macOS at `d4b484e`.

| Check | Result |
|---|---|
| Formatting and all-target Clippy | Pass, warnings denied |
| Rust tests | 43 passed on each platform; S3 conformance runs separately, and the process-worker helper runs through its parent test |
| CLI, daemon and five MCP tools | Lifecycle, recovery, scopes/revocation, conflicts, pinned references, ranges, terminal output and file boundaries pass |
| Python SDK | Both integration tests pass on Linux and macOS |
| Local and memory backends | Conformance, cross-process conditional writes and concurrent version writes pass |
| MinIO and RustFS | Conformance and CLI/MCP acceptance pass |
| AWS S3 and Cloudflare R2 | Live optimized CLI/MCP/recovery acceptance passes; initialization takes 4.06 s and 4.43 s respectively |
| DigitalOcean Spaces and Vultr Object Storage | Live backend conformance and CLI/MCP/recovery acceptance pass at `bb70283`; initialization takes 3.32 s and 3.91 s respectively |
| Linux keyring | Native Secret Service initialization, restart and decryption pass without a plaintext key file |
| macOS Keychain | Native initialization, restart, phrase recovery into a fresh home and test entry cleanup pass on Apple Silicon |
| MCP Inspector | Lists all five tools and completes put/get |
| Worktree handoffs | Three sessions share a locker; fresh repository/branch/HEAD context, stale-update conflicts and manual-context opt-out pass |
| OpenCode | V1/V2 JSON/JSONC registration, comment preservation, backups, private permissions and idempotence pass; native OpenCode 1.19.6 lists the server locally |
| Dependency policy | `cargo deny check` and `cargo audit` pass without waivers |

Regression coverage includes delayed head replies and real rollback, lock
reclamation, concurrent SQLite writers, mixed-permission batches, missing pinned
versions, fragmented IPC and revocation during incomplete messages. Acceptance
checks stored bytes and captured logs for plaintext canaries and token leakage.

The [performance report](PERFORMANCE.md) retains the original 18 paired benchmark
trials, six additional DigitalOcean/Vultr trials, an earlier incomplete
DigitalOcean attempt, binary hashes and reproduction commands. The AWS/R2 runs
removed their test objects and disposable buckets. Earlier live S3 conformance passed at
`481caa4` for AWS and `ebfe5b8` for R2; the S3 backend is unchanged by the runtime
optimizations.

DigitalOcean Spaces and Vultr checks on 2026-12-19 UTC used a current debug build
and isolated prefixes in existing buckets. Both passed conditional creation, stale
replacement rejection, ranges, 1,001-object pagination, 800 concurrent updates,
and full CLI/MCP/recovery acceptance. All temporary objects were removed.
Google Cloud Storage failed the required write-precondition checks; Blob refused
initialization. Its temporary objects were also removed. See [storage support](STORAGE.md).

## Local macOS Keychain check

On 2026-12-18, `sh scripts/test-keyring.sh` passed on macOS 27.2.1 (Apple M2,
arm64) with both local builds of `f7a5486` using Rust 1.100.1.

| CLI | Binary SHA-256 |
|---|---|
| Debug | `39f99d56d449e3e489ea59c5a958fa9d1ae3bf3834ae671e33bb39f4b093395f` |
| Installed from local release archive | `1db966a7d6dc6fe91669411771d2a78b61342095fd433864c65918827ff3bce4` |

Blob stored the key in Keychain without creating `secret.key`. The original
and recovered lockers both decrypted the test object after a daemon restart.
The test removed the original entry before recovery and verified cleanup
of the recreated entry afterward.

## Formal checks

The [conditional-write record](../formal/conditional-write/VERIFY.md) checks two
properties in a three-writer TLA+ model: a conditional commit requires the
expected current version, and at most one writer can consume that version.
All 36,790 reachable states pass, including up to three SDK attempts per writer
and three transient failures/lost replies. Eight Local traces and eight retry
scenarios on each of AWS S3 and Cloudflare R2 match the model. Six deliberate
fault probes and damaged Local/retry traces are rejected. Both cloud test
buckets were removed. CI checks source drift, models and traces, with retry
regressions on MinIO and RustFS.

This is bounded protocol verification, not a proof of the whole implementation
or cryptography. S3-compatible providers must implement atomic conditional writes;
their internal behavior is outside the model. See the record for exclusions.

## Native artifacts and signing

[Signed release run 50422030582](https://github.com/tarnover/bloblocker/actions/runs/50422030582)
passes at `d4b484e` for `v0.1.0-rc.1`.

| Artifact | Validation |
|---|---|
| Linux x86_64 / ARM64 CLI | Native installation and complete CLI/MCP/recovery acceptance; glibc 2.28 baseline |
| macOS x86_64 / ARM64 CLI | Native installation and complete CLI/MCP/recovery acceptance |
| Linux x86_64 / ARM64 wheels | Native build and import |
| macOS universal2 wheel | Exact release wheel imports on Intel and ARM; SDK integration passes on ARM with the packaged CLI |
| Windows x86_64 wheel | Native build and import; no Windows daemon |
| Cosign manifest | Real signature verification, rejection of modified manifests/wrong identities, and independent verification of all 15 payload hashes |

The published assets were independently downloaded. The exact tag identity,
source commit and all 15 payload hashes verified successfully, and the downloaded
Linux x86_64 archive passed installation and full CLI/MCP/recovery acceptance.
The public signed installer also passed in a fresh temporary prefix; its installed
binary matched the independently verified archive.
The manifest fingerprint and commands are in [signed releases](SIGNED-RELEASES.md).

## Reproduce

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build -p blob-cli --locked
BLOB_BINARY="$PWD/target/debug/blob" python3 demo/e2e.py
BLOB_BINARY="$PWD/target/debug/blob" python3 demo/worktrees.py
cargo deny check
cargo audit
```

See [release acceptance](ACCEPTANCE.md) for native keyrings, S3, SDK and agent-client
checks, and [signed releases](SIGNED-RELEASES.md) for release validation.

## Remaining stable-release checks

- Two independent Linux/macOS five-minute trials with real agent clients.
- Review prerelease feedback before declaring a stable release.

Automated acceptance does not establish human setup time or model compliance.
