# blob.locker v0.1.0-rc.2

Security and reliability update.

- Authenticate namespace keys, with migration for existing lockers.
- Preserve append-only history and harden downloads, exports and credentials.
- Narrow default agent permissions and improve macOS path handling.

For existing lockers, pause all clients, back up trusted storage, upgrade every
device and restart its daemon. Then run:

```sh
blob doctor --migrate-namespace-keys
```

Index freshness and listing completeness remain open; this is a release candidate.

[Install and verify](https://github.com/tarnover/bloblocker/blob/main/spec/SIGNED-RELEASES.md)
· [Quickstart](https://github.com/tarnover/bloblocker/blob/main/QUICKSTART.md)
