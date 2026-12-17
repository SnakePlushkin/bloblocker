# Blob versus files, a handoff skill, and rclone

Executed 2026-12-17 on Linux x86_64. Three fresh trials produced identical
functional observations. The [raw results](rclone-results.json) include binary
hashes, the harness hash, environment information, and individual timings.

## Finding

Rclone plus a file convention was sufficient for the sequential developer
handoff tested here. Both approaches preserved the exact findings and final
report, carried the remaining work into a second workspace, recovered using
saved key material, hid the test content and names from storage, and rejected
modified ciphertext.

Blob supplied additional enforced behavior: conditional writes, version history
for every accepted object write, checkpoint artifact validation, scoped MCP
access, and rollback detection on a device that had seen the newer version.
These are reasons to evaluate Blob for coordinated agent work; this experiment
does not establish adoption, willingness to pay, or a blanket security advantage.

## Setup and fairness

- Blob 0.1.0: the installed Linux release candidate from native release run 9
  (`5ac1b3f`), binary SHA-256 recorded in the results. Two separate daemon homes
  shared an S3 backend and used independent MCP sessions and scoped tokens.
- Rclone: official **v1.76.1**, downloaded from its GitHub release mirror because
  the primary download host returned HTTP 403. Archive SHA-256 matched its
  published checksum:
  `76e009a1d5d9325eeec3f9e0f6140c48f7b06a8cc66cec4d8ce8f1024ffa6c31`.
  The user's installed custom build was not used or changed.
- Both used different prefixes in the same disposable, loopback MinIO server.
  MinIO was the existing source-built test binary; it reports
  `DEVELOPMENT.GOGET`. Its Go build metadata identifies
  `github.com/minio/minio@v0.0.0-20260212201848-7aac2a2c5b7c`; its exact binary
  hash is also retained rather than assigning it a release version.
- Rclone used crypt with file/directory name encryption, randomly generated
  password and salt, two local workspaces, atomic local file replacement, and
  unique backup directories. The [prototype skill](../../demo/rclone-handoff/SKILL.md)
  defines checkpoint fields and artifact SHA-256 checks. It was validated but
  not installed in a real agent client.
- Actors were scripted. Blob exercised real MCP and CLI calls; rclone exercised
  real CLI operations and scripted equivalents of the skill's file checks.
  No LLM inference, new-user onboarding, agent compliance, or paid cloud account
  was tested.
- Every trial had independent test keys and temporary state. Blob's disposable
  test homes used `--insecure-file-key`; production OS-keyring usability was not
  measured. Existing user lockers and configurations were not accessed.

## Observed results

| Scenario | Blob | Files + skill + rclone |
|---|---|---|
| Agent A saves findings; B resumes, writes report, and finishes | Pass: exact bytes, remaining work, final status | Pass: same assertions after publish/pull |
| Two writers start from the same revision | With `if_version: 1`, one accepted, one `conflict` | Sequential bisync of independent local edits preserves both as `task.json.conflict1` and `.conflict2`; no canonical `task.json` remains |
| Three accepted object writes / local edits, publishing only the first and last | All three Blob versions readable | First and final retained; unpublished intermediate edit absent |
| Publish every rclone edit with unique backup directories | Same three Blob versions | All three revisions retained |
| Checkpoint references a missing artifact | Rejected before checkpoint commit | Upload succeeds; scripted resume validation detects the missing artifact |
| Fresh local state with saved recovery material and backend access | Original content recovered from phrase | Original content recovered from crypt password, salt, and remote configuration |
| Write outside an agent's permitted namespace | Scoped MCP request rejected | Same crypt credential can write outside the task prefix |
| Flip a byte in encrypted object content | Read rejected | Read rejected |
| Replace current state with valid, older ciphertext | Old head rejected as `rollback_detected` on the previously used device | Old content decrypts successfully |
| Search raw backend object bytes and names for synthetic canaries | No matches | No matches |

