"""Use only freshly generated locker IDs and delete only their disposable credentials."""
from concurrent.futures import ThreadPoolExecutor
import ctypes
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import tempfile
import time
import tomllib


class Credential(ctypes.Structure):
    _fields_ = [("flags", w.DWORD), ("kind", w.DWORD), ("target", w.LPWSTR),
                ("comment", w.LPWSTR), ("modified", w.FILETIME), ("size", w.DWORD),
                ("blob", ctypes.c_void_p), ("persist", w.DWORD)]


def remove_test_entry(account):
    assert re.fullmatch(r"(admin:)?[a-f0-9]{32}", account)
    target = account + ".blob.locker"
    api = ctypes.windll.advapi32
    entry = ctypes.POINTER(Credential)()
    assert api.CredReadW(target, 1, 0, ctypes.byref(entry)), "Missing test credential"
    try:
        assert entry.contents.persist == 2, "Expected CRED_PERSIST_LOCAL_MACHINE"
    finally:
        api.CredFree(entry)
        assert api.CredDeleteW(target, 1, 0), "Disposable credential cleanup failed"


def main(root):
    binary = os.environ["BLOB_BINARY"]
    env = dict(os.environ)
    for name in ("BLOB_TOKEN", "BLOB_MASTER_SECRET", "BLOB_PASSPHRASE"):
        env.pop(name, None)
    original, recovered, fallback = [root / name for name in ("home space \u2603", "recovered", "fallback")]
    phrase = root / "phrase"
    password = secrets.token_urlsafe()

    def cli(home, *args, data=None, check=True):
        local = dict(env, BLOB_HOME=str(home))
        if home == fallback:
            local["BLOB_PASSPHRASE"] = password
        result = subprocess.run([binary, *args, "--json"], input=data, capture_output=True,
                                env=local, encoding="utf8", timeout=35)
        if not check:
            return
        assert result.returncode == 0, (args[:2], result.returncode, result.stderr)
        return json.loads(result.stdout)

    def stop(home):
        cli(home, "daemon", "stop", check=False)
        for _ in range(100):
            if not (home / "run/daemon.pid").exists():
                return
            time.sleep(.05)
        raise AssertionError("Daemon failed to stop")

    def clear(home):
        config = home / "config.toml"
        if config.exists():
            settings = tomllib.loads(config.read_text(encoding="utf8"))
            if settings["secret_mode"] == "keyring":
                remove_test_entry(settings["locker_id"])
                remove_test_entry((home / "admin.keyring").read_text())

    active = original
    try:
        init = cli(original, "init", "--yes")
        assert not (original / "secret.key").exists()
        assert not (original / "admin.token").exists()
        cli(original, "put", "projects/test/note", data="private fixture")
        stop(original)
        with ThreadPoolExecutor(max_workers=4) as pool:
            list(pool.map(lambda _: cli(original, "daemon", "start"), range(4)))
        assert cli(original, "get", "projects/test/note")["content"] == "private fixture"
        stop(original)
        active = None
        clear(original)
        phrase.write_text(init["recovery_phrase"], encoding="utf8")
        active = recovered
        cli(recovered, "init", "--recover", "--phrase-file", str(phrase),
            "--path", str(original / "store"), "--yes")
        phrase.unlink()
        assert cli(recovered, "get", "projects/test/note")["content"] == "private fixture"
        cli(fallback, "init", "--yes")
        assert (fallback / "secret.key").read_bytes().startswith(b"BKEY1")
        stop(fallback)
        cli(fallback, "daemon", "start")
        assert not cli(fallback, "ls", "projects/test")["objects"]
        for home in (original, recovered, fallback):
            log = (home / "audit.log").read_text()
            assert all(secret not in log for secret in (password, init["recovery_phrase"], "private fixture"))
    finally:
        if (fallback / "config.toml").exists():
            stop(fallback)
            clear(fallback)
        if active:
            stop(active)
            clear(active)
    print("PASS: native persistence, competing starts, fresh recovery, passphrase and isolation")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="blob-win-") as directory:
        main(Path(directory))
