#!/usr/bin/env python3
"""Compare local publication latency across namespace sizes and writer counts.

Only disposable lockers are used. Each trial has a fresh daemon, 4 KiB objects,
pre-authenticated persistent IPC connections, and two daemon worker threads.
Untimed fixtures may be built on a faster filesystem, then copied while stopped.
No personal locker, cloud account, or client configuration is accessed.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import os
import platform
import re
import shutil
from pathlib import Path
import socket
import statistics
import sys
import subprocess
import tempfile
import threading
import time
import tomllib


class Connection:
    def __init__(self, home, token):
        self.socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.socket.settimeout(180)
        self.socket.connect(str(home / 'run/lockerd.sock'))
        self.wire = self.socket.makefile('rwb')
        self.sequence = 0
        self.call('auth.hello', {'token': token})

    def call(self, method, params):
        self.sequence += 1
        self.wire.write(json.dumps({'jsonrpc': '2.0', 'id': self.sequence,
                                   'method': method, 'params': params}).encode() + b'\n')
        self.wire.flush()
        response = json.loads(self.wire.readline())
        assert response.get('id') == self.sequence
        if 'error' in response:
            raise RuntimeError('Benchmark RPC failed: ' +
                               str(response['error'].get('data', {}).get('code', 'unknown')))
        return response['result']

    def close(self):
        self.wire.close()
        self.socket.close()


def percentile(samples, fraction):
    return sorted(samples)[max(0, math.ceil(len(samples) * fraction) - 1)]


def process_running(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    status = subprocess.run(['ps', '-o', 'stat=', '-p', str(pid)],
                            capture_output=True, text=True, timeout=5)
    return status.returncode == 0 and bool(status.stdout.strip()) and not status.stdout.lstrip().startswith('Z')


def daemon_memory(pid):
    if sys.platform.startswith('linux'):
        status = Path(f'/proc/{pid}/status').read_text().splitlines()
        peak = int(next(line for line in status if line.startswith('VmHWM:')).split()[1])
        return {'peak_daemon_rss_kib': peak, 'rss_measurement': 'Linux VmHWM'}
    # ps reports current RSS in KiB on macOS, not the process high-water mark.
    result = subprocess.run(['ps', '-o', 'rss=', '-p', str(pid)],
                            capture_output=True, text=True, check=True, timeout=5)
    return {'peak_daemon_rss_kib': None, 'final_daemon_rss_kib': int(result.stdout.strip()),
            'rss_measurement': 'final resident memory; peak unavailable'}


def stop(binary, home, env):
    pid_file = home / 'run/daemon.pid'
    if not pid_file.exists():
        return
    pid = int(pid_file.read_text())
    subprocess.run([str(binary), 'daemon', 'stop', '--json'], env=env,
                   capture_output=True, timeout=15)
    for _ in range(200):
        if not process_running(pid):
            return
        time.sleep(.05)
    raise RuntimeError('Disposable benchmark daemon did not stop')


def trial(binary, label, iteration, count, widths, operations, directory, fixture_directory):
    content = ('catalogue fixture\n' * 256)[:4096]
    assert len(content) == 4096
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(('BLOB_', 'AWS_'))}
    env.update(TOKIO_WORKER_THREADS='2', RUST_LOG='error')
    with (tempfile.TemporaryDirectory(prefix='blob-bench-', dir=directory) as temp,
          tempfile.TemporaryDirectory(prefix='blob-fixture-', dir=fixture_directory) as seed):
        home, seed_home = Path(temp) / 'home', Path(seed) / 'home'
        seed_env = {**env, 'BLOB_HOME': str(seed_home)}
        fixture_client = None
        try:
            initialized = subprocess.run(
                [str(binary), 'init', '--yes', '--insecure-file-key', '--json'],
                env=seed_env, capture_output=True, timeout=60)
            assert initialized.returncode == 0, 'Benchmark initialization failed'
            fixture_client = Connection(seed_home, (seed_home / 'admin.token').read_text().strip())
            fixtures = [fixture_client.call('obj.put', {'namespace': 'projects',
                'name': f'fixture-{index}.txt', 'content': content, 'if_version': 0})
                for index in range(count)]
            fixture_client.call('ckpt.save', {'task': 'benchmark', 'status': 'in_progress',
                'summary': 'Benchmark fixture', 'next_action': 'Validate references',
                'if_version': 0, 'artifacts': [{'uri': item['uri'] + '@1'} for item in fixtures[-10:]]})
        finally:
            if fixture_client:
                fixture_client.close()
            stop(binary, seed_home, seed_env)
        # Copy only a stopped, disposable locker; measured writes use the target filesystem.
        shutil.copytree(seed_home, home, ignore=shutil.ignore_patterns('run'))
        config_path = home / 'config.toml'
        config = config_path.read_text()
        old_store = Path(tomllib.loads(config)['backend']['path'])
        relative_store = old_store.relative_to(seed_home)
        config, replacements = re.subn(r'(?m)^path = .*$',
            lambda _: 'path = ' + json.dumps(str(home / relative_store), ensure_ascii=False), config)
        assert replacements == 1
        config_path.write_text(config)
        env['BLOB_HOME'] = str(home)
        clients = []
        try:
            started = subprocess.run([str(binary), 'daemon', 'start', '--json'],
                env=env, capture_output=True, timeout=60)
            assert started.returncode == 0, 'Benchmark daemon restart failed'
            token = (home / 'admin.token').read_text().strip()
            clients = [Connection(home, token) for _ in range(max(widths))]
            expected = {index: 1 for index in range(max(widths))}
            measurements = []

            def measure(operation, width, total, call):
                barrier = threading.Barrier(width, timeout=30)
                def execute(worker):
                    timings = []
                    barrier.wait()
                    for _ in range(total // width):
                        start = time.perf_counter()
                        call(worker)
                        timings.append((time.perf_counter() - start) * 1000)
                    return timings
                with ThreadPoolExecutor(max_workers=width) as pool:
                    start = time.perf_counter()
                    samples = [value for group in pool.map(execute, range(width)) for value in group]
                    elapsed = time.perf_counter() - start
                measurements.append({'operation': operation, 'concurrency': width, 'operations': len(samples),
                    'seconds': round(elapsed, 6), 'operations_per_second': round(len(samples) / elapsed, 2),
                    'p50_ms': round(statistics.median(samples), 3),
                    'p95_ms': round(percentile(samples, .95), 3),
                    'latency_ms': [round(value, 3) for value in samples]})

            def write(worker):
                clients[worker].call('obj.put', {'namespace': 'projects',
                    'name': f'fixture-{worker}.txt', 'content': content,
                    'if_version': expected[worker]})
                expected[worker] += 1

            def listing(worker):
                result = clients[worker].call('obj.list', {'namespace': 'projects', 'limit': 10})
                assert len(result['objects']) == 10
                assert result['next_cursor'] == '10'

            def resume(worker):
                result = clients[worker].call('ckpt.resume', {'task': 'benchmark'})
                assert len(result['artifacts']) == 10
                assert all(item['exists'] and item['version'] == 1 and item['size'] == 4096
                           for item in result['artifacts'])

            # Warm metadata reads consistently after the daemon restart.
            listing(0)
            resume(0)
            for width in widths:
                measure('update', width, operations, write)
                for index in range(width):
                    read = clients[0].call('obj.get', {'namespace': 'projects',
                        'name': f'fixture-{index}.txt'})
                    assert read['version'] == expected[index]
                    assert read['content'] == content
                # Reads use the same number of clients, in separate phases.
                read_operations = math.ceil(32 / width) * width
                measure('list', width, read_operations, listing)
                measure('resume', width, read_operations, resume)
                print(f'{label} trial {iteration}, {count} objects, {width} clients: PASS', flush=True)
            pid = int((home / 'run/daemon.pid').read_text())
            return {'label': label, 'iteration': iteration, 'namespace_objects': count,
                    **daemon_memory(pid), 'measurements': measurements, 'passed': True}
        finally:
            for client in clients:
                client.close()
            stop(binary, home, env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', action='append', required=True, help='LABEL=/path/to/blob')
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--counts', type=int, nargs='+', default=[100, 1000])
    parser.add_argument('--writers', type=int, nargs='+', default=[1, 8, 32])
    parser.add_argument('--operations', type=int, default=32)
    parser.add_argument('--temp-dir', type=Path, required=True, help='Directory on the tested filesystem')
    parser.add_argument('--fixture-dir', type=Path, help='Filesystem for untimed fixture setup (defaults to --temp-dir)')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if (not 1 <= args.runs <= 20 or not 1 <= min(args.writers) <= max(args.writers) <= 32
            or not max(args.writers) + 10 <= min(args.counts) <= max(args.counts) <= 10000
            or not 1 <= args.operations <= 4096
            or any(args.operations % width for width in args.writers)):
        parser.error('Use 1–20 runs, 1–32 writers, at least 10 untouched objects, and operations divisible by every width')
    binaries = {}
    for value in args.binary:
        label, separator, path = value.partition('=')
        if not separator or not label or label in binaries:
            parser.error('--binary needs a unique LABEL=/path/to/blob')
        binaries[label] = Path(path).resolve(strict=True)
    os.umask(0o077)
    report = {'platform': {'system': platform.system(), 'release': platform.release(),
                           'machine': platform.machine(), 'python': platform.python_version()},
              'backend': 'local', 'fixture_bytes': 4096, 'daemon_worker_threads': 2,
              'transport': 'persistent authenticated daemon IPC',
              'fixture_setup': 'fresh stopped locker copied to measured filesystem; metadata reads warmed',
              'operations_per_width': args.operations, 'trials': [], 'binaries': {},
              'passed': False}
    for label, path in binaries.items():
        with path.open('rb') as binary:
            report['binaries'][label] = hashlib.file_digest(binary, 'sha256').hexdigest()
    try:
        for iteration in range(1, args.runs + 1):
            order = list(binaries.items())
            if iteration % 2 == 0:
                order.reverse()
            for count in args.counts:
                for label, binary in order:
                    report['trials'].append(trial(binary, label, iteration, count,
                        args.writers, args.operations, args.temp_dir, args.fixture_dir or args.temp_dir))
                    args.output.write_text(json.dumps(report, indent=2) + '\n')
        report['passed'] = True
    finally:
        args.output.write_text(json.dumps(report, indent=2) + '\n')


if __name__ == '__main__':
    main()
