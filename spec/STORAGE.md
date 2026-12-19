# Storage support

Blob supports local directories and the S3-compatible API. Local is
the default. There is no hosted Blob service or native Drive/Dropbox backend.

| Backend | Verification | Intended use |
|---|---|---|
| Local directory | Linux runtime and cross-process conditional writes pass | Start without cloud credentials; keep data on this machine |
| MinIO | Disposable local-server conformance and CLI/MCP acceptance pass | Self-hosted S3-compatible storage |
| RustFS 1.0.7 | Disposable local-server conformance and CLI/MCP acceptance pass | Self-hosted S3-compatible storage |
| AWS S3 | Live conformance and optimized CLI/MCP/recovery acceptance pass; disposable us-west-2 bucket | Bring your own bucket |
| Cloudflare R2 | Live conformance and optimized CLI/MCP/recovery acceptance pass; disposable bucket | Bring your own bucket |
| DigitalOcean Spaces | Live conformance and CLI/MCP/recovery acceptance pass | Bring your own bucket |
| Vultr Object Storage | Live conformance and CLI/MCP/recovery acceptance pass | Bring your own bucket |
| Google Cloud Storage XML API | Current S3 backend is incompatible; live writes ignored ETag preconditions and Blob refused initialization | Requires a dedicated generation-aware adapter |
| Other S3-compatible services | Not certified by the API label alone | Validate required conditional writes and run a disposable handoff/recovery trial |

Evidence and remaining native-platform checks are in [verification](VERIFICATION.md).
See [measured performance](PERFORMANCE.md) for paired before/after timings, exact
build revisions and successful cleanup of the disposable cloud buckets.
This is a tested-provider matrix, not a guarantee about every service version or
deployment configuration.

DigitalOcean Spaces and Vultr Object Storage passed live checks on 2026-12-19 UTC: conditional creation,
stale-write rejection, 1,001-object pagination, 800 concurrent updates, and the
full CLI/MCP/recovery suite. Tests used isolated prefixes in existing buckets;
all test objects were removed.

Google Cloud Storage is not a drop-in S3 backend for Blob. Its XML API uses
[generation preconditions for writes](https://docs.cloud.google.com/storage/docs/request-preconditions).
Even with the AWS SDK checksum compatibility setting, live tests accepted both
an existing-object create and a stale replacement using S3 ETag headers. Blob's
initialization probe rejected the backend. No Google Cloud support is claimed.

## Create a separate S3 locker

Use your existing AWS credential provider configuration, such as environment
credentials, shared profiles, or a credential process. Credentials are not saved
in the storage backend. Native SSO support is not compiled in; use a credential
process if your provider requires it.

```sh
export BLOB_HOME="$HOME/.blob-remote"
blob init --backend s3 --bucket YOUR_BUCKET --prefix blob/ --region YOUR_REGION
blob doctor --backend-probe
blob connect claude-code --skill
# Or: blob connect codex --skill
```

For another provider, add `--endpoint https://YOUR_S3_ENDPOINT` and use its
required region. Use a dedicated empty prefix. Initialization probes conditional
write behavior and refuses a backend that fails it; `blob doctor --backend-probe`
can check again. The probe creates and removes disposable objects under the
configured prefix. A successful probe does not replace a full provider trial.

Keep `BLOB_HOME` set for subsequent CLI commands. `blob connect` records that
home for its client, replacing that client's previous Blob registration with a
backup. Restart the client after changing its registration.

This creates a new locker; it does not move an existing local locker. To recover
an existing S3 locker on another machine, use a fresh `BLOB_HOME`, the same backend
arguments, and `blob init --recover`, entering the original phrase privately.

## Backups

Stop the daemon before taking a snapshot of a local store. Keep recovery material
separately. File-sync mounts are not supported as live backends; a successful
snapshot restore does not establish safe concurrent writes.
