#!/usr/bin/env python3
"""Check installed release connections without changing real app configurations."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

binary = str(Path(sys.argv[1]).resolve())
# Keep Unix socket paths short on macOS. This locker contains only disposable data.
with tempfile.TemporaryDirectory(prefix='blob-setup-', dir='/tmp') as folder:
    root = Path(folder)
    env = {**os.environ, 'BLOB_HOME': str(root / 'locker')}

    def run(*args):
        result = subprocess.run([binary, *args], env=env, capture_output=True, text=True, timeout=30)
        if result.returncode:
            raise RuntimeError(f'blob {args[0]} failed (exit {result.returncode})')
        return json.loads(result.stdout)

    try:
        run('--json', 'init', '--yes', '--insecure-file-key')
        clients = [(client, None) for client in ('claude-desktop', 'claude-code', 'codex', 'opencode', 'cursor')]
        for client, layout in clients + [('opencode', 'v1'), ('opencode', 'v2')]:
            label = client + (f' {layout}' if layout else '')
            config = root / label / ('config.toml' if client == 'codex' else 'config.json')
            skills = root / label / 'skills'
            args = ['connect', client, '--config-file', str(config)]
            if client in ('claude-code', 'codex', 'opencode'):
                args += ['--skill', '--skill-dir', str(skills)]
            if layout:
                args += ['--opencode-format', layout]
            result = run(*args)
            assert result['configured'] is True, client
            content = config.read_bytes()
            parsed = tomllib.loads(content.decode()) if client == 'codex' else json.loads(content)
            if client == 'codex':
                server = parsed['mcp_servers']['blob']
            elif client == 'opencode':
                servers = parsed['mcp'] if layout == 'v1' or 'blob' in parsed['mcp'] else parsed['mcp']['servers']
                server = servers['blob']
            else:
                server = parsed['mcpServers']['blob']
            environment = server['environment'] if client == 'opencode' else server['env']
            assert all(isinstance(value, str) for value in environment.values()), client
            command = server['command']
            assert (command[0] if isinstance(command, list) else command) == binary, client
            assert run(*args)['configured'] is True, client
            assert config.read_bytes() == content, f'{client}: repeat connection changed config'
            if '--skill' in args:
                assert (skills / 'blob/SKILL.md').is_file(), client
            print(f'PASS: {label} configuration and repeat connection')
    finally:
        subprocess.run([binary, 'daemon', 'stop'], env=env, stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=15)
