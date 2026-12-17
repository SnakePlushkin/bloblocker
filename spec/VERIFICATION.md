# MVP verification — 2026-12-16

Runtime checkpoint: `c62e3d0`, on `mvp-release`. Release tooling and this report are committed after that checkpoint. Rust 1.100.1 on Linux x86_64. These are executed checks, not a claim that all M0–M8 release gates are complete.

| Check | Result |
|---|---|
| Workspace fmt and Clippy, all targets, warnings denied | Pass |
| Workspace Rust tests | 21 passed; two default-ignored entries exercised separately as described below |
| Dependency checks | `cargo deny check` passes advisories/licenses/bans/sources; `cargo audit` reports zero advisories across 380 packages; no waivers |
| Local backend, memory backend and rejecting a backend that ignores CAS | Pass |
| Cross-process local CAS | Pass, four processes produce exactly 800 increments |
| Concurrent version writes | Pass, two engines produce 200 consecutive versions; eight callers of one engine produce 80 |
| S3 conformance: RustFS 1.0.7 | Pass, including 1,001-key pagination and 800 concurrent CAS increments (68.24 s) |
| S3 conformance: actual MinIO | Pass, official source commit `7aac2a2c5b7c` (3.40 s; repeated at 3.68 s with portable release acceptance) |
| Installed optimized portable CLI/daemon/stdio MCP | Full local and MinIO flows pass |
| Linux native keyring | Pass in private D-Bus/GNOME Keyring session: keyring mode, no plaintext key file, daemon restart and decryption |
| Official MCP Inspector 2.19.0, Node 26.12.1 | Lists exactly five tools; put/get round-trip passes |
| Installed Claude Code and Codex CLIs | Recognize generated registrations using temporary config/overrides; no real model call or user config modification |
| Python manylinux_2_28 x86_64 wheel | Installed into clean venv; both SDK tests pass against installed portable CLI |
| Fresh Debian Bookworm container | Offline archive installation, complete CLI/MCP flow and Python wheel import pass |
| Fresh Ubuntu 24.04 container | Archive installation, complete CLI/MCP flow and Python wheel import pass |
| Linux release ELF dependencies | Both architectures require glibc no newer than 2.28; libc/libm/pthread/dl are the only system libraries required |
| Release tools | Twelve tests pass: offline/HTTPS installs, checksum failures, existing-install preservation, upload ordering, draft retention, dirty-tree/overwrite refusal and manifest validation |
| Workflow configuration | Four YAML files parse; remote runner execution still pending |
| Initial Windows MSVC SDK cross-check | Pass at initial implementation; no Windows daemon or runtime validation |
| cargo-dist 0.34.0 plan | Pass, 11 planned artifacts; Forgejo installers/publication use the supplied scripts |

The two default-ignored Rust entries are the separately executed S3 test and a process-worker helper invoked by the parent CAS test. The real-process flow verifies phrase recovery into a fresh device home, scopes/revocation, all five MCP tools, checkpoint history, conflicts, range/paginated reads, binary transfer, symlink escape rejection, TTL, restore/delete, Markdown round-trips, configuration backups and idempotence. It scans stored bytes, decoded base64/hex views, audit records and captured stderr under `RUST_LOG=trace` for plaintext canaries and token leakage.

## Built artifacts

Artifacts live in ignored `dist/`. Exact archive/wheel hashes are recorded separately in `spec/RELEASE-CHECKSUMS.txt` in the source repository and `dist/SHA256SUMS` alongside the artifacts. Every CLI archive also has its own checksum sidecar. The archives contain the CLI, licenses, documentation, installers and sample app.

| Artifact | Build / runtime status |
|---|---|
| `blob-x86_64-unknown-linux-gnu.tar.gz` | Built with glibc 2.28 baseline; installed runtime tests pass |
| `blob-aarch64-unknown-linux-gnu.tar.gz` | Cross-built with glibc 2.28 baseline; native runtime pending |
| `blob_locker-0.1.0-cp39-abi3-manylinux_2_28_x86_64.whl` | Built, installed, imported and SDK tests pass |
| `blob_locker-0.1.0-cp39-abi3-manylinux_2_28_aarch64.whl` | Cross-built; native runtime pending |
| `blob_locker-0.1.0-cp39-abi3-macosx_10_12_universal2.macosx_10_12_x86_64.macosx_11_0_arm64.whl` | Cross-built; native runtime pending; linker emitted an SDK-discovery warning |
| macOS CLI archives / Windows x86_64 wheel | Native build jobs provided; artifacts not built here |

## Reproduce

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo deny check
cargo audit
cargo zigbuild --release -p blob-cli --locked --target x86_64-unknown-linux-gnu.2.28
scripts/package.sh x86_64-unknown-linux-gnu
scripts/install.sh dist/blob-x86_64-unknown-linux-gnu.tar.gz /tmp/blob-verify
BLOB_BINARY=/tmp/blob-verify/bin/blob python3 demo/e2e.py
BLOB_BINARY=/tmp/blob-verify/bin/blob scripts/test-keyring.sh
python3 scripts/test-release.py
```

Cross-build tools: cargo-zigbuild 0.25.0, Zig 0.17.1, maturin 1.16.0. Build manylinux wheels with `maturin build --release --locked --zig --compatibility manylinux_2_28 --target TARGET --out dist` and the universal2 wheel with `--target universal2-apple-darwin`. Foreign PyO3 targets may need `PYO3_CROSS_PYTHON_VERSION=3.9`. See [acceptance instructions](ACCEPTANCE.md) for actual MinIO, native platforms, installed client listing and human trials.

## Remaining gates

- Run native macOS CLI/Keychain and SDK checks, native ARM64 acceptance, and the registered remote CI jobs. Windows wheel/import coverage remains optional for the MVP.
- Publish the reviewed candidate on the existing private Forgejo host using an authenticated session/API token; no release, crates.io package or PyPI package is published yet. The candidate scripts do not confer registry ownership or host authentication.
- Conduct and record the two independent Linux/macOS five-minute human trials with real agent clients. No timings or live cross-model results have been invented.
- Live AWS/R2 trials need a suitable disposable bucket and credentials; local MinIO/RustFS results establish S3-compatible behavior only.
