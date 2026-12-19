# Start locally, then connect your agents

Blob stores encrypted files and explicit task checkpoints. Local storage is the
default; S3-compatible storage is the only remote backend. You can use a local
locker without a cloud account or a Blob subscription.

## Install

For a source checkout, build with the Rust version required in `Cargo.toml`:

```sh
cargo build --release -p blob-cli --locked
export PATH="$PWD/target/release:$PATH"
blob --version
```

Prebuilt Linux/macOS binaries are available in [v0.1.0-rc.1](https://github.com/tarnover/bloblocker/releases/tag/v0.1.0-rc.1).
With Cosign 3 or newer installed, run the signed installer from a trusted checkout:

```sh
sh scripts/install-github-release.sh v0.1.0-rc.1
export PATH="$HOME/.local/bin:$PATH"
blob --version
```

The installer verifies the workflow identity and artifact hash before installing
into `~/.local/bin`. See [signed releases](spec/SIGNED-RELEASES.md) for manual
verification and offline installation.

For upgrades, repeat the installer. A failed copy preserves the old installation;
running daemons keep their current executable until restarted. When your agent
sessions are idle, run `blob daemon stop` followed by `blob daemon start` to use
the updated daemon, then restart the clients. Do not run `blob init` again for an
existing locker. Published release availability and native platform checks are
recorded in [verification](spec/VERIFICATION.md).

## Create a local locker

```sh
blob init
blob doctor
```

Write down the recovery phrase privately and answer the two word checks. It
restores keys, not deleted storage. If no OS keyring is available, Blob asks for
a passphrase to protect the local key; `blob daemon start` unlocks it after a
restart. Keep the phrase and passphrase out of agent prompts and repository files.

## Connect a client and its handoff skill

Run the commands for your clients:

```sh
blob connect claude-code --skill
blob connect codex --skill
blob connect opencode --skill
```

Restart the selected clients. Registration installs the MCP connection and the
bundled `blob` skill. Repeating it is safe; changed configuration and skill files
are backed up. Omitting `--skill` preserves the existing MCP-only behavior.

Claude Code uses `~/.claude/skills/blob` (or `CLAUDE_CONFIG_DIR/skills/blob`). Codex
uses `~/.agents/skills/blob`, independently of its `CODEX_HOME` config directory.
OpenCode uses `~/.config/opencode/skills/blob` (respecting `XDG_CONFIG_HOME`).
Its connector preserves JSON/JSONC comments and other settings, backs up changes,
and detects an existing V1/V2 MCP layout or the installed CLI version. For a new
config without an installed CLI it defaults to V2; `--opencode-format v1` or `v2`
selects explicitly. Configuration goes to `OPENCODE_CONFIG` when set, otherwise
`~/.config/opencode/opencode.jsonc` if present, or `opencode.json`. Existing
project-level overrides still take precedence in OpenCode.
`--skill-dir PATH` selects an explicit skills root and adds `blob/SKILL.md` below
it. With `--config-file`, also supply `--skill-dir` so an isolated configuration
cannot accidentally install a global skill. Other MCP clients can use
`blob connect print` and the bundled skill instructions manually.

Skill installation does not change client approval settings or tool permissions.
Connections retain the existing default `**:rw` token scopes. To restrict a
connection, use explicit `--scope` arguments or `--scope-preset safe`; see
[storage and tokens](README.md#storage-and-tokens).

Personal skill locations follow the official
[Codex skill documentation](https://learn.chatgpt.com/docs/build-skills) and
[Claude Code skill documentation](https://code.claude.com/docs/en/skills).
OpenCode layouts follow its [V1](https://opencode.ai/v1/docs/mcp-servers/) and
[V2](https://opencode.ai/docs/mcp-servers/) MCP documentation.

## Try a handoff

Ask the first agent:

> Use Blob to review this project's README and identify one useful improvement.
> Save the findings in projects/my-project as readme-review.md. Checkpoint the task
> as readme-review, leaving implementation for another session.

In a fresh agent session, ask:

> Use Blob to resume readme-review. Read the saved artifact version, make the
> proposed improvement if it fits my request, verify it, and checkpoint the result.

Inspect the saved state:

```sh
blob ckpt show readme-review
blob ls projects/my-project
blob log projects/my-project/readme-review.md
```

The checkpoint records the author and exact artifact revisions. New checkpoint
references are pinned even when the caller supplies an unversioned URI. Updates
should supply `if_version` from the last read so another agent's work cannot be
silently replaced. A missing or inaccessible artifact must be resolved before
relying on it. A skill guides the agent; it does not guarantee that a model will
invoke the tools correctly.

After a storage timeout, reread the object or resume the task before retrying:
the write may already be saved. Reconcile the current state and keep `if_version`.

## Parallel sessions and Git worktrees

Start each agent in its own worktree, sharing the same locker. MCP checkpoints
refresh `context.repo`, `branch`, `commit` (full HEAD SHA), `worktree` and `cwd`
on every save. Custom context fields are retained. The repository is its origin
URL with credentials, query and fragment removed, or its common Git directory
when no usable origin exists. Linked worktrees therefore share repository identity
while keeping their own branches and commits.

Use distinct task IDs such as `app-auth` and `app-api` for independent work.
Reuse the task ID when another agent takes over the same work. Resume the task,
verify its recorded commit against the checkout, and update with `if_version`.
Git handles source commits, pushes and merges; Blob records task state and evidence.
A checkpoint does not save uncommitted changes or guarantee a clean worktree.

By default discovery uses the MCP process's startup directory. `context.cwd` can
select another existing directory inside its allowed roots. Omit it when moving
a task to a new session's worktree. Set `auto_context: false` to preserve supplied
context for another checkout. Detached checkouts record `branch: "HEAD"`; unborn
branches omit `commit`. Outside Git, or if Git is unavailable or times out, only
`cwd` and custom fields remain. Discovery is local and bounded to two seconds.
The Python SDK and direct IPC keep their explicit-context behavior.

## Add remote storage when needed

See the [provider matrix and S3 setup](spec/STORAGE.md). Keep using the local
locker until remote storage is useful. S3 setup creates a separate locker with
a separate `BLOB_HOME`; changing a backend setting is not a migration command.
Drive and other file-sync services are not live Blob backends.
