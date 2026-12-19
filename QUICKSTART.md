# Start locally, then connect your agents

## Install

Clone the repository and install the signed Linux/macOS release. Requires
[Cosign 3 or newer](https://docs.sigstore.dev/cosign/system_config/installation/):

```sh
git clone https://github.com/tarnover/bloblocker.git
cd bloblocker
sh scripts/install-github-release.sh v0.1.0-rc.1
export PATH="$HOME/.local/bin:$PATH"
blob --version
```

To build from source instead, use the Rust version in `Cargo.toml`:

```sh
cargo build --release -p blob-cli --locked
export PATH="$PWD/target/release:$PATH"
```

See [signed releases](spec/SIGNED-RELEASES.md) for manual verification. To upgrade,
repeat the installer, then restart the daemon and clients when idle:
`blob daemon stop` followed by `blob daemon start`. Do not reinitialize the locker.

## Create a local locker

```sh
blob init
blob doctor
```

Write down the recovery phrase privately and complete the word checks. Recovery
requires both the phrase and stored data. If no OS keyring is available, Blob
asks for a passphrase; use `blob daemon start` to unlock after restarting.
Keep both secrets out of agent prompts and repository files.

## Connect a client and its handoff skill

Run the commands for your clients, then restart them:

```sh
blob connect claude-code --skill
blob connect codex --skill
blob connect opencode --skill
```

These register MCP and install the Blob skill, backing up changed files.
The default token scope is `**:rw`; use `--scope-preset safe` or explicit `--scope`
arguments to restrict it. Client approval settings stay unchanged.

For custom installations, `--skill-dir PATH` selects the skills root and is
required with `--config-file`. OpenCode honors `OPENCODE_CONFIG` and detects
V1/V2 layouts; `--opencode-format v1` or `v2` overrides detection. Other MCP
clients can use `blob connect print` and [the skill](skills/blob/SKILL.md).

## Try a handoff

Ask the first agent:

> Use Blob to review this project's README. Save one useful improvement in
> projects/my-project as readme-review.md and checkpoint the task as readme-review.

In another agent session:

> Use Blob to resume readme-review. Read the saved finding, implement the
> improvement if appropriate, verify it, and checkpoint the result.

Inspect the saved state:

```sh
blob ckpt show readme-review
blob ls projects/my-project
blob log projects/my-project/readme-review.md
```

Checkpoints pin artifact versions. Use the last checkpoint's `version` as
`if_version` when updating; reload and reconcile on conflict. After a timeout, reread before
retrying because the write may have committed. Blob saves explicit task state,
not conversations.

## Parallel sessions and Git worktrees

Use one worktree per session and share the locker. Give independent tasks distinct
IDs; reuse an ID for handoffs. MCP checkpoints record repository, branch, HEAD and
worktree. Verify that context before continuing. Git handles code commits and
merges; checkpoints do not save uncommitted changes.

MCP discovers context from its working directory. Omit `context.cwd` when handing
off to a new worktree; use `auto_context: false` for manual context. Supply context explicitly
with the Python SDK. See the [MCP reference](spec/MCP.md#blob_checkpoint).

## Add remote storage when needed

Follow [S3 setup](spec/STORAGE.md) to create a separate remote locker or recover
one on another machine. Changing a backend setting does not migrate local data.
