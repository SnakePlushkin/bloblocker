"""blob.locker: encrypted portable agent memory through the local daemon."""
import base64
import json
from . import _native

class BlobError(Exception):
    def __init__(self, message, code="internal", hint=None):
        super().__init__(message)
        self.code, self.hint = code, hint
class ConflictError(BlobError): pass
class NotFoundError(BlobError): pass
class ForbiddenError(BlobError): pass
class IntegrityError(BlobError): pass
class RollbackDetectedError(BlobError): pass
class DaemonUnavailableError(BlobError): pass
_ERRORS = {"conflict": ConflictError, "not_found": NotFoundError, "forbidden": ForbiddenError,
           "integrity_error": IntegrityError, "rollback_detected": RollbackDetectedError,
           "daemon_unavailable": DaemonUnavailableError}
class Record(dict):
    """Result supporting both key and attribute access."""
    def __getattr__(self, key):
        try: return self[key]
        except KeyError: raise AttributeError(key) from None

def _record(value):
    if isinstance(value, dict): return Record({k: _record(v) for k, v in value.items()})
    if isinstance(value, list): return [_record(v) for v in value]
    return value

def _ref(namespace_or_uri, name=None):
    if name is None:
        if not namespace_or_uri.startswith("blob://"):
            raise ValueError("Use a blob:// URI or namespace and name")
        return {"uri": namespace_or_uri}
    return {"namespace": namespace_or_uri, "name": name}

class Locker:
    def __init__(self, token=None): self._token = token
    def _call(self, method, params):
        params = {k: v for k, v in params.items() if v is not None}
        reply = json.loads(_native.call(method, json.dumps(params), self._token))
        if "error" in reply:
            e = reply["error"]
            raise _ERRORS.get(e["code"], BlobError)(e["message"], e["code"], e.get("hint"))
        return _record(reply["result"])
    def put(self, namespace, name, content, *, tags=None, meta=None, ttl=None, if_version=None, content_type=None):
        encoding = "base64" if isinstance(content, bytes) else "utf8"
        if encoding == "base64": content = base64.b64encode(content).decode("ascii")
        return self._call("obj.put", dict(namespace=namespace, name=name, content=content, encoding=encoding,
                         tags=tags or [], meta=meta or {}, ttl=ttl, if_version=if_version, content_type=content_type))
    def get(self, namespace_or_uri, name=None, *, lines=None, bytes=None, version=None,
            max_tokens=8000, encoding="utf8", include_deleted=False):
        return self._call("obj.get", dict(**_ref(namespace_or_uri, name), lines=lines, bytes=bytes,
                          version=version, max_tokens=max_tokens, encoding=encoding, include_deleted=include_deleted))
    def list(self, namespace=None, *, recursive=False, tags=None, name_prefix=None, include_deleted=False):
        params = dict(namespace=namespace, recursive=recursive, tags=tags or [], name_prefix=name_prefix,
                      include_deleted=include_deleted, limit=200)
        while True:
            result = self._call("obj.list", params)
            yield from result.get("objects", result.get("namespaces", []))
            if not result.get("next_cursor"): break
            params["cursor"] = result.next_cursor
    def versions(self, namespace_or_uri, name=None):
        return self._call("obj.versions", _ref(namespace_or_uri, name)).versions
    def restore(self, namespace_or_uri, name=None, *, version):
        return self._call("obj.restore", dict(**_ref(namespace_or_uri, name), version=version))
    def delete(self, namespace_or_uri, name=None):
        return self._call("obj.delete", _ref(namespace_or_uri, name))
    def checkpoint(self, *, task, status, summary, next_action, **fields):
        return self._call("ckpt.save", dict(task=task, status=status, summary=summary, next_action=next_action, **fields))
    def resume(self, task=None, *, namespace=None, version=None, include_done=False, limit=10):
        return self._call("ckpt.resume", dict(task=task, namespace=namespace, version=version, include_done=include_done, limit=limit))

def connect(token=None):
    """Connect with an explicit token, BLOB_TOKEN, or the local admin credential."""
    return Locker(token)
