# Verification

Updated 2026-12-18. Runtime checks below cover `773c709`; signed native artifacts
cover `fb7efd5`. Blob is prerelease software. No public release, crates.io package
or PyPI package has been published, and the cryptographic implementation has not
had an independent audit.

## Runtime checks

[CI run 50399229999](https://github.com/tarnover/bloblocker/actions/runs/50399229999)
passes on Linux and macOS at `773c709`.

| Check | Result |
|---|---|
| Formatting and all-target Clippy | Pass, warnings denied |
| Rust tests | 43 passed on each platform; S3 conformance runs separately, and the process-worker helper runs through its parent test |
| CLI, daemon and five MCP tools | Lifecycle, recovery, scopes/revocation, conflicts, pinned references, ranges, terminal output and file boundaries pass |
| Python SDK | Both integration tests pass on Linux and macOS |
| Local and memory backends | Conformance, cross-process conditional writes and concurrent version writes pass |
| MinIO and RustFS | Conformance and CLI/MCP acceptance pass |
| AWS S3 and Cloudflare R2 | Live optimized CLI/MCP/recovery acceptance passes; initialization takes 4.06 s and 4.43 s respectively |
| Linux keyring | Native Secret Service initialization, restart and decryption pass without a plaintext key file |
| MCP Inspector | Lists all five tools and completes put/get |
| Worktree handoffs | Three sessions share a locker; fresh repository/branch/HEAD context, stale-update conflicts and manual-context opt-out pass |
| OpenCode | V1/V2 JSON/JSONC registration, comment preservation, backups, private permissions and idempotence pass; native OpenCode 1.19.6 lists the server locally |
| Dependency policy | `cargo deny check` and `cargo audit` pass without waivers |

Regression coverage includes delayed head replies and real rollback, lock
reclamation, concurrent SQLite writers, mixed-permission batches, missing pinned
versions, fragmented IPC and revocation during incomplete messages. Acceptance
checks stored bytes and captured logs for plaintext canaries and token leakage.

The [performance report](PERFORMANCE.md) retains all 18 latest benchmark trials,
binary hashes and reproduction commands. Both live provider runs removed their
test objects and disposable buckets. Earlier live S3 conformance passed at
`481caa4` for AWS and `ebfe5b8` for R2; the S3 backend is unchanged by the runtime
optimizations.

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

[Signed release run 50379328942](https://github.com/tarnover/bloblocker/actions/runs/50379328942)
passes at `fb7efd5`.

| Artifact | Validation |
|---|---|
| Linux x86_64 / ARM64 CLI | Native installation and complete CLI/MCP/recovery acceptance; glibc 2.28 baseline |
| macOS x86_64 / ARM64 CLI | Native installation and complete CLI/MCP/recovery acceptance |
| Linux x86_64 / ARM64 wheels | Native build and import |
| macOS universal2 wheel | Native Intel import; ARM SDK integration is tested separately from source |
| Windows x86_64 wheel | Native build and import; no Windows daemon |
| Cosign manifest | Real signature verification, rejection of modified manifests/wrong identities, and independent verification of all 15 payload hashes |

This was a validation build, not a published release. The signed manifest's
fingerprint and verification commands are in [signed releases](SIGNED-RELEASES.md).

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

## Remaining release checks

- Native macOS Keychain initialization, restart and recovery.
- Import the exact universal2 release wheel on ARM macOS.
- Two independent Linux/macOS five-minute trials with real agent clients.
- Build and publish a reviewed signed candidate from the intended release commit.

Automated acceptance does not establish human setup time or model compliance.
