# Encrypted snapshot round trips through Google Drive

This follow-up to the [rclone handoff comparison](rclone.md) measures real cloud
uploads and downloads. Both layouts use the same Google Drive connection and
rclone transport. Blob has no native Google Drive backend: its local encrypted
store is stopped, copied as a snapshot, uploaded, downloaded, and recovered.
This is a backup-and-restore comparison, not a live Drive backend or a test of
concurrent access through a mounted filesystem.

Executed 2026-12-17 on Linux x86_64. All **18 layout runs** (three workloads,
three repeats, two layouts) passed ciphertext, recovered plaintext, and checkpoint
field checks. The [raw observations](drive-results.json) retain every timing.

## Results

Median seconds across three repeats. Each total is the median of the per-run
totals, so it need not equal the sum of the independently calculated medians.

| Workload | Layout | Encrypted files | Prepare | Upload | Download | Restore / verify | Total | Total range |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 4 × 4 KiB | Blob snapshot | 22 | 0.124 | 36.51 | 5.30 | 0.125 | **41.76** | 38.12–42.78 |
| 4 × 4 KiB | Rclone crypt | 5 | 0.111 | 6.97 | 2.81 | 0.056 | **10.09** | 9.95–10.89 |
| 32 × 8 KiB | Blob snapshot | 78 | 0.146 | 72.98 | 10.03 | 0.215 | **84.36** | 82.96–94.79 |
| 32 × 8 KiB | Rclone crypt | 33 | 0.110 | 17.95 | 5.17 | 0.060 | **23.42** | 20.84–27.14 |
| 1 × 8 MiB | Blob snapshot | 16 | 0.191 | 27.72 | 8.79 | 0.190 | **38.19** | 29.25–47.00 |
| 1 × 8 MiB | Rclone crypt | 2 | 0.139 | 7.61 | 3.84 | 0.072 | **11.50** | 10.96–12.72 |

The rclone file baseline was faster in all nine paired cases. Blob's median total
time was about 3.3–4.1 times rclone's across these workloads. Cloud command latency
dominated both layouts; local preparation and recovery together stayed below
half a second in each run.

Blob's snapshots contain more files and directories. Extra Drive operations are
a plausible contributor to the difference, but API request counts and server
latency were not instrumented, so this is an inference rather than a measured
breakdown. The larger-artifact result varied substantially between repeats.

| Workload | Blob encrypted bytes | Rclone encrypted bytes |
|---|---:|---:|
| 4 × 4 KiB | 39,538 | 17,313 |
| 32 × 8 KiB | 321,745 | 267,441 |
| 1 × 8 MiB | 8,409,869 | 8,391,101 |

For these Drive backups, rclone crypt was sufficient and faster. Blob's reason
to exist should be the agent workflow: validated checkpoints, version history,
conditional writes, and scoped access. This test does not establish that those
features justify adoption; the earlier functional comparison and real developer
trials address different parts of that question.

## Method

The harness runs three fresh trials of each workload, alternating which layout
runs first:

| Workload | Synthetic artifacts | Checkpoint |
|---|---|---|
| Small handoff | 4 × 4 KiB | Task state and references to all artifacts |
| Many small files | 32 × 8 KiB | Same checkpoint fields |
| Large artifact | 1 × 8 MiB | Same checkpoint fields |

Both layouts receive identical random artifact bytes within each paired case.
Blob writes through a real MCP session and pins checkpoint references to version
1. The rclone baseline encrypts files plus a JSON checkpoint containing paths
and SHA-256 digests. Both are prepared locally before the timed cloud transfer.

Each upload targets a new subdirectory. Each download targets a new empty local
directory. The harness compares every downloaded ciphertext file with its source,
then recovers into fresh local state and checks every artifact's plaintext hash
and the checkpoint's task fields. Recovery material is retained outside Drive;
it is never uploaded or included in the results.

Transport settings are identical: official rclone v1.76.1, four transfers, eight
checkers, `--fast-list`, two high-level retries and three low-level retries.
Each command has a five-minute wall-clock limit. The Blob executable is the
Linux x86_64 0.1.0 release candidate used in the earlier comparison. Exact binary
and harness hashes are recorded in the [raw results](drive-results.json).

