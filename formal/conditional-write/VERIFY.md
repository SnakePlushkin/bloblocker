# Conditional checkpoint writes and SDK retries

Bounded model check plus real-code traces, using **formal-proofs 0.5.14** and
TLC 1.7.4 (its banner says 2.19). This verifies a small concurrency model, not
all of Blob, its cryptography, or every execution of the Rust implementation.

## Promise and test gap

| Rule | Promise | Harm if broken |
|---|---|---|
| `ConditionalCommit` | A write with `if_version=n` changes the head only while its current version is n. | An agent silently overwrites work it has not seen. |
| `OneWinner` | At most one conditional write attempt consumes a given expected version. | Two agents both commit competing replacements from the same checkpoint. |

`demo/worktrees.py` races two MCP sessions and checks one success and one
conflict. `crates/blob-core/tests/engine.rs` exercises 200 concurrent versions
and stale writes; `crates/blob-backend/tests/process_cas.rs` tests real
cross-process conditional replacement. Those tests do not enumerate every
ordering of read, immutable upload, head replacement and cancellation, including
a replacement that succeeds after the caller stops waiting for its reply.

TLA+ is used because the protocol crosses backend/storage boundaries that loom
cannot schedule. The model explores **36,790 states** with three writers: a and b
expect version 1, c expects version 2, and the object starts at version 1. Each
writer makes one application request with up to three SDK attempts. A shared
budget permits three transient failures/lost replies, enough to exhaust one
request. Any writer may stop at any modeled boundary. OneWinner now also counts
repeated commits by the same writer; its plain promise is unchanged.
Two peers expose competing updates; a third exposes a following revision and
late first-revision requests. This is not a checked argument for all sizes.

## Mapping and assumptions

| Code | Model | Mapping |
|---|---|---|
| `Service::checkpoint` forwards `if_version` to `Engine::put` | `Expected` | Exact for this field; schema, authorization and artifact validation are outside this model. |
| `Engine::head/read_head` reads and authenticates bytes with their ETag | `Read` | Simplified to a version; assumes authentic heads and distinct ETags for successive replacements. Local snapshot reads and observation locking are covered below. |
| `Engine::write` compares `if_version`, increments the version, then writes the immutable object | `Upload` or `Reject` | Local guard/computation is grouped with upload; another writer cannot change this caller's snapshot. Cancellation before and after upload remains possible. |
| Local conditional put / each S3 HTTP attempt | `Commit` or `Conflict` | One storage replacement per step. An S3 backend call can contain several SDK attempts; each must retain its original ETag and payload. |
| Append-only policy or history-limit rejection before immutable upload | `Stop` | The request returns without modifying storage. Retention policy and GC remain outside this model. |
| Conditional failure reads the head before returning an error | `Refresh`, `FinishConflict` | Read is separate; its returned conflict-detail version is omitted because it changes neither rule. |
| Successful write records the observation and returns | `Reply` | Simplified local success path. SQLite failure may stop a request after commit, represented by `Stop`. |
| Transient timeout or HTTP 503 before dispatch | `BeforeFailure`, `Retry` | Same state effect; separate live scenarios check SDK classification. Retry keeps the original ETag and payload. |
| Real commit followed by a lost reply | `Commit`, `LoseReply`, `Retry` | Storage and response delivery are separate steps; a newer writer can commit between them. |
| SDK exhausts three attempts | `Exhausted` | Request returns unavailable. Earlier deadline/quota termination is represented by Stop. |
| Service returns HTTP 409 without replacement | `ServiceConflict` | Can fail even if the snapshot matches; 409 and 412 map to PreconditionFailed. |
| Dropped request/failed response | `Stop` | Overapproximation at every boundary, including after stored commit. It never undoes persisted data. An in-flight backend operation may finish; choose its commit before `Stop`, or stop before it. |
| `Local::put`, `condition`, `Local::lock` | Atomic CAS | Assumes local rename visibility and file-lock exclusion; covered helper code and existing cross-process tests support this abstraction, but TLC does not verify the OS. |
| `S3::put` sends `If-Match` | Atomic CAS | Assumes the provider implements linearizable conditional replacement. Real-code traces use Local and the actual Engine/S3/SDK against AWS, R2 and local S3 services. |

The model uses the version number as a stand-in for the opaque ETag: this is
valid for the modeled writers because each successful `Engine::write` replacement
increments the version and changes its ETag. Other head writers such as GC are
excluded; GC can change an ETag without changing the current version. If either
behavior changes, model CAS identity separately from version before assessing
the change. Do not merely resync the old model.

