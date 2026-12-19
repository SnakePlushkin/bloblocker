#!/usr/bin/env python3
"""Native Secret Service acceptance, isolated from the user's desktop keyring."""
import json
import os
import pathlib
import subprocess
import tempfile
import time
import tomllib

BINARY = str(pathlib.Path(os.environ.get("BLOB_BINARY", "target/debug/blob")).resolve())

def main():
    with tempfile.TemporaryDirectory(prefix="blob-native-keyring-") as directory:
        root = pathlib.Path(directory)
        for name in ("data", "runtime"):
            (root / name).mkdir(mode=0o700)
        env = {**os.environ, "BLOB_HOME": str(root / "locker"),
               "XDG_DATA_HOME": str(root / "data"), "XDG_RUNTIME_DIR": str(root / "runtime")}
        for name in ("BLOB_MASTER_SECRET", "BLOB_PASSPHRASE", "BLOB_TOKEN", "GNOME_KEYRING_CONTROL"):
            env.pop(name, None)
        # A private bus is required; the caller starts this script with dbus-run-session.
        assert os.environ.get("BLOB_PRIVATE_TEST_BUS") == "1", "Run through scripts/test-keyring.sh"
        with (root / "keyring.log").open("w+") as log:
            daemon = subprocess.Popen(["gnome-keyring-daemon", "--foreground", "--components=secrets", "--unlock"],
                                      env=env, stdin=subprocess.PIPE, stdout=log, stderr=log)
            daemon.stdin.write(b"disposable-test-keyring-password")
            daemon.stdin.close()
            def cli(*args, binary=BINARY):
                result = subprocess.run([binary, *args, "--json"], env=env, stdin=subprocess.DEVNULL,
                                        capture_output=True, text=True, timeout=20)
                assert result.returncode == 0, (args, result.stdout, result.stderr)
                return json.loads(result.stdout)
            try:
                for _ in range(100):
                    probe = subprocess.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.DBus",
                                            "/org/freedesktop/DBus", "org.freedesktop.DBus.NameHasOwner",
                                            "string:org.freedesktop.secrets"], env=env, capture_output=True, timeout=2)
                    if b"boolean true" in probe.stdout:
                        break
                    time.sleep(.05)
                else:
                    raise AssertionError("Private Secret Service did not start")
                legacy = os.environ.get("BLOB_TEST_LEGACY_BINARY")
                cli("init", "--yes", binary=legacy or BINARY)
                if legacy:
                    assert (root / "locker/admin.token").exists()
                    cli("daemon", "stop", binary=legacy)
                    cli("daemon", "start")
                    assert cli("doctor", "--migrate-namespace-keys")["ok"]
                config = tomllib.loads((root / "locker/config.toml").read_text())
                assert config["secret_mode"] == "keyring"
                assert not (root / "locker/admin.token").exists()
                assert (root / "locker/admin.keyring").exists()
                assert cli("token", "rotate-admin")["rotated"]
                assert not (root / "locker/admin.token").exists()
                assert not (root / "locker/secret.key").exists()
                source = root / "note.txt"
                source.write_text("Native keyring survives daemon restart.")
                cli("put", "projects/keyring/note", str(source))
                cli("daemon", "stop")
                # Simulate an interrupted legacy unlink; restart must retry cleanup.
                (root / "locker/admin.token").write_text("obsolete fixture")
                cli("daemon", "start")
                assert not (root / "locker/admin.token").exists()
                assert cli("get", "projects/keyring/note")["content"] == source.read_text()
                print("PASS: native Linux keyring init, no plaintext keyfile, daemon restart and encrypted data recovery")
            finally:
                subprocess.run([BINARY, "daemon", "stop", "--json"], env=env, capture_output=True, timeout=10)
                daemon.terminate()
                daemon.wait(timeout=10)

if __name__ == "__main__":
    main()