## Timing definitions and limits

- **Prepare:** initialize an isolated locker or crypt configuration, write the
  artifacts/checkpoint, encrypt them, and prepare the ciphertext snapshot.
- **Upload:** one `rclone copy` of the ciphertext snapshot into a new Drive path,
  including directory creation and any retries.
- **Download:** one `rclone copy` into an empty local destination, including remote
  listing and any retries.
- **Restore and verify:** recover a fresh Blob home or decrypt through a fresh
  crypt configuration, then check checkpoint fields and artifact hashes.
- **Total:** the sum of those four timed phases. It excludes fixture generation,
  the intermediate ciphertext hash comparison, and final remote cleanup.

These are three observations per workload and layout from one connection. Other
network activity, provider throttling, and provider-side caching were not
controlled. Fresh local destinations ensure downloads cannot reuse local copies;
they do not guarantee cold provider caches. Numbers describe complete command
latency, not pure bandwidth or cryptographic throughput.

The layouts preserve different functionality. Blob includes its indexes,
version records, and checkpoint metadata; the file baseline contains the current
artifact files and one checkpoint. File counts are part of this particular
snapshot workflow, not a comparison of equivalent live storage protocols.

This test does not measure incremental synchronization, edits to existing remote
files, conflict resolution, live multi-device use, S3 performance, human setup
time, or model behavior. In particular, copying a stopped Blob store with rclone
does not establish conditional-write support on Google Drive. See the separate
[functional comparison](rclone.md) for the tested history and conflict behavior.

## Isolation and cleanup

Only generated fixtures are uploaded. The harness copies just the selected Drive
remote's configuration into a private temporary file so token refreshes do not
write to the original backup configuration. Blob homes, recovery phrases, rclone
keys, and plaintext fixtures remain in private temporary local directories.
The uploaded Blob snapshot excludes local advisory lock files.

The remote folder has a random `blob-performance-temp-` name and an ownership
marker. Cleanup checks both before attempting to trash test data. It does not
empty the account's Trash or modify existing backups. Cleanup status and the
original configuration's byte-equality check are retained in the sanitized results.

**Cleanup limitation:** the measured run passed all data checks but exited
nonzero during final cleanup. It tried stopping daemons that had already stopped,
and Drive rejected parent-folder removal with HTTP 403 `appNotAuthorizedToChild`
under the existing `drive.file` authorization. A follow-up verified ownership and
successfully trashed all benchmark files. Drive still rejected removal of part of
the empty directory tree, including a subsequent attempt to delete only that
owned test tree. Empty directories and `comparison-owner.json` remain for manual
removal in Drive. No test daemon remains, and the original configuration stayed
byte-for-byte unchanged throughout the run and cleanup attempts.

The checked-in harness avoids duplicate daemon stops, captures its source hash
at startup, and records partial cleanup explicitly. It trashes files individually
before attempting empty-directory removal. The measured phases were not rerun
after these bookkeeping and cleanup corrections; the results retain both the
executed and published harness hashes. Syntax and static checks pass. The
existing restricted authorization still prevents a claim of complete automatic
folder cleanup.

## Reproduce

Requires Python 3.11+, Blob, rclone, and a working Google Drive remote configured
in an rclone configuration file. The remote must have `type = drive`; this harness
does not use or change an existing crypt backup remote.

```sh
python3 demo/compare_drive.py \
  --blob /absolute/path/to/blob \
  --rclone /absolute/path/to/rclone \
  --drive-config /absolute/path/to/rclone.conf \
  --drive-remote your-drive-remote \
  --runs 3 --output /tmp/blob-drive-results.json
```

This explicitly creates and later trashes one temporary folder on that account.
Allow several minutes for the small-file workloads; the harness bounds runs to
one through five. If cleanup fails, the command exits nonzero and the result
records the folder and completed data checks. Remove that specific test folder
through Drive's UI; broader authorization is not required to obtain measurements.
No production dependency on rclone is added to Blob.

References: [rclone Google Drive backend](https://rclone.org/drive/),
[copy behavior](https://rclone.org/commands/rclone_copy/),
[file deletion](https://rclone.org/commands/rclone_delete/),
[empty-directory removal](https://rclone.org/commands/rclone_rmdirs/).
