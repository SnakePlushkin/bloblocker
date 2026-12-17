#!/usr/bin/env python3
"""Publish built artifacts to this repository's Forgejo releases API."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import urllib.error
import urllib.parse
import urllib.request
import uuid

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("version", help="For example v0.1.0-rc.1")
    parser.add_argument("--dist", type=Path, default=Path("dist"))
    parser.add_argument("--notes", type=Path, required=True)
    parser.add_argument("--publish", action="store_true", help="Publish the draft after all uploads succeed")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    if not re.fullmatch(r"v\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?", args.version):
        parser.error("Expected a semantic version tag")
    remote = subprocess.check_output(["git", "remote", "get-url", "origin"], text=True).strip()
    url = urllib.parse.urlparse(remote)
    if url.scheme not in {"ssh", "https"} or not url.hostname:
        parser.error("Origin must be an explicit ssh:// or https:// repository URL")
    repository = url.path.removesuffix(".git").strip("/")
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository):
        parser.error("Invalid origin repository path")
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    files = sorted(p for p in args.dist.iterdir() if p.is_file() and (
        p.name.startswith("blob-") and p.name.endswith((".tar.gz", ".tar.gz.sha256"))
        or p.name.startswith("blob_locker-") and p.suffix == ".whl"))
    if not files:
        parser.error("No release artifacts found")
    for path in files:
        if path.name.endswith(".tar.gz"):
            sidecar = path.with_name(path.name + ".sha256")
            if sidecar not in files or sidecar.read_text().split() != [hashlib.sha256(path.read_bytes()).hexdigest(), path.name]:
                parser.error("Missing or mismatched checksum for " + path.name)
        elif path.name.endswith(".tar.gz.sha256") and path.with_suffix("") not in files:
            parser.error("Checksum without archive: " + path.name)
    files += [Path("scripts/install-release.sh")]
    manifest = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in files}
    checksum_file = args.dist / "SHA256SUMS"
    if checksum_file.exists():
        expected = {p.name: manifest[p.name] for p in files if p.name.endswith((".tar.gz", ".whl"))}
        try:
            recorded = {name: digest for digest, name in (line.split() for line in checksum_file.read_text().splitlines())}
        except ValueError:
            parser.error("Invalid SHA256SUMS")
        if recorded != expected:
            parser.error("SHA256SUMS does not match the selected archives and wheels")
        files += [checksum_file]
        manifest[checksum_file.name] = hashlib.sha256(checksum_file.read_bytes()).hexdigest()
    payload = {"tag_name": args.version, "target_commitish": commit, "name": "blob.locker " + args.version,
               "body": args.notes.read_text(), "draft": True, "prerelease": "-" in args.version}
    print(json.dumps({"repository": "https://" + url.hostname + "/" + repository,
                      "commit": commit, "tag": args.version, "artifacts": manifest,
                      "publish": args.publish}, indent=2))
    if args.dry_run:
        return
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=normal"], text=True).strip():
        parser.error("Commit source changes before creating a release")
    token = os.environ.get("FORGEJO_TOKEN")
    if not token:
        parser.error("FORGEJO_TOKEN is required; do not put it in command-line arguments")
    host = url.hostname
    if url.scheme == "https" and url.port:
        host += ":" + str(url.port)
    api = "https://" + host + "/api/v1/repos/" + repository
    # Authentication must never follow a redirect to another host.
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *unused):
            return None
    opener = urllib.request.build_opener(NoRedirect)
    def request(path, method="GET", value=None, raw=None, content_type="application/json"):
        data = json.dumps(value).encode() if value is not None else raw
        req = urllib.request.Request(api + path, data=data, method=method,
            headers={"Authorization": "token " + token, "Content-Type": content_type})
        with opener.open(req, timeout=120) as response:
            return json.load(response)
    # Refuse to overwrite a release or its assets on retries.
    try:
        request("/releases/tags/" + args.version)
    except urllib.error.HTTPError as error:
        if error.code != 404:
            raise
        error.close()
    else:
        parser.error("Release already exists; review it before uploading another version")
    release = request("/releases", "POST", payload)
    print("Created draft release " + str(release["id"]))
    for path in files:
        boundary = uuid.uuid4().hex
        body = (f'--{boundary}\r\nContent-Disposition: form-data; name="attachment"; filename="{path.name}"\r\n'
                'Content-Type: application/octet-stream\r\n\r\n').encode() + path.read_bytes() + f'\r\n--{boundary}--\r\n'.encode()
        request(f'/releases/{release["id"]}/assets?name=' + urllib.parse.quote(path.name), "POST",
                raw=body, content_type="multipart/form-data; boundary=" + boundary)
    if args.publish:
        request(f'/releases/{release["id"]}', "PATCH", {"draft": False})
    print(release["html_url"])

if __name__ == "__main__":
    main()
