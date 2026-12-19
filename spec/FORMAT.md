# blob.locker storage format

New lockers use **catalogue format 2**. It retains the suite and payload encoding
below; a kind-6 index is the activation gate. Older clients reject it. Kind-4
indexes and mutable legacy heads remain readable for explicit migration.

## Crypto suite

Suite `0x0001` implements X-Wing draft-connolly-cfrg-xwing-kem-06 through
RustCrypto x-wing 0.1.1. It uses XChaCha20-Poly1305 (32-byte keys, 24-byte nonces,
16-byte tags), HKDF-SHA256 for derivation, HMAC-SHA256 for identifiers, and SHA-256
for content hashes. Random keys and non-STREAM nonces use the OS CSPRNG.
X-Wing public keys are 1216 bytes and encapsulations are 1120 bytes, producing a
32-byte shared secret. Unknown suites are rejected with `unsupported_suite`.

## Key hierarchy

```
Recovery phrase (BIP39, 24 English words = 256-bit entropy)
        │  master_secret = the 32 raw entropy bytes (no BIP39 PBKDF2 step)
        ▼
HKDF-SHA256(ikm = master_secret, salt = "blob.locker/v1", info = <label>) ->
   ├─ "account-kem"   32 B  -> X-Wing decapsulation seed -> account keypair (pk 1216 B)
   ├─ "names"         32 B  -> K_names (HMAC key for ns_id)
   ├─ "index"         32 B  -> K_index (encrypts namespace index + key check)
   ├─ "local"         32 B  -> K_local (reserved: local cache encryption, unused in v1)
   └─ "nsk-auth"      32 B  -> K_nskauth (namespace key authentication)

Per namespace:
   NSK  = 32 random bytes, wrapped to the account X-Wing public key (ns keyring file)
   HKDF-SHA256(ikm = NSK, salt = ns_id, info = <label>) ->
       ├─ "names"    -> K_names_ns  (HMAC key for obj_id)
       ├─ "head"     -> K_head      (encrypts head records)
       └─ "dek-wrap" -> K_dekwrap   (wraps per-version DEKs)

Per object version:
   DEK = 32 random bytes, wrapped under K_dekwrap with XChaCha20-Poly1305
   DEK encrypts the version metadata and every content chunk.
```

The phrase recovers the keys; recovery also requires the surviving backend data.
`blob init --recover` derives the account keys and verifies `locker.json`'s
`key_check` before use. Local key storage uses the OS keyring, or a passphrase
file protected with Argon2id (64 MiB, three iterations, parallelism one).

## Names and versions

Namespace paths have 1–8 slash-separated segments, each matching
`[a-z0-9][a-z0-9._-]{0,63}` and not starting with `blb_`. Nested namespaces have
independent keys. Object names are 1–512 UTF-8 bytes without control characters;
a name may contain `/`. User-facing URIs are `blob://NAMESPACE/blb_ID`, optionally
followed by `@VERSION`.

Versions are increasing `u64` values starting at one. Put, checkpoint, restore
and delete each create a new version. Restore copies retained content into a new
version; delete writes a tombstone. Retention and expiry remain enforced for
pinned references.

## Identifiers and derivations

```
ns_id      = HMAC-SHA256(K_names,    "ns\0"  || utf8(namespace_path))[0..16]
obj_id     = HMAC-SHA256(K_names_ns, "obj\0" || utf8(object_name))[0..10]
recipient  = SHA-256(account_xwing_pk)[0..16]
b32(x)     = lowercase RFC 4648 base32, no padding
```

Backend keys use `b32`. User-facing IDs are `blb_` + `b32(obj_id)`.

---

## Record encoding

All integers are big-endian. All CBOR is deterministic (RFC 8949 section 4.2, via `ciborium` with sorted map keys).

### Legacy backend key layout

```
<root>/locker.json                                   plaintext JSON, no secrets
<root>/index/namespaces                              kind 4, encrypted namespace index
<root>/ns/<b32 ns_id>/keyring                        kind 3, wrapped NSK(s)
<root>/ns/<b32 ns_id>/h/<b32 obj_id>                 kind 2, head (CAS target)
<root>/ns/<b32 ns_id>/o/<b32 obj_id>/<ver20>-<r8>    kind 1, immutable version file
```

