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
        cli("connect", "codex", "--config-file", str(config))
        entry = tomllib.loads(config.read_text())["mcp_servers"]["blob"]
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
        cli("connect", "claude-code")
        result = run(["claude", "mcp", "get", "blob"])
        assert "blob" in result and entry["command"] in result, result
        print("PASS: installed Claude Code and Codex CLIs recognize generated registration; user configs unchanged")
    finally:
        subprocess.run([binary, "daemon", "stop", "--json"], env=env, capture_output=True, timeout=10)
