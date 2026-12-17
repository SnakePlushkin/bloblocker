# Implementation decisions

The supplied MVP spec is the product contract. User authorization to build it covers implementation and acceptance tests; no additional skill approval gate is introduced.

## Dependencies (verified against crates.io, 2026-12-16)

All direct dependencies are exact-pinned in Cargo.toml; Cargo.lock pins transitives. The 0.10 XChaCha / SHA-2, 0.12 HKDF/HMAC, 0.5 Argon2 family is retained as a compatible stable set. X-Wing 0.1.1 uses its own current RustCrypto dependencies and implements draft revision 06. No custom cryptographic primitives.

- `x-wing`: registry stable `0.1.1`
- `bip39`: registry stable `3.0.0`
- `pyo3`: registry stable `0.30.1`
- `rmcp`: registry stable `3.15.0`
- `chacha20poly1305`: registry stable `0.11.0`
- `tokio`: registry stable `1.54.2`
- `serde`: registry stable `1.0.230`
- `serde_json`: registry stable `1.0.157`
- `schemars`: registry stable `1.2.3`
- `thiserror`: registry stable `2.0.21`
- `clap`: registry stable `4.6.10`
- `getrandom`: registry stable `0.4.4`
- `rand_core`: registry stable `0.10.1`
- `hkdf`: registry stable `0.13.0`
- `hmac`: registry stable `0.13.0`
- `sha2`: registry stable `0.11.3`
- `zeroize`: registry stable `1.9.2`
- `secrecy`: registry stable `0.10.3`
- `subtle`: registry stable `2.6.1`
- `argon2`: registry stable `0.6.0`
- `object_store`: registry stable `0.14.3`
- `rusqlite`: registry stable `0.44.0`
- `fs4`: registry stable `1.1.1`
- `async-trait`: registry stable `0.1.92`
- `bytes`: registry stable `1.12.2`
- `ciborium`: registry stable `0.2.2`
- `humantime`: registry stable `2.4.0`
- `data-encoding`: registry stable `2.11.1`
- `keyring`: registry stable `4.2.0`
- `yaml_serde`: registry stable `0.10.7`
- `chrono`: registry stable `0.4.46`
- `base64`: registry stable `0.23.1`
- `hex`: registry stable `0.4.3`
- `tempfile`: registry stable `3.27.0`
- `proptest`: registry stable `1.12.0`
- `toml`: registry stable `1.2.3+spec-1.1.0`
- `directories`: registry stable `6.0.0`
- `interprocess`: registry stable `2.4.11`
- `anyhow`: registry stable `1.0.105`
- `tracing`: registry stable `0.1.45`
- `tracing-subscriber`: registry stable `0.3.24`
- `insta`: registry stable `1.49.0`
- `assert_cmd`: registry stable `2.2.2`
- `testcontainers`: registry stable `0.29.2`
- `maturin`: registry stable `1.16.0`
- `rpassword`: registry stable `7.5.5`

## Scope and verification

Binary: `blob`; crate names `blob-*` (crypto name available at initial check; no crates published). Linux and macOS are release targets. Actual publication, cross-platform release jobs, and the two-person usability trial require external execution; local test success is not that evidence.

## Format clarifications

- Head `current` and each historical entry include the full VersionMeta. Section 8.7 prose requires full metadata but its abbreviated field listing omits name/tags/TTL; full metadata is necessary for content-free listing.
- Deterministic CBOR uses RFC 8949 core deterministic ordering by encoded key bytes, recursively.
- Audit records omit plaintext namespace paths and names (stricter than section 10.3, consistent with sections 0/3).
- Local CAS uses standard-library advisory file locks, available in the tested Rust toolchain (1.100.1).

## Implemented MVP checkpoint

The local workflow is implemented end to end: suite-1 crypto and binary format, local/memory/S3 backends, the versioned object engine, SQLite rollback memory, scoped credentials, lockerd, CLI, five rmcp tools, checkpoints, lossless Markdown import/export, and the PyO3 IPC SDK. All ten proposed crate names returned 404 (available) from crates.io on 2026-12-16; no packages were published.

The current implementation is a working pre-release MVP, **not completion of every M0–M8 release acceptance gate**. The original document is retained in spec/MVP.md. Milestones were developed in dependency order; full Ubuntu/macOS CI and human acceptance cannot be certified from this Linux workstation.

### Verified locally

