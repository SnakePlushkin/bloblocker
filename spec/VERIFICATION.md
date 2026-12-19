# Verification

[v0.1.0-rc.2](https://github.com/tarnover/bloblocker/releases/tag/v0.1.0-rc.2)
passed the [release workflow](https://github.com/tarnover/bloblocker/actions/runs/50469650257)
at `05a103a` on 2026-12-19 UTC.

## Runtime checks

| Check | Result |
|---|---|
| Linux/macOS Rust and Python suites | Pass |
| CLI, daemon and five MCP tools | Lifecycle, recovery, scopes, revocation, conflicts, pinned versions and file boundaries pass |
| Legacy migration | Signed Linux binary preserves stored objects and passes restart and old/new-client interoperability |
| Local storage | Cross-process conditional writes and concurrent version updates pass |
| MinIO and RustFS | Conformance and CLI/MCP acceptance pass |
| AWS S3, Cloudflare R2, DigitalOcean Spaces and Vultr | Live conformance and CLI/MCP/recovery acceptance pass |
| Native key storage | Linux Secret Service and macOS Keychain checks pass, including macOS recovery |
| Worktree handoffs | Repository context, concurrent checkpoint conflicts and manual-context override pass |
| Client registration | Claude Code, Codex, OpenCode V1/V2 and MCP Inspector checks pass |
| Dependencies | `cargo deny check` and `cargo audit` pass without waivers |

Live provider results are from earlier runs using isolated disposable data. DigitalOcean/Vultr conformance
covered `bb70283`; native macOS Keychain checks covered `f7a5486` on Apple Silicon.
Google Cloud Storage failed required write preconditions and remains unsupported.
See [storage support](STORAGE.md) and [benchmarks](PERFORMANCE.md).

## Formal checks

The [conditional-write model](../formal/conditional-write/VERIFY.md) passes
36,790 states with three writers and bounded retries. It checks that commits
require the expected version and that only one attempt consumes that version.
Local, AWS and R2 traces match; deliberate fault probes are rejected.

This covers the bounded protocol model, not the whole implementation or
cryptography. It assumes atomic backend conditional writes.

## Native artifacts and signing

| Artifact | Validation |
|---|---|
| Linux/macOS CLI, x86_64 and ARM64 | Native installation and full CLI/MCP/recovery acceptance |
| Linux x86_64/ARM64 and Windows x86_64 wheels | Native import; Windows has no daemon |
| macOS universal2 wheel | Intel/ARM imports and ARM SDK integration with the packaged CLI |
| Signed manifest | Exact tag identity, source commit and all 15 payload hashes verified independently |
| Public installer | Linux and Intel/ARM macOS setup pass; Linux binary matches the verified archive |

Release source: `05a103ad2c8e328be8bff2720252ffaf5523c0b0`.
Verified `SHA256SUMS` fingerprint:

```text
55f7fc3962cbdd327b92faa654f5f237c9118308ba9b7a3b8f6f55f784bb55d1
```

See [signed releases](SIGNED-RELEASES.md) for verification commands.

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

[Release acceptance](ACCEPTANCE.md) covers native keyrings, SDK and live providers.
Index freshness and listing completeness remain open.
Independent Linux/macOS user trials and prerelease feedback review remain pending
before a stable release. The cryptographic implementation has not been independently audited.
