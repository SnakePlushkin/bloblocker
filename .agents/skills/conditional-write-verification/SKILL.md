---
name: conditional-write-verification
description: Use when editing Engine::write/read_head in crates/blob-core/src/lib.rs, conditional Local or S3 backend writes in crates/blob-backend/src/lib.rs or s3.rs, or checkpoint if_version forwarding in crates/lockerd/src/service.rs; recheck the conditional-write model and traces before syncing covered code.
---
Read [formal/conditional-write/VERIFY.md](../../../formal/conditional-write/VERIFY.md) and follow its verification and change procedure.