- fmt and Clippy across the workspace/all targets with warnings denied.
- Rust unit/integration/property tests: deterministic recovery, X-Wing wrapping, chunk boundaries and random sizes up to 2 MiB, per-byte tampering, range reconstruction, checked-in deterministic vectors, TTL/deletion/restore, rollback replay, scope matrix and revocation.
- Memory and local backend conformance, 1,001-key pagination, 16 tasks × 50 CAS increments; four separate local processes × 200 CAS increments.
- Two engines produced 200 consecutive versions. Eight concurrent callers of one engine produced 80 versions without false rollback errors.
- A fake backend ignoring If-Match is rejected by the capability probe.
- Full real-process CLI/daemon/stdio-MCP cross-agent demo, including ranges, truncation, symlink escape rejection, config backups/idempotence, recovery into a fresh home, author history, and ciphertext/audit canaries.
- S3 conformance and the same end-to-end flow against disposable RustFS 1.0.7 and actual MinIO built from official source commit `7aac2a2c5b7c`, including second-device recovery and raw-object canary checks. Retired/denied MinIO binary downloads were avoided by building the pinned Go module.
- Linux abi3 Python wheel installed into a clean virtual environment; both SDK tests passed. The Windows named-pipe SDK cross-check passed; no Windows daemon is implemented.
- cargo-dist 0.34.0 validated a plan with 11 artifacts. Hosted installer generation requires a release host. Enabling installers without one triggered an upstream cargo-dist panic, so hosted installers stay disabled. A checksum-verifying local archive installer is supplied instead.

### Remaining release gates

- Dependency maintenance advisories were removed in the release follow-up below; cargo-deny and cargo-audit now pass.
- Run the registered Forgejo CI runners and native macOS build, keychain and SDK tests. Linux archives and manylinux wheels for x86_64/ARM64 and the macOS universal2 wheel are built locally. Linux x86_64 runtime, actual MinIO, native Linux keyring and MCP Inspector pass. Both installed Claude Code and Codex CLIs recognize generated registration using isolated configuration; no paid model call was made. ARM64/macOS native execution, the optional Windows wheel/runtime and live AWS/R2 trials remain unverified.
- Publish prebuilt installers/packages on the existing repository host. The owner supplied security@thirdkey.ai as the private disclosure contact. This checkout's remote is a private Forgejo/Gitea-style host, not a GitHub release destination.
- Have two new users complete the README demo on clean Linux and macOS machines in under five minutes and record real timings. The scripted test is not a substitute for those observations.

### Explicit implementation choices

- Tokio Unix sockets serve Linux/macOS. Python's Windows client uses a named pipe; native Windows daemon support remains deferred as allowed for the MVP's non-blocking Windows target.
- CLI source reads and admin import/export use explicit local paths. MCP source/save_to paths are constrained to its working directory plus configured roots. Existing symlinks that escape a root are rejected. Export rejects traversal and sidecar collisions.
- Retained tombstone heads preserve monotonic version numbers after data purge. They and their empty current-version file remain; old content is purged after 30 days. GC gives unreferenced version files a one-hour grace period so an in-flight writer cannot lose its newly uploaded data. The purge interval is fixed at the specified default in this MVP.
- Namespace keyrings and index IDs follow the byte-string CBOR representation. Head entries carry full metadata to support listing without reading version content. Range reads fetch headers and selected chunks and validate stored object length through backend metadata.
- Revocation is checked before every request; idle sessions close on a 250 ms timer. Audit records identify token IDs and operations without names/content. There is no application trace subscriber that could dump request bodies.
- Sources use the stable toolchain tested here, Rust 1.100.1; rust-version is 1.100. Dependency versions are exact-pinned; unused suggested dependencies were omitted. The initial futures-util upgrade removed the pin-utils maintenance advisory; the S3 migration later removed the direct futures-util dependency.
- Standard Clippy warnings are denied. The broad pedantic lint group is not enabled; conversions at binary-format boundaries are checked by bounds validation and tests. CLI coverage is end-to-end assertions rather than insta golden snapshots. The MCP stdio acceptance harness is a scripted JSON-RPC client rather than an rmcp client, to also test wire compatibility independently.
- The doctor command verifies format, key availability, backend access and optional CAS support. It reports local UTC but does not claim to measure remote clock skew.
- Release follow-up Linux artifacts target glibc 2.28 with Zig; the earlier host-specific wheel was replaced. No hosted service, semantic search, external model calls, key rotation or other deferred feature was added.

## Initial dependency advisory assessment — 2026-12-16 (superseded)

