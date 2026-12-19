#!/usr/bin/env python3
"""Disposable CLI/MCP file-output regression checks."""
import json
import os
import pathlib
import subprocess
import tempfile
import unittest

from e2e import BINARY, MCP


class FileOutputTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="blob-file-check-")
        self.root = pathlib.Path(self.temp.name)
        self.work = self.root / "work"
        self.work.mkdir()
        self.env = {**os.environ, "BLOB_HOME": str(self.root / "locker"), "BLOB_BINARY": BINARY}
        for key in ("BLOB_TOKEN", "BLOB_MASTER_SECRET", "BLOB_PASSPHRASE"):
            self.env.pop(key, None)
        self.cli("init", "--yes", "--insecure-file-key")
        token = self.cli("token", "create", "--name", "file-check", "--scope", "projects/**:rw")["token"]
        self.client = MCP(self.env, self.work, token)
        self.note = self.client.tool("blob_put", {"namespace": "projects/test", "name": "note.txt", "content": "new content"})

    def cli(self, *args, code=0):
        result = subprocess.run([BINARY, *args, "--json"], env=self.env, capture_output=True, text=True, timeout=40)
        self.assertEqual(result.returncode, code, result.stderr)
        return json.loads(result.stdout)

    def tearDown(self):
        if hasattr(self, "client"):
            self.client.close()
        subprocess.run([BINARY, "daemon", "stop"], env=self.env, capture_output=True, timeout=10)
        self.temp.cleanup()

    def test_absolute_root_alias_is_supported(self):
        # macOS exposes /private/var through /var; emulate that alias on any Unix.
        alias = self.root / 'root-alias'
        alias.symlink_to(self.root, target_is_directory=True)
        self.client.tool('blob_get', {'uri': self.note['uri'], 'save_to': str(alias / 'work' / 'alias-note.txt')})
        self.assertEqual((self.work / 'alias-note.txt').read_text(), 'new content')
        # An alias below the authorized root must still be rejected.
        (self.work / 'loop').symlink_to(self.work, target_is_directory=True)
        self.client.tool('blob_get', {'uri': self.note['uri'], 'save_to': str(alias / 'work' / 'loop' / 'denied.txt')}, error='forbidden')
        self.assertFalse((self.work / 'denied.txt').exists())
        # An external alias chain resolving exactly to the root stays confined.
        chained = self.root / 'chained-alias'
        chained.symlink_to(self.work / 'loop', target_is_directory=True)
        self.client.tool('blob_get', {'uri': self.note['uri'], 'save_to': str(chained / 'chained.txt')})
        self.assertEqual((self.work / 'chained.txt').read_text(), 'new content')
        self.client.tool('blob_get', {'uri': self.note['uri'], 'save_to': str(chained / '.envrc')}, error='forbidden')
        self.assertFalse((self.work / '.envrc').exists())
        outside = self.root / 'outside'
        outside.mkdir()
        outside_alias = self.root / 'outside-alias'
        outside_alias.symlink_to(outside, target_is_directory=True)
        self.client.tool('blob_get', {'uri': self.note['uri'], 'save_to': str(outside_alias / 'denied.txt')}, error='forbidden')
        self.assertFalse((outside / 'denied.txt').exists())

    def test_output_preserves_existing_file(self):
        self.client.tool("blob_get", {"uri": self.note["uri"], "save_to": "fresh.txt"})
        self.assertEqual((self.work / "fresh.txt").read_text(), "new content")
        existing = self.work / "existing.txt"
        existing.write_text("keep me")
        existing.chmod(0o755)
        self.client.tool("blob_get", {"uri": self.note["uri"], "save_to": "existing.txt"}, error="forbidden")
        self.assertEqual(existing.read_text(), "keep me")
        self.assertEqual(existing.stat().st_mode & 0o777, 0o755)

    def test_output_rejects_sensitive_and_symlink_paths(self):
        (self.work / ".git/hooks").mkdir(parents=True)
        for name in (".git/hooks/test", ".envrc", ".GIT/config"):
            self.client.tool("blob_get", {"uri": self.note["uri"], "save_to": name}, error="forbidden")
        (self.work / "inside").mkdir()
        (self.work / "alias").symlink_to(self.work / "inside", target_is_directory=True)
        self.client.tool("blob_get", {"uri": self.note["uri"], "save_to": "alias/out.txt"}, error="forbidden")
        self.assertFalse((self.work / "inside/out.txt").exists())
        (self.work / "link").symlink_to(self.root, target_is_directory=True)
        self.client.tool("blob_get", {"uri": self.note["uri"], "save_to": "link/out.txt"}, error="forbidden")
        self.assertFalse((self.root / "out.txt").exists())

    def test_default_connection_is_scoped_and_does_not_invoke_client(self):
        config = self.root / 'claude.json'
        config.write_text(json.dumps({'keep': True, 'mcpServers': {'existing': {'command': 'other'}}}))
        bindir = self.root / 'bin'
        bindir.mkdir()
        marker = self.root / 'client-called'
        fake = bindir / 'claude'
        fake.write_text(f'#!/bin/sh\ntouch "{marker}"\nexit 1\n')
        fake.chmod(0o755)
        self.env['PATH'] = str(bindir) + os.pathsep + self.env['PATH']
        result = self.cli('connect', 'claude-code', '--config-file', str(config))
        self.assertTrue(result['configured'])
        self.assertFalse(marker.exists())
        settings = json.loads(config.read_text())
        self.assertTrue(settings['keep'])
        self.assertEqual(settings['mcpServers']['existing']['command'], 'other')
        token = settings['mcpServers']['blob']['env']['BLOB_TOKEN']
        client = MCP(self.env, self.work, token)
        try:
            client.tool('blob_put', {'namespace': 'projects/new', 'name': 'allowed', 'content': 'yes'})
            client.tool('blob_put', {'namespace': 'memory/preferences', 'name': 'denied', 'content': 'no'}, error='forbidden')
            client.tool('blob_get', {'namespace': 'private', 'name': 'denied'}, error='forbidden')
        finally:
            client.close()
        self.assertFalse(self.cli('connect', 'claude-code', '--config-file', str(config))['changed'])
        self.assertTrue(pathlib.Path(result['backup']).exists())
        config.write_text('{broken')
        self.cli('connect', 'claude-code', '--config-file', str(config), code=2)
        self.assertEqual(config.read_text(), '{broken')

    def test_admin_rotation_rejects_old_credential(self):
        old = (pathlib.Path(self.env['BLOB_HOME']) / 'admin.token').read_text()
        self.assertTrue(self.cli('token', 'rotate-admin')['rotated'])
        self.cli('status')
        denied = subprocess.run([BINARY, 'status', '--json'], env={**self.env, 'BLOB_TOKEN': old},
                                capture_output=True, text=True, timeout=10)
        self.assertEqual(denied.returncode, 4)
        self.cli('daemon', 'stop')
        self.cli('status')
        self.assertNotEqual((pathlib.Path(self.env['BLOB_HOME']) / 'admin.token').read_text(), old)

    def test_export_preserves_existing_files(self):
        destination = self.root / 'export'
        self.cli('export', str(destination))
        existing = destination / 'projects/test/note.txt'
        existing.write_text('keep existing export')
        existing.chmod(0o755)
        self.cli('export', str(destination), code=2)
        self.assertEqual(existing.read_text(), 'keep existing export')
        self.assertEqual(existing.stat().st_mode & 0o777, 0o755)

    def test_export_rejects_sensitive_names(self):
        self.client.tool("blob_put", {"namespace": "projects/test", "name": ".envrc", "content": "fixture"})
        destination = self.root / "export"
        self.cli("export", str(destination), code=2)
        self.assertFalse((destination / "projects/test/.envrc").exists())


if __name__ == "__main__":
    unittest.main()
