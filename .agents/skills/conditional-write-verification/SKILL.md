---
name: conditional-write-verification
description: Use when editing catalogue publication, revision observations or GC in crates/blob-core/src/catalogue.rs, Engine::write/read_head in crates/blob-core/src/lib.rs, conditional Local writes or S3 client setup, reads, writes and error mapping in crates/blob-backend/src/lib.rs or s3.rs, or checkpoint if_version forwarding in crates/lockerd/src/service.rs, or SDK pins in Cargo.toml/Cargo.lock; recheck the conditional-write/retry model and traces before syncing covered code.
---
Read [formal/conditional-write/VERIFY.md](../../../formal/conditional-write/VERIFY.md) and follow its verification and change procedure.
