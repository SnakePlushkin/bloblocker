# Storage support

Blob uses local directories or S3-compatible storage. Local storage is the default.

| Backend | Status |
|---|---|
| Local directory | Tested on Linux and macOS |
| AWS S3, Cloudflare R2, DigitalOcean Spaces, Vultr | Live conformance and handoff/recovery tests pass |
| MinIO, RustFS 1.0.7 | Local-server conformance and handoff/recovery tests pass |
| Google Cloud Storage XML API | Unsupported: failed required S3 write preconditions |
| Other S3-compatible services | Require conditional-write and handoff/recovery validation |

See [verification](VERIFICATION.md) and [benchmarks](PERFORMANCE.md).

## Create a separate S3 locker

Configure credentials through environment variables, an AWS profile or a credential
process. Native SSO is not compiled in; use a credential process when needed.

```sh
export BLOB_HOME="$HOME/.blob-remote"
blob init --backend s3 --bucket YOUR_BUCKET --prefix blob/ --region YOUR_REGION
blob doctor --backend-probe
blob connect claude-code --skill
```

For other providers, add `--endpoint https://YOUR_S3_ENDPOINT` and use their
required region. Start with a dedicated empty prefix. Initialization checks
conditional writes and rejects incompatible backends; the probe creates and
removes temporary objects. A passing probe is not a full provider validation.

Keep `BLOB_HOME` set for later commands. `blob connect` records it for the client,
backing up the previous registration. Restart the client afterward.

This creates a new locker, not a migration. To recover an existing remote locker,
use a fresh `BLOB_HOME`, the same backend arguments and `blob init --recover`.
Enter the original recovery phrase privately.

## Backups

Stop the daemon before snapshotting a local store. Keep recovery material
separately. File-sync mounts are not supported as live backends.
