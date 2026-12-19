//! Cryptographic suite 0x0001. No I/O other than the OS random source.
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit, Payload},
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use x_wing::{Decapsulate, Decapsulator, KeyExport};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<[u8; 32]>;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("integrity_error")]
    Integrity,
    #[error("invalid recovery phrase (expected 24 English words)")]
    Phrase,
    #[error("secure randomness unavailable")]
    Random,
    #[error("invalid_argument")]
    Invalid,
}
pub type Result<T> = std::result::Result<T, Error>;
/// Implementations must supply cryptographically secure bytes in production.
pub trait Entropy {
    fn fill(&mut self, out: &mut [u8]) -> Result<()>;
}
pub struct OsEntropy;
impl Entropy for OsEntropy {
    fn fill(&mut self, out: &mut [u8]) -> Result<()> {
        getrandom::fill(out).map_err(|_| Error::Random)
    }
}
pub fn random<const N: usize>(rng: &mut impl Entropy) -> Result<[u8; N]> {
    let mut b = [0; N];
    rng.fill(&mut b)?;
    Ok(b)
}
pub fn hash(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}
pub fn derive(key: &[u8], salt: &[u8], label: &[u8]) -> Secret {
    let mut out = Secret::new([0; 32]);
    Hkdf::<Sha256>::new(Some(salt), key)
        .expand(label, out.as_mut())
        .expect("32 bytes is a valid HKDF length");
    out
}
pub fn id<const N: usize>(key: &[u8; 32], label: &[u8], name: &str) -> [u8; N] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC accepts 32-byte keys");
    mac.update(label);
    mac.update(name.as_bytes());
    let full = mac.finalize().into_bytes();
    let mut out = [0; N];
    out.copy_from_slice(&full[..N]);
    out
}
/// HMAC-SHA256 over the concatenation of `parts`.
pub fn mac(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC accepts 32-byte keys");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}
/// Constant-time equality for secret-dependent byte strings.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.ct_eq(b))
}
pub fn b32(bytes: &[u8]) -> String {
    data_encoding::BASE32_NOPAD
        .encode(bytes)
        .to_ascii_lowercase()
}
pub fn unb32(s: &str) -> Result<Vec<u8>> {
    if s.bytes()
        .any(|b| !b.is_ascii_lowercase() && !(b'2'..=b'7').contains(&b))
    {
        return Err(Error::Invalid);
    }
    data_encoding::BASE32_NOPAD
        .decode(s.to_ascii_uppercase().as_bytes())
        .map_err(|_| Error::Invalid)
}
pub fn seal(key: &[u8; 32], nonce: &[u8; 24], pt: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    XChaCha20Poly1305::new(key.into())
        .encrypt(XNonce::from_slice(nonce), Payload { msg: pt, aad })
        .map_err(|_| Error::Integrity)
}
pub fn open(key: &[u8; 32], nonce: &[u8; 24], ct: &[u8], aad: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    XChaCha20Poly1305::new(key.into())
        .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad })
        .map(Zeroizing::new)
        .map_err(|_| Error::Integrity)
}
pub struct Account {
    pub kem: x_wing::DecapsulationKey,
    pub names: Secret,
    pub index: Secret,
    pub local: Secret,
    /// Authenticates namespace keys recorded in the namespace index.
    pub nsk_auth: Secret,
}
impl Account {
    pub fn new(master: &[u8; 32]) -> Self {
        Self {
            kem: x_wing::DecapsulationKey::from(*derive(master, b"blob.locker/v1", b"account-kem")),
            names: derive(master, b"blob.locker/v1", b"names"),
            index: derive(master, b"blob.locker/v1", b"index"),
            local: derive(master, b"blob.locker/v1", b"local"),
            nsk_auth: derive(master, b"blob.locker/v1", b"nsk-auth"),
        }
    }
    pub fn public_key(&self) -> Vec<u8> {
        self.kem.encapsulation_key().to_bytes().to_vec()
    }
    pub fn recipient(&self) -> [u8; 16] {
        hash(&self.public_key())[..16]
            .try_into()
            .expect("fixed size")
    }
    pub fn ns_id(&self, path: &str) -> [u8; 16] {
        id(&self.names, b"ns\0", path)
    }
    pub fn encapsulate(&self, rng: &mut impl Entropy) -> Result<(Vec<u8>, Secret)> {
        let random = Zeroizing::new(random::<64>(rng)?);
        let (ct, ss) = self
            .kem
            .encapsulation_key()
            .encapsulate_deterministic(&(*random).into());
        Ok((ct.to_vec(), Secret::new(ss.into())))
    }
    pub fn decapsulate(&self, ct: &[u8]) -> Result<Secret> {
        let ss = self
            .kem
            .decapsulate_slice(ct)
            .map_err(|_| Error::Integrity)?;
        Ok(Secret::new(ss.into()))
    }
}
pub fn phrase(master: &[u8; 32]) -> Result<Zeroizing<String>> {
    bip39::Mnemonic::from_entropy(master)
        .map(|m| Zeroizing::new(m.to_string()))
        .map_err(|_| Error::Phrase)
}
pub fn from_phrase(s: &str) -> Result<Secret> {
    let m = bip39::Mnemonic::parse_in(bip39::Language::English, s).map_err(|_| Error::Phrase)?;
    let entropy = Zeroizing::new(m.to_entropy());
    Ok(Secret::new(
        entropy.as_slice().try_into().map_err(|_| Error::Phrase)?,
    ))
}
pub fn passphrase_key(pass: &str, salt: &[u8]) -> Result<Secret> {
    let params = argon2::Params::new(65536, 3, 1, Some(32)).map_err(|_| Error::Invalid)?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut k = Secret::new([0; 32]);
    a.hash_password_into(pass.as_bytes(), salt, k.as_mut())
        .map_err(|_| Error::Invalid)?;
    Ok(k)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery() {
        let s = [7; 32];
        let p = phrase(&s).unwrap();
        assert_eq!(p.split_whitespace().count(), 24);
        assert_eq!(*from_phrase(&p).unwrap(), s);
        assert_eq!(Account::new(&s).public_key(), Account::new(&s).public_key());
        assert!(from_phrase("not a phrase").is_err());
    }
    #[test]
    fn aead() {
        let k = [0; 32];
        let n = [1; 24];
        let ct = seal(&k, &n, b"secret", b"bound").unwrap();
        assert_eq!(&*open(&k, &n, &ct, b"bound").unwrap(), b"secret");
        assert!(open(&k, &n, &ct, b"moved").is_err());
    }
}

#[cfg(test)]
mod passphrase_tests {
    use super::*;
    #[test]
    fn encrypted_key_fallback() {
        let key = passphrase_key("correct horse battery staple", &[1; 16]).unwrap();
        let wrong = passphrase_key("wrong password", &[1; 16]).unwrap();
        let nonce = [2; 24];
        let sealed = seal(&key, &nonce, &[3; 32], b"locker-id").unwrap();
        assert_eq!(
            open(&key, &nonce, &sealed, b"locker-id")
                .unwrap()
                .as_slice(),
            &[3; 32]
        );
        assert!(open(&wrong, &nonce, &sealed, b"locker-id").is_err());
        assert!(open(&key, &nonce, &sealed, b"other-locker").is_err());
    }
}
