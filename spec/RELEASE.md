# blob.locker 0.1.0 release candidate

Encrypted local or S3-compatible storage for agents, with versioned objects, scoped tokens, a local daemon, five MCP tools, portable task checkpoints, lossless Markdown import/export, and a typed Python SDK.

This candidate removes the initial dependency maintenance advisories using maintained time, keyring and AWS SDK libraries. The encrypted storage format and existing recovery phrases remain compatible. Native Linux keyring storage, actual MinIO, RustFS, MCP Inspector, recovery and concurrent writes have been exercised.

MCP registration writes `BLOB_HOME` as a string for every client. Re-running `blob connect` repairs the malformed environment entry produced by earlier builds without reinitializing the locker. Isolated Claude configuration directories are respected when checking and backing up registrations.

Recovery phrases wrap into aligned, bordered rows that fit the terminal, up to 60 columns wide. Word order and JSON output are preserved.

Agent skills can be installed with `blob connect claude-code --skill` or `blob connect codex --skill`. Checkpoints pin artifact references to the saved revision, so later edits do not silently change the evidence for a handoff.

Remote initialization batches the default namespace keys and publishes their index conditionally. Reads overlap independent metadata requests, checkpoint discovery scans up to eight namespaces concurrently, and named resumes reuse the authenticated head that selected the checkpoint content. Fresh policy checks and rollback detection remain in place. Interrupted setup retains a recoverable empty index. The IPC reader also preserves partial messages across token checks, preventing sporadic disconnects during binary transfers.

Checkpoint and resume calls now validate multiple artifacts in batches, sharing fresh namespace metadata within each request and fetching up to eight heads concurrently. Observation locks order reads per object, so unrelated objects can proceed independently while delayed responses and replayed versions remain distinguishable. Uncached listing heads also load concurrently. Permissions, artifact order, duplicate references, pinned revisions, missing-version behavior and conditional writes are preserved.

The GitHub release workflow builds and exercises CLI archives on Linux and macOS, for both x86_64 and ARM64. It also builds Linux, macOS universal2 and Windows Python wheels. Quality checks must pass before the workflow signs the complete checksum manifest using Cosign and GitHub's identity provider. Version tags create a draft release for review. The signed installer verifies the exact version-tag identity, manifest and archive before replacing an installed binary. See [signature verification and installation](SIGNED-RELEASES.md).

Native macOS Keychain checks and the two-person five-minute usability trial remain separate acceptance gates. Windows has a Python IPC client, not a Blob daemon. See [verification](VERIFICATION.md) for executed results, measured limits and outstanding gates; a successful build is not a completed human usability trial.

Private vulnerability reports: security@thirdkey.ai.
