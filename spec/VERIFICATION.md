# MVP verification — updated 2026-12-18

Current runtime checkpoint: `091707e`; signed native release checkpoint: `fb7efd5`; initial runtime checkpoint: `c62e3d0`. Local checks use Rust 1.100.1 on Linux x86_64. The dated follow-ups below preserve earlier results and distinguish them from current checks. These are executed checks, not a claim that all M0–M8 release gates are complete.

| Check | Result |
|---|---|
| Workspace fmt and Clippy, all targets, warnings denied | Pass |
| Workspace Rust tests | 36 passed at `091707e` on Linux and macOS; two default-ignored entries exercised separately as described below |
| Dependency checks | `cargo deny check` passes advisories/licenses/bans/sources; `cargo audit` reports zero advisories across 381 packages; no waivers |
| Local backend, memory backend and rejecting a backend that ignores CAS | Pass |
| Cross-process local CAS | Pass, four processes produce exactly 800 increments |
| Concurrent version writes | Pass, two engines produce 200 consecutive versions; eight callers of one engine produce 80 |
| S3 conformance: RustFS 1.0.7 | Pass, including 1,001-key pagination and 800 concurrent CAS increments (68.24 s) |
| S3 conformance: actual MinIO | Pass, official source commit `7aac2a2c5b7c` (3.40 s; repeated at 3.68 s with portable release acceptance) |
| Live AWS S3 / Cloudflare R2 | Conformance passes on both; optimized CLI/MCP/recovery acceptance passes at `091707e`, including initialization under 10 seconds |
| Performance comparison | Three paired trials per local/AWS/R2 backend pass in both the [initial report](PERFORMANCE.md) and [artifact batching follow-up](ARTIFACT-PERFORMANCE.md); exact builds, all samples and successful bucket cleanup are recorded |
| Installed optimized portable CLI/daemon/stdio MCP | Full local and MinIO flows pass |
| Linux native keyring | Pass in private D-Bus/GNOME Keyring session: keyring mode, no plaintext key file, daemon restart and decryption |
| Official MCP Inspector 2.19.0, Node 26.12.1 | Lists exactly five tools; put/get round-trip passes |
| Installed Claude Code and Codex CLIs | Recognize generated registrations using temporary config/overrides; no real model call or user config modification |
| Python manylinux_2_28 x86_64 wheel | Installed into clean venv; both SDK tests pass against installed portable CLI |
| Fresh Debian Bookworm container | Offline archive installation, complete CLI/MCP flow and Python wheel import pass |
| Fresh Ubuntu 24.04 container | Archive installation, complete CLI/MCP flow and Python wheel import pass |
| Linux release ELF dependencies | Both architectures require glibc no newer than 2.28; libc/libm/pthread/dl are the only system libraries required |
| Release tools | Fourteen tests pass: offline/HTTPS installs, checksum failures, interrupted-copy preservation, active-daemon upgrades, upload ordering, draft retention, dirty-tree/overwrite refusal and manifest validation |
| Remote workflows | GitHub CI run 50386023948 passes at `091707e` on Linux/macOS, MinIO and RustFS; earlier Forgejo CI run 10, native Linux release run 9 and runner preflight run 11 also pass |
| Signed GitHub validation | Run 50379328942 passes at `fb7efd5`: native CLI acceptance on four targets, four wheel builds/imports, real Cosign signing and negative checks; downloaded signature and all 15 payload hashes independently verified |
| Initial Windows MSVC SDK cross-check | Pass at initial implementation; no Windows daemon or runtime validation |
| cargo-dist 0.34.0 plan | Pass, 11 planned artifacts; Forgejo installers/publication use the supplied scripts |

The two default-ignored Rust entries are the separately executed S3 test and a process-worker helper invoked by the parent CAS test. The real-process flow verifies phrase recovery into a fresh device home, scopes/revocation, all five MCP tools, checkpoint history, conflicts, range/paginated reads, binary transfer, symlink escape rejection, TTL, restore/delete, Markdown round-trips, configuration backups and idempotence. It scans stored bytes, decoded base64/hex views, audit records and captured stderr under `RUST_LOG=trace` for plaintext canaries and token leakage.