The provider assumption follows the documented conditional-write contracts for
[AWS S3](https://docs.aws.amazon.com/AmazonS3/latest/userguide/conditional-writes.html)
and [Cloudflare R2](https://developers.cloudflare.com/r2/api/s3/conditional-operations/).
Live scenarios exercise their conditional-write contracts and SDK retries;
the services' implementations are not formally verified.

The harness is a separate crate, outside the product workspace, with path
dependencies on the actual core/backend/IPC crates. Three independent Engines
have separate in-memory SQLite caches and share a new temporary Local store.
The Local harness loads no cloud credentials or user locker. The S3 harness
explicitly uses selected test credentials with a newly created disposable bucket;
both harnesses use a fixed synthetic fixture key and in-memory SQLite.

The Local controller gates **every** backend call made by the writers and waits for
each actual operation to finish before allowing the next. It alone writes the
log. Reads of namespace metadata are guarded `Aux` stutters. After replacement,
an independent Engine reads/decrypts the persisted head; logged versions are not
invented from the model. A cancellation after commit withholds the real reply,
aborts the writer, and leaves the stored head intact. Final content is also read
and checked. This validates eight chosen schedules, not every Rust execution,
and does not independently test the storage helper's mutual exclusion.

The 2026-12-18 retention update was rechecked against the unchanged concurrency
rules: 36,790 states, all six fault probes, eight Local and eight MinIO schedules,
and both damaged-trace checks passed. Retention and credential lifecycle are
covered by regression tests, not this model.

## Live S3 retry evidence

The S3 harness runs the actual Engine, S3 backend, AWS SDK and HTTPS transport.
`S3::with_client` accepts a configured client without changing default construction.
A connector wraps real head PUTs, compares URI/If-Match/body across all attempts,
and fails before dispatch or discards a real success response. It buffers only
small fixture heads (under 64 KiB), preserving their signed bytes. An independent
Engine reads/decrypts actual persisted state before each Commit event. A paused
response lets another Engine commit before the SDK retries. The fingerprint
assertion assumes one backend head PUT call per conditional Engine request. If
that changes, distinguish application calls from SDK attempts in the harness
before classifying a fingerprint mismatch; confirm the persisted-state effect.

| Scenario | Attempts | Observed outcome |
|---|---:|---|
| Timeout before first dispatch | 2 | Success; version 2 |
| HTTP 503 before first dispatch | 2 | Success; version 2 |
| Real commit, lost reply | 2 | Conflict returned; version 2 stored |
| Lost reply, then newer writer | 2 | Conflict; newer version 3 preserved |
| All attempts fail before dispatch | 3 | Unavailable; version 1 remains |
| Commit, lost reply, remaining attempts fail | 3 | Unavailable; version 2 stored |
| Competing writer before original PUT | 1 | Real HTTP 412; other writer preserved |
| Injected HTTP 409 before replacement | 1 | Conflict; version 1 remains |

On 2026-12-18, all eight scenarios passed on **AWS S3 and Cloudflare R2**.
Both disposable buckets were deleted. All sixteen logs fit the model, with
seven distinct sequences per provider: timeout and 503 intentionally map to the
same BeforeFailure step. This validates these schedules, not every Rust/SDK run.

The harness explicitly selects standard retries, three attempts and a 30-second
operation deadline. Three attempts match the
[SDK default](https://docs.aws.amazon.com/sdk-for-rust/latest/dg/retries.html);
production retains its configured SDK defaults/environment. No runtime timeout
setting was changed. Liveness and maximum wall-clock latency are not verified.

The runner creates a fresh bucket and deletes only that bucket. Reports omit
credentials, account IDs and bucket names. A private cleanup record remains if
creation or cleanup fails; reconcile it before reusing that log folder.

## Rerun

From the repository root, create fresh logs (build with one job to limit memory):

```sh
trace_dir=$(mktemp -d)
CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked \
  --manifest-path formal/conditional-write/trace/Cargo.toml --bins
formal/conditional-write/trace/target/debug/conditional-write-trace "$trace_dir/local"
```

Expect `PASS: 8 controlled schedules, actual Local backend, scratch storage only`.
For either harness, require successful exit and its final PASS before counting
a trace check. A failed run can leave a valid partial log; acceptance of that
prefix does not validate the failed run. Always use fresh log folders.

The runner supports AWS CLI v1 and v2. It uses `aws` from PATH; pass
`--aws-cli /path/to/aws` to select another installation. CI runs the standalone
runner with both versions against MinIO.

For credential-free S3 checks, export MINIO_BINARY as the path of a MinIO executable:

```sh
python3 scripts/test-s3-retries.py --provider local \
  --server-binary "$MINIO_BINARY" \
  --binary formal/conditional-write/trace/target/debug/s3_retry \
  --trace-dir "$trace_dir/s3"
```

The runner starts a private store on an unused loopback port, generates fixture
credentials, limits Go to one execution thread and a 256 MiB heap target, then
stops the server and removes the store. Expect eight PASS scenarios and cleanup.
Do not run a compiler and TLC together on a memory-constrained machine.

For a provider claim or SDK retry change, rerun the cloud suite. With the intended
test profile exported as AWS_PROFILE:

```sh
python3 scripts/test-s3-retries.py --provider aws --profile "$AWS_PROFILE" \
  --binary formal/conditional-write/trace/target/debug/s3_retry \
  --trace-dir "$trace_dir/aws"
```

For R2, configure its standard AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY and
AWS_ENDPOINT_URL environment variables, then use `--provider r2`, no profile
argument, and `--trace-dir "$trace_dir/r2"`. Both modes create a new
`blob-retry-*` bucket. Cloud credentials are not required for routine contributor
checks; CI runs the same harness on MinIO and RustFS.

Use the **tla-check** skill of the **formal-proofs 0.5.14** plugin for the table
below. Use its **maintain-formal-verification** `drift.sh` from the repository
root to check the covered block. The plugin supplies the command syntax; do not
assume a machine-specific installation path. Set
`JAVA_TOOL_OPTIONS='-Xmx512m -XX:ActiveProcessorCount=1'` and `TLA_JOBS=1` to run
one small JVM at a time. TLC needs permission to open its local RMI listener.

All spec/config paths in this table are relative to this folder.

| Spec | Config | Logs / fault | Rule | Expected |
|---|---|---|---|---|
| `ConditionalWrite.tla` | `ConditionalWrite.cfg` | None | Both | Pass; 36,790 distinct states, depth 24 |
| `ConditionalWrite.tla` | `ConditionalWrite.cfg` | `skip-version` | `ConditionalCommit`, separately `OneWinner` | Each fault run detects a violation |
| `ConditionalWrite.tla` | `ConditionalWrite.cfg` | `skip-cas` | `ConditionalCommit`, separately `OneWinner` | Each fault run detects a violation |
| `ConditionalWrite.tla` | `ConditionalWrite.cfg` | `drop-retry-guard` | `ConditionalCommit`, separately `OneWinner` | Each fault run detects a violation |
| `ConditionalWriteTrace.tla` | `ConditionalWriteTrace.cfg` | Each generated log folder | Both | Every log followed (8 distinct Local; 7 distinct S3) |
| `ConditionalWriteTrace.tla` | `ConditionalWriteTrace.cfg` | Copy of schedule-0 with its first Upload line removed | Both | Trace rejected, exit 1 |
| `ConditionalWriteTrace.tla` | `ConditionalWriteTrace.cfg` | Copy of S3 lost-reply with its first Retry removed | Both | Trace rejected, exit 1 |

`skip-version` removes the early version guard; `skip-cas` bypasses CAS;
`drop-retry-guard` lets a repeated SDK attempt ignore its original CAS guard.
These are model switches, never production features. Normal `Faults = {}`.
All actions execute: Read 3,606; Upload 3,080; Reject 4,086; Commit 2,726;
Conflict 7,472; Refresh/FinishConflict/ServiceConflict 10,198 each; Reply 7,892;
BeforeFailure 5,118; LoseReply 4,610; Retry 7,118; Exhausted 720;
Stop 57,096; terminal stutter 3,993. No normal action has zero coverage.

The model takes under two seconds on the development machine. JVM startup makes
six fault probes and trace checks take tens of seconds; compilation is additional.
The standalone lockfile must use the workspace's dependency versions/checksums.
CI checks formatting/linting, source drift, model, faults, Local traces and actual
MinIO/RustFS retry traces. There are no new product dependencies.

## Independent record review

A fresh reader followed this record in two disposable copies. It rejected a
seeded version-reuse regression: after updating the model to separate ETag
identity from version, both TLC and a real-code replay showed two writers
consuming the same expected version. It left that broken copy unsynced. It also
accepted a behavior-preserving rename, reran all checks and synced the revised
citations. These were deliberate scratch changes, not findings in the product.
The exercise prompted the explicit CAS-identity assumption above. Both scratch
copies were removed, and the unchanged product checks were rerun afterward.

A second fresh reader reviewed the retry extension. It detected a seeded
application-retry regression: Local and MinIO replays confirmed that a stale
conditional request could overwrite a newer revision. The reader updated the
scratch model, confirmed both invariant failures and left the broken copy
unsynced. An error-mapper rename passed the model, both local suites, six fault
probes and both damaged-trace checks; its citations were updated and synced.
The exercise clarified SDK versus application retries and the requirement that
a harness finish successfully before its trace counts as evidence. These were
scratch regressions, not product findings. Both copies and their build outputs
were removed; the working repository passed its final verification afterward.

## Limits and known behavior

No broken promised rule was found in this scope. A committed write can lose its
reply: timeout/unavailable does not establish that nothing was saved. A lost
success response can become conflict after SDK retry. Reload/reconcile and keep
if_version before a new application request. A stopped/losing
writer can leave an unreferenced immutable upload. Both paths are present in the
model. It promises safety, not eventual completion or exactly-once replies.

Excluded: creation with `if_version=0`, application-level/unconditional retry loops, deletion,
retention/GC, artifact pinning, rollback attacks, corrupt storage, ETag/random-ID
collisions, authentication/revocation, Git context accuracy, power loss and
storage providers that violate CAS. Unconditional requests do not express the
user's expected version; use `if_version` for guarded handoffs.

The current conditional Engine path returns on precondition failure, so it does
not enter the application retry loop. If a change makes that path retry, extend
this model with application rounds separately from SDK attempts, including new
snapshots and per-call attempt counters. The original `if_version` must still
guard every commit. Such a new path is not exempt from verification.

Other useful targets, not formally covered here: token scope/revocation (prevent
unauthorized reads), recovery/key handling (prevent permanent data loss), then
artifact version pinning (prevent resuming against different evidence). Their
existing integration tests remain necessary.

## Changing covered code

1. Read the changed code and update the mapping/model, including each new step.
   A rule naming steps must include new steps while retaining its plain promise.
2. Run the model, Local harness and local S3 harness, then check their traces.
   Replay any counterexample against unchanged product code before calling it a bug; distinguish model and harness errors.
3. Run all six deliberate fault probes and both damaged-trace checks again.
4. Only after review and passing checks, run the maintain skill's drift sync and
   inspect the reported spans. A green stale model says nothing about changed code.

A behavior-preserving rename still needs a read against the model, updated
citations and wording, then sync. Missing cited lines must be repaired first.
For a bug, keep the updated verification with the proposed change and **do not
sync**. When a recorded finding is fixed, move its promised rule into the normal
check. For changes already merged without a recheck, use the plugin's
**maintain-formal-verification** skill. The covered hashes detect drift; the
plugin's hook can remind agents after edits.

```text
covered:
  - crates/blob-core/src/lib.rs 65639cd775d3
    > fn observation(&self,
    > async fn read_head(&self,
    > pub async fn put(
    > async fn write(
    > if options.if_version.is_some_and(|v| v != current)
    > let mode = previous.map_or(PutMode::IfAbsent,
    > pub async fn stat(&self,
  - crates/blob-backend/src/lib.rs 829d14dbaf6d
    > fn condition(mode:
    > fn page(mut entries:
  - crates/blob-backend/src/lib.rs 49ae195f1d94
    > fn lock(&self,
    > impl Backend for Local
    > async fn put(&self,
    > async fn delete(&self,
  - crates/blob-backend/src/s3.rs 2f0aef2c444e
    > pub fn with_client(
    > fn key(&self,
  - crates/blob-backend/src/s3.rs 8f2dc2886d00
    > fn s3_error<E>(
    > impl Backend for S3
  - crates/blob-backend/src/s3.rs 37bb086d65f3
    > async fn get(&self,
    > async fn size(&self,
  - crates/blob-backend/src/s3.rs a8fa3e59d111
    > async fn put(&self,
    > async fn delete(&self,
  - crates/lockerd/src/service.rs 6e69a1ec6d68
    > let if_version = p
    > async fn resume(&self,
  - Cargo.toml a2adb9d4f306
    > aws-sdk-s3 =
    > aws-config =
  - Cargo.lock b72b71f39313
    > name = "aws-config"
    > dependencies = [
  - Cargo.lock 18808a027b59
    > name = "aws-sdk-s3"
    > dependencies = [
  - Cargo.lock b66d6ef281bf
    > name = "aws-smithy-runtime"
    > dependencies = [
  - Cargo.lock 5b4187c64c68
    > name = "aws-smithy-runtime-api"
    > dependencies = [
  - Cargo.lock 2ee4c342dfda
    > name = "aws-smithy-http-client"
    > dependencies = [
  - Cargo.lock 4c5b726a6097
    > name = "aws-smithy-types"
    > dependencies = [
```
