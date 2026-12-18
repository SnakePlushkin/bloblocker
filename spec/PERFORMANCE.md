# Performance measurements — 2026-12-18

The benchmark compares the implementation before and after the remote-request
optimizations in `fb7efd59180fb2b3fd80529e2871c0135f4efa0a`. See
[raw measurements](performance-results.json) for all trial timings, binary hashes,
source revisions, acceptance results and bucket cleanup status.

Median wall time in seconds; lower is better. Change is reduction in elapsed
time, so a negative percentage means slower.

| Operation | AWS before | AWS after | Reduction | R2 before | R2 after | Reduction |
|---|---:|---:|---:|---:|---:|---:|
| Initialize locker | 9.897 | 4.171 | 57.9% | 15.662 | 5.684 | 63.7% |
| First 4 KiB write | 0.746 | 0.771 | -3.4% | 1.350 | 1.169 | 13.4% |
| 4 KiB read after write | 0.596 | 0.459 | 23.0% | 0.836 | 0.684 | 18.2% |
| Second 4 KiB write | 0.768 | 0.683 | 11.0% | 1.228 | 1.054 | 14.1% |
| Save checkpoint (one artifact) | 1.184 | 0.912 | 23.0% | 1.691 | 1.463 | 13.5% |
| Resume named task | 1.481 | 0.777 | 47.5% | 1.847 | 1.073 | 41.9% |
| Discover checkpoints | 4.681 | 1.431 | 69.4% | 5.769 | 1.501 | 74.0% |
| Recover on second device | 2.414 | 2.296 | 4.9% | 2.630 | 2.410 | 8.4% |

AWS initialization is 2.37× faster; R2 initialization is 2.76× faster.
Discovery is 3.27× faster on AWS and 3.84× faster on R2. Named resume
improves by 47.5% and 41.9%, respectively. The first AWS write is 3.4%
slower in this run; recovery improves only 4.9% on AWS and 8.4% on R2.
These are workload-specific gains, not a claim that every operation is faster.

| Local operation | Before (ms) | After (ms) |
|---|---:|---:|
| Initialize locker | 108.3 | 106.4 |
| First 4 KiB write | 0.9 | 0.8 |
| 4 KiB read after write | 0.5 | 0.6 |
| Second 4 KiB write | 0.6 | 0.5 |
| Save checkpoint (one artifact) | 0.7 | 0.6 |
| Resume named task | 0.8 | 0.5 |
| Discover checkpoints | 2.0 | 1.6 |
| Recover on second device | 104.5 | 105.3 |

Local object operations are at or below 2 ms in these median measurements.
This, together with the reduced remote request count, supports prioritizing
network round trips over cryptographic micro-optimization for this workload.

Both final cloud builds pass the full CLI/MCP/recovery acceptance flow and
the under-10-second initialization gate. Acceptance initialization took
4.18 seconds on AWS and
5.79 seconds on R2.
Every disposable cloud object and bucket was deleted successfully.

Separate earlier backend conformance runs passed on AWS (388.80 s) and
R2 (572.57 s), including pagination and concurrent conditional writes.
The baseline release passed full AWS acceptance at 9.92 s initialization.
Baseline R2 functionality passed but initialization took 14.75 s, failing
the latency gate. Those earlier revisions and failures are retained in the
raw record; they are distinct from the final optimized runs.

## Method and limits

- Three paired trials per backend, alternating before/after execution order.
  Each trial creates a fresh locker and runs initialization, a 4 KiB text write,
  a read, a second write to the same object, a checkpoint with one artifact,
  named resume, checkpoint discovery, and recovery into a second device home.
- The MCP process stays connected during object operations. Initialization and
  recovery timings include CLI startup and daemon startup; object timings cover
  the full MCP call. MCP connection setup is outside those object timings.
- The first write uses a new object in a fresh locker. The second write is a new
  version of that object after a read; it is not an identical cold-write workload.
  Read timing follows a write and does not represent a fresh-device cold read.
- Local Linux x86_64 host: AMD Ryzen 9 7900X, Python 3.14.4. AWS S3 uses us-west-2;
  Cloudflare R2 uses its account S3 endpoint with no explicit placement hint.
  The two provider suites ran concurrently, with sequential trials within each.
  No remote compute placement or dedicated network isolation was used.
