# Release acceptance

The executed results are recorded in [VERIFICATION.md](VERIFICATION.md) in the source repository. A successful cross-build does not certify native execution. Do not fill in the human trial results from an automated run.

## Native platform checks

On each Linux/macOS machine, build or download the matching archive and checksum, then run:

```sh
scripts/install.sh dist/blob-TARGET.tar.gz /tmp/blob-acceptance
export BLOB_BINARY=/tmp/blob-acceptance/bin/blob
python3 demo/e2e.py
python3 demo/worktrees.py
python3 -m venv /tmp/blob-sdk-acceptance
/tmp/blob-sdk-acceptance/bin/pip install dist/MATCHING_WHEEL.whl pytest
/tmp/blob-sdk-acceptance/bin/python -m pytest -q python/tests
python3 demo/clients.py
```

The worktree check runs three independent MCP processes against one locker and
validates Git context, handoffs, concurrent checkpoint updates, and V1/V2 OpenCode
configuration. Set `BLOB_OPENCODE_BINARY` to an installed OpenCode 1.x executable
to also check a real client connection with disposable configuration.

The vendor CLI check requires installed Claude Code and Codex CLIs. It uses temporary registrations and does not invoke a model. The Inspector check requires Node 26.12.1 or another version accepted by Inspector 2.19.0:

```sh
npm install -g @modelcontextprotocol/inspector@2.19.0
python3 demo/inspector.py
```

### Native key storage

Run `sh scripts/test-keyring.sh` with the same `BLOB_BINARY` as above. On Linux
the script uses GNOME Keyring on a private D-Bus session. On macOS use a
disposable account with its login keychain unlocked. The Mac test creates a
temporary locker and one Keychain entry for its random locker ID. It verifies
`secret_mode = "keyring"`, the absence of `secret.key`, and decryption after a
daemon restart. It then removes that entry, recovers into a fresh home using
the phrase over stdin, restarts again, and verifies the original content.
Cleanup removes the recreated entry and checks that it is gone. Record the OS,
CPU, binary SHA-256 and result.

Windows currently has only the SDK IPC client. A daemon is not implemented
and Windows is not an MVP release blocker.

### S3-compatible storage

To reproduce MinIO conformance without relying on retired binary downloads:

```sh
go install github.com/minio/minio@v0.0.0-20260212201848-7aac2a2c5b7c
BLOB_TEST_S3_BINARY="$(go env GOPATH)/bin/minio" bash scripts/test-s3.sh
```

The script uses disposable local storage and credentials, runs pagination and concurrent CAS tests, and repeats the recovery/MCP flow. The default container backend is RustFS 1.0.7. Use a disposable bucket and suitable credentials for live AWS/R2 testing. Both providers passed directly executed conformance and optimized release acceptance on 2026-12-18; see [verification](VERIFICATION.md) and the [performance report](PERFORMANCE.md) for revisions, measurements and cleanup evidence.

## Two-person trial

Recruit two people who have not seen the project: one on clean Linux and one on clean macOS, with Claude Code and Codex CLI already installed and signed in. Give each the README and release archive (or the versioned hosted installer after publication). Start the clock before installation. Follow [the cross-agent demo](../demo/demo.md), using the bundled `demo/sample-app`. Stop when checkpoint history shows both client authors and the final report is present. Each trial must finish in less than five minutes. Record every delay exceeding 30 seconds, fix the cause, and repeat with a new participant if familiarity would bias the result.

| Trial | Participant | OS / CPU | Release hash | Elapsed | Delays / outcome |
|---|---|---|---|---|---|
| Linux | Pending | Pending | Pending | Not run | Pending |
| macOS | Pending | Pending | Pending | Not run | Pending |

No recovery phrases, credentials, tokens or private model output should be included in the trial record.

## Publish a reviewed candidate

Public GitHub candidates use the [signed release workflow](SIGNED-RELEASES.md).
Manual runs validate the build and signing; version tags create draft releases
after all checks pass. Review the draft before publishing.
