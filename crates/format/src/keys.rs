//! Ways in: a passphrase, a recovery key, or both. Each wraps the same random key,
//! so changing the passphrase never touches the data.

use crate::crypto::{Kdf, Key, Kind, b64, header, object_key, random};
use crate::{Code, Error, Result, VERSION};
use data_encoding::{Encoding, Specification};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use zeroize::{Zeroize, Zeroizing};

/// The openly readable start of a repository or vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    pub format: u16,
    #[serde(with = "crate::crypto::hex32")]
    pub id: [u8; 32],
    pub kdf: Kdf,
    #[serde(with = "b64")]
    pub by_passphrase: Vec<u8>,
    /// Missing only when the owner chose to have no recovery key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_recovery_key: Option<Wrapped>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wrapped(#[serde(with = "b64")] pub Vec<u8>);

/// Which secret opened it. Keeps the two wrappings from standing in for each other.
#[derive(Clone, Copy)]
enum By {
    Passphrase = 1,
    Recovery = 2,
    Kept = 3,
}

impl Lock {
    pub fn create(passphrase: &str, kdf: Kdf) -> Result<(Self, Key, RecoveryKey)> {
        let rk = RecoveryKey::random();
        let (lock, key) = Self::create_with(passphrase, kdf, &rk)?;
        Ok((lock, key, rk))
    }
    /// With a recovery key the person already has, so one sheet of paper opens everything.
    pub fn create_with(passphrase: &str, kdf: Kdf, rk: &RecoveryKey) -> Result<(Self, Key)> {
        let (id, key) = (random(), Key::random());
        let by_passphrase = wrap(&kdf.key(passphrase)?, By::Passphrase, &id, &key);
        let by_recovery_key = Some(Wrapped(wrap(&rk.key(), By::Recovery, &id, &key)));
        Ok((Self { format: VERSION, id, kdf, by_passphrase, by_recovery_key }, key))
    }

    pub fn open(&self, passphrase: &str) -> Result<Key> {
        crate::crypto::check_version(self.format)?;
        unwrap(&self.kdf.key(passphrase)?, By::Passphrase, &self.id, &self.by_passphrase)
            .map_err(|_| Error::new(Code::AuthRequired, "that passphrase does not open this backup"))
    }

    pub fn open_with_recovery(&self, rk: &RecoveryKey) -> Result<Key> {
        crate::crypto::check_version(self.format)?;
        let w = self.by_recovery_key.as_ref().ok_or_else(|| Error::new(Code::AuthRequired, "this backup was made without a recovery key"))?;
        unwrap(&rk.key(), By::Recovery, &self.id, &w.0).map_err(|_| Error::new(Code::AuthRequired, "that recovery key belongs to a different backup"))
    }

    pub fn set_passphrase(&mut self, key: &Key, passphrase: &str, kdf: Kdf) -> Result<()> {
        self.by_passphrase = wrap(&kdf.key(passphrase)?, By::Passphrase, &self.id, key);
        self.kdf = kdf;
        Ok(())
    }

    /// Old copies of the backup can still be opened with the old recovery key.
    pub fn set_recovery(&mut self, key: &Key, rk: &RecoveryKey) {
        self.by_recovery_key = Some(Wrapped(wrap(&rk.key(), By::Recovery, &self.id, key)));
    }
}

/// Every wrapping gets a fresh random salt, because the same wrapping key may be used again.
fn wrap(kek: &Key, by: By, id: &[u8; 32], key: &Key) -> Vec<u8> {
    let salt: [u8; 32] = random();
    let mut aad = header(Kind::WrappedKey, id).to_vec();
    aad.push(by as u8);
    let mut out = salt.to_vec();
    out.extend(object_key(kek, Kind::WrappedKey, &salt).seal(0, &aad, key.expose()));
    out
}

/// Seals one key with another, for keys that stay on this PC.
pub fn keep(with: &Key, k: &Key) -> Vec<u8> {
    wrap(with, By::Kept, &[0; 32], k)
}
pub fn kept(with: &Key, data: &[u8]) -> Result<Key> {
    unwrap(with, By::Kept, &[0; 32], data)
}

fn unwrap(kek: &Key, by: By, id: &[u8; 32], data: &[u8]) -> Result<Key> {
    let (salt, sealed) = data.split_at_checked(32).ok_or_else(|| Error::corrupt("the key record is cut short"))?;
    let mut aad = header(Kind::WrappedKey, id).to_vec();
    aad.push(by as u8);
    let mut plain = object_key(kek, Kind::WrappedKey, salt.try_into().expect("32 bytes")).open(0, &aad, sealed)?;
    let k: [u8; 32] = plain.as_slice().try_into().map_err(|_| Error::corrupt("the key record has the wrong size"))?;
    plain.zeroize();
    Ok(Key::from_bytes(k))
}

