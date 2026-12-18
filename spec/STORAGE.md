# Storage support

Blob initially supports local directories and the S3-compatible API. Local is
the default. There is no hosted Blob service or native Drive/Dropbox backend.

| Backend | Verification | Intended use |
|---|---|---|
| Local directory | Linux runtime and cross-process conditional writes pass | Start without cloud credentials; keep data on this machine |
| MinIO | Disposable local-server conformance and CLI/MCP acceptance pass | Self-hosted S3-compatible storage |
| RustFS 1.0.7 | Disposable local-server conformance and CLI/MCP acceptance pass | Self-hosted S3-compatible storage |
| AWS S3 | Live conformance and optimized CLI/MCP/recovery acceptance pass; disposable us-west-2 bucket | Bring your own bucket |
| Cloudflare R2 | Live conformance and optimized CLI/MCP/recovery acceptance pass; disposable bucket | Bring your own bucket |
| Other S3-compatible services | Not certified by the API label alone | Validate required conditional writes and run a disposable handoff/recovery trial |

Evidence and remaining native-platform checks are in [verification](VERIFICATION.md).
See [measured performance](PERFORMANCE.md) for paired before/after timings, exact
build revisions and successful cleanup of the disposable cloud buckets.
This is a tested-provider matrix, not a guarantee about every service version or
deployment configuration.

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

## Backups and other providers

Rclone can copy a stopped local Blob store as an encrypted snapshot. Keep recovery
material separately. Do not infer live concurrent-write support from a successful
snapshot restore or put a live locker on a sync mount without equivalent backend
guarantees. See the [Drive experiment](comparisons/drive.md) for measured snapshot
costs and its cleanup limitation.
