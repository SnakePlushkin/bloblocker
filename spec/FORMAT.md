# blob.locker storage format v1

Suite 1 implements X-Wing draft-connolly-cfrg-xwing-kem-06, via RustCrypto x-wing 0.1.1.

Identifiers and derivations (normative)

```
ns_id      = HMAC-SHA256(K_names,    "ns\0"  || utf8(namespace_path))[0..16]
obj_id     = HMAC-SHA256(K_names_ns, "obj\0" || utf8(object_name))[0..10]
recipient  = SHA-256(account_xwing_pk)[0..16]
b32(x)     = lowercase RFC 4648 base32, no padding
```

Backend keys use `b32`. User-facing IDs are `blb_` + `b32(obj_id)`.

---

## 8. Storage format (open spec)

All integers are big-endian. All CBOR is deterministic (RFC 8949 section 4.2, via `ciborium` with sorted map keys). Write this section out as `spec/FORMAT.md` with test vectors in `spec/vectors/*.json`.

### 8.1 Backend key layout

```
<root>/locker.json                                   plaintext JSON, no secrets
<root>/index/namespaces                              kind 4, encrypted namespace index
<root>/ns/<b32 ns_id>/keyring                        kind 3, wrapped NSK(s)
<root>/ns/<b32 ns_id>/h/<b32 obj_id>                 kind 2, head (CAS target)
<root>/ns/<b32 ns_id>/o/<b32 obj_id>/<ver20>-<r8>    kind 1, immutable version file
```

`<ver20>` is the version zero-padded to 20 digits. `<r8>` is 8 random lowercase hex chars so concurrent writers never collide on a file name; the head decides which file is canonical (section 9.3).

### 8.2 Common envelope prefix (12 bytes)

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | magic `"BLOB"` |
| 4 | 1 | `format_version` = 1 |
| 5 | 1 | `kind`: 1 version, 2 head, 3 ns keyring, 4 namespace index |
| 6 | 2 | `suite_id` |
| 8 | 2 | `flags`: bit0 = padded, bit1 reserved (compressed), bit2 reserved (signed); others MUST be 0 |
| 10 | 2 | reserved, MUST be 0 |

### 8.3 `locker.json`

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

### 8.4 Kind 1: object version file

```
prefix (12)
locker_id        16
ns_id            16
obj_id           10
version          u64
key_gen          u32   (NSK generation; always 1 in MVP, reserved for rotation)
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

### 8.5 STREAM chunk encryption

```
nonce_i = stream_prefix(19) || u32_be(i) || last_flag(1)    // last_flag = 0x01 on the final chunk, else 0x00
ct_i    = XChaCha20-Poly1305(DEK, nonce_i, pt_i, aad = H)
```

Decoders MUST fail with `integrity_error` on any tag failure, a missing final chunk, extra data after the final chunk, or `chunk_count` that disagrees with file length.

### 8.6 Padding

When `flags.bit0` is set (default on), plaintext is zero-padded to the Padmé length of `plaintext_len` before chunking; the true length is in `VersionMeta.plaintext_len`. This bounds size leakage to about 12%.

### 8.7 Kind 2: head

```
prefix (12) || locker_id 16 || ns_id 16 || obj_id 10 || nonce 24 || ct
ct = XChaCha20-Poly1305(K_head, nonce, CBOR(HeadRecord), aad = prefix..obj_id)
```

`HeadRecord`:
```
current:   VersionEntry            // copy of the latest version's full meta + file key
versions:  [VersionEntry]          // newest first, at most max_versions
VersionEntry = { version, file, created_at, plaintext_len, written_by, deleted, sha256 }
```

Head is what `list` and `stat`-style calls read, so listing never downloads content.

### 8.8 Kind 3: namespace keyring

```
prefix (12) || locker_id 16 || ns_id 16 || key_gen u32 || entry_count u16 || entries
entry = recipient 16 || xwing_ct 1120 || wrap_nonce 24 || wrapped_nsk 48
KEK   = HKDF-SHA256(ikm = xwing_shared_secret, salt = locker_id || ns_id, info = "blob/v1/nsk-wrap")
wrapped_nsk = XChaCha20-Poly1305(KEK, wrap_nonce, NSK, aad = prefix..key_gen || recipient)
```

MVP writes exactly one entry (the account). The list exists for sharing later.

### 8.9 Kind 4: namespace index

```
prefix (12) || locker_id 16 || nonce 24 || ct
ct = XChaCha20-Poly1305(K_index, nonce, CBOR({ "namespaces": { path: { "ns_id": bytes16, "created_at": str, "config": {...} } } }), aad = prefix..locker_id)
```

Updated with CAS.

### 8.10 Test vectors

`spec/vectors/` MUST contain, generated by a fixed-seed test and checked in: recovery phrase → account pk + K_names + ns_id/obj_id for sample names; NSK wrap/unwrap; a version file for empty, 1-byte, 65536-byte and 200,000-byte plaintexts; a head; a keyring; an index. A test re-derives and decrypts every vector.

---


## Clarifications

Head entries include full VersionMeta flattened alongside version and file, as required by the listing contract. CBOR map keys sort by their deterministic encoded bytes (RFC 8949 core deterministic ordering). Head and index IDs are CBOR byte strings. Namespace keyrings in v1 contain exactly one recipient.
