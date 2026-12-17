# blob.locker 0.1.0 release candidate

Encrypted local or S3-compatible storage for agents, with versioned objects, scoped tokens, a local daemon, five MCP tools, portable task checkpoints, lossless Markdown import/export, and a typed Python SDK.

This candidate removes the initial dependency maintenance advisories using maintained time, keyring and AWS SDK libraries. The encrypted storage format and existing recovery phrases remain compatible. Native Linux keyring storage, actual MinIO, RustFS, MCP Inspector, recovery and concurrent writes have been exercised.

MCP registration writes `BLOB_HOME` as a string for every client. Re-running `blob connect` repairs the malformed environment entry produced by earlier builds without reinitializing the locker. Isolated Claude configuration directories are respected when checking and backing up registrations.

Recovery phrases wrap into aligned, bordered rows that fit the terminal, up to 60 columns wide. Word order and JSON output are preserved.

Native macOS/Windows execution and the two-person five-minute usability trial still require their respective machines and participants. The release candidate must not be described as having passed those gates. See `spec/VERIFICATION.md` for the exact executed checks and supported artifact targets.

Private vulnerability reports: security@thirdkey.ai.
