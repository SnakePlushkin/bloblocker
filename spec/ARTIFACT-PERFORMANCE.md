# Batched artifact validation — 2026-12-18

This follow-up implements the first two priorities from the
[initial performance report](PERFORMANCE.md): group artifact validation within
checkpoint/resume requests and order head observations per object.

Candidate: `091707e381dfb93dfbb6da7cfd2585e1a57d8a03`. Baseline: `fb7efd5`, which already includes the
first round of optimizations. [All samples and hashes](artifact-performance-results.json)
are retained. These are medians of three paired trials, in seconds.

| Operation | References | AWS before | AWS after | Speedup | R2 before | R2 after | Speedup |
|---|---:|---:|---:|---:|---:|---:|---:|
| Save checkpoint | 1 | 0.915 | 0.900 | 1.02× | 1.189 | 1.222 | 0.97× |
| Resume task | 1 | 0.761 | 0.746 | 1.02× | 0.985 | 0.912 | 1.08× |
| Save checkpoint | 10 | 3.643 | 1.247 | 2.92× | 4.391 | 1.629 | 2.70× |
| Resume task | 10 | 3.485 | 1.083 | 3.22× | 3.674 | 1.151 | 3.19× |
| Save checkpoint | 100 | 32.098 | 2.955 | 10.86× | 37.205 | 4.252 | 8.75× |
| Resume task | 100 | 31.947 | 2.771 | 11.53× | 34.287 | 3.284 | 10.44× |

| Local operation | References | Before (ms) | After (ms) |
|---|---:|---:|---:|
| Save checkpoint | 1 | 1.0 | 0.9 |
| Resume task | 1 | 0.7 | 0.7 |
| Save checkpoint | 10 | 2.4 | 1.2 |
| Resume task | 10 | 2.3 | 1.1 |
| Save checkpoint | 100 | 16.3 | 3.4 |
| Resume task | 100 | 17.3 | 4.1 |

All 18 trials pass, including ordered pinned references, hashes and recovery.
Both cloud providers also pass the full CLI/MCP acceptance flow; all test
objects and both disposable buckets were removed. Acceptance initialization
took 4.06 s on AWS and 4.43 s on R2. The one-artifact checkpoint is 2.8% slower
on R2 in this run; the single-artifact read path is intentionally preserved.
Three samples cannot separate small implementation effects from network and
scheduling variation.

## Implementation and guarantees

`Engine::stat_many` loads one fresh namespace index and one authenticated keyring
per referenced namespace, then reads object heads with at most eight in flight
per batch. Empty batches perform no backend reads. A single reference retains
the existing overlapping index/keyring fetches. Metadata is reused only inside
that request; later requests reload it. For 100 references across two namespaces,
artifact validation needs 103 storage reads instead of 300, excluding the
checkpoint object's own read or write.

Checkpoint creation checks every reference's permissions before starting the
batch. Resume submits only permitted references, then reconstructs results in
the original order, including duplicates, inaccessible references and missing
retained versions. Explicit version pins and metadata continue to refer to the
same retained revision. This is not an atomic snapshot of multiple objects:
each head is authenticated when read, as in the sequential implementation.

The engine's former global observation mutex is now an object-scoped lock. Its
registry holds weak references and periodically removes idle entries; active
readers and waiters retain the same lock during cleanup. Reads of the same object
remain ordered across network fetches and version-floor updates. Successful
writes and explicit rollback acceptance use the same ordering. Unrelated objects
can proceed concurrently. Uncached listing heads also fetch up to eight at a
time; listing output keeps its existing sort order.

Regression tests count reads and concurrent operations, pause an old head response
while another engine writes a new version, force lock-registry cleanup during
that pause, verify a same-object reader cannot overtake it, and then verify that
a real replay still raises `rollback_detected`. Other tests cover authenticated
keyrings, missing namespaces and objects, duplicates, version pruning, expiry,
deletion, cached-list rollback and existing concurrent-writer behavior. The full
CLI/MCP flow covers mixed permissions and pinned/missing references in one batch.

[CI run 50386023948](https://github.com/tarnover/bloblocker/actions/runs/50386023948)
passes at the candidate commit: 36 Rust tests on Linux and macOS, CLI/MCP
acceptance, both SDK tests, formatting, Clippy, dependencies, and MinIO/RustFS
conformance. Local optimized CLI/MCP acceptance and both SDK tests also pass.

The concurrent fixture workload exposed a SQLite contention failure: token
authentication and rollback observations use separate connections to the same
database. The observation transaction now reserves its write before reading the
version floor, avoiding a deferred snapshot's failed upgrade when another
connection commits. A regression with an independent SQLite writer reproduced
the failure before the fix. This follows SQLite's documented
[transaction isolation behavior](https://www.sqlite.org/isolation.html); it keeps
the version-floor comparison and update atomic and does not weaken durability.

## Method and limits

`demo/benchmark_artifacts.py` runs three paired trials per backend, alternating
before/after order. Each binary and trial creates its own disposable locker,
seeds 100 distinct 4 KiB objects across `projects` and `artifacts` through eight
persistent daemon IPC connections that all authenticate before fixture writes
begin, then measures checkpoint creation and named resume through MCP with
1, 10 and 100 references. Fixture creation, process/connection setup, and recovery
are outside the measured calls. The daemon and its storage connections are warm;
the measured checkpoint/resume operations run sequentially through one MCP client.
Each MCP tool call includes its normal daemon authentication. Persistent IPC is
used only for unmeasured fixture setup, so the baseline can seed its data without
the concurrent authentication/write race described above. The fixed candidate
also separately passes the original concurrent MCP fixture workload.

Every response is checked for ordered versioned URIs, content hashes, sizes and
availability. After timing, an artifact is changed and the checkpoint must still
refer to version 1. That version is also read through a recovered device home.
The benchmark uses disposable file keys and does not measure keyring prompts,
model response time, human usability or cold-start performance.

Both binaries are local optimized builds with the same release profile and Rust
1.100.1. The baseline runtime is `fb7efd5` (unchanged by the documentation commits
through `6c8e4ba`); it already contains the first round of remote optimizations.
The host is Linux x86_64, AMD Ryzen 9 7900X, Python 3.14.4. AWS uses us-west-2;
R2 uses its S3 endpoint without a placement hint. Provider suites run concurrently,
with sequential paired trials inside each. Three samples establish neither
tail latency nor a general ranking of storage providers.

## Reproduce

Keep baseline and candidate executables in separate paths and leave them unchanged
throughout the run. Python 3.11 or newer is required.

```sh
python3 demo/benchmark_artifacts.py \
  --binary before=/absolute/path/to/baseline/blob \
  --binary after=/absolute/path/to/candidate/blob \
  --runs 3 --output /tmp/blob-artifact-results.json
```

For remote tests, configure credentials normally and set `BLOB_TEST_S3_BUCKET`,
`AWS_ENDPOINT_URL` and `AWS_REGION` for a private disposable bucket before running
the same command. Use `AWS_REGION=auto` for R2. Each trial uses a unique prefix.
The harness stops its daemons and removes local test homes; the caller must remove
all remote test objects and the disposable bucket. The recorded cloud runs use
wrappers that perform this cleanup on both success and failure.
