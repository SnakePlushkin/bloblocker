#!/usr/bin/env python3
"""Exercise a real legacy binary and the new CLI using a disposable locker.

Set BLOB_TEST_LEGACY_BINARY to an earlier release, and BLOB_BINARY to this build.
"""
import json
import os
import pathlib
import subprocess
import tempfile


def main():
    current = str(pathlib.Path(os.environ.get('BLOB_BINARY', 'target/debug/blob')).resolve())
    legacy = os.environ.get('BLOB_TEST_LEGACY_BINARY')
    if not legacy:
        raise SystemExit('Set BLOB_TEST_LEGACY_BINARY to an earlier release binary.')
    legacy = str(pathlib.Path(legacy).resolve())
    with tempfile.TemporaryDirectory(prefix='blob-migration-') as directory:
        root = pathlib.Path(directory)
        store = root / 'store'
        env = {**os.environ, 'BLOB_HOME': str(root / 'home')}
        for name in ('BLOB_TOKEN', 'BLOB_MASTER_SECRET', 'BLOB_PASSPHRASE'):
            env.pop(name, None)

        def cli(binary, *args, data=None, denied=False):
            result = subprocess.run([binary, *args, '--json'], input=data, text=True,
                                    capture_output=True, timeout=40,
                                    env={**env, 'BLOB_BINARY': binary})
            # Never print init output: it contains the disposable recovery phrase.
            if denied:
                assert result.returncode != 0, args[0]
            elif result.returncode:
                raise AssertionError(f'{args[0]} failed ({result.returncode})')
            return json.loads(result.stdout)

        try:
            cli(legacy, 'init', '--yes', '--insecure-file-key', '--path', str(store))
            cli(legacy, 'put', 'projects/legacy/note', data='legacy content')
            cli(legacy, 'daemon', 'stop')
            before = {p.relative_to(store): p.read_bytes() for p in (store / 'ns').rglob('*') if p.is_file()}
            state = cli(current, 'doctor')
            assert not state['ok'] and 'projects/legacy' in state['unauthenticated_namespaces']
            cli(current, 'get', 'projects/legacy/note', denied=True)
            assert cli(current, 'doctor', '--migrate-namespace-keys')['ok']
            assert cli(current, 'get', 'projects/legacy/note')['content'] == 'legacy content'
            assert all((store / path).read_bytes() == content for path, content in before.items())
            assert not cli(current, 'doctor', '--migrate-namespace-keys')['authenticated_namespace_keys']
            cli(current, 'daemon', 'stop')
            # Earlier readers can still read the content; index writes omit new fields.
            assert cli(legacy, 'get', 'projects/legacy/note')['content'] == 'legacy content'
            cli(legacy, 'put', 'projects/old-client/note', data='older client')
            cli(legacy, 'daemon', 'stop')
            assert cli(current, 'get', 'projects/legacy/note')['content'] == 'legacy content'
            assert 'projects/old-client' in cli(current, 'doctor')['unauthenticated_namespaces']
            assert cli(current, 'doctor', '--migrate-namespace-keys')['ok']
            assert cli(current, 'get', 'projects/old-client/note')['content'] == 'older client'
            print('PASS: legacy migration, unchanged objects, restart and old/new-client interoperability')
        finally:
            subprocess.run([current, 'daemon', 'stop', '--json'], env={**env, 'BLOB_BINARY': current},
                           capture_output=True, timeout=10)


if __name__ == '__main__':
    main()
