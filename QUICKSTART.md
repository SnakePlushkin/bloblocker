# Start locally, then connect your agents

## Install

On macOS or Linux:

```sh
curl -fsSL https://blob.locker/install.sh | sh
```

Choose your apps, save the recovery phrase and complete the word checks. Then
restart the apps. Setup verifies the release, configures your terminal path,
creates a local locker if needed and connects your clients. Existing lockers
are kept. Open a new terminal to use `blob`.

For installation only, use `sh -s -- --no-setup` at the end of the command.
Add `--no-modify-path` to leave shell files unchanged, or `--prefix PATH` to
choose the install directory. [Read the installer](https://blob.locker/install.sh).

From a repository checkout, build with the Rust version in `Cargo.toml`:

```sh
cargo build --release -p blob-cli --locked
export PATH="$PWD/target/release:$PATH"
```

See [signed releases](spec/SIGNED-RELEASES.md) for manual verification. To upgrade,
repeat the installer, then restart the daemon and clients when idle:
`blob daemon stop` followed by `blob daemon start`. Do not reinitialize the locker.

## Manual setup

If you skipped guided setup:

```sh
blob init
blob doctor
```

Write down the recovery phrase privately and complete the word checks. Recovery
requires both the phrase and stored data. If no OS keyring is available, Blob
asks for a passphrase; use `blob daemon start` to unlock after restarting.
Keep both secrets out of agent prompts and repository files.

### Connect more apps

Run the commands for your clients, then restart them:

```sh
blob connect claude-code --skill
blob connect codex --skill
blob connect opencode --skill
blob connect claude-desktop
blob connect cursor
```

These register MCP; `--skill` also installs the handoff skill for coding agents.
Changed files are backed up.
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