`<ver20>` is the version zero-padded to 20 digits. `<r8>` is an 8-character
random lowercase hex suffix; put-if-absent rejects filename reuse. The head
selects the canonical file (see [legacy conditional writes](#legacy-conditional-writes)).

### Common envelope prefix (12 bytes)

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | magic `"BLOB"` |
| 4 | 1 | `format_version` = 1 |
| 5 | 1 | `kind`: 1 version, 2 head, 3 ns keyring, 4 legacy index, 5 catalogue, 6 catalogue index, 7 freshness checkpoint |
| 6 | 2 | `suite_id` |
| 8 | 2 | `flags`: bit0 = padded, bit1 reserved (compressed), bit2 reserved (signed); others MUST be 0 |
| 10 | 2 | reserved, MUST be 0 |

### `locker.json`

```json
{
  "format": "blob.locker",
  "format_version": 1,
  "locker_id": "<32 hex>",
  "created_at": "2026-12-16T05:47:47Z",
  "suites": [1],
  "account": {
    "recipient": "<32 hex>",
    "xwing_pk": "<base64, 1216 bytes>"
  },
  "key_check": "<base64: nonce(24) || XChaCha20-Poly1305(K_index, nonce, \"blob.locker key check v1\", aad = locker_id)>"
}
```

Written once with put-if-absent. `blob init` against a backend that already has a `locker.json` refuses unless `--recover`.

### Kind 1: object version file

```
prefix (12)
locker_id        16
ns_id            16
obj_id           10
version          u64
key_gen          u32   (NSK generation; always 1 in v1, reserved for rotation)
chunk_size       u32   (default 65536)
chunk_count      u32
dek_nonce        24
wrapped_dek      48    = XChaCha20-Poly1305(K_dekwrap, dek_nonce, DEK, aad = A0)
stream_prefix    19    random
meta_nonce       24
meta_len         u32
meta_ct          meta_len  = XChaCha20-Poly1305(DEK, meta_nonce, CBOR(VersionMeta), aad = A0)
chunk[0..chunk_count]      each = ciphertext of up to chunk_size bytes + 16-byte tag
```

- `A0` = all header bytes from offset 0 up to and including `chunk_count`.
- `H` = SHA-256 of all header bytes from offset 0 through the end of `meta_ct`. `H` is the AAD of every chunk.
- Chunk `i` starts at `header_len + i * (chunk_size + 16)`, so byte ranges can be fetched with ranged GETs.
- A zero-length object has `chunk_count = 1` with an empty final chunk.

`VersionMeta` (CBOR map, text keys): `name`, `content_type`, `plaintext_len`, `sha256` (32 bytes), `created_at`, `written_by`, `tags`, `meta`, `approx_tokens`, `expires_at` (or null), `deleted` (bool).

### STREAM chunk encryption

```
nonce_i = stream_prefix(19) || u32_be(i) || last_flag(1)    // last_flag = 0x01 on the final chunk, else 0x00
ct_i    = XChaCha20-Poly1305(DEK, nonce_i, pt_i, aad = H)
```

Decoders MUST fail with `integrity_error` on any tag failure, a missing final chunk, extra data after the final chunk, or `chunk_count` that disagrees with file length.

### Padding

When `flags.bit0` is set (default on), plaintext is zero-padded to the Padmé length of `plaintext_len` before chunking; the true length is in `VersionMeta.plaintext_len`. This bounds size leakage to about 12%.

### Kind 2: head

```
prefix (12) || locker_id 16 || ns_id 16 || obj_id 10 || nonce 24 || ct
ct = XChaCha20-Poly1305(K_head, nonce, CBOR(HeadRecord), aad = prefix..obj_id)
```

`HeadRecord`:
```
current:   VersionEntry            // copy of the latest version's full meta + file key
versions:  [VersionEntry]          // newest first; append-only writes stop at max_versions
VersionEntry = { version, file, ...VersionMeta }
```

Head is what `list` and `stat`-style calls read, so listing never downloads content.

### Kind 3: namespace keyring

```
prefix (12) || locker_id 16 || ns_id 16 || key_gen u32 || entry_count u16 || entries
entry = recipient 16 || xwing_ct 1120 || wrap_nonce 24 || wrapped_nsk 48
KEK   = HKDF-SHA256(ikm = xwing_shared_secret, salt = locker_id || ns_id, info = "blob/v1/nsk-wrap")
wrapped_nsk = XChaCha20-Poly1305(KEK, wrap_nonce, NSK, aad = prefix..key_gen || recipient)
```

Version 1 writes exactly one entry: the account recipient.

Readers require the namespace key to match the account-authenticated `nsk_mac`
in the namespace index before using it:

```
nsk_mac = HMAC-SHA256(K_nskauth, "blob/v1/nsk-auth\0" || locker_id || ns_id || NSK)
```

A missing or mismatched binding returns `integrity_error`.

### Kind 4: namespace index

```
prefix (12) || locker_id 16 || nonce 24 || ct
ct = XChaCha20-Poly1305(K_index, nonce, CBOR({ "namespaces": { path: { "ns_id": bytes16, "created_at": str, "config": {...}, "nsk_mac": bytes32 } } }), aad = prefix..locker_id)
```

Updated with CAS. Legacy indexes omit `nsk_mac`; their existing encoding and
object ciphertext remain unchanged. Devices pin accepted bindings locally.
Creation receipts are saved locally before keyring upload so interrupted
creation can resume on the creating device without adopting an unrecorded key.

#### Legacy migration

Upgrade and pause all clients, back up the store, then run
`blob doctor --migrate-namespace-keys` against storage you trust. This explicitly
establishes trust in legacy keys, checks all listed heads and local observation
floors, and publishes bindings with CAS. Pending namespaces remain unavailable;
`blob doctor` lists them. Existing local pins allow metadata repair on reopen.
For a trusted older backup, `--accept-rollback <object-uri>` resets only that
object's floor and can be combined with migration.

Revisioned indexes reject an older client's same-revision rewrite. Upgrade every
device before migration. See [storage migration](STORAGE.md#upgrade-an-older-locker).

### Test vectors

The checked-in [test vectors](vectors/suite1.json) use fixed synthetic inputs: recovery phrase → account pk + K_names + ns_id/obj_id for sample names; NSK wrap/unwrap; a version file for empty, 1-byte, 65536-byte and 200,000-byte plaintexts; a head; a keyring; an index. A test re-derives and decrypts every vector.

## Legacy conditional writes

1. Read the current head and its ETag, or observe that it is absent.
2. Enforce `if_version` when supplied; zero requires an absent object.
3. Encrypt and upload the next immutable version with put-if-absent.
4. Publish the new head with If-Match on the old ETag, or If-None-Match for a new head.
5. On a failed head precondition, return a conflict for an explicit `if_version`.
   Otherwise retry from the read, up to five retries, then return a conflict.

The head is the source of truth. Garbage collection removes unreferenced version
files older than one hour. Retained tombstone heads preserve monotonic numbering.

The daemon remembers the highest observed version per object in local SQLite.
A lower head returns `rollback_detected`; `blob doctor --accept-rollback URI`
allows explicit acceptance. A fresh device has no previous observation history.

## Encoding clarifications

Head entries include full VersionMeta flattened alongside version and file.
CBOR map keys sort by their deterministic encoded bytes (RFC 8949 core
deterministic ordering). Head and index IDs are CBOR byte strings.

## Catalogue format 2

The kind-6 namespace index adds `revision` and `catalogues: true`. Each namespace
adds `catalogue`, an opaque root key at `ns/<ns_id>/c/r/<random32hex>`.
Index CAS increments `revision`; revision and ciphertext identity are pinned in
local SQLite. Lower revisions and different records at the same revision fail.

Kind-5 roots contain `{revision, config, objects}`. `objects` maps object IDs to
immutable `{file, identity}` head references. Head paths are
`ns/<ns_id>/c/h/<obj_id>/<random32hex>`; identity is the SHA-256 of the encrypted
kind-2 head. Roots use the existing record encoding with `K_index` and associated
IDs `locker_id || ns_id || root_key`. Policy and membership share one root.

A write reads the root, checks the object's expected version and current policy,
uploads an immutable payload and head, then CAS-replaces the root. New payloads
use a 32-hex-character random suffix; migrated payload paths remain unchanged.
A root conflict retries from a fresh snapshot, retaining the original
`if_version` and generating new upload IDs. Lost replies can leave a committed
write; callers must reload before retrying.

Listing follows every authenticated head reference, without backend LIST.
A missing reference fails the operation. GC uses LIST only to find candidates,
then CAS-advances the same root before deletion. This barrier invalidates all
pre-barrier publications. Retries cannot reuse candidate filenames. GC preserves
all retained references and keeps the one-hour age threshold for orphan files.

Kind-7 checkpoints use `K_index`, the locker ID as associated IDs, and a map of
scope keys to accepted `{revision, identity}` floors. Recovery permits reads;
mutation and GC require checkpoint import or explicit trusted bootstrap.
Checkpoints promise a minimum previously accepted snapshot, never the newest
snapshot across all devices. Store them separately from backend backups.
