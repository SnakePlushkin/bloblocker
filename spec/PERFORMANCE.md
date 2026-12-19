# Performance

## Namespace write coordination

Measured 2026-12-19: `f2df4c5` before, `b58ae28` with queued local writers.
[Raw results](catalogue-writer-performance-results.json) include every sample and
both binary hashes. These are local disk measurements.

p95 pools 96 operations across three trials; throughput is the median trial rate.

| Objects | Clients | Before p95 (ms) | Queued p95 (ms) | Before / queued writes/s |
|---:|---:|---:|---:|---:|
| 100 | 1 | 1,150.8 | 1,072.2 | 2.37 / 2.42 |
| 100 | 8 | 19,925.3 | 3,950.1 | 1.25 / 2.47 |
| 100 | 32 | 30,610.6 | 13,639.9 | 1.03 / 2.35 |
| 1,000 | 1 | 1,751.5 | 1,421.7 | 2.32 / 1.35 |
| 1,000 | 8 | 28,165.7 | 17,506.8 | 0.93 / 0.86 |
| 1,000 | 32 | 33,344.2 | 26,029.9 | 0.95 / 1.19 |

Peak daemon RSS: **68.8 MiB before, 76.0 MiB queued**.

XFS results are mixed: 1,000-object throughput fell at 1 and 8 clients. One trial
also raised pooled 32-client list p95 from 280 ms to 4,790 ms, and resume from
33 ms to 238 ms. These regressions remain in the raw results.

A separate [tmpfs comparison](catalogue-writer-tmpfs-results.json) isolates
coordination overhead from physical disk persistence. At 1,000 objects:

| Clients | Before / queued writes/s | Before / queued p95 (ms) |
|---:|---:|---:|
| 1 | 261.94 / 267.07 | 4.6 / 4.5 |
| 8 | 141.84 / 290.42 | 137.1 / 27.8 |
| 32 | 92.13 / 286.99 | 333.8 / 103.8 |

Read timings stayed comparable on tmpfs. The queue reduces redundant work, but
these measurements do not establish a general disk or cloud throughput gain.

The queue prevents writers in one daemon from invalidating each other’s snapshots.
Reads and other namespaces remain independent. Cross-device CAS, revision checks,
GC barriers and fsync remain enforced. An uncontended update still uses
[4 GET + 3 PUT](catalogue-request-results.json); catalogue bytes grow with namespace
size. Batching publication and paged catalogues are the next optimization candidates.

## Method

Linux x86_64, Ryzen 9 7900X, XFS; Rust 1.100.1 release builds. Fresh disposable
lockers contain 100 or 1,000 distinct 4 KiB objects. Each trial uses two daemon
threads, persistent authenticated IPC and 32-operation bursts at 1, 8 and 32 clients.
Writers update different objects with `if_version`; reads verify versions/content.
List and resume timings are included in the raw results.

Untimed fixtures are built on tmpfs, stopped, copied to XFS and restarted before
warming reads. Binary order alternates. No benchmark compiler or model checker runs
during timing. These short desktop trials do not establish cloud or sustained throughput.

## Run on macOS

Use Python 3.11+ and a native release build from the repository:

```sh
git pull --ff-only
CARGO_BUILD_JOBS=1 cargo build --release --locked -p blob-cli
mkdir -p /tmp/blob-benchmark
python3 demo/benchmark_catalogues.py \
  --binary current="$PWD/target/release/blob" \
  --runs 3 --temp-dir /tmp/blob-benchmark \
  --output /tmp/blob-performance.json
```

This uses disposable lockers. macOS reports final RSS; Linux reports peak RSS.
On Linux, choose `--temp-dir` on the disk being measured (`/tmp` is often RAM).
For a before/after comparison, pass two `--binary LABEL=/path/to/blob` arguments.

## Earlier measurements

[Catalogue vs rc.2](catalogue-performance-results.json),
[AWS/R2](performance-results.json) and [DigitalOcean/Vultr](provider-performance-results.json).
The cloud results predate catalogue format 2 and use a different workload.