- Baseline source: `ebfe5b8bdeef98b849578b141edc754043036070`, downloaded from
  [GitHub validation run 50374110631](https://github.com/tarnover/bloblocker/actions/runs/50374110631).
  Candidate source: `fb7efd59180fb2b3fd80529e2871c0135f4efa0a`, built locally with
  `cargo build --release -p blob-cli --locked`, Rust 1.100.1. Both are optimized
  builds; the baseline targets glibc 2.28. This compares delivered binaries, not
  an isolated same-build-environment experiment.
- Test lockers use `--insecure-file-key`; OS keyring interaction, passphrase KDF
  cost, model response time and human setup time are excluded. Contents and
  checkpoint references are asserted, and second-device recovery is checked.
  The separate full acceptance flow covers scopes, revocation, version pinning,
  conflicts, ranges, file boundaries, and ciphertext canaries.
- Medians of three samples describe this run only. They do not establish p95/p99,
  throughput under contention, large-object performance, or a provider ranking.
  Small differences can be network or scheduling noise. Raw samples are retained
  so regressions and variance remain visible.

## What changed

Initialization previously made 43 core storage calls (21 writes and 22 reads).
It now makes 12 writes and no reads, excluding the unchanged S3 conditional-write
probe and CLI/daemon startup. Nine default keyrings upload with at most eight in
flight, then one conditional update publishes the complete namespace index. An
initial empty index keeps interrupted setup recoverable. A regression test checks
the request count, publication order, interrupted setup and conditional-write
conflicts.

Namespace policy and keyring reads now overlap. Both remain fresh and authenticated
for every operation; a speculative keyring miss is retried after observing the
namespace index. Named resume reuses the authenticated head used to read its
checkpoint instead of fetching it again. Discovery scans up to eight permitted
namespaces concurrently. Recovery avoids a duplicate locker open.

No storage-format, encryption, conflict, revocation or durability guarantee was
relaxed. An independent IPC correction preserves partially received frames across
the daemon's periodic token checks; regression tests cover fragmented messages and
revocation during an incomplete message.

## Next speed improvements

With the current API, pass a known task ID to `blob_resume` instead of discovering
tasks first. If discovery is needed and the namespace is known, provide that
namespace to avoid scanning the others. Keep the daemon and MCP connection open
across operations. These options already exist and require no format changes.

These are proposals from the measured timings and current request paths, not
measured promises of further speedup. Start with per-operation request counts and
latency spans, then repeat larger workloads and at least 30 trials before setting
tail-latency targets. Keep object names, credentials and content out of telemetry.

1. **Batch work within checkpoint and resume calls.** Artifact validation currently
   calls `stat` sequentially for each artifact, reloading namespace metadata each
   time. Group artifacts by namespace, reuse one freshly authenticated namespace
   snapshot within the request, and perform independent reads with bounded
   concurrency. Benchmark 1, 10 and 100 artifacts and retain permission, expiry,
   pruning, version-pinning and conflict tests.
2. **Remove unrelated-object serialization.** `Engine::head` holds one observation
   mutex across its network read. Separate observation ordering by object, then
   fetch uncached listing heads concurrently. Keep same-object reads and writes
   ordered so a late response cannot cause a false rollback report or weaken the
   remembered version floor. Test mixed readers/writers and adversarial rollback
   before adopting this change.
3. **Reduce range-read round trips.** A range currently fetches a fixed header, the
   full header, the object size, and then each encrypted chunk sequentially.
   Return total size with the range response and coalesce adjacent encrypted
   chunks into bounded requests, retaining authenticated header, length and chunk
   checks. Measure partial reads of 1 MiB, 8 MiB and 100 MiB objects.
4. **Reduce discovery work at scale.** Reuse the request's fresh namespace index,
   and fetch selected checkpoint payloads concurrently. An encrypted checkpoint
   catalog could later avoid scanning unrelated objects, but it needs a defined
   update, recovery and conflict protocol; simply caching a stale index is not an
   equivalent change.
5. **Add bounded caching of immutable encrypted versions.** After validating the
   current policy and head, reuse verified version ciphertext locally. Preserve
   pruning, expiry and deletion semantics; any offline behavior must be explicit.
   This targets repeated reads, not the first read or durable writes.

For deployment, measure the network path and keep compute close to its bucket.
AWS recommends same-region compute and bounded parallel requests in its
[S3 performance guidelines](https://docs.aws.amazon.com/AmazonS3/latest/userguide/optimizing-performance-guidelines.html).
The daemon already reuses an AWS SDK client; it does not construct one per object.
The read path still needs fresh metadata, an authenticated head, and content;
the write path still needs metadata, a head read, a durable version upload and a
conditional head update. Avoiding more of these network stages requires careful
protocol changes. Disabling those checks or acknowledging a write before remote
commit would change the product's guarantees.

## Reproduce

Build two revisions into separate binary paths; do not rebuild either executable
while the benchmark runs. Python 3.11 or newer is required.

```sh
python3 demo/benchmark.py \
  --binary before=/absolute/path/to/baseline/blob \
  --binary after=/absolute/path/to/candidate/blob \
  --runs 3 --output /tmp/blob-local-results.json
```

For cloud testing, first create a private disposable bucket using your provider's
tools, configure credentials through the usual AWS SDK environment/profile, and
set the endpoint and region:

```sh
export BLOB_TEST_S3_BUCKET=YOUR_DISPOSABLE_BUCKET
export AWS_REGION=us-west-2
export AWS_ENDPOINT_URL=https://s3.us-west-2.amazonaws.com
python3 demo/benchmark.py \
  --binary before=/absolute/path/to/baseline/blob \
  --binary after=/absolute/path/to/candidate/blob \
  --runs 3 --output /tmp/blob-s3-results.json
BLOB_BINARY=/absolute/path/to/candidate/blob python3 demo/e2e.py
```

For R2, use its S3 endpoint and `AWS_REGION=auto` with R2 S3 credentials. Every
trial uses a unique remote prefix. The harness removes its temporary local homes
and stops its daemons; the caller must delete test objects and the disposable
bucket afterward. The recorded cloud runs used wrappers that performed this
cleanup even on failure. Never point cleanup commands at an existing data bucket.
Acceptance output may contain recovery material; publish only sanitized results.
