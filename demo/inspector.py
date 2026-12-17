#!/usr/bin/env python3
"""Acceptance against the official MCP Inspector CLI (installed separately)."""
import json
import os
import pathlib
import shutil
import subprocess
import tempfile

binary = str(pathlib.Path(os.environ.get("BLOB_BINARY", "target/debug/blob")).resolve())
inspector = os.environ.get("BLOB_INSPECTOR") or shutil.which("mcp-inspector")
assert inspector, "Install @modelcontextprotocol/inspector or set BLOB_INSPECTOR"
with tempfile.TemporaryDirectory(prefix="blob-inspector-") as directory:
    root = pathlib.Path(directory)
    env = {**os.environ, "BLOB_HOME": str(root / "locker"), "MCP_CATALOG_PATH": str(root / "catalog.json")}
    for key in ("BLOB_TOKEN", "BLOB_MASTER_SECRET", "BLOB_PASSPHRASE"):
        env.pop(key, None)
    def cli(*args):
        result = subprocess.run([binary, *args, "--json"], env=env, capture_output=True, text=True, timeout=30)
        assert result.returncode == 0, (args, result.stdout, result.stderr)
        return json.loads(result.stdout)
    def inspect(method, *args):
        result = subprocess.run([inspector, "--cli", "--config", str(root / "config.json"), "--server", "blob",
                                 "--method", method, *args], env=env, capture_output=True, text=True, timeout=40)
        assert result.returncode == 0, (method, result.stdout, result.stderr)
        return json.loads(result.stdout)
    try:
        cli("init", "--yes", "--insecure-file-key")
        token = cli("token", "create", "--name", "inspector", "--scope", "**:rw")["token"]
        config = root / "config.json"
        config.write_text(json.dumps({"mcpServers": {"blob": {"command": binary, "args": ["mcp"],
            "env": {"BLOB_HOME": env["BLOB_HOME"], "BLOB_TOKEN": token}}}}))
        config.chmod(0o600)
        tools = inspect("tools/list")
        assert {t["name"] for t in tools["tools"]} == {"blob_put", "blob_get", "blob_list", "blob_checkpoint", "blob_resume"}
        result = inspect("tools/call", "--tool-name", "blob_put", "--tool-arg", "namespace=projects/inspector",
                         "name=note", "content=Inspector round-trip")
        assert not result.get("isError"), result
        uri = result["structuredContent"]["uri"]
        result = inspect("tools/call", "--tool-name", "blob_get", "--tool-arg", "uri=" + uri)
        assert result["structuredContent"]["content"] == "Inspector round-trip"
        print("PASS: official MCP Inspector lists all five tools and completes put/get")
    finally:
        subprocess.run([binary, "daemon", "stop", "--json"], env=env, capture_output=True, timeout=10)
