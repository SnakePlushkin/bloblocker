# MVP verification — 2026-12-16

Code checkpoint: `a94602c` on `codex/mvp`. Tested on Linux x86_64 with Rust 1.100.1. This records executed local checks; it does not certify the unexecuted release gates in [DECISIONS.md](../DECISIONS.md).

| Check | Result |
|---|---|
| `cargo fmt --all --check` | Pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Pass |
| `cargo test --workspace --locked` | 20 passed, zero failed; two opt-in/helper entries ignored by the default run |
| S3 conformance on disposable RustFS 1.0.7 | Pass, including pagination and 800 concurrent CAS increments |
| Four-process local CAS | Pass, final counter 800 |
| Two-engine concurrent object writes | Pass, 200 consecutive versions |
| Eight callers sharing one engine | Pass, 80 consecutive versions |
| Installed optimized CLI + daemon + stdio MCP, local backend | Pass |
| Same installed CLI flow, S3-compatible backend | Pass |
| Optimized Python wheel installed into a temporary venv | Pass, both SDK tests |
| Windows MSVC SDK cross-compilation check | Pass; this is not a Windows runtime test |
| `cargo-dist` 0.34.0 plan | Pass, 11 planned artifacts; hosted installers disabled pending a release host |
| Local archive checksum validation and installation | Pass; installed binary reports `blob 0.1.0` |
| `cargo audit` | No known vulnerability findings; five unmaintained-package warnings |
| `cargo deny check` | **Fail:** maintenance advisories; license, bans and sources checks pass |

The two default-ignored Rust entries are the separately executed S3 test and a process-worker helper invoked by the parent CAS test. They are not two untested product behaviors.

The real-process acceptance flow verifies initialization, phrase recovery into a fresh device home, scoped tokens and revocation, all five MCP tools, cross-agent checkpoint history, version conflicts, range and paginated reads, binary file transfer, symlink escape rejection, TTL, restore/delete, Markdown round-trips, configuration backups and idempotence. It scans stored bytes, base64/hex-decoded views, audit records and captured stderr under `RUST_LOG=trace` for plaintext canaries and token leakage. No live vendor account or cloud model is used.

## Locally built artifacts

Artifacts are in `dist/` and intentionally ignored by Git. The archive contains the CLI, license, notice and README. The Python wheel uses the build host's glibc baseline; release jobs must produce broader platform coverage.

| Artifact | SHA-256 |
|---|---|
| `blob-x86_64-unknown-linux-gnu.tar.gz` | `ff0e1a79c04a3a5ec3bcf5a5fb332e0627493a21cf87c8f3f9b4222fe7716282` |
| `blob_locker-0.1.0-cp39-abi3-manylinux_2_39_x86_64.whl` | `3889a6e1b0eef0439559ff02c549161925325f78a288096cc9c3818ef7360e07` |
| Installed `blob` executable | `612ea4b93fe968006ad3eabfd94154541893f27b1da5aafa10f555a6139c89ce` |

## Reproduce the acceptance checks

```sh
cargo build --release -p blob-cli --locked
bash scripts/package.sh x86_64-unknown-linux-gnu
scripts/install.sh dist/blob-x86_64-unknown-linux-gnu.tar.gz /tmp/blob-verify
BLOB_BINARY=/tmp/blob-verify/bin/blob python3 demo/e2e.py
python3 -m pip install . pytest
BLOB_BINARY=/tmp/blob-verify/bin/blob python3 -m pytest -q python/tests
BLOB_BINARY=/tmp/blob-verify/bin/blob bash scripts/test-s3.sh
```

The S3 script needs Docker and an available test image. Actual MinIO, public AWS/R2, native OS keyring trials, MCP Inspector, the cross-platform release jobs and the two-person five-minute trial remain unverified. No release was published and no dependency advisory was waived.
