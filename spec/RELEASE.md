# blob.locker 0.1.0 release candidate

Encrypted local or S3-compatible storage for coding agents. One CLI and daemon,
five MCP tools, and a typed Python SDK share versioned files and task checkpoints.

- Client-side encryption of content and metadata, with recovery from a 24-word phrase.
- Scoped agent tokens, conditional writes, local rollback detection and retention controls.
- Checkpoints that pin exact artifact revisions and capture worktree, branch and HEAD.
- Bundled workflow skills for Claude Code, Codex and OpenCode, plus lossless Markdown import/export.
- Batched remote initialization and artifact validation with bounded concurrency.
- Linux/macOS CLI archives and Python wheels, with a Cosign-signed checksum manifest.

See [verification](VERIFICATION.md) for tested platforms and remaining release
checks, [performance](PERFORMANCE.md) for measured timings, and
[signed releases](SIGNED-RELEASES.md) for installation and verification.
Windows has an SDK client, not a daemon. No hosted service is included.

Private vulnerability reports: security@thirdkey.ai.
