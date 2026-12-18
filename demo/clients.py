#!/usr/bin/env python3
"""Check generated registration with installed vendor CLIs without altering user config."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

binary = str(Path(os.environ.get("BLOB_BINARY", "target/debug/blob")).resolve())
user_configs = [Path.home() / ".claude.json", Path(os.environ.get("CODEX_HOME", Path.home() / ".codex")) / "config.toml"]
user_configs += [Path.home() / ".agents/skills/blob/SKILL.md", Path.home() / ".claude/skills/blob/SKILL.md"]
before = {p: p.read_bytes() if p.exists() else None for p in user_configs}
with tempfile.TemporaryDirectory(prefix="blob-client-registration-") as directory:
    root = Path(directory)
    env = {**os.environ, "BLOB_HOME": str(root / "locker"), "CLAUDE_CONFIG_DIR": str(root / "claude")}
    for key in ("BLOB_TOKEN", "BLOB_MASTER_SECRET", "BLOB_PASSPHRASE"):
        env.pop(key, None)
    def run(args):
        result = subprocess.run(args, env=env, cwd=root, text=True, capture_output=True, timeout=60)
        assert result.returncode == 0, (args[0], result.stdout, result.stderr)
        return result.stdout
    def cli(*args):
        return json.loads(run([binary, *args, "--json"]))
    try:
        cli("init", "--yes", "--insecure-file-key")
        config = root / "config.toml"
        connected = cli("connect", "codex", "--config-file", str(config), "--skill", "--skill-dir", str(root / "skills"))
        assert Path(connected["skill"]["path"]).read_bytes() == (Path(__file__).resolve().parent.parent / "skills/blob/SKILL.md").read_bytes()
        entry = tomllib.loads(config.read_text())["mcp_servers"]["blob"]
        assert entry["env"]["BLOB_HOME"] == env["BLOB_HOME"], "Generated BLOB_HOME must be a string path"
        assert all(isinstance(value, str) for value in entry["env"].values()), "MCP env must map names to strings"
        executable = os.environ.get("BLOB_CODEX_BINARY") or shutil.which("codex")
        assert executable, "Install the Codex CLI or set BLOB_CODEX_BINARY"
        arguments = [executable, "mcp", "get", "blob", "--json"]
        # Transient overrides exercise the real CLI's parser, without replacing its home/config.
        for name, value in entry.items():
            if isinstance(value, dict):
                for key, item in value.items():
                    arguments += ["-c", "mcp_servers.blob." + name + "." + key + "=" + json.dumps(item)]
            else:
                arguments += ["-c", "mcp_servers.blob." + name + "=" + json.dumps(value)]
        registered = json.loads(run(arguments))
        assert registered["transport"]["command"] == entry["command"], registered
        assert registered["transport"]["env"]["BLOB_HOME"] == env["BLOB_HOME"]
        connected = cli("connect", "claude-code", "--skill")
        assert Path(connected["skill"]["path"]) == root / "claude/skills/blob/SKILL.md"
        repeated = cli("connect", "claude-code", "--skill")
        assert not repeated["changed"] and not repeated["skill"]["changed"]
        result = run(["claude", "mcp", "get", "blob"])
        assert "blob" in result and entry["command"] in result, result
        print("PASS: installed Claude Code and Codex CLIs recognize registration; bundled skills installed idempotently; user configs and skills unchanged")
    finally:
        subprocess.run([binary, "daemon", "stop", "--json"], env=env, capture_output=True, timeout=10)
        assert {p: p.read_bytes() if p.exists() else None for p in user_configs} == before, "User configuration was changed"
