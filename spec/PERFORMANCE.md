# Performance

## Catalogue format 2

Measured 2026-12-19 against the signed rc.2 binary. Candidate product code:
`f7f9bcd`. [Raw timings](catalogue-performance-results.json) include every sample
and both binary hashes. These are local disk results, not cloud measurements.

Latency columns show pooled p50 / p95 across three trials (96 operations per
cell); throughput is the median trial rate.

| Objects | Clients | rc.2 write (ms) | Catalogue write (ms) | rc.2 / catalogue ops/s |
|---:|---:|---:|---:|---:|
| 100 | 1 | 188.7 / 1,028.6 | 266.9 / 1,286.8 | 3.82 / 2.29 |
| 100 | 8 | 726.0 / 2,088.8 | 1,405.4 / 22,461.7 | 7.71 / 1.32 |
| 100 | 32 | 1,951.5 / 2,696.0 | 18,961.3 / 33,430.4 | 12.15 / 1.02 |
| 1,000 | 1 | 189.0 / 969.9 | 261.4 / 1,021.5 | 3.70 / 2.58 |
| 1,000 | 8 | 590.5 / 1,453.5 | 2,007.3 / 25,109.7 | 10.40 / 0.97 |
| 1,000 | 32 | 1,934.7 / 2,775.9 | 19,016.5 / 33,373.6 | 11.32 / 0.94 |

| Objects | Read operation | rc.2, 1 client (ms) | Catalogue, 1 client (ms) | rc.2 / catalogue p95, 32 clients (ms) |
|---:|---|---:|---:|---:|
| 100 | list | 2.3 / 2.6 | 1.8 / 2.0 | 38.6 / 34.7 |
| 100 | resume | 0.6 / 0.8 | 0.9 / 1.0 | 10.1 / 10.5 |
| 1,000 | list | 49.1 / 51.9 | 13.1 / 15.3 | 484.7 / 274.6 |
| 1,000 | resume | 0.6 / 0.9 | 2.1 / 2.3 | 9.6 / 34.6 |

Peak daemon RSS was **67.8 MiB / 70.6 MiB** (rc.2 / catalogue).

### Request cost and next optimization

The [Engine call counts](catalogue-request-results.json) compare current legacy
and catalogue paths using an in-memory backend, without HTTP, retries or daemon
authentication. A 4 KiB update changes from **3 GET + 2 PUT** to **4 GET + 3 PUT**.
Uploaded bytes rise from 5.4 KiB to 23.3 KiB at 100 objects, or 181.5 KiB at 1,000.

The shared catalogue adds write contention and rewrites metadata proportional to
namespace size. Listing avoids backend LIST but still fetches every head, even
when the caller requests a small page. Next: serialize writers within one daemon
to avoid redundant CAS retries, then evaluate paged catalogues. Cross-process CAS,
freshness checks and durable writes must remain enforced.

### Method and limits

- Linux x86_64, Ryzen 9 7900X, XFS; Rust 1.100.1 release builds, Python 3.14.4.
- Fresh disposable lockers, 100 or 1,000 distinct 4 KiB objects, two daemon worker
  threads and persistent authenticated IPC. Binary order alternates across trials.
- Untimed setup runs on tmpfs. The stopped locker is copied to XFS, its daemon
  restarts and metadata reads warm up. All measured writes use normal disk fsync.
- Each operation/client-count combination is a 32-operation burst. Writers update
  different objects in one namespace using `if_version`; reads validate resulting
  versions/content. Resume checks ten untouched pinned artifacts.
- No local compiler or model checker ran alongside measurements. Short desktop
  trials do not establish sustained throughput, cloud latency or large-file speed.

```sh
python3 demo/benchmark_catalogues.py \
  --binary rc2=/absolute/path/to/released/blob \
  --binary catalogue=/absolute/path/to/current/blob \
  --runs 3 --fixture-dir /tmp --temp-dir /path/on/tested/disk \
  --output /tmp/catalogue-results.json
CARGO_BUILD_JOBS=1 cargo run --locked -p blob-core --example catalogue_requests
```

## Earlier cloud measurements (legacy format)

The measurements below predate catalogue format 2 and use a different workload.
They are retained as historical results; they do not describe the new format.

[AWS/R2 artifact timings](performance-results.json) and
[DigitalOcean/Vultr timings](provider-performance-results.json) retain the earlier
samples. Their harness is [benchmark_artifacts.py](../demo/benchmark_artifacts.py).
