# Performance

Measured 2026-12-18: checkpoint creation and task resume with 1, 10 and 100 artifact
references on local storage, AWS S3 and Cloudflare R2.

Candidate: `091707e381dfb93dfbb6da7cfd2585e1a57d8a03`. Baseline: `fb7efd5`, which already includes the
first round of optimizations. [All samples and hashes](performance-results.json)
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

## Additional provider measurements

Measured 2026-12-19 UTC with the **exact same optimized candidate binary** as the
AWS/R2 results above (SHA-256 recorded in both result files). DigitalOcean Spaces
and Vultr each completed three validated trials. Medians are in seconds.

| Operation | References | DigitalOcean Spaces | Vultr Object Storage |
|---|---:|---:|---:|
| Save checkpoint | 1 | 0.642 | 0.748 |
| Resume task | 1 | 0.538 | 0.488 |
| Save checkpoint | 10 | 0.854 | 1.145 |
| Resume task | 10 | 0.729 | 0.677 |
| Save checkpoint | 100 | 2.032 | 2.689 |
| Resume task | 100 | 1.885 | 1.971 |

The workload, eight fixture connections, warm MCP transport, pinned-reference
checks and recovery checks match the earlier harness. Providers ran sequentially,
with `AWS_MAX_ATTEMPTS=2`, at a later time; network routes, service locations and
load differ. These results describe this client and setup, not a provider ranking
or an additional implementation speedup. No compilation ran during measurement.

An earlier DigitalOcean attempt completed two validated trials, then failed during
the third trial's recovery validation after its timed operations completed. The
original harness did not capture a specific error code or retain that trial's
timings. A full rerun with improved error diagnostics passed all three trials; the
original cause remains unknown. The incomplete attempt is retained alongside
the successful samples in [the provider results](provider-performance-results.json).

All benchmark and acceptance objects were removed from isolated test prefixes;
the existing buckets were retained. Google Cloud Storage was excluded because it
failed the required conditional-write checks; see [storage support](STORAGE.md).

## What changed

Artifact validation loads one fresh namespace index and one authenticated keyring
per namespace, then reads up to eight heads concurrently. With 100 references in
two namespaces, that is 103 storage reads instead of 300, excluding the checkpoint
object's own read/write. Metadata is shared only within the request.

Per-object locks replace the global observation lock. Unrelated objects can be
read concurrently while same-object reads and version-floor updates remain
ordered. SQLite observations reserve their write transaction before reading the
version floor, avoiding contention with token authentication.

Permissions, version pins, duplicates, result order, expiry, pruning, conditional
writes and rollback detection remain enforced. Batches do not provide an atomic
snapshot across objects. [Verification](VERIFICATION.md) records regression and
cloud acceptance coverage.

## Method and limits

- Three paired trials per backend, alternating before/after order. Both executables
  are local optimized builds with Rust 1.100.1 and the same release profile.
- Linux x86_64, AMD Ryzen 9 7900X, Python 3.14.4. AWS uses us-west-2; R2 uses its
  S3 endpoint without a placement hint. Provider suites run concurrently.
- Each trial creates a fresh locker and 100 distinct 4 KiB objects across two
  namespaces. Fixture writes use eight persistent daemon IPC connections that
  authenticate before writing, avoiding a concurrent-authentication race in the
  baseline. The fixed candidate also passes the original concurrent MCP fixture.
- Measured operations run sequentially through a persistent stdio MCP client,
  including normal per-call daemon authentication. Connections are warm; setup,
  fixture writes and recovery are outside the timings.
- Every trial verifies ordered pinned URIs, hashes, sizes and availability, then
  edits an artifact and checks its pinned revision from a recovered device home.
- Three samples do not establish tail latency, cold-start performance, large-file
  throughput, a storage-provider ranking or human setup time.

Original paired timings and binary hashes are in [the raw results](performance-results.json);
the later runs are in [the provider results](provider-performance-results.json).

## Reproduce

Keep the baseline and candidate binaries unchanged throughout the run. Requires
Python 3.11 or newer.

```sh
python3 demo/benchmark_artifacts.py \
  --binary before=/absolute/path/to/baseline/blob \
  --binary after=/absolute/path/to/candidate/blob \
  --runs 3 --output /tmp/blob-artifact-results.json
```

For cloud tests, configure credentials and set `BLOB_TEST_S3_BUCKET`,
`AWS_ENDPOINT_URL` and `AWS_REGION` for a private disposable bucket (`auto` for
R2). Each trial uses a unique prefix. Optionally set `BLOB_TEST_S3_PREFIX` to a
unique parent prefix to group one run in an existing bucket. The harness cleans
up local homes and processes; the caller must remove remote test objects under
that prefix. Delete the bucket only if it was created for the test.
`demo/benchmark.py` also measures initialization, reads, writes and discovery.

## Further work

Measure before changing these paths; no further speedup is claimed yet.

- Coalesce adjacent encrypted range reads while retaining length and chunk authentication.
- Reuse fresh namespace metadata and fetch checkpoint payloads concurrently during discovery.
- Evaluate bounded caching of immutable versions without bypassing policy, expiry or pruning.