The conflict trial deliberately used rclone's default conflict-preserving policy
(`--conflict-resolve none --conflict-loser num`) and a separate bisync state
directory per device. It did not run overlapping bisync processes against the
same tree. An initial one-file fixture triggered rclone's all-files-changed
safety check; adding an unchanged sentinel made the fixture representative
without disabling that safeguard. All reported trials used the corrected fixture.

Conditional-write protection depends on supplying `if_version`; Blob does not
automatically resolve competing decisions. Its history records successful writes
to Blob, not every edit an agent makes in an unrelated local file. Rclone backups
also cannot preserve an edit that was overwritten before rclone observed it.
Immutable revision files or publishing each edit address that limitation.

Rclone's file convention is not an authorization boundary. Separate credentials,
OS isolation, or a wrapper could add one. Blob token scopes likewise do not
sandbox a coding agent with owner-level access to the daemon's files and keys.

Both tools authenticated modified ciphertext in the tested case. Blob's replay
test relied on existing local rollback memory; recovery into a new device does
not inherit that memory or solve malicious forks across devices. An independently
trusted checkpoint digest could detect a mismatched rclone artifact, but replaying
the matching checkpoint and artifact together requires additional freshness state.
The ciphertext scan is a canary check, not a cryptographic audit.

## Machine timings

Median of three trials, in seconds:

| Operation | Blob | Rclone baseline |
|---|---:|---:|
| Programmatic setup | 0.256 | 0.050 |
| Scripted sequential handoff | 0.028 | 0.303 |
| Fresh local-state recovery | 0.115 | 0.110 |

These are loopback timings for tiny fixtures with tools already installed.
Setup consists of two Blob homes, daemon startup, tokens and MCP initialization,
versus generating an rclone configuration and two local directories; those costs
are not equivalent. Handoff uses persistent MCP processes versus several rclone
process launches and explicit publish/pull. Recovery retains backend access and
saved key material. None of these numbers measures human setup time, internet
performance, scalability, or model task duration. No performance ranking is claimed.

The raw file counts and sizes are diagnostic only: scenarios create different
metadata, backups, and conflict files, so their totals are not a storage-efficiency
benchmark.

## Product implication

For a single developer doing sequential handoffs, the simpler rclone baseline
worked. Encryption and copying checkpoints alone do not distinguish Blob in this
experiment. The case for Blob is the packaged, enforced workflow around coordinated
writes, history, permissions, and validated handoffs. Further developer trials
should measure whether those benefits justify installation and learning costs.

A fair next user study would assign the same real tasks to both setups, observe
successful resumption without coaching, count manual interventions and repeated
work, and interview users after repeated use. That study has not been run here.

The [Google Drive follow-up](drive.md) measures cold encrypted snapshot uploads,
downloads, and recovery over a real connection using rclone transport for both
layouts. It is separate from the live S3 workflow tested here.

## Reproduce

Requires Python 3.11+, the Blob CLI, rclone, a MinIO executable, and AWS CLI.
No cloud credentials are needed: the harness generates disposable loopback-only
credentials and supplies an explicit rclone configuration for every operation.

```sh
python3 demo/compare_rclone.py \
  --blob /absolute/path/to/blob \
  --rclone /absolute/path/to/rclone \
  --minio /absolute/path/to/minio \
  --aws /absolute/path/to/aws \
  --runs 3 --output /tmp/blob-rclone-results.json
```

The harness stops its daemons/server and removes temporary state. Only sanitized
observations, binary identities, and timings enter the result file. Runtime
assertions must pass before a result file is written. This is a manually invoked
comparison; it adds no production dependency on rclone or MinIO.

References: [rclone crypt](https://rclone.org/crypt/),
[bisync conflicts and limitations](https://rclone.org/bisync/),
[backup directory behavior](https://rclone.org/docs/#backup-dir-string),
[official release](https://github.com/rclone/rclone/releases/tag/v1.76.1).
