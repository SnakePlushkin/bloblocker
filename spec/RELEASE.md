# blob.locker v0.1.0-rc.1

The first public release candidate: encrypted storage for coding-agent handoffs.
Save files, findings and task checkpoints with one agent, then continue with
another using the same local directory or S3-compatible bucket.

- Linux and macOS CLI/daemon for x86_64 and ARM64; five MCP tools and a Python SDK.
- Connectors and workflow skills for Claude Code, Codex and OpenCode.
- Versioned files, pinned artifact references, scoped tokens and conflict detection.
- Worktree-aware checkpoints that record repository, branch and HEAD.
- Client-side encryption and recovery from a 24-word phrase plus the stored data.
- Tested storage: AWS S3, Cloudflare R2, DigitalOcean Spaces, Vultr, MinIO and RustFS.
- Cosign-signed checksum manifest covering all CLI archives, wheels and installers.

## Install and verify

Download the archive for your platform from this release. Follow the
[signed installation guide](https://github.com/tarnover/bloblocker/blob/v0.1.0-rc.1/spec/SIGNED-RELEASES.md)
to verify the workflow identity and checksums before installation. The release tag
is `v0.1.0-rc.1`; the CLI and SDK package version is `0.1.0`.

Then use the [quickstart](https://github.com/tarnover/bloblocker/blob/v0.1.0-rc.1/QUICKSTART.md)
to create a locker and connect your agents. Keep the recovery phrase private.

## Scope and remaining validation

This is a prerelease. The independent Linux/macOS five-minute user trials remain
pending. The cryptographic implementation has not had an independent audit.
Windows includes the SDK client only; there is no Windows daemon or hosted service.
Google Cloud Storage is incompatible with the current S3 backend's required write
preconditions. No crates.io or PyPI publication is included.

The [verification record](https://github.com/tarnover/bloblocker/blob/v0.1.0-rc.1/spec/VERIFICATION.md)
records test scope. The [benchmarks](https://github.com/tarnover/bloblocker/blob/v0.1.0-rc.1/spec/PERFORMANCE.md)
include all validated samples and an earlier incomplete DigitalOcean recovery run.

Private vulnerability reports: security@thirdkey.ai.
