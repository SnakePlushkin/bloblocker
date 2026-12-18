# Design decisions

## Architecture

One `blob` executable contains the CLI, local daemon and stdio MCP server.
The Python SDK talks to the same daemon. Linux and macOS use Unix sockets;
the Windows SDK has an IPC client, but there is no Windows daemon.

The daemon owns keys, enforces scoped tokens, encrypts records, and talks to
local or S3-compatible storage. There is no hosted service, semantic search,
remote MCP endpoint, offline synchronization or key rotation in this release.

## Storage and concurrency

- Each write uploads an immutable encrypted version, then conditionally updates
  the object's head. The head selects committed content; losing uploads become
  orphans. An explicit `if_version` mismatch returns a conflict. Unconditional
  writes retry a bounded number of times and can also return a conflict.
- Local conditional writes use advisory file locks, temporary files, fsync and
  atomic rename across processes. S3 uses the official AWS SDK and conditional
  requests. Initialization rejects a backend that ignores those conditions.
- Retained tombstones preserve version numbers after content purge. Garbage
  collection removes old deleted content after 30 days and gives unreferenced
  version files a one-hour grace period for in-flight writes.
- Head entries contain full version metadata, so listing does not fetch content.
  ETag-based head caching avoids unchanged downloads. Rollback memory is local to
  each device; it cannot detect every fork between devices.
- Batch validation shares fresh namespace metadata within one request and reads
  up to eight heads concurrently. Per-object locks order observations; short
  SQLite write transactions keep version-floor comparisons and updates atomic.
  This does not create an atomic snapshot across multiple objects.
- Checkpoints pin artifact versions. Pinning identifies the evidence; it does
  not extend retention or override deletion, expiry or access permissions.

## Keys and access

Suite 1 uses library implementations of X-Wing and XChaCha20-Poly1305. The
[storage format](spec/FORMAT.md) defines derivation labels, encoding and test
vectors. Format or suite changes require a new version and matching vectors.

Master keys use the native OS key store, with a passphrase-encrypted file as the
headless fallback. The service/account identifiers remain stable across upgrades.
Audit records omit plaintext names, paths and content. Revocation is checked on
every request, and idle connections are checked at most 250 ms apart.

MCP file access is restricted to its working directory and configured roots;
symlinks escaping those roots are rejected. CLI import/export uses explicit local
paths. Retrieved content remains untrusted data. See [security](SECURITY.md).

## Dependencies and releases

`Cargo.toml` pins direct dependencies and `Cargo.lock` pins the resolved graph.
The implementation uses `aws-sdk-s3`, `time`, `fundu`, and explicit platform
keyring stores; CI runs `cargo deny check` and `cargo audit` without advisory
waivers. The Rust requirement is recorded in `Cargo.toml`.

Linux release binaries target glibc 2.28. GitHub release builds exercise native
CLI archives and sign their checksum manifest with Cosign. See
[release signing](spec/SIGNED-RELEASES.md), [verification](spec/VERIFICATION.md)
and [acceptance](spec/ACCEPTANCE.md) for the commands and remaining checks.
