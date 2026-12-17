#!/usr/bin/env python3
"""Compare encrypted snapshot handoffs via a fresh Google Drive temp folder.

Both layouts use rclone as the Drive transport. Blob is stopped before its
ciphertext store is copied. Existing backup objects/configuration are untouched.
Only synthetic data is uploaded. Cleanup attempts to move owned data to Drive
trash and reports any folder-removal limitation of the existing authorization.
"""

import argparse
import configparser
import datetime
import json
import os
import pathlib
import secrets
import shutil
import statistics
import subprocess
import tempfile
import time
import uuid

import e2e
from compare_rclone import digest, require


class DriveTrial:
    def __init__(self, root, args):
        self.root, self.args = root, args
        self.env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("BLOB_", "RCLONE_", "AWS_"))
        }
        self.env.update(
            HOME=str(root),
            XDG_CONFIG_HOME=str(root / "config"),
            XDG_CACHE_HOME=str(root / "cache"),
        )
        self.config = root / "drive.conf"
        self.harness_hash = digest(pathlib.Path(__file__).read_bytes())
        self.original_hash = digest(args.drive_config.read_bytes())
        original = configparser.RawConfigParser()
        original.read(args.drive_config)
        require(
            original[args.drive_remote].get("type") == "drive",
            "Selected remote must be Google Drive",
        )
        selected = configparser.RawConfigParser()
        selected["drive"] = dict(original[args.drive_remote])
        with self.config.open("w") as stream:
            selected.write(stream)
        self.config.chmod(0o600)
        self.identifier = str(uuid.uuid4())
        self.folder = "blob-performance-temp-" + self.identifier
        self.remote = "drive:" + self.folder
        self.owned = False
        self.homes = []
        self.clients = []
        self.results = []
        self.cleanup_status = "not created"
        self.cleanup_errors = []

    def run(self, argv, *, env=None, input=None, timeout=300):
        start = time.monotonic()
        p = subprocess.run(
            [str(a) for a in argv],
            env=env or self.env,
            input=input,
            text=True,
            capture_output=True,
            timeout=timeout,
        )
        # Third-party errors may contain account/config details; never log them.
        require(
            p.returncode == 0,
            f"{pathlib.Path(argv[0]).name} operation failed with exit {p.returncode}",
        )
        return p.stdout, time.monotonic() - start

    def rc(self, *args, config=None, input=None):
        return self.run(
            [
                self.args.rclone,
                "--config",
                config or self.config,
                "--transfers",
                "4",
                "--checkers",
                "8",
                "--fast-list",
                "--retries",
                "2",
                "--low-level-retries",
                "3",
                "--stats",
                "0",
                "--contimeout",
                "20s",
                "--timeout",
                "60s",
                "--drive-use-trash=true",
                *args,
            ],
            input=input,
        )

    def blob(self, home, *args, input=None):
        out, _ = self.run(
            [self.args.blob, *args, "--json"],
            env={**self.env, "BLOB_HOME": str(home), "BLOB_BINARY": self.args.blob},
            input=input,
        )
        return json.loads(out)

    def create_remote(self):
        self.rc("mkdir", self.remote)
        self.rc(
            "rcat",
            self.remote + "/comparison-owner.json",
            input=json.dumps({"id": self.identifier}),
        )
        self.owned = True
        self.cleanup_status = "pending"
        print("Isolated Drive folder:", self.folder, flush=True)

    def crypt_config(self, source, target, password, salt):
        conf = configparser.RawConfigParser()
        conf["cipher"] = {
            "type": "crypt",
            "remote": str(target),
            "filename_encryption": "standard",
            "directory_name_encryption": "true",
            "password": password,
            "password2": salt,
        }
        with source.open("w") as stream:
            conf.write(stream)
        source.chmod(0o600)

    def fixtures(self, root, count, size):
        source = root / "plaintext"
        source.mkdir(parents=True)
        expected = {}
        for n in range(count):
            path = source / f"artifact-{n:03}.bin"
            path.write_bytes(secrets.token_bytes(size))
            expected[path.name] = digest(path.read_bytes())
        checkpoint = {
            "task": "drive-handoff",
            "status": "in_progress",
            "summary": "Synthetic benchmark artifacts saved.",
            "completed": ["Save artifacts"],
            "remaining": ["Review artifacts"],
            "next_action": "Read all referenced artifacts and verify their hashes.",
        }
        return source, expected, checkpoint

    def prepare_blob(self, root, source, expected, checkpoint):
        started = time.monotonic()
        home = root / "blob-home"
        self.homes.append(home)
        init = self.blob(home, "init", "--yes", "--insecure-file-key")
        phrase = root / "phrase"
        phrase.write_text(init["recovery_phrase"])
        phrase.chmod(0o600)
        token = self.blob(
            home, "token", "create", "--name", "benchmark-writer", "--scope", "**:rw"
        )["token"]
        client = e2e.MCP({**self.env, "BLOB_HOME": str(home)}, root, token)
        self.clients.append(client)
        refs = []
        for name in expected:
            entry = client.tool(
                "blob_put",
                {
                    "namespace": "projects/benchmark",
                    "name": name,
                    "source": str(source / name),
                },
            )
            refs.append({"uri": entry["uri"] + "@1"})
        client.tool("blob_checkpoint", {**checkpoint, "artifacts": refs})
        client.close()
        self.clients.remove(client)
        self.blob(home, "daemon", "stop")
        self.homes.remove(home)
        snapshot = root / "blob-ciphertext"
        shutil.copytree(
            home / "store", snapshot, ignore=shutil.ignore_patterns(".locks")
        )
        return snapshot, phrase, time.monotonic() - started

    def prepare_rclone(self, root, source, expected, checkpoint):
        started = time.monotonic()
        plain = root / "rclone-plaintext"
        shutil.copytree(source, plain)
        checkpoint = {
            **checkpoint,
            "artifacts": [{"path": name, "sha256": h} for name, h in expected.items()],
        }
        (plain / "checkpoint.json").write_text(json.dumps(checkpoint))
        password, _ = self.rc("obscure", "-", input=secrets.token_urlsafe(32) + "\n")
        salt, _ = self.rc("obscure", "-", input=secrets.token_urlsafe(32) + "\n")
        ciphertext = root / "rclone-ciphertext"
        conf = root / "crypt.conf"
        self.crypt_config(conf, ciphertext, password.strip(), salt.strip())
        self.rc("copy", plain, "cipher:", config=conf)
        return ciphertext, (password.strip(), salt.strip()), time.monotonic() - started

    def restore_blob(self, root, downloaded, phrase, expected, checkpoint):
        started = time.monotonic()
        home = root / "blob-recovered"
        self.homes.append(home)
        self.blob(
            home,
            "init",
            "--recover",
            "--phrase-file",
            phrase,
            "--path",
            downloaded,
            "--yes",
            "--insecure-file-key",
        )
        resumed = self.blob(home, "ckpt", "show", checkpoint["task"])
        for field in checkpoint:
            require(
                resumed["checkpoint"][field] == checkpoint[field],
                "Blob checkpoint mismatch",
            )
        for name, h in expected.items():
            output = root / ("blob-read-" + name)
            self.blob(
                home,
                "get",
                "projects/benchmark/" + name,
                "--version",
                "1",
                "--output",
                output,
            )
            require(
                digest(output.read_bytes()) == h, "Blob downloaded artifact mismatch"
            )
        self.blob(home, "daemon", "stop")
        self.homes.remove(home)
        return time.monotonic() - started

    def restore_rclone(self, root, downloaded, material, expected, checkpoint):
        started = time.monotonic()
        conf = root / "crypt-recovered.conf"
        self.crypt_config(conf, downloaded, *material)
        plain = root / "rclone-recovered"
        self.rc("copy", "cipher:", plain, config=conf)
        resumed = json.loads((plain / "checkpoint.json").read_text())
        for field in checkpoint:
            require(resumed[field] == checkpoint[field], "Rclone checkpoint mismatch")
        for name, h in expected.items():
            require(
                digest((plain / name).read_bytes()) == h,
                "Rclone downloaded artifact mismatch",
            )
        return time.monotonic() - started

    def case(self, trial, label, count, size, order):
        root = self.root / f"trial-{trial}-{label}"
        source, expected, checkpoint = self.fixtures(root, count, size)
        row = {
            "trial": trial,
            "workload": label,
            "artifact_count": count,
            "artifact_bytes": count * size,
            "execution_order": order,
            "layouts": {},
        }
        for layout in order:
            print(f"Trial {trial} {label} {layout}: prepare", flush=True)
            snapshot, material, prepare_seconds = getattr(self, "prepare_" + layout)(
                root, source, expected, checkpoint
            )
            files = [p for p in snapshot.rglob("*") if p.is_file()]
            hashes = {
                str(p.relative_to(snapshot)): digest(p.read_bytes()) for p in files
            }
            remote = f"{self.remote}/trial-{trial}/{label}/{layout}"
            print(
                f"Trial {trial} {label} {layout}: upload {len(files)} encrypted objects",
                flush=True,
            )
            _, upload = self.rc("copy", snapshot, remote)
            print(
                f"Trial {trial} {label} {layout}: download into fresh directory",
                flush=True,
            )
            downloaded = root / (layout + "-downloaded")
            _, download = self.rc("copy", remote, downloaded)
            require(
                {
                    str(p.relative_to(downloaded)): digest(p.read_bytes())
                    for p in downloaded.rglob("*")
                    if p.is_file()
                }
                == hashes,
                "Ciphertext round trip mismatch",
            )
            restore_seconds = getattr(self, "restore_" + layout)(
                root, downloaded, material, expected, checkpoint
            )
            row["layouts"][layout] = {
                "prepare_seconds": prepare_seconds,
                "upload_seconds": upload,
                "download_seconds": download,
                "restore_verify_seconds": restore_seconds,
                "total_seconds": prepare_seconds + upload + download + restore_seconds,
                "encrypted_files": len(files),
                "encrypted_bytes": sum(p.stat().st_size for p in files),
                "ciphertext_verified": True,
                "plaintext_verified": True,
                "checkpoint_verified": True,
            }
            print(
                f"Trial {trial} {label} {layout}: verified; upload {upload:.2f}s, download {download:.2f}s",
                flush=True,
            )
        self.results.append(row)
        self.save()

    def save(self):
        medians = {}
        for label in sorted({r["workload"] for r in self.results}):
            medians[label] = {}
            for layout in ("blob", "rclone"):
                rows = [
                    r["layouts"][layout] for r in self.results if r["workload"] == label
                ]
                medians[label][layout] = {
                    k: statistics.median(r[k] for r in rows)
                    for k in rows[0]
                    if k.endswith("seconds")
                }
        result = {
            "method": "Cold encrypted snapshot round trips via Google Drive; rclone transport for both layouts; scripted actors",
            "executed_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "remote_temp_folder": self.folder,
            "cleanup": self.cleanup_status,
            "cleanup_errors": self.cleanup_errors,
            "original_config_unchanged": digest(self.args.drive_config.read_bytes())
            == self.original_hash,
            "harness_sha256": self.harness_hash,
            "versions": self.args.versions,
            "trials": self.results,
            "median_seconds": medians,
            "transport_settings": {
                "transfers": 4,
                "checkers": 8,
                "fast_list": True,
                "retries": 2,
            },
        }
        self.args.output.parent.mkdir(parents=True, exist_ok=True)
        self.args.output.write_text(json.dumps(result, indent=2) + "\n")

    def close(self):
        errors = []
        for client in self.clients:
            try:
                client.close()
            except Exception:
                errors.append("MCP cleanup failed")
        for home in self.homes:
            try:
                self.blob(home, "daemon", "stop")
            except Exception:
                errors.append("Disposable daemon cleanup failed")
        if self.owned:
            try:
                require(
                    self.remote == "drive:blob-performance-temp-" + self.identifier,
                    "Cleanup path does not match owned folder",
                )
                text, _ = self.rc("cat", self.remote + "/comparison-owner.json")
                require(
                    json.loads(text) == {"id": self.identifier},
                    "Ownership marker mismatch",
                )
                # Drive's drive.file scope can reject trashing a populated parent.
                # Keep the ownership marker until every other entry is removed.
                self.rc("delete", self.remote, "--exclude", "/comparison-owner.json")
                self.cleanup_status = "benchmark files trashed; empty directories and ownership marker retained"
                self.rc("rmdirs", self.remote, "--leave-root")
                remaining, _ = self.rc("lsf", self.remote, "--recursive")
                require(
                    remaining.splitlines() == ["comparison-owner.json"],
                    "Unexpected entries remain in test folder",
                )
                self.rc("deletefile", self.remote + "/comparison-owner.json")
                self.rc("rmdir", self.remote)
                self.cleanup_status = (
                    "owned test files and empty folders moved to Google Drive trash"
                )
            except Exception:
                if self.cleanup_status == "pending":
                    self.cleanup_status = "cleanup failed; owned folder retained"
                errors.append("Drive test folder cleanup failed")
        self.cleanup_errors = errors
        self.save()
        require(not errors, "; ".join(errors))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--blob", required=True)
    parser.add_argument("--rclone", required=True)
    parser.add_argument("--drive-config", type=pathlib.Path, required=True)
    parser.add_argument("--drive-remote", required=True)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--output", type=pathlib.Path, required=True)
    args = parser.parse_args()
    require(1 <= args.runs <= 5, "Use 1 to 5 bounded trials")
    args.versions = {}
    for name in ("blob", "rclone"):
        path = pathlib.Path(getattr(args, name)).resolve()
        setattr(args, name, str(path))
        version = subprocess.run(
            [str(path), "version" if name == "rclone" else "--version"],
            text=True,
            capture_output=True,
            check=True,
        ).stdout.splitlines()[0]
        args.versions[name] = {
            "version": version,
            "binary_sha256": digest(path.read_bytes()),
        }
    e2e.BINARY = args.blob
    with tempfile.TemporaryDirectory(prefix="blob-drive-compare-") as tmp:
        test = DriveTrial(pathlib.Path(tmp), args)
        try:
            test.create_remote()
            workloads = [
                ("handoff", 4, 4096),
                ("small-files", 32, 8192),
                ("large-artifact", 1, 8 * 1024 * 1024),
            ]
            for trial in range(1, args.runs + 1):
                for i, (label, count, size) in enumerate(workloads):
                    order = (
                        ["blob", "rclone"] if (trial + i) % 2 else ["rclone", "blob"]
                    )
                    test.case(trial, label, count, size, order)
        finally:
            test.close()
    print(
        "PASS: cloud round trips verified; test folder trashed; config check recorded.",
        flush=True,
    )


if __name__ == "__main__":
    main()