/// Crockford's alphabet: no I, L, O or U, so a handwritten copy can be read back.
pub(crate) static CROCKFORD: LazyLock<Encoding> = LazyLock::new(|| {
    let mut s = Specification::new();
    s.symbols.push_str("0123456789ABCDEFGHJKMNPQRSTVWXYZ");
    s.translate.from.push_str("abcdefghjkmnpqrstvwxyzoOiIlL");
    s.translate.to.push_str("ABCDEFGHJKMNPQRSTVWXYZ001111");
    s.ignore.push_str("- \r\n\t");
    s.encoding().expect("the alphabet is valid")
});

pub(crate) fn in_groups(s: &str, n: usize) -> String {
    s.as_bytes().chunks(n).map(|c| std::str::from_utf8(c).expect("ASCII")).collect::<Vec<_>>().join("-")
}

/// 256 random bits and a short check, so a typing mistake is found at once.
#[derive(Clone)]
pub struct RecoveryKey([u8; 32]);
impl std::fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryKey(hidden)")
    }
}
impl Drop for RecoveryKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl RecoveryKey {
    pub fn random() -> Self {
        Self(random())
    }
    /// Sealed with a vault's key, so new backup places can get the same recovery key.
    /// Whoever reads it back has already opened that vault.
    pub fn keep(&self, vault: &Key) -> Vec<u8> {
        keep(&vault.derive("pcbk 1 kept recovery key", &[]), &Key(self.0))
    }
    pub fn kept(data: &[u8], vault: &Key) -> Result<Self> {
        Ok(Self(*kept(&vault.derive("pcbk 1 kept recovery key", &[]), data)?.expose()))
    }
    pub(crate) fn from_bytes(b: [u8; 32]) -> Self {
        Self(b)
    }
    pub(crate) fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
    fn key(&self) -> Key {
        Key(self.0).derive("pcbk 1 recovery key", &[])
    }
    fn check(&self) -> [u8; 3] {
        let h = blake3::derive_key("pcbk 1 recovery key check", &self.0);
        [h[0], h[1], h[2]]
    }
    /// 56 letters and digits in groups of four.
    pub fn text(&self) -> Zeroizing<String> {
        let mut b = Zeroizing::new(self.0.to_vec());
        b.extend(self.check());
        Zeroizing::new(in_groups(&CROCKFORD.encode(&b), 4))
    }
    pub fn parse(s: &str) -> Result<Self> {
        let bad = |m| Error::new(Code::AuthRequired, m);
        let b = Zeroizing::new(CROCKFORD.decode(s.trim().as_bytes()).map_err(|_| bad("that is not a complete recovery key. It has 56 letters and digits"))?);
        let k = Self(b.get(..32).and_then(|k| k.try_into().ok()).ok_or_else(|| bad("that recovery key is too short. It has 56 letters and digits"))?);
        if b.len() != 35 || b[32..] != k.check() {
            return Err(bad("that recovery key has a typing mistake in it"));
        }
        Ok(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub fn fast() -> Kdf {
        Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)
    }

    #[test]
    fn both_ways_in_open_the_same_key() {
        let (l, k, rk) = Lock::create("correct horse", fast()).unwrap();
        let l: Lock = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(l.open("correct horse").unwrap().expose(), k.expose());
        assert_eq!(l.open_with_recovery(&RecoveryKey::parse(&rk.text()).unwrap()).unwrap().expose(), k.expose());
        assert_eq!(l.open("Correct horse").unwrap_err().code, Code::AuthRequired);
        assert_eq!(l.open_with_recovery(&RecoveryKey::random()).unwrap_err().code, Code::AuthRequired);
    }

    #[test]
    fn changing_the_passphrase_keeps_the_key() {
        let (mut l, k, rk) = Lock::create("old", fast()).unwrap();
        l.set_passphrase(&k, "new", fast()).unwrap();
        assert!(l.open("old").is_err());
        assert_eq!(l.open("new").unwrap().expose(), k.expose());
        assert!(l.open_with_recovery(&rk).is_ok());
        let fresh = RecoveryKey::random();
        l.set_recovery(&k, &fresh);
        assert!(l.open_with_recovery(&rk).is_err());
        assert!(l.open_with_recovery(&fresh).is_ok());
    }

    #[test]
    fn a_typing_mistake_in_a_recovery_key_is_found() {
        let rk = RecoveryKey::random();
        let t = rk.text().to_string();
        assert_eq!(t.replace('-', "").len(), 56);
        assert_eq!(RecoveryKey::parse(&t.to_lowercase().replace('-', " ")).unwrap().bytes(), rk.bytes());
        let mut wrong = t.clone().into_bytes();
        wrong[0] = if wrong[0] == b'7' { b'8' } else { b'7' };
        assert!(RecoveryKey::parse(std::str::from_utf8(&wrong).unwrap()).is_err());
        assert!(RecoveryKey::parse(&t[..20]).is_err());
        assert!(RecoveryKey::parse("").is_err());
    }
}
