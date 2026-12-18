#!/usr/bin/env python3
"""Compare CLI/MCP latency using disposable lockers and a caller-owned test bucket.

Use --binary before=/path/to/old/blob --binary after=/path/to/new/blob.
With BLOB_TEST_S3_BUCKET and AWS_ENDPOINT_URL set, each trial uses a unique remote
prefix. The caller must remove the disposable bucket afterward. Credentials,
recovery phrases, object contents and provider account IDs are never reported.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time
import uuid

import e2e


def trial(binary, label, iteration):
    e2e.BINARY = str(binary)
    phase = 'setup'
    timings = {}
    with tempfile.TemporaryDirectory(prefix='blob-perf-', dir='/tmp') as temp:
        root = Path(temp)
        env = {k: v for k, v in os.environ.items() if k not in (
            'BLOB_TOKEN', 'BLOB_MASTER_SECRET', 'BLOB_PASSPHRASE')}
        env.update(BLOB_HOME=str(root/'home'), BLOB_BINARY=str(binary), RUST_LOG='warn')
        homes = [env]
        client = None

        def cli(*args, custom_env=None):
            result = subprocess.run([str(binary), *args, '--json'], env=custom_env or env,
                                    capture_output=True, text=True, timeout=60)
            if result.returncode:
                raise RuntimeError('CLI operation failed')
            return json.loads(result.stdout)

        def measure(name, operation):
            nonlocal phase
            phase = name
            started = time.perf_counter()
            result = operation()
            timings[name] = round(time.perf_counter()-started, 4)
            return result

        backend = []
        if os.environ.get('BLOB_TEST_S3_BUCKET'):
            backend = ['--backend', 's3', '--bucket', os.environ['BLOB_TEST_S3_BUCKET'],
                       '--endpoint', os.environ['AWS_ENDPOINT_URL'], '--prefix', 'perf-'+uuid.uuid4().hex]
        try:
            initialized = measure('init', lambda: cli('init', '--yes', '--insecure-file-key', *backend))
            token = (root/'home/admin.token').read_text().strip()
            client = e2e.MCP(env, root, token)
            content = ('performance fixture\n'*205)[:4096]
            obj = measure('put_4k', lambda: client.tool('blob_put', {
                'namespace': 'projects', 'name': 'benchmark.txt', 'content': content}))
            read = measure('get_4k', lambda: client.tool('blob_get', {'uri': obj['uri']}))
            assert read['content'] == content
            measure('put_4k_warm', lambda: client.tool('blob_put', {
                'namespace':'projects', 'name':'benchmark.txt', 'content':content}))
            measure('checkpoint', lambda: client.tool('blob_checkpoint', {
                'task':'benchmark', 'status':'in_progress', 'summary':'Benchmark fixture',
                'next_action':'Verify recovery', 'artifacts':[{'uri':obj['uri']}]}))
            resumed = measure('resume_task', lambda: client.tool('blob_resume', {'task':'benchmark'}))
            assert resumed['artifacts'][0]['exists']
            discovered = measure('discover', lambda: client.tool('blob_resume', {}))
            assert len(discovered['checkpoints']) == 1
            phrase = root/'phrase'
            phrase.write_text(initialized['recovery_phrase'])
            recovered = {**env, 'BLOB_HOME':str(root/'recovered')}
            homes.append(recovered)
            recover_backend = backend or ['--path',str(root/'home/store')]
            measure('recover', lambda: cli('init','--recover','--phrase-file',str(phrase),
                    '--yes','--insecure-file-key',*recover_backend,custom_env=recovered))
            assert cli('get',obj['uri'],custom_env=recovered)['content'] == content
            return {'label':label,'iteration':iteration,'seconds':timings,'passed':True}
        except Exception:
            raise RuntimeError(f'{label} trial {iteration} failed during {phase}') from None
        finally:
            try:
                if client:
                    client.close()
            finally:
                for home in homes:
                    subprocess.run([str(binary),'daemon','stop','--json'],env=home,
                                   capture_output=True,timeout=15)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', action='append', required=True, help='LABEL=/path/to/blob')
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.runs <= 20:
        parser.error('--runs must be between 1 and 20')
    binaries = {}
    for item in args.binary:
        label, separator, path = item.partition('=')
        if not separator or not label or label in binaries:
            parser.error('--binary needs a unique LABEL=/path/to/blob')
        binaries[label] = Path(path).resolve(strict=True)
    os.umask(0o077)
    hashes = {}
    for label,path in binaries.items():
        with path.open('rb') as binary:
            hashes[label] = hashlib.file_digest(binary,'sha256').hexdigest()
    report = {'backend':'s3' if os.environ.get('BLOB_TEST_S3_BUCKET') else 'local',
              'binaries':hashes,'trials':[]}
    try:
        for iteration in range(1,args.runs+1):
            # Alternate order to reduce systematic warm-up or network-time bias.
            order = list(binaries.items())
            if iteration % 2 == 0:
                order.reverse()
            for label,binary in order:
                report['trials'].append(trial(binary,label,iteration))
                print(f'{label} trial {iteration}: PASS',flush=True)
        report['median_seconds'] = {
            label:{name:round(statistics.median(t['seconds'][name] for t in report['trials']
                   if t['label']==label),4) for name in report['trials'][0]['seconds']}
            for label in binaries}
        report['passed'] = True
    finally:
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report['median_seconds'],indent=2))


if __name__ == '__main__':
    main()