Cargo audit reports **zero known vulnerabilities** and five maintenance warnings. Cargo deny passes license, source and ban checks, but fails its unmaintained-advisory gate. These are informational maintenance advisories with no patched versions, not discovered exploitable vulnerabilities. No waiver or risk acceptance was entered.

| Advisory | Resolved package | Dependency path / disposition |
|---|---|---|
| [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543) | chrono 0.4.46 | Direct clock/date handling, and transitive through required object_store/rmcp/schemars. Migrating direct code alone cannot remove it. Await compatible parent updates or an owner-approved replacement plan. |
| [RUSTSEC-2026-0542](https://rustsec.org/advisories/RUSTSEC-2026-0542) | humantime 2.4.0 | The spec explicitly selected it for TTLs. A maintained duration parser is a follow-up migration. |
| [RUSTSEC-2026-0371](https://rustsec.org/advisories/RUSTSEC-2026-0371) | zbus_names 4.3.5 | keyring → zbus-secret-service-keyring-store → zbus; parent stack needs migration. |
| [RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370) | zvariant 5.15.1 | Same Linux OS-keyring stack; functionality moved into zbus 6. |
| [RUSTSEC-2026-0372](https://rustsec.org/advisories/RUSTSEC-2026-0372) | zvariant_derive 5.15.1 | Same Linux OS-keyring stack. |

The dependency alert skill was used for the read-only path/advisory assessment. The initial pin-utils warning was eliminated by selecting the current direct futures-util release during this greenfield implementation. No vulnerable dependency patch or external alert dismissal was performed. The Apache-2.0 WITH LLVM-exception license used by PyO3's target-lexicon build dependency was added to the explicit license list.

Client config references checked: [Codex MCP](https://developers.openai.com/codex/mcp/), [Claude Code MCP](https://code.claude.com/docs/en/mcp), [Cursor-compatible MCP config](https://cursor.com/docs/context/mcp), [Claude Desktop path in the official MCP SDK](https://py.sdk.modelcontextprotocol.io/api/mcp/cli/claude/). X-Wing's crate README identifies draft revision 06.

Assessment inventory: `Cargo.lock` SHA-256 `cc7c4550c320a5282ea8c748f33db6c382cf8a56f69a21ad2e0dd4ab72c68d5a`. At assessment this was the newly authored, uncommitted MVP checkout; no deployed artifact was assessed.

The implementation was subsequently committed as `a94602c`. The optimized archive was installed and passed the complete local and S3 acceptance flows, including raw and base64/hex-decoded canary scans with trace logging requested. The optimized Python wheel passed both SDK tests against that installed binary. [VERIFICATION.md](spec/VERIFICATION.md) records the checks and artifact hashes.

## Release follow-up — maintained dependencies

After the owner requested the remaining work, all five unmaintained packages were removed from Cargo.lock without exceptions or advisory waivers. `cargo deny check` now passes advisories, licenses, bans and sources; `cargo audit` reports no advisories across 380 resolved packages.

- S3 now uses official `aws-sdk-s3` 1.166.0 and `aws-config` 1.15.0 instead of object_store. Conditional writes, ETags, ranged reads and AWS credential providers remain; listing uses native continuation tokens rather than loading the full listing for each page.
- Timestamp handling uses `time` 0.3.55. TTL parsing uses `fundu` 2.1.1 with the prior duration aliases and month/year multipliers. A regression test checks duration values, overflow rejection and UTC millisecond serialization.
- rmcp default features are disabled; the actual server/stdio/macros features remain, removing its unused chrono support.
- Key storage uses `keyring-core` 1.1.0 with explicit platform stores: dbus-secret-service-keyring-store 1.1.0 on Linux, Apple Keychain 1.0.3 on macOS, and Windows native store 1.1.0. Linux D-Bus communications remain encrypted. Existing service/username identifiers are unchanged.
- Native Linux Secret Service was verified in a private D-Bus session and disposable GNOME keyring: no plaintext key file, daemon restart and successful decryption. The desktop keyring was not altered.
- All 21 Rust tests, fmt and Clippy pass, along with the local acceptance flow and RustFS conformance (68.24 seconds) plus S3 acceptance flow. Official MCP Inspector 2.19.0 with Node 26.12.1 discovers all five tools and completes put/get.
- SECURITY.md now publishes the owner-selected security@thirdkey.ai contact.

## Release follow-up — packaging and acceptance

- `cargo-zigbuild` 0.25.0 and Zig 0.17.1 produced Linux x86_64/ARM64 CLI binaries with a maximum required glibc symbol version of 2.28. Maturin 1.16.0 produced both manylinux_2_28 abi3 wheels and a macOS universal2 abi3 wheel. The macOS cross-build emitted an SDK-discovery warning; it is an unvalidated artifact until native import/runtime tests pass.
- The installed x86_64 release passed the complete local and actual MinIO flows, Linux Secret Service restart/recovery, both Python SDK tests, and installation/acceptance in fresh Debian Bookworm and Ubuntu 24.04 containers. Native macOS and ARM64 execution are not inferred from those results.
- Existing Claude Code and Codex CLIs recognized their generated MCP registrations. The harness uses `CLAUDE_CONFIG_DIR`, an explicit TOML file, and transient CLI overrides; user registrations are unchanged. This verifies the M7 listing/config requirement, not a live cross-model usability session.
- Forgejo workflows now match the actual repository host. CI includes RustFS and source-built MinIO; native release jobs retain their artifacts for collection across platforms. GitHub workflows remain available for a future mirror. No registered remote runner execution is claimed.
- The offline and versioned HTTPS installers verify the selected archive bytes before running or copying the CLI, and extract only the executable. The release archive includes the sample app, demo and acceptance instructions. Twelve release-tool tests exercise installation, corruption/missing-checksum rejection, private download headers, dry-run manifests, overwrite refusal, clean-source enforcement and draft preservation on upload failure. ShellCheck checks the release scripts.
- A Forgejo API publisher derives the destination from origin, binds the release to committed HEAD, refuses existing releases, and defaults to a draft. All intended platform artifacts must be collected before publication. It is a host-compatible alternative to cargo-dist's hosted installer generation; cargo-dist's artifact plan remains available, but generated hosted installers are disabled.
- Exact local checks and remaining gates are in `spec/VERIFICATION.md`. Archive/wheel hashes are in `spec/RELEASE-CHECKSUMS.txt` and `dist/SHA256SUMS`; that separate manifest avoids a self-referential archive hash. No release, crate or PyPI package has been published.

## MCP environment configuration follow-up

A real client launch exposed a gap in the original registration check: serializing `OsString` directly wrote `BLOB_HOME` as a platform-tagged map. The client requires string environment values. `blob connect` now converts the path to UTF-8 before any token changes, rejects unrepresentable paths explicitly, and uses the same string for TOML, JSON and CLI registration. Reconnecting replaces an older malformed entry while preserving other settings and saving a backup.

The end-to-end test now starts with the malformed TOML shape and checks its repair, exact string values in TOML/JSON/printed configuration, backups and idempotence. The vendor CLI harness validates the generated environment before applying overrides and checks the parsed value afterward; the previous override-only check could conceal the bug. Claude registration now respects `CLAUDE_CONFIG_DIR` when reading and backing up config, allowing the isolated harness to run when a real user registration exists. It checks repeat-registration idempotence and verifies that real user config files remain byte-for-byte unchanged.

The normative supplied spec is retained as the original design. The maintained-library substitutions above are intentional implementation changes authorized by the request to complete the blocked release work.

## Recovery display follow-up

The initialization display previously put the full phrase on one line between fixed borders. It now reads the output terminal width using `terminal_size`, caps the box at 60 columns, and wraps whole English BIP39 words into padded rows with side borders. Redirected output uses 60 columns. Formatting streams the existing phrase without allocating another phrase string; recovery data and JSON output are unchanged.

Formatter tests check alignment and word order from 12 to 120 columns, including maximum-length words. The CLI acceptance flow also exercises real pseudo-terminals at 24, 40 and 80 columns and redirected output, using disposable lockers and comparing their displayed words with the stored phrase without logging it.

## Remote CI follow-up

The Docker-backed Forgejo runner could not reach RustFS through a port published on the Docker host's loopback interface. The disposable S3 server now shares the current job container's network namespace when that container can be identified; ordinary host execution retains loopback port publication. Startup probes have bounded connection/read timeouts and show the last probe error and disposable server log on failure. Both RustFS and actual MinIO then passed on the remote runner.

The two-engine concurrency test incorrectly assumed every unconditional write must succeed within the engine's retry budget. Section 9.3 explicitly permits Conflict after five retries. The test now retries only that permitted result, with a 30-second deadline per write; other errors still fail immediately. It still requires exactly 200 consecutive versions and additionally requires 100 committed versions from each writer. The eight-client test uses the same bounded helper instead of an unbounded loop. Production write/retry behavior is unchanged.
