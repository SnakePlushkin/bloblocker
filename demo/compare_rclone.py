#!/usr/bin/env python3
"""Disposable Blob/rclone comparison on the same loopback MinIO server.

Uses scripted actors, not LLM calls. No real locker, rclone configuration, or
cloud account is read. All generated keys/data are destroyed after each run.
Only sanitized observations and timings are written to --output.
"""

import argparse
import concurrent.futures
import datetime
import hashlib
import json
import os
import pathlib
import platform
import secrets
import shutil
import socket
import statistics
import subprocess
import tempfile
import threading
import time
import urllib.request

import e2e


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


class Trial:
    def __init__(self, root, args):
        self.root, self.args = root, args
        self.clients, self.homes, self.secrets = [], [], []
        self.server = None
        self.timings, self.observations = {}, {}
        self.tick = 0
        self.env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("BLOB_", "AWS_", "RCLONE_", "MINIO_"))
        }
        isolated = root / "environment"
        isolated.mkdir()
        self.env.update(
            HOME=str(isolated),
            XDG_CONFIG_HOME=str(isolated / "config"),
            XDG_CACHE_HOME=str(isolated / "cache"),
            AWS_ACCESS_KEY_ID="comparison-" + secrets.token_hex(8),
            AWS_SECRET_ACCESS_KEY=secrets.token_hex(24),
            AWS_DEFAULT_REGION="us-east-1",
            AWS_REGION="us-east-1",
            AWS_EC2_METADATA_DISABLED="true",
            AWS_MAX_ATTEMPTS="1",
            AWS_CONFIG_FILE=str(isolated / "aws-config"),
            AWS_SHARED_CREDENTIALS_FILE=str(isolated / "aws-credentials"),
            AWS_PAGER="",
            NO_PROXY="127.0.0.1,localhost",
        )
        self.secrets.extend(
            [self.env["AWS_ACCESS_KEY_ID"], self.env["AWS_SECRET_ACCESS_KEY"]]
        )
        self.config = root / "rclone.conf"

    def run(self, argv, *, env=None, input=None, code=0, timeout=60):
        p = subprocess.run(
            [str(x) for x in argv],
            env=env or self.env,
            input=input,
            text=True,
            capture_output=True,
            timeout=timeout,
        )
        if p.returncode != code:
            detail = p.stderr[-1500:]
            for secret in self.secrets:
                detail = detail.replace(secret, "[redacted]")
            raise AssertionError(
                f"{pathlib.Path(argv[0]).name} {argv[1]} returned "
                f"{p.returncode}, expected {code}: {detail}"
            )
        return p

    def blob(self, home, *argv, input=None, code=0):
        env = {**self.env, "BLOB_HOME": str(home), "BLOB_BINARY": self.args.blob}
        return json.loads(
            self.run(
                [self.args.blob, *argv, "--json"], env=env, input=input, code=code
            ).stdout
        )

    def rc(self, *argv, config=None, input=None):
        return self.run(
            [
                self.args.rclone,
                "--config",
                config or self.config,
                "--retries",
                "1",
                "--low-level-retries",
                "1",
                *argv,
            ],
            input=input,
        )

    def write(self, path, data):
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(path.name + ".tmp")
        temporary.write_bytes(data)
        temporary.replace(path)
        # Distinct metadata avoids depending on local filesystem time resolution.
        self.tick += 1
        timestamp = 1_800_000_000 + self.tick * 2
        os.utime(path, (timestamp, timestamp))

    def start(self):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        self.endpoint = f"http://127.0.0.1:{port}"
        log = open(self.root / "minio.log", "w")
        env = {
            **self.env,
            "MINIO_ROOT_USER": self.env["AWS_ACCESS_KEY_ID"],
            "MINIO_ROOT_PASSWORD": self.env["AWS_SECRET_ACCESS_KEY"],
            "MINIO_BROWSER": "off",
        }
        self.server = subprocess.Popen(
            [
                self.args.minio,
                "server",
                str(self.root / "server"),
                "--address",
                f"127.0.0.1:{port}",
            ],
            env=env,
            stdout=log,
            stderr=log,
        )
        log.close()
        for _ in range(100):
            require(
                self.server.poll() is None, "Disposable MinIO exited during startup"
            )
            try:
                with urllib.request.urlopen(
                    self.endpoint + "/minio/health/ready", timeout=1
                ):
                    break
            except OSError:
                time.sleep(0.1)
        else:
            raise AssertionError("Disposable MinIO did not become ready")
        self.run(
            [
                self.args.aws,
                "--endpoint-url",
                self.endpoint,
                "s3api",
                "create-bucket",
                "--bucket",
                "comparison",
            ]
        )
        self.backend = [
            "--backend",
            "s3",
            "--bucket",
            "comparison",
            "--prefix",
            "blob",
            "--endpoint",
            self.endpoint,
            "--region",
            "us-east-1",
        ]

    def setup(self):
        started = time.monotonic()
        self.a, self.b = self.root / "blob-a", self.root / "blob-b"
        self.homes.extend([self.a, self.b])
        init = self.blob(self.a, "init", "--yes", "--insecure-file-key", *self.backend)
        self.phrase = init["recovery_phrase"]
        self.secrets.append(self.phrase)
        phrase_file = self.root / "phrase"
        phrase_file.write_text(self.phrase)
        phrase_file.chmod(0o600)
        self.blob(
            self.b,
            "init",
            "--recover",
            "--phrase-file",
            str(phrase_file),
            "--yes",
            "--insecure-file-key",
            *self.backend,
        )
        self.phrase_file = phrase_file
        e2e.BINARY = self.args.blob
        for home, name in [(self.a, "agent-a"), (self.b, "agent-b")]:
            token = self.blob(
                home,
                "token",
                "create",
                "--name",
                name,
                "--scope",
                "projects/**:rw",
                "--scope",
                "checkpoints:rw",
            )["token"]
            self.secrets.append(token)
            env = {**self.env, "BLOB_HOME": str(home), "BLOB_BINARY": self.args.blob}
            self.clients.append(e2e.MCP(env, self.root, token))
        self.ma, self.mb = self.clients
        self.timings["blob_two_device_setup_seconds"] = time.monotonic() - started

        started = time.monotonic()
        self.password, self.salt = secrets.token_urlsafe(32), secrets.token_urlsafe(32)
        self.secrets.extend([self.password, self.salt])
        self.base_config = (
            f"[storage]\ntype = s3\nprovider = Minio\nenv_auth = true\n"
            f"endpoint = {self.endpoint}\nregion = us-east-1\n"
            "force_path_style = true\n"
        )
        self.config.write_text(self.base_config)
        self.config.chmod(0o600)
        self.configure_crypt(self.config)
        self.ra, self.rb = self.root / "files-a", self.root / "files-b"
        self.ra.mkdir()
        self.rb.mkdir()
        self.timings["rclone_two_directory_setup_seconds"] = time.monotonic() - started

    def configure_crypt(self, target):
        password = self.rc("obscure", "-", input=self.password + "\n").stdout.strip()
        salt = self.rc("obscure", "-", input=self.salt + "\n").stdout.strip()
        self.secrets.extend([password, salt])
        target.write_text(
            self.base_config + "\n[locker]\ntype = crypt\n"
            "remote = storage:comparison/rclone\nfilename_encryption = standard\n"
            "directory_name_encryption = true\n"
            f"password = {password}\npassword2 = {salt}\n"
        )
        target.chmod(0o600)

    def publish(self, source, snapshot):
        self.rc(
            "copy",
            source,
            "locker:current",
            "--backup-dir",
            f"locker:backups/{snapshot}",
        )

    def snapshot(self, name, remote="locker:"):
        path = self.root / name
        path.mkdir()
        self.rc("copy", remote, path)
        return {
            str(p.relative_to(path)): p.read_bytes()
            for p in path.rglob("*")
            if p.is_file()
        }

    def handoff(self):
        findings = (
            b"# Auth findings\nHANDOFF-CANARY-83bd\nThe session secret is hardcoded.\n"
        )
        report = b"# Final report\nHANDOFF-CANARY-83bd\nAuthentication and authorization reviewed.\n"
        ck = {
            "task": "auth-review",
            "status": "in_progress",
            "summary": "Authentication reviewed.",
            "completed": ["Review authentication"],
            "remaining": ["Review authorization"],
            "next_action": "Review authorization and write final report.",
        }
        started = time.monotonic()
        item = self.ma.tool(
            "blob_put",
            {
                "namespace": "projects/comparison",
                "name": "findings.md",
                "content": findings.decode(),
            },
        )
        self.findings_uri = item["uri"]
        ck["artifacts"] = [{"uri": item["uri"] + "@1", "description": "Findings"}]
        self.ma.tool("blob_checkpoint", ck)
        resumed = self.mb.tool("blob_resume", {"task": "auth-review"})
        require(
            resumed["checkpoint"]["remaining"] == ck["remaining"],
            "Blob task state mismatch",
        )
        require(
            self.mb.tool("blob_get", {"uri": item["uri"], "version": 1})[
                "content"
            ].encode()
            == findings,
            "Blob findings mismatch",
        )
        final = self.mb.tool(
            "blob_put",
            {
                "namespace": "projects/comparison",
                "name": "report.md",
                "content": report.decode(),
            },
        )
        ck.update(status="done", remaining=[], next_action="Apply fixes.")
        ck["artifacts"].append({"uri": final["uri"] + "@1"})
        self.mb.tool("blob_checkpoint", ck)
        require(
            self.ma.tool("blob_resume", {"task": "auth-review"})["checkpoint"]["status"]
            == "done",
            "Blob final checkpoint missing",
        )
        self.timings["blob_handoff_seconds"] = time.monotonic() - started

        started = time.monotonic()
        ck.update(
            status="in_progress",
            remaining=["Review authorization"],
            next_action="Review authorization and write final report.",
        )
        ck["artifacts"] = [
            {"path": "projects/comparison/findings.md", "sha256": digest(findings)}
        ]
        self.write(self.ra / "projects/comparison/findings.md", findings)
        self.write(self.ra / "checkpoints/auth-review.json", json.dumps(ck).encode())
        self.publish(self.ra, "handoff-a")
        self.rc("copy", "locker:current", self.rb)
        resumed = json.loads((self.rb / "checkpoints/auth-review.json").read_bytes())
        require(resumed["remaining"] == ck["remaining"], "Rclone task state mismatch")
        require(
            digest((self.rb / resumed["artifacts"][0]["path"]).read_bytes())
            == digest(findings),
            "Rclone findings mismatch",
        )
        self.write(self.rb / "projects/comparison/report.md", report)
        resumed.update(status="done", remaining=[], next_action="Apply fixes.")
        resumed["artifacts"].append(
            {"path": "projects/comparison/report.md", "sha256": digest(report)}
        )
        self.write(
            self.rb / "checkpoints/auth-review.json", json.dumps(resumed).encode()
        )
        self.publish(self.rb, "handoff-b")
        final_files = self.snapshot("handoff-readback", "locker:current")
        require(
            json.loads(final_files["checkpoints/auth-review.json"])["status"] == "done",
            "Rclone final checkpoint missing",
        )
        require(
            final_files["projects/comparison/report.md"] == report,
            "Rclone report mismatch",
        )
        self.timings["rclone_handoff_seconds"] = time.monotonic() - started
        self.observations["sequential_handoff"] = {
            "blob": "pass",
            "rclone": "pass",
            "checks": [
                "exact artifact bytes",
                "remaining work",
                "final status",
                "second workspace",
            ],
        }

    def conflicts(self):
        self.ma.tool(
            "blob_put",
            {"namespace": "projects/comparison", "name": "race.txt", "content": "base"},
        )
        # Both agents observe v1 before either writes.
        for client in [self.ma, self.mb]:
            require(
                client.tool(
                    "blob_get", {"namespace": "projects/comparison", "name": "race.txt"}
                )["version"]
                == 1,
                "Expected shared race baseline",
            )
        barrier = threading.Barrier(2)

        def write(client, value):
            barrier.wait(timeout=10)
            return client.call(
                "tools/call",
                {
                    "name": "blob_put",
                    "arguments": {
                        "namespace": "projects/comparison",
                        "name": "race.txt",
                        "content": value,
                        "if_version": 1,
                    },
                },
            )["result"]

        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            futures = [
                pool.submit(write, self.ma, "writer-a"),
                pool.submit(write, self.mb, "writer-b-longer"),
            ]
            results = [f.result(timeout=30) for f in futures]
        accepted = sum(not x.get("isError", False) for x in results)
        rejected = [
            x["structuredContent"]["error"]["code"] for x in results if x.get("isError")
        ]
        require(
            accepted == 1 and rejected == ["conflict"],
            "Blob did not reject stale writer",
        )

        a, b = self.root / "bisync-a", self.root / "bisync-b"
        a.mkdir()
        b.mkdir()
        self.write(a / "task.json", b'{"decision":"base"}')
        self.write(
            a / "unchanged.txt",
            b"Stable file for bisync all-files-changed safety check.",
        )
        wa, wb = self.root / "bisync-state-a", self.root / "bisync-state-b"

        def sync(path, state, resync=False):
            self.rc(
                "bisync",
                path,
                "locker:race",
                "--workdir",
                state,
                "--conflict-resolve",
                "none",
                "--conflict-loser",
                "num",
                *(["--resync"] if resync else []),
            )

        sync(a, wa, True)
        sync(b, wb, True)
        av, bv = b'{"decision":"writer-a"}', b'{"decision":"writer-b-longer"}'
        self.write(a / "task.json", av)
        self.write(b / "task.json", bv)
        sync(a, wa)
        sync(b, wb)
        files = self.snapshot("conflicts", "locker:race")
        require(
            av in files.values() and bv in files.values(),
            "Rclone did not preserve both conflict edits",
        )
        self.observations["stale_writers"] = {
            "blob": {"accepted": accepted, "rejected": rejected},
            "rclone": {
                "both_edits_preserved": True,
                "remote_files": sorted(files),
                "canonical_task_present": "task.json" in files,
                "resolution": "caller must reconcile conflict copies",
            },
        }

    def history(self):
        values = [b"history-one", b"history-two-middle", b"history-three-final"]
        for value in values:
            self.blob(
                self.a, "put", "projects/comparison/history.txt", input=value.decode()
            )
        blob_versions = [
            self.blob(
                self.a, "get", "projects/comparison/history.txt", "--version", str(v)
            )["content"].encode()
            for v in range(1, 4)
        ]
        require(blob_versions == values, "Blob history lost an accepted write")
        f = self.root / "history.txt"
        self.write(f, values[0])
        self.rc("copyto", f, "locker:history/current.txt")
        self.write(f, values[1])
        self.write(f, values[2])
        self.rc(
            "copyto",
            f,
            "locker:history/current.txt",
            "--backup-dir",
            "locker:history-backups/second",
        )
        files = self.snapshot("history-readback")
        kept = [value in files.values() for value in values]
        require(kept == [True, False, True], "Unexpected rclone between-sync history")
        for i, value in enumerate(values):
            self.write(f, value)
            self.rc(
                "copyto",
                f,
                "locker:every-write/current.txt",
                "--backup-dir",
                f"locker:every-write-backups/{i}",
            )
        files = self.snapshot("every-write-readback")
        every = [
            v
            in [data for name, data in files.items() if name.startswith("every-write")]
            for v in values
        ]
        require(all(every), "Rclone per-publication backups lost a version")
        self.observations["history"] = {
            "blob_versions": len(blob_versions),
            "rclone_one_publish_after_two_edits": kept,
            "rclone_publish_every_edit_with_unique_backup": every,
        }

    def artifact_validation(self):
        bad = {
            "task": "broken-handoff",
            "status": "in_progress",
            "summary": "Missing artifact",
            "next_action": "Read artifact",
            "artifacts": [{"uri": "blob://projects/comparison/blb_aaaaaaaaaaaaaaaa"}],
        }
        self.ma.tool("blob_checkpoint", bad, error="invalid_argument")
        missing = {
            "path": "projects/comparison/missing.md",
            "sha256": digest(b"missing"),
        }
        bad["artifacts"] = [missing]
        self.write(
            self.ra / "checkpoints/broken-handoff.json", json.dumps(bad).encode()
        )
        self.publish(self.ra, "broken-handoff")
        files = self.snapshot("broken-readback", "locker:current")
        # The documented skill detects the error on resume; rclone accepts the bytes.
        require(
            "checkpoints/broken-handoff.json" in files and missing["path"] not in files,
            "Unexpected missing-artifact fixture",
        )
        self.observations["missing_artifact"] = {
            "blob": "rejected before checkpoint commit",
            "rclone": "upload succeeds; skill detects missing file on resume",
        }

    def recovery(self):
        # New local state, existing remote data and previously saved key material.
        started = time.monotonic()
        home = self.root / "blob-recovered"
        self.homes.append(home)
        self.blob(
            home,
            "init",
            "--recover",
            "--phrase-file",
            str(self.phrase_file),
            "--yes",
            "--insecure-file-key",
            *self.backend,
        )
        original = self.blob(home, "get", self.findings_uri, "--version", "1")[
            "content"
        ]
        require("HANDOFF-CANARY-83bd" in original, "Blob recovery mismatch")
        self.timings["blob_fresh_home_recovery_seconds"] = time.monotonic() - started
        started = time.monotonic()
        recovered_config = self.root / "recovered-rclone.conf"
        self.configure_crypt(recovered_config)
        path = self.root / "recovered-files"
        self.rc("copy", "locker:current", path, config=recovered_config)
        require(
            (path / "projects/comparison/findings.md").read_text() == original,
            "Rclone recovery mismatch",
        )
        self.timings["rclone_fresh_config_recovery_seconds"] = (
            time.monotonic() - started
        )
        self.observations["fresh_device_recovery"] = {
            "blob": "pass: phrase + backend credentials",
            "rclone": "pass: crypt password + salt + backend credentials/location",
        }

    def boundaries(self):
        self.ma.tool(
            "blob_put",
            {
                "namespace": "private",
                "name": "outside.txt",
                "content": "synthetic-outside-scope",
            },
            error="forbidden",
        )
        outside = self.root / "outside.txt"
        self.write(outside, b"synthetic-outside-scope")
        self.rc("copyto", outside, "locker:private/outside.txt")
        require(
            self.rc("cat", "locker:private/outside.txt").stdout
            == "synthetic-outside-scope",
            "Expected unrestricted rclone crypt credential to access this prefix",
        )
        self.observations["namespace_permission"] = {
            "blob": "out-of-scope MCP write rejected",
            "rclone": "same crypt credential wrote outside the task prefix; separate isolation required",
            "boundary": "Blob token scopes do not sandbox agents with owner-level filesystem access",
        }

    def integrity(self):
        def keys():
            return set(
                self.rc(
                    "lsf", "storage:comparison/blob", "--recursive", "--files-only"
                ).stdout.splitlines()
            )

        before = keys()
        args = {
            "namespace": "projects/integrity",
            "name": "record.txt",
            "content": "valid-one",
        }
        self.ma.tool("blob_put", args)
        added = keys() - before
        head = next(k for k in added if "/h/" in k)
        old = self.root / "old-head"
        self.rc("copyto", "storage:comparison/blob/" + head, old)
        before = keys()
        self.ma.tool("blob_put", {**args, "content": "valid-two"})
        version = next(k for k in keys() - before if "/o/" in k)
        require(
            self.ma.tool(
                "blob_get", {"namespace": args["namespace"], "name": args["name"]}
            )["content"]
            == "valid-two",
            "Expected latest value before replay",
        )
        latest = self.root / "latest-head"
        self.rc("copyto", "storage:comparison/blob/" + head, latest)
        self.rc("copyto", old, "storage:comparison/blob/" + head, "--ignore-times")
        self.ma.tool(
            "blob_get",
            {"namespace": args["namespace"], "name": args["name"]},
            error="rollback_detected",
        )
        self.rc("copyto", latest, "storage:comparison/blob/" + head, "--ignore-times")
        blob_cipher = self.root / "blob-version"
        self.rc("copyto", "storage:comparison/blob/" + version, blob_cipher)
        original = blob_cipher.read_bytes()
        damaged = bytearray(original)
        damaged[len(damaged) // 2] ^= 1
        blob_cipher.write_bytes(damaged)
        self.rc(
            "copyto",
            blob_cipher,
            "storage:comparison/blob/" + version,
            "--ignore-times",
        )
        self.ma.tool(
            "blob_get",
            {"namespace": args["namespace"], "name": args["name"]},
            error="integrity_error",
        )
        blob_cipher.write_bytes(original)
        self.rc(
            "copyto",
            blob_cipher,
            "storage:comparison/blob/" + version,
            "--ignore-times",
        )

        before = set(
            self.rc(
                "lsf", "storage:comparison/rclone", "--recursive", "--files-only"
            ).stdout.splitlines()
        )
        f = self.root / "integrity.txt"
        self.write(f, b"valid-one")
        self.rc("copyto", f, "locker:integrity/record.txt")
        after = set(
            self.rc(
                "lsf", "storage:comparison/rclone", "--recursive", "--files-only"
            ).stdout.splitlines()
        )
        key = next(iter(after - before))
        old_cipher = self.root / "rclone-old-ciphertext"
        self.rc("copyto", "storage:comparison/rclone/" + key, old_cipher)
        self.write(f, b"valid-two-newer")
        self.rc("copyto", f, "locker:integrity/record.txt")
        require(
            self.rc("cat", "locker:integrity/record.txt").stdout == "valid-two-newer",
            "Rclone latest mismatch",
        )
        latest_cipher = self.root / "rclone-latest-ciphertext"
        self.rc("copyto", "storage:comparison/rclone/" + key, latest_cipher)
        self.rc(
            "copyto", old_cipher, "storage:comparison/rclone/" + key, "--ignore-times"
        )
        require(
            self.rc("cat", "locker:integrity/record.txt").stdout == "valid-one",
            "Expected valid old rclone ciphertext to decrypt",
        )
        cipher = bytearray(latest_cipher.read_bytes())
        cipher[len(cipher) // 2] ^= 1
        broken = self.root / "rclone-damaged-ciphertext"
        broken.write_bytes(cipher)
        self.rc("copyto", broken, "storage:comparison/rclone/" + key, "--ignore-times")
        p = subprocess.run(
            [
                self.args.rclone,
                "--config",
                str(self.config),
                "--retries",
                "1",
                "--low-level-retries",
                "1",
                "cat",
                "locker:integrity/record.txt",
            ],
            env=self.env,
            capture_output=True,
            timeout=30,
        )
        require(p.returncode != 0, "Rclone accepted modified ciphertext")
        self.rc(
            "copyto",
            latest_cipher,
            "storage:comparison/rclone/" + key,
            "--ignore-times",
        )
        self.observations["tamper_detection"] = {
            "blob": "modified ciphertext rejected",
            "rclone": "modified ciphertext rejected",
        }
        self.observations["replay_detection"] = {
            "blob": "old head rejected on device that observed newer version",
            "rclone": "old valid ciphertext decrypted; skill digest can detect mismatch if trusted checkpoint survives",
            "limit": "Blob fresh-device recovery does not inherit prior device rollback memory",
        }

    def encrypted_storage(self):
        raw = self.root / "raw-objects"
        self.rc("copy", "storage:comparison", raw)
        needles = [
            b"HANDOFF-CANARY-83bd",
            b"findings.md",
            b"projects/comparison",
            b"auth-review",
        ]
        groups = {}
        for name in ["blob", "rclone"]:
            files = [p for p in (raw / name).rglob("*") if p.is_file()]
            require(bool(files), "Missing raw ciphertext objects")
            for p in files:
                data = p.read_bytes()
                e2e.assert_no_plaintext(data, needles, "ciphertext canary")
                require(
                    not any(n in str(p.relative_to(raw)).encode() for n in needles),
                    "Name canary leaked",
                )
            groups[name] = {
                "canary_absent": True,
                "objects": len(files),
                "bytes": sum(p.stat().st_size for p in files),
            }
        self.observations["remote_ciphertext_scan"] = groups

    def close(self):
        for client in self.clients:
            client.close()
        for home in self.homes:
            subprocess.run(
                [self.args.blob, "daemon", "stop", "--json"],
                env={**self.env, "BLOB_HOME": str(home)},
                capture_output=True,
                timeout=15,
            )
        if self.server:
            self.server.terminate()
            try:
                self.server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.server.kill()
                self.server.wait(timeout=10)

    def execute(self):
        try:
            for name in [
                "start",
                "setup",
                "handoff",
                "conflicts",
                "history",
                "artifact_validation",
                "recovery",
                "boundaries",
                "integrity",
                "encrypted_storage",
            ]:
                getattr(self, name)()
                print(f"  {name}: complete", flush=True)
            return {"observations": self.observations, "timings": self.timings}
        finally:
            self.close()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ["blob", "rclone", "minio", "aws"]:
        p.add_argument(
            "--" + name, default=shutil.which(name), required=shutil.which(name) is None
        )
    p.add_argument("--runs", type=int, default=3)
    p.add_argument("--output", type=pathlib.Path, required=True)
    args = p.parse_args()
    require(args.runs > 0, "--runs must be positive")
    for name in ["blob", "rclone", "minio", "aws"]:
        setattr(args, name, str(pathlib.Path(getattr(args, name)).resolve()))
    versions = {}
    for name in ["blob", "rclone", "minio"]:
        binary = getattr(args, name)
        command = [binary, "version" if name == "rclone" else "--version"]
        versions[name] = {
            "version": subprocess.run(
                command, capture_output=True, text=True, check=True
            ).stdout.splitlines()[0],
            "binary_sha256": digest(pathlib.Path(binary).read_bytes()),
        }
    results = []
    for n in range(args.runs):
        print(f"Trial {n + 1}/{args.runs}", flush=True)
        with tempfile.TemporaryDirectory(prefix="blob-rclone-compare-") as temp:
            results.append(Trial(pathlib.Path(temp), args).execute())
    summary = {
        "method": "scripted actors; loopback MinIO; disposable credentials; no model calls",
        "executed_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "environment": {
            "os": platform.system(),
            "architecture": platform.machine(),
            "python": platform.python_version(),
        },
        "harness_sha256": digest(pathlib.Path(__file__).read_bytes()),
        "versions": versions,
        "trials": results,
        "median_seconds": {
            key: statistics.median(r["timings"][key] for r in results)
            for key in results[0]["timings"]
        },
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(summary, indent=2) + "\n")
    print("PASS: all comparison assertions; sanitized results:", args.output)


if __name__ == "__main__":
    main()
