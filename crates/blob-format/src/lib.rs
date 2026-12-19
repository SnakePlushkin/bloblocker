//! Version 1 wire format. Integers are big endian; records are deterministic CBOR.
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use blob_crypto::{self as c, Account, Entropy, Secret};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
pub const CHUNK: usize = 65536;
pub const FIXED_HEADER: usize = 193;
pub const MAX_SIZE: usize = 100 * 1024 * 1024;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("integrity_error")]
    Integrity,
    #[error("unsupported_suite")]
    UnsupportedSuite,
    #[error("unsupported format version")]
    UnsupportedFormat,
    #[error("invalid_argument")]
    Invalid,
}
impl From<c::Error> for Error {
    fn from(_: c::Error) -> Self {
        Self::Integrity
    }
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Meta {
    pub name: String,
    pub content_type: String,
    pub plaintext_len: u64,
    #[serde(with = "bytes32")]
    pub sha256: [u8; 32],
    pub created_at: String,
    pub written_by: String,
    pub tags: Vec<String>,
    pub meta: BTreeMap<String, String>,
    pub approx_tokens: Option<u64>,
    pub expires_at: Option<String>,
    pub deleted: bool,
}
mod bytes32 {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
    pub fn serialize<S: Serializer>(v: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            v.serialize(s)
        } else {
            s.serialize_bytes(v)
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let v = ciborium::value::Value::deserialize(d)?;
        match v {
            ciborium::value::Value::Bytes(b) => b
                .try_into()
                .map_err(|_| D::Error::custom("expected 32 bytes")),
            ciborium::value::Value::Array(a) => {
                let b: Vec<u8> = a
                    .into_iter()
                    .map(|v| {
                        v.as_integer()
                            .and_then(|i| u8::try_from(i).ok())
                            .ok_or_else(|| D::Error::custom("expected byte"))
                    })
                    .collect::<Result<_, _>>()?;
                b.try_into()
                    .map_err(|_| D::Error::custom("expected 32 bytes"))
            }
            _ => Err(D::Error::custom("expected bytes")),
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Entry {
    pub version: u64,
    pub file: String,
    #[serde(flatten)]
    pub meta: Meta,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Head {
    pub current: Entry,
    pub versions: Vec<Entry>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct NamespaceConfig {
    pub default_ttl: Option<String>,
    pub max_versions: usize,
    pub max_object_size: usize,
    pub append_only: bool,
}
impl Default for NamespaceConfig {
    fn default() -> Self {
        Self {
            default_ttl: None,
            max_versions: 100,
            max_object_size: MAX_SIZE,
            append_only: false,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Namespace {
    #[serde(with = "bytes16")]
    pub ns_id: Vec<u8>,
    pub created_at: String,
    pub config: NamespaceConfig,
    /// Account-authenticated namespace key binding; absent in legacy indexes.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_bytes32")]
    pub nsk_mac: Option<[u8; 32]>,
    /// Authoritative catalogue root; absent before catalogue migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalogue: Option<String>,
}
mod opt_bytes32 {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(v: &Option<[u8; 32]>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(b) => s.serialize_bytes(b),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u8; 32]>, D::Error> {
        match ciborium::value::Value::deserialize(d)? {
            ciborium::value::Value::Null => Ok(None),
            ciborium::value::Value::Bytes(b) => b
                .try_into()
                .map(Some)
                .map_err(|_| D::Error::custom("expected 32 bytes")),
            _ => Err(D::Error::custom("expected bytes")),
        }
    }
}
/// Authenticator binding a namespace key to this account, locker and namespace.
pub fn nsk_mac(account: &Account, locker: &[u8; 16], ns: &[u8; 16], nsk: &[u8; 32]) -> [u8; 32] {
    c::mac(&account.nsk_auth, &[b"blob/v1/nsk-auth\0", locker, ns, nsk])
}
mod bytes16 {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(v)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let v = ciborium::value::Value::deserialize(d)?;
        match v {
            ciborium::value::Value::Bytes(b) if b.len() == 16 => Ok(b),
            _ => Err(D::Error::custom("expected 16 bytes")),
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct Index {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub revision: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub catalogues: bool,
    pub namespaces: BTreeMap<String, Namespace>,
}
fn is_zero(v: &u64) -> bool {
    *v == 0
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Locker {
    pub format: String,
    pub format_version: u8,
    pub locker_id: String,
    pub created_at: String,
    pub suites: Vec<u16>,
    pub account: PublicAccount,
    pub key_check: String,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct PublicAccount {
    pub recipient: String,
    pub xwing_pk: String,
}
impl Locker {
    pub fn new(
        account: &Account,
        id: [u8; 16],
        created_at: String,
        rng: &mut impl Entropy,
    ) -> Result<Self> {
        let nonce = c::random::<24>(rng)?;
        let mut check = nonce.to_vec();
        check.extend(c::seal(
            &account.index,
            &nonce,
            b"blob.locker key check v1",
            &id,
        )?);
        Ok(Self {
            format: "blob.locker".into(),
            format_version: 1,
            locker_id: hex::encode(id),
            created_at,
            suites: vec![1],
            account: PublicAccount {
                recipient: hex::encode(account.recipient()),
                xwing_pk: B64.encode(account.public_key()),
            },
            key_check: B64.encode(check),
        })
    }
    pub fn verify(&self, account: &Account) -> Result<[u8; 16]> {
        if self.format != "blob.locker" || self.format_version != 1 {
            return Err(Error::UnsupportedFormat);
        }
        if self.suites != [1] {
            return Err(Error::UnsupportedSuite);
        }
        let id: [u8; 16] = hex::decode(&self.locker_id)
            .map_err(|_| Error::Integrity)?
            .try_into()
            .map_err(|_| Error::Integrity)?;
        if self.account.recipient != hex::encode(account.recipient())
            || self.account.xwing_pk != B64.encode(account.public_key())
        {
            return Err(Error::Integrity);
        }
        let check = B64.decode(&self.key_check).map_err(|_| Error::Integrity)?;
        if check.len() < 40 {
            return Err(Error::Integrity);
        }
        let pt = c::open(
            &account.index,
            check[..24].try_into().map_err(|_| Error::Integrity)?,
            &check[24..],
            &id,
        )?;
        if pt.as_slice() != b"blob.locker key check v1" {
            return Err(Error::Integrity);
        }
        Ok(id)
    }
}
pub fn cbor<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut v = ciborium::value::Value::serialized(value).map_err(|_| Error::Invalid)?;
    fn sort(v: &mut ciborium::value::Value) -> Result<()> {
        use ciborium::value::Value;
        match v {
            Value::Map(entries) => {
                for (k, v) in entries.iter_mut() {
                    sort(k)?;
                    sort(v)?;
                }
                let mut pairs = Vec::new();
                for (k, v) in std::mem::take(entries) {
                    let mut b = Vec::new();
                    ciborium::into_writer(&k, &mut b).map_err(|_| Error::Invalid)?;
                    pairs.push((b, k, v));
                }
                pairs.sort_by(|a, b| a.0.cmp(&b.0));
                *entries = pairs.into_iter().map(|(_, k, v)| (k, v)).collect();
            }
            Value::Array(a) => {
                for v in a {
                    sort(v)?
                }
            }
            _ => {}
        }
        Ok(())
    }
    sort(&mut v)?;
    let mut b = Vec::new();
    ciborium::into_writer(&v, &mut b).map_err(|_| Error::Invalid)?;
    Ok(b)
}
pub fn decode<T: DeserializeOwned>(b: &[u8]) -> Result<T> {
    let mut cur = std::io::Cursor::new(b);
    let v = ciborium::from_reader(&mut cur).map_err(|_| Error::Integrity)?;
    if cur.position() != b.len() as u64 {
        return Err(Error::Integrity);
    }
    Ok(v)
}
fn prefix(kind: u8, padded: bool) -> Vec<u8> {
    vec![
        b'B',
        b'L',
        b'O',
        b'B',
        1,
        kind,
        0,
        1,
        0,
        u8::from(padded),
        0,
        0,
    ]
}
pub fn inspect(b: &[u8]) -> Result<(u8, bool)> {
    if b.len() < 12 || &b[..4] != b"BLOB" {
        return Err(Error::Integrity);
    }
    if b[4] != 1 {
        return Err(Error::UnsupportedFormat);
    }
    if b[6..8] != [0, 1] {
        return Err(Error::UnsupportedSuite);
    }
    if !(1..=7).contains(&b[5])
        || b[8] != 0
        || b[9] > 1
        || b[10..12] != [0, 0]
        || (b[5] != 1 && b[9] != 0)
    {
        return Err(Error::Integrity);
    }
    Ok((b[5], b[9] == 1))
}
fn check(b: &[u8], kind: u8) -> Result<bool> {
    let (k, p) = inspect(b)?;
    if k != kind {
        return Err(Error::Integrity);
    }
    Ok(p)
}
pub fn record<T: Serialize>(
    kind: u8,
    ids: &[u8],
    key: &[u8; 32],
    v: &T,
    rng: &mut impl Entropy,
) -> Result<Vec<u8>> {
    let mut b = prefix(kind, false);
    b.extend(ids);
    let n = c::random::<24>(rng)?;
    let ct = c::seal(key, &n, &cbor(v)?, &b)?;
    b.extend(n);
    b.extend(ct);
    Ok(b)
}
pub fn read_record<T: DeserializeOwned>(
    kind: u8,
    ids: &[u8],
    key: &[u8; 32],
    b: &[u8],
) -> Result<T> {
    check(b, kind)?;
    let l = 12 + ids.len();
    if b.len() < l + 40 || b[12..l] != *ids {
        return Err(Error::Integrity);
    }
    decode(&c::open(
        key,
        b[l..l + 24].try_into().map_err(|_| Error::Integrity)?,
        &b[l + 24..],
        &b[..l],
    )?)
}
pub fn keyring(
    account: &Account,
    locker: &[u8; 16],
    ns: &[u8; 16],
    nsk: &[u8; 32],
    rng: &mut impl Entropy,
) -> Result<Vec<u8>> {
    let mut b = prefix(3, false);
    b.extend(locker);
    b.extend(ns);
    b.extend(1u32.to_be_bytes());
    let mut aad = b.clone();
    aad.extend(account.recipient());
    b.extend(1u16.to_be_bytes());
    let (ct, ss) = account.encapsulate(rng)?;
    let salt = [locker.as_slice(), ns.as_slice()].concat();
    let kek = c::derive(ss.as_ref(), &salt, b"blob/v1/nsk-wrap");
    let nonce = c::random::<24>(rng)?;
    b.extend(account.recipient());
    b.extend(ct);
    b.extend(nonce);
    b.extend(c::seal(&kek, &nonce, nsk, &aad)?);
    Ok(b)
}
pub fn read_keyring(
    account: &Account,
    locker: &[u8; 16],
    ns: &[u8; 16],
    b: &[u8],
) -> Result<Secret> {
    check(b, 3)?;
    if b.len() != 1258
        || b[12..28] != *locker
        || b[28..44] != *ns
        || b[44..48] != 1u32.to_be_bytes()
        || b[48..50] != [0, 1]
        || b[50..66] != account.recipient()
    {
        return Err(Error::Integrity);
    }
    let ss = account.decapsulate(&b[66..1186])?;
    let kek = c::derive(
        ss.as_ref(),
        &[locker.as_slice(), ns.as_slice()].concat(),
        b"blob/v1/nsk-wrap",
    );
    let aad = [&b[..48], &b[50..66]].concat();
    let pt = c::open(
        &kek,
        b[1186..1210].try_into().map_err(|_| Error::Integrity)?,
        &b[1210..],
        &aad,
    )?;
    Ok(Secret::new(
        pt.as_slice().try_into().map_err(|_| Error::Integrity)?,
    ))
}
pub fn padme(n: usize) -> usize {
    if n < 2 {
        return n;
    }
    let e = usize::BITS - 1 - n.leading_zeros();
    let s = u32::BITS - e.leading_zeros();
    let last = e.saturating_sub(s);
    let mask = (1usize << last) - 1;
    (n + mask) & !mask
}
#[derive(Clone, Copy)]
pub struct Location {
    pub locker: [u8; 16],
    pub ns: [u8; 16],
    pub obj: [u8; 10],
    pub version: u64,
}
impl Location {
    fn bytes(&self) -> Vec<u8> {
        [
            self.locker.as_slice(),
            self.ns.as_slice(),
            self.obj.as_slice(),
            &self.version.to_be_bytes(),
        ]
        .concat()
    }
}
pub fn version(
    loc: Location,
    wrap: &[u8; 32],
    meta: &Meta,
    pt: &[u8],
    rng: &mut impl Entropy,
) -> Result<Vec<u8>> {
    if pt.len() > MAX_SIZE
        || meta.plaintext_len != pt.len() as u64
        || meta.sha256 != c::hash(pt)
        || loc.version == 0
    {
        return Err(Error::Invalid);
    }
    let len = padme(pt.len());
    let count = len.div_ceil(CHUNK).max(1);
    let dek = Secret::new(c::random(rng)?);
    let mut b = prefix(1, true);
    b.extend(loc.bytes());
    b.extend(1u32.to_be_bytes());
    b.extend((CHUNK as u32).to_be_bytes());
    b.extend((count as u32).to_be_bytes());
    let a0 = b.clone();
    let nonce = c::random::<24>(rng)?;
    b.extend(nonce);
    b.extend(c::seal(wrap, &nonce, dek.as_ref(), &a0)?);
    let stream = c::random::<19>(rng)?;
    b.extend(stream);
    let nonce = c::random::<24>(rng)?;
    let ct = c::seal(&dek, &nonce, &cbor(meta)?, &a0)?;
    b.extend(nonce);
    b.extend((ct.len() as u32).to_be_bytes());
    b.extend(ct);
    let h = c::hash(&b);
    for i in 0..count {
        let start = i * CHUNK;
        let end = ((i + 1) * CHUNK).min(len);
        let mut chunk = vec![0; end - start];
        if start < pt.len() {
            let l = (pt.len() - start).min(chunk.len());
            chunk[..l].copy_from_slice(&pt[start..start + l]);
        }
        let n = stream_nonce(&stream, i, count);
        b.extend(c::seal(&dek, &n, &chunk, &h)?);
    }
    Ok(b)
}
fn stream_nonce(stream: &[u8; 19], i: usize, count: usize) -> [u8; 24] {
    let mut n = [0; 24];
    n[..19].copy_from_slice(stream);
    n[19..23].copy_from_slice(&(i as u32).to_be_bytes());
    n[23] = u8::from(i == count - 1);
    n
}
pub fn header_len(fixed: &[u8]) -> Result<usize> {
    check(fixed, 1)?;
    if fixed.len() < FIXED_HEADER {
        return Err(Error::Integrity);
    }
    let n = u32::from_be_bytes(fixed[189..193].try_into().map_err(|_| Error::Integrity)?) as usize;
    if !(16..=65536).contains(&n) {
        return Err(Error::Integrity);
    }
    Ok(FIXED_HEADER + n)
}
pub struct VersionReader {
    pub meta: Meta,
    pub header_len: usize,
    pub total_len: usize,
    pub chunk_count: usize,
    padded_len: usize,
    dek: Secret,
    h: [u8; 32],
    stream: [u8; 19],
}
impl VersionReader {
    pub fn new(loc: Location, wrap: &[u8; 32], b: &[u8]) -> Result<Self> {
        let padded = check(b, 1)?;
        let hl = header_len(b)?;
        if b.len() < hl
            || b[12..62] != loc.bytes()
            || loc.version == 0
            || b[62..66] != 1u32.to_be_bytes()
            || b[66..70] != (CHUNK as u32).to_be_bytes()
        {
            return Err(Error::Integrity);
        }
        let count =
            u32::from_be_bytes(b[70..74].try_into().map_err(|_| Error::Integrity)?) as usize;
        let key = c::open(
            wrap,
            b[74..98].try_into().map_err(|_| Error::Integrity)?,
            &b[98..146],
            &b[..74],
        )?;
        let dek = Secret::new(key.as_slice().try_into().map_err(|_| Error::Integrity)?);
        let meta: Meta = decode(&c::open(
            &dek,
            b[165..189].try_into().map_err(|_| Error::Integrity)?,
            &b[193..hl],
            &b[..74],
        )?)?;
        let len = usize::try_from(meta.plaintext_len).map_err(|_| Error::Integrity)?;
        if len > MAX_SIZE {
            return Err(Error::Integrity);
        }
        let pl = if padded { padme(len) } else { len };
        if count != pl.div_ceil(CHUNK).max(1) {
            return Err(Error::Integrity);
        }
        Ok(Self {
            meta,
            header_len: hl,
            total_len: hl + pl + count * 16,
            chunk_count: count,
            padded_len: pl,
            dek,
            h: c::hash(&b[..hl]),
            stream: b[146..165].try_into().map_err(|_| Error::Integrity)?,
        })
    }
    pub fn chunk_range(&self, i: usize) -> Result<std::ops::Range<u64>> {
        if i >= self.chunk_count {
            return Err(Error::Invalid);
        }
        let start = self.header_len + i * (CHUNK + 16);
        let len = (self.padded_len - i * CHUNK).min(CHUNK) + 16;
        Ok(start as u64..(start + len) as u64)
    }
    pub fn chunk(&self, i: usize, ct: &[u8]) -> Result<Vec<u8>> {
        let r = self.chunk_range(i)?;
        if ct.len() as u64 != r.end - r.start {
            return Err(Error::Integrity);
        }
        let pt = c::open(
            &self.dek,
            &stream_nonce(&self.stream, i, self.chunk_count),
            ct,
            &self.h,
        )?;
        let real = (self.meta.plaintext_len as usize)
            .saturating_sub(i * CHUNK)
            .min(pt.len());
        if pt[real..].iter().any(|x| *x != 0) {
            return Err(Error::Integrity);
        }
        Ok(pt[..real].to_vec())
    }
    pub fn all(&self, b: &[u8]) -> Result<Vec<u8>> {
        if b.len() != self.total_len {
            return Err(Error::Integrity);
        }
        let mut out = Vec::new();
        for i in 0..self.chunk_count {
            let r = self.chunk_range(i)?;
            out.extend(self.chunk(i, &b[r.start as usize..r.end as usize])?);
        }
        if c::hash(&out) != self.meta.sha256 {
            return Err(Error::Integrity);
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    fn meta(pt: &[u8]) -> Meta {
        Meta {
            name: "notes.md".into(),
            content_type: "text/markdown".into(),
            plaintext_len: pt.len() as u64,
            sha256: c::hash(pt),
            created_at: "2026-12-16T00:00:00Z".into(),
            written_by: "test".into(),
            tags: vec![],
            meta: BTreeMap::new(),
            approx_tokens: Some((pt.len() as u64).div_ceil(4)),
            expires_at: None,
            deleted: false,
        }
    }
    fn loc() -> Location {
        Location {
            locker: [1; 16],
            ns: [2; 16],
            obj: [3; 10],
            version: 1,
        }
    }
    #[test]
    fn sizes() {
        for n in [0, 1, 65535, 65536, 65537, 200000] {
            let pt = vec![42; n];
            let b = version(loc(), &[7; 32], &meta(&pt), &pt, &mut c::OsEntropy).unwrap();
            let r = VersionReader::new(loc(), &[7; 32], &b).unwrap();
            assert_eq!(r.all(&b).unwrap(), pt);
            assert!(r.all(&b[..b.len() - 1]).is_err());
            let mut extra = b.clone();
            extra.push(0);
            assert!(r.all(&extra).is_err());
        }
    }
    #[test]
    fn every_bit() {
        let pt = b"encrypted";
        let b = version(loc(), &[7; 32], &meta(pt), pt, &mut c::OsEntropy).unwrap();
        for i in 0..b.len() {
            for bit in 0..8 {
                let mut bad = b.clone();
                bad[i] ^= 1 << bit;
                assert!(
                    VersionReader::new(loc(), &[7; 32], &bad)
                        .and_then(|r| r.all(&bad))
                        .is_err(),
                    "{i}:{bit}"
                );
            }
        }
        let mut moved = loc();
        moved.obj[0] ^= 1;
        assert!(VersionReader::new(moved, &[7; 32], &b).is_err());
    }
    #[test]
    fn key_wrap() {
        let a = Account::new(&[1; 32]);
        let b = keyring(&a, &[2; 16], &[3; 16], &[4; 32], &mut c::OsEntropy).unwrap();
        assert_eq!(*read_keyring(&a, &[2; 16], &[3; 16], &b).unwrap(), [4; 32]);
        assert!(read_keyring(&Account::new(&[0; 32]), &[2; 16], &[3; 16], &b).is_err());
        for i in 0..b.len() {
            let mut bad = b.clone();
            bad[i] ^= 1;
            assert!(read_keyring(&a, &[2; 16], &[3; 16], &bad).is_err(), "{i}");
        }
    }
    #[test]
    fn namespace_authenticator_round_trips_and_is_optional() {
        let a = Account::new(&[1; 32]);
        let mac = nsk_mac(&a, &[2; 16], &[3; 16], &[4; 32]);
        assert_ne!(mac, nsk_mac(&a, &[2; 16], &[3; 16], &[5; 32]));
        assert_ne!(mac, nsk_mac(&a, &[2; 16], &[6; 16], &[4; 32]));
        assert_ne!(
            mac,
            nsk_mac(&Account::new(&[0; 32]), &[2; 16], &[3; 16], &[4; 32])
        );
        let mut ns = Namespace {
            ns_id: vec![3; 16],
            created_at: "2026-12-19T00:00:00Z".into(),
            config: Default::default(),
            nsk_mac: Some(mac),
            catalogue: None,
        };
        let back: Namespace = decode(&cbor(&ns).unwrap()).unwrap();
        assert_eq!(back.nsk_mac, Some(mac));
        // Older indexes omit the field entirely; their encoding is unchanged.
        ns.nsk_mac = None;
        let legacy = cbor(&ns).unwrap();
        assert!(!legacy.windows(7).any(|w| w == b"nsk_mac"));
        assert_eq!(decode::<Namespace>(&legacy).unwrap().nsk_mac, None);
    }
    proptest! {#![proptest_config(ProptestConfig::with_cases(12))]#[test]fn arbitrary(n in 0usize..2*1024*1024,a in 0usize..2*1024*1024,b in 0usize..2*1024*1024){let pt=(0..n).map(|i|(i%251)as u8).collect::<Vec<_>>();let bytes=version(loc(),&[7;32],&meta(&pt),&pt,&mut c::OsEntropy).unwrap();let r=VersionReader::new(loc(),&[7;32],&bytes).unwrap();prop_assert_eq!(r.all(&bytes).unwrap(),pt.clone());let start=a.min(b).min(n);let end=a.max(b).min(n);let mut chunks=Vec::new();if start<end{for i in start/CHUNK..=(end-1)/CHUNK{let cr=r.chunk_range(i).unwrap();chunks.extend(r.chunk(i,&bytes[cr.start as usize..cr.end as usize]).unwrap());}prop_assert_eq!(&chunks[start%CHUNK..start%CHUNK+end-start],&pt[start..end]);}}}
}
