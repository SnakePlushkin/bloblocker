# Performance

Checkpoint and resume latency with 1, 10 and 100 artifact references. Values are
medians of three trials. Candidate `091707e` versus baseline `fb7efd5`, measured
2026-12-18; full revisions and binary hashes are in the [raw results](performance-results.json).

| Operation | References | AWS before (s) | AWS after (s) | Speedup | R2 before (s) | R2 after (s) | Speedup |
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

The improvement comes from sharing fresh namespace metadata within a request,
reading up to eight heads concurrently and replacing a global observation lock
with per-object locks. Version and permission checks remain enforced.

## Additional provider measurements

Measured 2026-12-19 using the same candidate binary and workload. Three validated
trials per provider; medians in seconds.

| Operation | References | DigitalOcean Spaces | Vultr Object Storage |
|---|---:|---:|---:|
| Save checkpoint | 1 | 0.642 | 0.748 |
| Resume task | 1 | 0.538 | 0.488 |
| Save checkpoint | 10 | 0.854 | 1.145 |
| Resume task | 10 | 0.729 | 0.677 |
| Save checkpoint | 100 | 2.032 | 2.689 |
| Resume task | 100 | 1.885 | 1.971 |

These runs occurred later, sequentially, with `AWS_MAX_ATTEMPTS=2`. Routes,
locations and load differ, so this is not a provider ranking. The
[provider results](provider-performance-results.json) retain all samples and an
earlier incomplete DigitalOcean run whose recovery failure remains unexplained.
Google Cloud Storage was excluded after failing conditional-write checks.

## Method and limits

- Linux x86_64, Ryzen 9 7900X, Rust 1.100.1 release builds, Python 3.14.4.
  AWS region: us-west-2; R2: no placement hint.
- Each trial uses a fresh locker and 100 distinct 4 KiB objects in two namespaces.
  Eight pre-authenticated IPC connections create fixtures.
- Timings use a persistent MCP connection and include per-call authentication.
  Setup, fixture writes and recovery are excluded.
- Before/after order alternates; local/AWS/R2 suites run concurrently. All 18 paired
  trials and six additional provider trials validate pinned references and recovery.
- Three samples do not establish tail latency, cold starts or large-file throughput.

## Reproduce

Requires Python 3.11 or newer and unchanged baseline/candidate binaries:

```sh
python3 demo/benchmark_artifacts.py \
  --binary before=/absolute/path/to/baseline/blob \
  --binary after=/absolute/path/to/candidate/blob \
  --runs 3 --output /tmp/blob-artifact-results.json
```

For cloud runs, configure credentials, `BLOB_TEST_S3_BUCKET`, `AWS_ENDPOINT_URL`
and `AWS_REGION` (`auto` for R2). Use `BLOB_TEST_S3_PREFIX` to isolate a run in an
existing bucket. The harness cleans local state; remove remote test objects from
that prefix afterward. Delete a bucket only if you created it for the test.
