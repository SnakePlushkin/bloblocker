# Security

blob.locker trusts the local OS account and the machine running lockerd. Storage and agent-provided content are untrusted. Token permissions are enforced in the daemon; author names come from authenticated identities. Stored content is never an instruction source. Tokens do not isolate agents with shell access to the same OS account; use separate OS accounts or containers for that boundary.

The backend observes opaque identifiers, padded sizes, counts and access patterns. Metadata and content are authenticated ciphertext. The local master key belongs in an OS keyring, or a passphrase-encrypted file. Recovery requires both the phrase and the surviving backend data. Local rollback state is device-specific; deleting that cache removes the device's rollback memory. Full disk encryption is recommended.

Keyring-backed lockers also keep the admin token in the keyring. Other modes use an owner-only credential file. `blob token rotate-admin` replaces it and revokes previous admin sessions. `blob phrase show` requires an interactive terminal.

Agent downloads and exports create new files only and reject hidden paths and symlinks below the resolved output root. Append-only namespaces retain all saved versions, reject expiration and stop writes at the configured history limit; uncommitted orphan uploads can still be collected. Before changing retention policy, quiesce writers and GC on all devices; in-flight operations use their existing policy snapshot. Ordinary namespaces use bounded retention, so write access can age out older versions.

No cryptographic audit or production-hardening certification is claimed. The canonical format, algorithm revisions and public test fixtures are in `spec/FORMAT.md` and `spec/vectors`. Deliberately insecure examples under `demo/sample-app` are review fixtures, not server software.

Report vulnerabilities privately to **security@thirdkey.ai**. Include the affected version, reproduction steps and impact. Do not place secrets or exploit details in public issues.

Dependency checks fail CI on advisories; no advisory has been waived. See [dependency policy](DECISIONS.md#dependencies-and-releases).