## Built artifacts

The table below describes GitHub validation run [50379328942](https://github.com/tarnover/bloblocker/actions/runs/50379328942) at `fb7efd5`. Its release manifest records the exact artifact hashes. Older local artifacts live in ignored `dist/`; `spec/RELEASE-CHECKSUMS.txt` records the earlier private Forgejo candidate and is not the manifest for this GitHub build. Every CLI archive also has its own checksum sidecar. The archives contain the CLI, licenses, documentation, installers and sample app.

| Artifact | Build / runtime status |
|---|---|
| Linux x86_64 CLI archive | glibc 2.28 baseline; native installation and complete CLI/MCP/recovery acceptance pass |
| Linux ARM64 CLI archive | glibc 2.28 baseline; native installation and complete CLI/MCP/recovery acceptance pass |
| macOS x86_64 CLI archive | Native build, installation and complete CLI/MCP/recovery acceptance pass |
| macOS ARM64 CLI archive | Native build, installation and complete CLI/MCP/recovery acceptance pass |
| Linux x86_64 / ARM64 Python wheels | Both build and import on their native runners; Linux x86_64 quality job also passes SDK integration tests |
| macOS universal2 Python wheel | Build and native Intel import pass; macOS ARM quality job separately passes SDK integration tests from source |
| Windows x86_64 Python wheel | Native build and import pass; no Windows daemon |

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

- Complete the native macOS Keychain check; current automated CLI acceptance uses disposable file keys. The universal2 release wheel has been imported on Intel; importing that exact wheel on ARM is still unverified.
- Complete acceptance and publish a reviewed signed GitHub candidate. The older private Forgejo `v0.1.0-rc.1` draft remains separate. No release, crates.io package or PyPI package is publicly published yet.
- Conduct and record the two independent Linux/macOS five-minute human trials with real agent clients. No timings or live cross-model results have been invented.

## MCP environment regression follow-up

The original vendor CLI check used transient overrides and did not prove the generated `BLOB_HOME` value had the required string type. A real launch revealed a platform-tagged map instead. The regression check reproduced that failure with the old binary. The correction serializes a validated UTF-8 string and preserves the existing locker and token.

The user's malformed field was repaired after making a private backup; all other config values were checked unchanged. The installed Codex CLI then loaded the actual file successfully without overrides, and the registered server initialized against the running locker and listed all five tools without reading or modifying stored content. This is configuration/protocol validation, not a completed live cross-model trial.

The corrected portable x86_64 binary passes the complete end-to-end flow, including repair of an existing malformed entry, exact string environment values in TOML/JSON/printed registration, preserved settings/backups and repeat-registration idempotence. Both installed vendor CLIs pass the strengthened registration harness; their real config files remain byte-for-byte unchanged. Formatting and CLI Clippy checks pass. Both Linux architectures were rebuilt with the glibc 2.28 baseline and their archive hashes refreshed; native ARM64 execution is still pending.

## Recovery display regression follow-up

The old binary failed the new terminal alignment check: it printed all 24 words on one line between fixed-width borders. The corrected formatter passes two unit tests covering aligned borders, maximum-length words and unchanged word order at widths from 12 to 120 columns. CLI formatting and Clippy checks pass. The new terminal-width dependency passes `cargo deny check` and `cargo audit` across 381 packages without exceptions.

Both portable Linux binaries were rebuilt. The x86_64 binary passes real pseudo-terminal checks at 24, 40 and 80 columns, plus redirected output, using disposable lockers. Each displayed phrase matches the corresponding stored phrase; no phrase is logged. The complete end-to-end flow, including JSON initialization and second-device recovery, also passes. Native ARM64 execution remains pending. The same terminal checks now run automatically from `demo/e2e.py` and can be run alone with `BLOB_BINARY=/path/to/blob python3 demo/terminal.py`.

## User-reported live handoff

The owner supplied CLI output from a real Linux Claude Code → Codex run against source revision `6f59fa7`. The `auth-review` history shows version 1 written by `claude-code` with status `in_progress`, followed by version 2 written by `codex` with status `done` and no remaining steps. Both the original findings and final report exist, retain their respective author identities, and are referenced by the completed checkpoint. The owner also retrieved the final report through the CLI.

This provides evidence of one successful live cross-agent handoff. It does not establish two independent users, a clean macOS run, or a measured five-minute setup. The supplied private report and recovery phrase are not included in the repository.

## Remote acceptance and draft candidate — 2026-12-17

[Forgejo CI run 10](https://git.dx.pe/Tarnover/blob/actions/runs/10) passes all four jobs at `548a379`: Rust checks, dependency policy, actual MinIO and RustFS. The Rust job also passes native Linux Secret Service, terminal/CLI/MCP acceptance, official MCP Inspector and both Python SDK tests. The RustFS job needed a network-namespace correction for the container runner. The concurrency workload now respects the specified bounded-retry Conflict result, retains the 200-version assertion and verifies 100 versions per writer; all core tests and 20 repeated two-engine runs passed locally before the remote run.

[Native Linux release run 9](https://git.dx.pe/Tarnover/blob/actions/runs/9) passes at `5ac1b3f`, including optimized CLI acceptance, 12 release-tool tests and both SDK tests. Its Linux archive and wheel were downloaded from the run artifact. The archive checksum matches, its installed CLI runs successfully, and the binary requires glibc no newer than 2.28. The only change between this build and `548a379` is the read-only runner-preflight workflow.

[Runner preflight run 11](https://git.dx.pe/Tarnover/blob/actions/runs/11) confirms the additional host runner is Linux x86_64, with no Rust tools or macOS `security` utility available. No macOS or ARM64 execution is inferred from it.

The [v0.1.0-rc.1 draft candidate](https://git.dx.pe/Tarnover/blob/releases/tag/v0.1.0-rc.1) is pinned to `548a379`. All nine uploaded assets were checked against the intended filenames and sizes: the runner-built Linux x86_64 archive and wheel, the existing ARM64/Linux and macOS SDK cross-builds, archive sidecars, the versioned installer and SHA256SUMS. The authenticated hosted installer successfully downloaded, checksum-verified and installed the candidate into a disposable prefix. The release notes explicitly retain the native-platform and two-user timing gates; the draft is not a published release. The checked-in checksum manifest records these candidate bytes.

## Rclone comparison — 2026-12-17

Three independent disposable MinIO trials compared the installed Linux release candidate with official rclone v1.76.1 plus Markdown/JSON checkpoint conventions. Both passed the sequential handoff, fresh-state recovery, ciphertext canary scan, and modified-ciphertext rejection. Blob rejected stale conditional writes and invalid checkpoint references; rclone preserved both independent edits as conflict copies and retained all revisions when every edit was published with a unique backup directory. Blob's existing-device replay protection was also exercised. The [comparison report](comparisons/rclone.md) records the exact method, permission and rollback limits, machine timings, and [sanitized raw observations](comparisons/rclone-results.json). The harness uses scripted actors and is not a human usability or model-compliance trial. Its syntax/static checks and the prototype skill validator pass. No production code or release artifact changed.

## Google Drive comparison — 2026-12-17

The [Drive snapshot comparison](comparisons/drive.md) completed three repeats of three workloads for both Blob's stopped local store and rclone crypt, using the same real Drive connection and rclone transport. All 18 runs passed downloaded ciphertext, recovered plaintext, and checkpoint field checks. Rclone's median total times were 10.09 / 23.42 / 11.50 seconds versus Blob's 41.76 / 84.36 / 38.19 seconds for a four-file handoff, 32 small files, and an 8 MiB artifact. This is snapshot backup and recovery, not a native Blob Drive backend or concurrent live storage test.

Final cleanup made the original harness exit nonzero: duplicate daemon stops were unnecessary, and the connection's restricted authorization rejected folder removal. A follow-up trashed every benchmark data file and verified that only empty directories and the ownership marker remain. No disposable daemon remains; the original backup configuration is unchanged. The corrected harness records partial cleanup and avoids duplicate stops; syntax and static checks pass. The report and raw results distinguish the executed harness from those later cleanup corrections. The remaining test folder needs removal through Drive's UI. Production code and release artifacts are unchanged.

## Installation, agent skills and pinned handoffs — 2026-12-17

Both installers now stage the replacement executable in its destination directory
and rename it into place. An injected failing copy reproduced corruption of the
previous installation before the fix; the corrected installers preserve it and
remove their staging files. Fourteen release-tool checks pass, including offline
and local-HTTPS upgrades while a disposable real Blob daemon is running. A fresh
temporary archive of the updated Linux development binary also passes those
checks and contains the quickstart, storage matrix and bundled skill. The existing
draft release assets and checksum manifest were not replaced.

`blob connect claude-code --skill` and `blob connect codex --skill` install the
embedded workflow in the documented personal skill locations. The installed
vendor CLIs recognize the generated MCP registrations. Tests cover default and
explicit skill directories, isolated client homes, idempotence, backup of a
customized skill, and rejection of ambiguous alternate-config installation. Real
user configurations and skill files remain unchanged. The skill validator passes;
this checks installation and protocol compatibility, not a new model-compliance
or human usability trial.

The old binary fails the new regression that requires a checkpoint's evidence to
stay on its original revision after another writer edits the artifact. The updated
daemon passes the full local and actual MinIO CLI/MCP flows, including automatic
version pinning, explicit older references, matching size/hash/author metadata,
legacy unversioned checkpoint reads, stale checkpoint conflicts, restricted
readers, and pruned references without substitution of newer content. MinIO S3
conformance also passes (3.59 s). Pinning preserves the reference, not indefinite
retention of the content.

Workspace formatting, all-target Clippy with warnings denied, all 23 Rust tests,
the two installed Python SDK tests, shell/Python syntax checks and Python static
checks pass. No new dependencies were introduced. Native macOS/ARM64 checks, live
AWS/R2 trials, independent timed user trials and release publication remain the
gates listed above.

## Owner-reported AWS S3 and Cloudflare R2 tests — 2026-12-18

The project owner confirmed that live testing passed on both AWS S3 and
Cloudflare R2. This updates the earlier pending-provider entries. These results
are owner-reported; the test commands, logs, and exact build revisions were not
supplied for this record. Automated local MinIO and RustFS evidence remains
recorded separately above.

## Executed AWS/R2 acceptance and performance — 2026-12-18

Directly executed backend conformance passes on AWS S3 in us-west-2 (388.80 s)
and Cloudflare R2 (572.57 s), including pagination and concurrent conditional
writes. These conformance runs used the earlier revisions identified in the
[sanitized results](performance-results.json); the S3 backend itself is unchanged
by the performance commit.

The optimized Linux release at `fb7efd5` passes the complete CLI/MCP/recovery
acceptance on both providers. Measured initialization in those acceptance runs
is 4.18 s on AWS and 5.79 s on R2, below the 10 s gate. Each run used a newly
created disposable bucket; all objects and both buckets were deleted afterward.
The baseline release passed AWS acceptance at 9.92 s initialization. Its R2
functional checks passed, but 14.75 s initialization failed the latency gate.
Earlier debug-build latency failures remain visible in the raw record.

Three alternating paired trials per backend compare `ebfe5b8` with `fb7efd5`.
Median initialization falls from 9.90 to 4.17 s on AWS and 15.66 to 5.68 s on R2.
Discovery falls from 4.68 to 1.43 s and 5.77 to 1.50 s; named resume falls from
1.48 to 0.78 s and 1.85 to 1.07 s. The first AWS write is 3.4% slower in this run.
The [performance report](PERFORMANCE.md) preserves every operation, all samples,
binary hashes, build differences and measurement limits. These scripted tests
do not fill the independent human-trial gate.

The Linux GitHub quality job at `fb7efd5` passes all 31 Rust tests, formatting,
all-target Clippy, CLI acceptance, Linux keyring, MCP Inspector and both Python
SDK tests. Dependency checks, actual MinIO and RustFS also pass. Local optimized
CLI acceptance and the two SDK tests pass again. New regression coverage verifies
recoverable batched initialization, publication conflicts, fresh namespace policy
and authenticated keyrings, same-head checkpoint reads, fragmented IPC frames
across timer ticks, and revocation during an incomplete frame.

## Native GitHub release and signing — 2026-12-18

[Signed release run 50379328942](https://github.com/tarnover/bloblocker/actions/runs/50379328942)
passes at `fb7efd5`. Linux and macOS x86_64/ARM64 archives all pass native
installation and CLI/MCP/recovery acceptance. Linux x86_64/ARM64, macOS universal2
and Windows x86_64 wheels build and import on their builder platforms. The macOS
ARM quality job also passes the two SDK integration tests from source; this is
distinct from importing the universal2 release wheel on Intel.

An earlier ARM macOS acceptance failure exposed cancellation of a partially read
IPC frame when the periodic token-check timer fired. The frame future now remains
alive across timer ticks, and the native run plus focused fragmentation/revocation
tests pass. Revocation checks and frame-size limits remain in place.

The signing job verifies the real Sigstore bundle, rejects a modified manifest
and wrong workflow identity, then uploads `signed-release`. After independent
download, Cosign 3.1.5 verifies the exact main-branch workflow identity and GitHub
Actions issuer; all 15 manifest payloads match their hashes. The signed
`release.json` pins `fb7efd5` and the run URL. The manifest fingerprint is recorded
in [signed releases](SIGNED-RELEASES.md#executed-validation--2026-12-18).
This manual run creates no public release or tag and does not replace the older
private Forgejo candidate.

## Batched artifact validation and concurrent observations — 2026-12-18

[GitHub CI run 50386023948](https://github.com/tarnover/bloblocker/actions/runs/50386023948)
passes at `091707e`: formatting, all-target Clippy with warnings denied, 36 Rust
tests on both Linux and macOS, CLI/MCP acceptance, both SDK tests, dependency
checks, and MinIO/RustFS conformance. Linux also passes its native keyring and MCP
Inspector checks. Local optimized CLI/MCP acceptance and both SDK tests pass.

Five new core tests verify grouped fresh metadata, at most eight concurrent head
reads, exact result order, authenticated keyrings, missing and retained versions,
expiry/deletion, delayed same-object replies, lock-registry reclamation, real
rollback detection, cached listing and an independent SQLite writer. The full
CLI/MCP flow now checks mixed permissions, duplicate references, descriptions and
missing pinned versions in one batch. The SQLite regression reproduced the old
deferred-transaction failure; reserving the observation write before reading its
version floor fixes the failure while retaining the atomic comparison/update.
The original concurrent MCP fixture workload also passes after the fix.

Three alternating paired trials on each of local storage, AWS S3 and Cloudflare
R2 compare `fb7efd5` with `091707e`. All 18 trials pass 1/10/100-reference checks,
version pins after later edits, and recovery. For 100 artifacts, median checkpoint
time falls from 32.10 to 2.95 s on AWS and 37.21 to 4.25 s on R2; resume falls
from 31.95 to 2.77 s and 34.29 to 3.28 s. Local medians fall from 16.3 to 3.4 ms
and 17.3 to 4.1 ms. The one-artifact R2 checkpoint is 2.8% slower in this run.
The [report](ARTIFACT-PERFORMANCE.md) and
[raw samples](artifact-performance-results.json) preserve the methodology,
per-operation results, exact hashes and limits.

The complete optimized CLI/MCP/recovery acceptance flow passes on both cloud
providers at `091707e`, including mixed-permission batch cases. Initialization
takes 4.06 s on AWS and 4.43 s on R2. All objects and both disposable buckets were
deleted successfully. These binaries are local optimized builds; the signed
native artifacts described above remain pinned to `fb7efd5`.
