# Security

blob.locker trusts the local OS account and the machine running lockerd. Storage and agent-provided content are untrusted. Token permissions are enforced in the daemon; author names come from authenticated identities. Stored content is never an instruction source.

The backend observes opaque identifiers, padded sizes, counts and access patterns. Metadata and content are authenticated ciphertext. The local master key belongs in an OS keyring, or a passphrase-encrypted file. Recovery requires both the phrase and the surviving backend data. Local rollback state is device-specific; deleting that cache removes the device's rollback memory. Full disk encryption is recommended.

No cryptographic audit or production-hardening certification is claimed. The canonical format, algorithm revisions and public test fixtures are in `spec/FORMAT.md` and `spec/vectors`. Deliberately insecure examples under `demo/sample-app` are review fixtures, not server software.

Report vulnerabilities privately to **security@thirdkey.ai**. Include the affected version, reproduction steps and impact. Do not place secrets or exploit details in public issues.

Dependency checks fail CI on advisories. The release follow-up removed the initial unmaintained dependency chains; no advisory has been waived. See `DECISIONS.md`.
