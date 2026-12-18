# Conditional checkpoint writes

Bounded model check plus real-code traces, using **formal-proofs 0.5.14** and
TLC 1.7.4 (its banner says 2.19). This verifies a small concurrency model, not
all of Blob, its cryptography, or every execution of the Rust implementation.

## Promise and test gap

| Rule | Promise | Harm if broken |
|---|---|---|
| `ConditionalCommit` | A write with `if_version=n` changes the head only while its current version is n. | An agent silently overwrites work it has not seen. |
| `OneWinner` | At most one conditional write consumes a given expected version. | Two agents both commit competing replacements from the same checkpoint. |

`demo/worktrees.py` races two MCP sessions and checks one success and one
conflict. `crates/blob-core/tests/engine.rs` exercises 200 concurrent versions
and stale writes; `crates/blob-backend/tests/process_cas.rs` tests real
cross-process conditional replacement. Those tests do not enumerate every
ordering of read, immutable upload, head replacement and cancellation, including
a replacement that succeeds after the caller stops waiting for its reply.

TLA+ is used because the protocol crosses backend/storage boundaries that loom
cannot schedule. The model explores **1,098 states** with three writers: a and b
expect version 1, c expects version 2, and the object starts at version 1. Each
writer makes one conditional request and may stop at any modeled boundary.
Two peers expose competing updates; a third exposes a following revision and
late first-revision requests. This is not a checked argument for all sizes.

## Mapping and assumptions

| Code | Model | Mapping |
|---|---|---|
| `Service::checkpoint` forwards `if_version` to `Engine::put` | `Expected` | Exact for this field; schema, authorization and artifact validation are outside this model. |
| `Engine::head/read_head` reads and authenticates bytes with their ETag | `Read` | Simplified to a version; assumes authentic heads and distinct ETags for successive replacements. Local snapshot reads and observation locking are covered below. |
| `Engine::write` compares `if_version`, increments the version, then writes the immutable object | `Upload` or `Reject` | Local guard/computation is grouped with upload; another writer cannot change this caller's snapshot. Cancellation before and after upload remains possible. |
| `Engine::write` calls `Backend::put` with the original ETag | `Commit` or `Conflict` | Exact conditional replacement boundary; version increments and the snapshot ETag must both remain correct. |
| Conditional failure reads the head before returning an error | `Refresh`, `FinishConflict` | Read is separate; its returned conflict-detail version is omitted because it changes neither rule. |
| Successful write records the observation and returns | `Reply` | Simplified local success path. SQLite failure may stop a request after commit, represented by `Stop`. |
| Dropped request/failed response | `Stop` | Overapproximation at every boundary, including after stored commit. It never undoes persisted data. An in-flight backend operation may finish; choose its commit before `Stop`, or stop before it. |
| `Local::put`, `condition`, `Local::lock` | Atomic CAS | Assumes local rename visibility and file-lock exclusion; covered helper code and existing cross-process tests support this abstraction, but TLC does not verify the OS. |
| `S3::put` sends `If-Match` | Atomic CAS | Assumes the provider implements linearizable conditional replacement. The real-code trace uses Local, not an S3 service. |

The model uses the version number as a stand-in for the opaque ETag: this is
valid for the modeled writers because each successful `Engine::write` replacement
increments the version and changes its ETag. Other head writers such as GC are
excluded; GC can change an ETag without changing the current version. If either behavior changes, model CAS identity separately
from version before assessing the change. Do not merely resync the old model.

