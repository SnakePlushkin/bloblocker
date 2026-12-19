#!/usr/bin/env python3
"""Profile disposable local lockers, including filesystem syncs on Linux.

Use --temp-dir on the filesystem to measure. Example:
  strace -ff -ttt -T -yy -o trace -e trace=fsync,fdatasync \
    python3 demo/profile_local.py --binary target/release/blob \
    --temp-dir /path/to/test-disk --output phases.json

Phase timestamps align with strace; output contains no credentials or contents.
"""
import argparse
import json
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import e2e
from benchmark_catalogues import process_running

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', required=True)
p.add_argument('--temp-dir', required=True)
p.add_argument('--output', required=True)
p.add_argument('--runs', type=int, default=8)
a = p.parse_args()
if not 1 <= a.runs <= 64:
    p.error('--runs must be between 1 and 64')
os.umask(0o077)
binary = str(Path(a.binary).resolve(strict=True))
e2e.BINARY = binary
with Path(binary).open('rb') as stream:
    binary_hash = hashlib.file_digest(stream, 'sha256').hexdigest()
report = {'binary_sha256': binary_hash, 'backend': 'local', 'daemon_worker_threads': 2,
          'fixture_bytes': 4096, 'phases': [], 'passed': False}
with tempfile.TemporaryDirectory(prefix='blob-io-', dir=a.temp_dir) as temp:
    root = Path(temp)
    env = {'PATH': '/usr/bin:/bin', 'HOME': str(root), 'BLOB_HOME': str(root/'home'),
           'BLOB_BINARY': binary, 'TOKIO_WORKER_THREADS': '2', 'RUST_LOG': 'warn'}
    client = None

    def cli(*args):
        result = subprocess.run([binary, *args, '--json'], env=env, cwd=root,
                                text=True, capture_output=True, timeout=120)
        if result.returncode:
            raise RuntimeError('CLI failed: ' + args[0])
        return json.loads(result.stdout)

    def measured(operation, call):
        start = time.time()
        before = time.perf_counter()
        result = call()
        elapsed = time.perf_counter()-before
        report['phases'].append({'operation': operation, 'start': start,
                                 'end': time.time(), 'elapsed_ms': elapsed*1000})
        return result

    try:
        measured('init', lambda: cli('init', '--yes', '--insecure-file-key', '--backend', 'local'))
        token = (root/'home/admin.token').read_text().strip()
        client = e2e.MCP(env, root, token, timeout=120)
        content = 'x'*4096
        obj = measured('first_write', lambda: client.tool('blob_put', {
            'namespace': 'projects', 'name': 'fixture', 'content': content}))
        assert client.tool('blob_get', {'uri': obj['uri']})['content'] == content
        for index in range(a.runs):
            obj = measured('repeat_write', lambda: client.tool('blob_put', {
                'namespace': 'projects', 'name': 'fixture', 'content': content,
                'if_version': index+1}))
            assert obj['version'] == index+2
        checkpoint = {'task': 'io-check', 'status': 'in_progress', 'summary': 'Fixture',
                      'next_action': 'Verify', 'artifacts': [{'uri': obj['uri']}]}
        for index in range(a.runs):
            measured('checkpoint', lambda: client.tool('blob_checkpoint', {
                **checkpoint, 'if_version': index}))
        for index in range(a.runs):
            value = measured('resume', lambda: client.tool('blob_resume', {'task': 'io-check'}))
            assert value['artifacts'][0]['exists']
            assert value['artifacts'][0]['version'] == a.runs+1
        report['passed'] = True
    finally:
        try:
            if client:
                client.close()
        finally:
            pid_path = root/'home/run/daemon.pid'
            pid = int(pid_path.read_text()) if pid_path.exists() else None
            try:
                subprocess.run([binary, 'daemon', 'stop', '--json'], env=env, cwd=root,
                               capture_output=True, timeout=15)
                if pid:
                    for _ in range(100):
                        if not process_running(pid):
                            break
                        time.sleep(.05)
                    else:
                        report['passed'] = False
                        raise RuntimeError('Disposable daemon did not stop')
            finally:
                Path(a.output).write_text(json.dumps(report, indent=2)+'\n')
print('Profile workload passed', flush=True)
