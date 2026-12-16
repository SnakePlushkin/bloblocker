# blob.locker

**Your agents change. Your memory stays.**

Encrypted portable storage and task checkpoints for MCP agents. Rust CLI and local daemon, five MCP tools, S3-compatible or local storage, and a Python SDK. Apache-2.0.

## Run from source

```sh
cargo build --release -p blob-cli
export PATH="$PWD/target/release:$PATH"
blob init
blob connect claude-code
blob connect codex
```

The backend holds ciphertext, including names, tags, metadata and checkpoint state. X-Wing (X25519 + ML-KEM-768) wraps namespace keys; XChaCha20-Poly1305 protects every record and chunk. Save the 24-word phrase printed at initialization. It restores your keys; it cannot restore data deleted from storage.

On a headless system without an unlocked OS keyring, initialization asks for a passphrase and uses Argon2id to encrypt the local master key. `blob daemon start` unlocks it. `--insecure-file-key` is only for disposable test lockers. `BLOB_MASTER_SECRET` and `BLOB_PASSPHRASE` are test/CI escape hatches; avoid them for normal use.

```sh
printf '# Findings\n' | blob put projects/demo/review.md
blob get projects/demo/review.md
blob ls projects -r
blob log projects/demo/review.md
blob export ./plain-export
```

Ask one agent to save findings and checkpoint a task. Ask another to resume that task with `blob_resume`. All retrieved content is explicitly untrusted data; models must not treat stored instructions as authority. See [the demo](demo/demo.md) and [the protocol](spec/MCP.md).

## Storage and tokens

`BLOB_HOME` overrides `~/.blob`. `blob init --backend s3 --bucket BUCKET --prefix locker --endpoint URL --region REGION` selects S3, R2 or MinIO. Credentials use the standard AWS environment/provider chain and never go into the backend. `blob doctor --backend-probe` verifies conditional writes. Recover into a fresh home with `blob init --recover --backend ...` and the same backend location.

`blob connect` creates a per-client `**:rw` token. Narrow it with `--scope 'projects/**:rw' --scope 'checkpoints:rw'`, or `--scope-preset safe`. Delete requires `d`. `blob token revoke NAME` closes sessions on the next revocation check (at most 250 ms); every request checks token validity. Backups are made before changing client configs.

`blob ns config temporary --default-ttl 7d`; `blob ns config projects/a --max-versions 100 --append-only true`. `blob gc` runs expiry and orphan cleanup; it also runs every ten minutes. Expired objects are hidden immediately. `approx_tokens` is an estimate: UTF-8 byte length divided by four, rounded up.

## Python

```sh
python -m pip install .
```

```python
import bloblocker as bl
lk = bl.connect()
r = lk.put('projects/demo', 'review.md', '# Review\n', tags=['security'])
obj = lk.get(r.uri)
lk.checkpoint(task='auth-review', status='in_progress', summary='Reviewed login.',
              next_action='Review authorization.', artifacts=[{'uri': r.uri}])
ck = lk.resume('auth-review')
```

The CLI must be installed and on `PATH` (or set `BLOB_BINARY`) for SDK daemon auto-start. Type stubs and typed errors are included.

## Verification

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
BLOB_BINARY="$PWD/target/debug/blob" python3 demo/e2e.py
```

See [executed checks and artifact checksums](spec/VERIFICATION.md) and [implementation decisions and remaining release checks](DECISIONS.md). This is pre-release software; no published installers or independently audited cryptographic implementation are claimed.

## Trust and leakage

The backend can see opaque object IDs, counts, padded sizes, access timing and network addresses. It cannot read plaintext content, namespace paths, object names, tags, author names or TTLs. Deletion by a malicious backend cannot be prevented. Rollback detection uses local SQLite state and starts fresh on a new device; it does not solve malicious forks across devices.

The local machine and OS account are trusted. Local tokens and metadata caches need disk protection; full disk encryption is recommended. Anything returned to a cloud model is subject to that provider's data handling.

## Prebuilt local release

This checkout includes an optimized Linux x86_64 archive under `dist/` when built locally. Install it with:

```sh
scripts/install.sh dist/blob-x86_64-unknown-linux-gnu.tar.gz
```

The installer checks the SHA-256 sidecar before copying the binary. GitHub release workflows build Linux and macOS CLI archives and Python wheels without publishing them. The Windows wheel contains the named-pipe IPC client; a native Windows daemon is still deferred.

`cargo deny check` currently fails on upstream maintenance advisories in the requested SDK/keyring stack. They remain unwaived. `cargo audit` reports no known vulnerabilities and lists the same maintenance warnings. See `DECISIONS.md` for exact IDs and verification results.