The provider assumption follows the documented conditional-write contracts for
[AWS S3](https://docs.aws.amazon.com/AmazonS3/latest/userguide/conditional-writes.html)
and [Cloudflare R2](https://developers.cloudflare.com/r2/api/s3/conditional-operations/).
Their services and the AWS SDK retry behavior are not verified by these Local traces.

The harness is a separate crate, outside the product workspace, with path
dependencies on the actual core/backend/IPC crates. Three independent Engines
have separate in-memory SQLite caches and share a new temporary Local store.
No configuration, credentials, cloud services or user locker are loaded.

The controller gates **every** backend call made by the writers and waits for
each actual operation to finish before allowing the next. It alone writes the
log. Reads of namespace metadata are guarded `Aux` stutters. After replacement,
an independent Engine reads/decrypts the persisted head; logged versions are not
invented from the model. A cancellation after commit withholds the real reply,
aborts the writer, and leaves the stored head intact. Final content is also read
and checked. This validates eight chosen schedules, not every Rust execution,
and does not independently test the storage helper's mutual exclusion.

## Rerun

From the repository root, create fresh logs (build with one job to limit memory):

```sh
trace_dir=$(mktemp -d)
CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 cargo run --locked \
  --manifest-path formal/conditional-write/trace/Cargo.toml -- "$trace_dir"
```

Expect `PASS: 8 controlled schedules, actual Local backend, scratch storage only`.
Use the **tla-check** skill of the **formal-proofs 0.5.14** plugin for the table
below. Use its **maintain-formal-verification** `drift.sh` from the repository
root to check the covered block. The plugin supplies the command syntax; do not
assume a machine-specific installation path. Set
`JAVA_TOOL_OPTIONS='-Xmx512m -XX:ActiveProcessorCount=1'` and `TLA_JOBS=1` to run
one small JVM at a time. TLC needs permission to open its local RMI listener.

All spec/config paths in this table are relative to this folder.

| Spec | Config | Logs / fault | Rule | Expected |
|---|---|---|---|---|
| `ConditionalWrite.tla` | `ConditionalWrite.cfg` | None | Both | Pass; 1,098 distinct states, depth 14 |
| `ConditionalWrite.tla` | `ConditionalWrite.cfg` | `skip-version` | `ConditionalCommit`, separately `OneWinner` | Each fault run detects a violation |
| `ConditionalWrite.tla` | `ConditionalWrite.cfg` | `skip-cas` | `ConditionalCommit`, separately `OneWinner` | Each fault run detects a violation |
| `ConditionalWriteTrace.tla` | `ConditionalWriteTrace.cfg` | `$trace_dir` | Both | All eight distinct logs followed |
| `ConditionalWriteTrace.tla` | `ConditionalWriteTrace.cfg` | Copy of schedule-0 with its first Upload line removed | Both | Trace rejected, exit 1 |

`skip-version` removes the early version guard; `skip-cas` allows replacing a
head whose ETag has changed. Both are model switches, never production features.
Normal config has `Faults = {}`. All actions execute: Read 240, Upload 204,
Reject 198, Commit 132, Conflict/Refresh/FinishConflict 72 each, Reply 396,
Stop 1,386, terminal stutter 211. No normal action has zero coverage.
Recorded traces contain 46 Aux, 23 Read, 19 Upload, 15 Commit, 13 Reply, 5 Stop,
and three each of Reject, Conflict, Refresh and FinishConflict.

Model, four fault checks and eight trace checks take about 15 seconds on the
development machine; the warm harness takes under two seconds. Compilation is
additional. CI requires the standalone lockfile to use the same dependency
versions and checksums as the workspace lockfile. Refresh it when workspace
dependencies change. The separate Formal verification workflow runs the bounded check,
faults, trace generation and drift check. It adds no runtime/product dependency.

## Independent record review

A fresh reader followed this record in two disposable copies. It rejected a
seeded version-reuse regression: after updating the model to separate ETag
identity from version, both TLC and a real-code replay showed two writers
consuming the same expected version. It left that broken copy unsynced. It also
accepted a behavior-preserving rename, reran all checks and synced the revised
citations. These were deliberate scratch changes, not findings in the product.
The exercise prompted the explicit CAS-identity assumption above. Both scratch
copies were removed, and the unchanged product checks were rerun afterward.

## Limits and known behavior

No broken promised rule was found in this scope. A committed write can lose its
reply: a timeout does not establish that nothing was saved. A stopped/losing
writer can leave an unreferenced immutable upload. Both paths are present in the
model. It promises safety, not eventual completion or exactly-once replies.

Excluded: creation with `if_version=0`, unconditional retry loops, deletion,
retention/GC, artifact pinning, rollback attacks, corrupt storage, ETag/random-ID
collisions, authentication/revocation, Git context accuracy, power loss and
storage providers that violate CAS. Unconditional requests do not express the
user's expected version; use `if_version` for guarded handoffs.

Other useful targets, not formally covered here: token scope/revocation (prevent
unauthorized reads), recovery/key handling (prevent permanent data loss), then
artifact version pinning (prevent resuming against different evidence). Their
existing integration tests remain necessary.

## Changing covered code

1. Read the changed code and update the mapping/model, including each new step.
   A rule naming steps must include new steps while retaining its plain promise.
2. Run the model and trace harness. Replay any counterexample against unchanged
   product code before calling it a bug; distinguish model and harness errors.
3. Run every deliberate fault and the damaged-trace check again.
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
  - crates/blob-core/src/lib.rs b9099d5e20fa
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
  - crates/blob-backend/src/s3.rs a8fa3e59d111
    > async fn put(&self,
    > async fn delete(&self,
  - crates/lockerd/src/service.rs 6e69a1ec6d68
    > let if_version = p
    > async fn resume(&self,
```
