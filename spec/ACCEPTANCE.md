# Release acceptance

Record results in [verification](VERIFICATION.md). Test packaged binaries on each
native platform; automated runs do not substitute for human trials.

## Native platform checks

Verify the release using the [signing guide](SIGNED-RELEASES.md), then run from a checkout:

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

Client checks require installed Claude Code and Codex CLIs. Set
`BLOB_OPENCODE_BINARY` to also check OpenCode 1.x. These use temporary registrations
without invoking models. For MCP Inspector, use a supported Node version:

```sh
npm install -g @modelcontextprotocol/inspector@2.19.0
python3 demo/inspector.py
```

### Native key storage

Run `sh scripts/test-keyring.sh` with the same `BLOB_BINARY`. Linux requires GNOME
Keyring and D-Bus; macOS requires a disposable account with an unlocked login
keychain. The script checks key storage, restart, recovery and cleanup. Record
OS, CPU, binary SHA-256 and result.

### S3-compatible storage

With Go installed, run MinIO conformance locally:

```sh
go install github.com/minio/minio@v0.0.0-20260212201848-7aac2a2c5b7c
BLOB_TEST_S3_BINARY="$(go env GOPATH)/bin/minio" bash scripts/test-s3.sh
```

The default container backend is RustFS 1.0.7. Live provider tests must use
disposable data and include conditional writes, pagination, concurrency and
CLI/MCP recovery. See [storage support](STORAGE.md) for tested providers.

## Two-person trial

Use one new participant on Linux and one on macOS, with agent clients installed
and signed in. Give each the README and release, then time installation through
the [cross-agent demo](../demo/demo.md). Target: under five minutes, with both
authors in checkpoint history and the final report saved.

Record OS/CPU, release hash, elapsed time and delays over 30 seconds. Fix blockers
and retest with a new participant. Exclude secrets and private model output.

## Publish a reviewed candidate

The [release workflow](SIGNED-RELEASES.md#run-the-workflow) creates a draft after
checks and signing pass. Review its notes and assets before publishing.
