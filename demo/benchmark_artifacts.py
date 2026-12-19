#!/usr/bin/env python3
"""Compare checkpoint/resume latency with 1, 10 and 100 artifact references.

Each binary/trial gets a disposable locker. Fixture writes run through eight
persistent daemon IPC connections outside measured MCP calls. BLOB_TEST_S3_BUCKET and
AWS_ENDPOINT_URL select a caller-owned disposable cloud bucket; the caller must
delete the remote objects afterward. BLOB_TEST_S3_PREFIX optionally groups all
trial prefixes beneath a caller-selected parent. Results contain only hashes and timings.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import socket
import statistics
import subprocess
import tempfile
import threading
import time
import uuid

import e2e


def trial(binary, label, iteration, counts):
    e2e.BINARY = str(binary)
    timings = {}
    phase = 'setup'
    with tempfile.TemporaryDirectory(prefix='blob-batch-', dir='/tmp') as temp:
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
                code = 'cli_operation_failed'
                try:
                    code = json.loads(result.stdout).get('error', {}).get('code', code)
                except (ValueError, AttributeError):
                    pass
                raise RuntimeError({'error': {'code': code}})
            return json.loads(result.stdout)

        def measure(name, operation):
            nonlocal phase
            phase = name
            start = time.perf_counter()
            value = operation()
            timings[name] = round(time.perf_counter()-start, 4)
            return value

        backend = []
        if os.environ.get('BLOB_TEST_S3_BUCKET'):
            parent = os.environ.get('BLOB_TEST_S3_PREFIX', '').strip('/')
            prefix = (parent+'/' if parent else '')+'batch-'+uuid.uuid4().hex
            backend = ['--backend', 's3', '--bucket', os.environ['BLOB_TEST_S3_BUCKET'],
                       '--endpoint', os.environ['AWS_ENDPOINT_URL'], '--prefix', prefix]
        try:
            phase = 'initialization'
            initialized = cli('init', '--yes', '--insecure-file-key', *backend)
            token = (root/'home/admin.token').read_text().strip()
            content = ('artifact fixture\n'*256)[:4096]
            expected_hash = hashlib.sha256(content.encode()).hexdigest()
            authenticated = threading.Barrier(8, timeout=30)

            def seed(indices):
                try:
                    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
                        connection.settimeout(180)
                        connection.connect(str(root/'home/run/lockerd.sock'))
                        with connection.makefile('rwb') as wire:
                            def rpc(method, params, request_id):
                                wire.write(json.dumps({'jsonrpc':'2.0','id':request_id,
                                                       'method':method,'params':params}).encode()+b'\n')
                                wire.flush()
                                response = json.loads(wire.readline())
                                assert response.get('id') == request_id
                                if 'error' in response:
                                    raise AssertionError({'error':response['error'].get('data',{})})
                                return response['result']
                            rpc('auth.hello', {'token':token}, 1)
                            # Fixture setup must also work on the baseline, whose
                            # per-call MCP authentication can race with writes.
                            authenticated.wait()
                            return [(i, rpc('obj.put', {
                                'namespace': 'projects' if i % 2 == 0 else 'artifacts',
                                'name': f'fixture-{i}.txt', 'content': content}, i+2)) for i in indices]
                except Exception:
                    authenticated.abort()
                    raise

            phase = 'fixture creation'
            with ThreadPoolExecutor(max_workers=8) as pool:
                groups = list(pool.map(seed, [range(i, max(counts), 8) for i in range(8)]))
            fixtures = [item[1] for item in sorted(item for group in groups for item in group)]
            phase = 'MCP connection'
            client = e2e.MCP(env, root, token, timeout=180)
            for count in counts:
                task = f'benchmark-{count}'
                references = [{'uri': item['uri']} for item in fixtures[:count]]
                measure(f'checkpoint_{count}', lambda: client.tool('blob_checkpoint', {
                    'task': task, 'status': 'in_progress', 'summary': 'Artifact benchmark',
                    'next_action': 'Verify pinned evidence', 'artifacts': references, 'if_version': 0}))
                resumed = measure(f'resume_{count}', lambda: client.tool('blob_resume', {'task': task}))
                expected = [item['uri']+'@1' for item in fixtures[:count]]
                assert [a['uri'] for a in resumed['checkpoint']['artifacts']] == expected
                assert [a['uri'] for a in resumed['artifacts']] == expected
                assert all(a['exists'] and a['version'] == 1 and a['size'] == 4096
                           and a['sha256'] == expected_hash for a in resumed['artifacts'])
                print(f'{label} trial {iteration}: {count} artifacts PASS',flush=True)
            phase = 'pinned version and recovery validation'
            client.tool('blob_put', {'namespace':'projects', 'name':'fixture-0.txt',
                                    'content':'A later revision', 'if_version':1})
            pinned = client.tool('blob_resume', {'task':f'benchmark-{max(counts)}'})
            assert pinned['artifacts'][0]['version'] == 1
            assert pinned['artifacts'][0]['sha256'] == expected_hash
            phrase = root/'phrase'
            phrase.write_text(initialized['recovery_phrase'])
            recovered = {**env, 'BLOB_HOME':str(root/'recovered')}
            homes.append(recovered)
            recover_backend = backend or ['--path',str(root/'home/store')]
            phase = 'recovery initialization'
            cli('init','--recover','--phrase-file',str(phrase),'--yes','--insecure-file-key',
                *recover_backend,custom_env=recovered)
            phase = 'recovered pinned read'
            assert cli('get',fixtures[0]['uri']+'@1',custom_env=recovered)['content'] == content
            return {'label':label, 'iteration':iteration, 'seconds':timings, 'passed':True}
        except Exception as error:
            detail = type(error).__name__
            if error.args and isinstance(error.args[0],dict):
                code = error.args[0].get('error',{}).get('code')
                if isinstance(code,str) and code.replace('_','').isalnum():
                    detail += ':'+code
            raise RuntimeError(f'{label} trial {iteration} failed during {phase} ({detail})') from None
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
    parser.add_argument('--binary',action='append',required=True,help='LABEL=/path/to/blob')
    parser.add_argument('--runs',type=int,default=3)
    parser.add_argument('--counts',type=int,nargs='+',default=[1,10,100])
    parser.add_argument('--output',type=Path,required=True)
    args = parser.parse_args()
    if not 1 <= args.runs <= 20 or not args.counts or any(n < 1 or n > 100 for n in args.counts):
        parser.error('Use 1–20 runs and artifact counts between 1 and 100')
    counts = sorted(set(args.counts))
    binaries = {}
    for item in args.binary:
        label,separator,path = item.partition('=')
        if not separator or not label or label in binaries:
            parser.error('--binary needs a unique LABEL=/path/to/blob')
        binaries[label] = Path(path).resolve(strict=True)
    os.umask(0o077)
    hashes = {}
    for label,path in binaries.items():
        with path.open('rb') as binary:
            hashes[label] = hashlib.file_digest(binary,'sha256').hexdigest()
    report = {'backend':'s3' if os.environ.get('BLOB_TEST_S3_BUCKET') else 'local',
              'binaries':hashes, 'artifact_counts':counts, 'fixture_bytes':4096,
              'fixture_namespaces':['projects','artifacts'], 'fixture_connections':8,
              'fixture_transport':'persistent daemon IPC', 'measured_transport':'stdio MCP',
              'trials':[], 'passed':False}
    try:
        for iteration in range(1,args.runs+1):
            order = list(binaries.items())
            if iteration % 2 == 0:
                order.reverse()
            for label,binary in order:
                report['trials'].append(trial(binary,label,iteration,counts))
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
