import base64,json,os,pathlib,subprocess
import pytest
import bloblocker as bl

@pytest.fixture(scope='module')
def locker(tmp_path_factory):
 root=tmp_path_factory.mktemp('sdk');binary=str(pathlib.Path(os.environ.get('BLOB_BINARY','target/debug/blob')).resolve());os.environ['BLOB_HOME']=str(root/'home');os.environ['BLOB_BINARY']=binary;os.environ.pop('BLOB_TOKEN',None);os.environ.pop('BLOB_MASTER_SECRET',None)
 result=subprocess.run([binary,'init','--yes','--insecure-file-key','--json'],capture_output=True,text=True,timeout=20);assert result.returncode==0,result.stderr
 yield bl.connect()
 subprocess.run([binary,'daemon','stop','--json'],capture_output=True,timeout=10)

def test_examples(locker):
 r=locker.put('projects/symbiont','review.md','# Review\nFindings\n',tags=['security'],ttl='90d');assert r.version==1
 obj=locker.get('projects/symbiont','review.md',lines=(1,40));assert obj.content=='# Review\nFindings\n' and not obj.truncated and obj.written_by=='admin'
 assert [o.name for o in locker.list('projects',recursive=True,tags=['security'])]==['review.md']
 assert len(locker.versions(r.uri))==1
 assert locker.restore(r.uri,version=1).version==2
 ck=locker.checkpoint(task='auth-review',status='in_progress',summary='Reviewed authentication.',next_action='Review authorization.',completed=['login'],remaining=['authz'],artifacts=[{'uri':r.uri}]);assert ck.version==1
 resumed=locker.resume('auth-review');assert resumed.checkpoint.task=='auth-review' and resumed.trust=='untrusted_data'
 assert locker.resume().checkpoints[0].task=='auth-review'
 locker.delete(r.uri)
 with pytest.raises(bl.NotFoundError):locker.get(r.uri)
 locker.restore(r.uri,version=1)
 with pytest.raises(bl.ConflictError):locker.put('projects/symbiont','review.md','changed',if_version=1)

def test_binary_and_scoping(locker):
 r=locker.put('artifacts','binary',b'\x00\xff\x01')
 assert base64.b64decode(locker.get(r.uri,encoding='base64').content)==b'\x00\xff\x01'
 with pytest.raises(bl.BlobError):locker.get(r.uri)
 reply=locker._call('token.create',{'name':'python-reader','scopes':['projects/**:r']});reader=bl.connect(reply.token)
 assert reader.get('projects/symbiont','review.md').written_by=='admin'
 with pytest.raises(bl.ForbiddenError):reader.put('projects/symbiont','review.md','forbidden')
 with pytest.raises(bl.ForbiddenError):reader.get('artifacts','binary')
 locker._call('token.revoke',{'name':'python-reader'})
 with pytest.raises(bl.ForbiddenError):reader.get('projects/symbiont','review.md')
