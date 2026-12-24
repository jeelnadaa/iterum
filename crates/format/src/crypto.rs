//! Every use of cryptography in one place. Only reviewed libraries, nothing home-made.

use crate::{Code, Error, MAGIC, Result, VERSION};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use std::io::Read;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// No single encrypted record may unpack to more than this. Stops a crafted file from filling memory.
pub const MAX_RECORD: usize = 256 * 1024 * 1024;
pub const TAG: usize = 16;

/// 32 secret bytes, wiped when dropped and never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Key(pub(crate) [u8; 32]);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(hidden)")
    }
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    // Without good randomness nothing here is safe, so there is no fallback.
    getrandom::fill(&mut b).expect("Windows could not supply random numbers");
    b
}

impl Key {
    pub fn random() -> Self {
        Self(random())
    }
    pub fn from_bytes(b: [u8; 32]) -> Self {
        Self(b)
    }
    pub fn expose(&self) -> &[u8; 32] {
        &self.0
    }
    /// A separate key for each purpose, so one never stands in for another.
    pub fn derive(&self, purpose: &'static str, id: &[u8]) -> Self {
        let mut h = blake3::Hasher::new_derive_key(purpose);
        h.update(&self.0).update(id);
        Self(*h.finalize().as_bytes())
    }
    /// Keyed hash. Without the key nobody can check whether a known file is in the backup.
    pub fn hash(&self, data: &[u8]) -> [u8; 32] {
        *blake3::keyed_hash(&self.0, data).as_bytes()
    }
    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&self.0).expect("the key is 32 bytes")
    }
    /// `counter` must never repeat for the same key. Callers use a fresh key for each object
    /// and count its parts, so that holds by construction.
    pub(crate) fn seal(&self, counter: u64, context: &[u8], plain: &[u8]) -> Vec<u8> {
        self.cipher()
            .encrypt(&nonce(counter), Payload { msg: plain, aad: context })
            .expect("the record is far below the AES-GCM limit")
    }
    pub(crate) fn open(&self, counter: u64, context: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
        self.cipher()
            .decrypt(&nonce(counter), Payload { msg: sealed, aad: context })
            .map_err(|_| Error::corrupt("the data is damaged or was changed"))
    }
}

fn nonce(counter: u64) -> Nonce<aes_gcm::aead::consts::U12> {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&counter.to_be_bytes());
    n.into()
}

/// How a passphrase becomes a key. Stored openly beside the wrapped key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kdf {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
    #[serde(with = "hex32")]
    pub salt: [u8; 32],
}

impl Kdf {
    /// Below this a passphrase is too cheap to guess. Files that ask for less are refused.
    pub const MIN_MEMORY_KIB: u32 = 19 * 1024;
    /// Above this a small PC could not open the backup. Also stops a crafted header.
    pub const MAX_MEMORY_KIB: u32 = 1024 * 1024;

    pub fn with_cost(memory_kib: u32, passes: u32) -> Self {
        Self { memory_kib, passes, lanes: 1, salt: random() }
    }

    /// Aims for about half a second here, using no more than an eighth of the memory
    /// and never more than 256 MiB, so a smaller PC can still open it.
    pub fn calibrated(total_memory: u64) -> Self {
        let cap = ((total_memory / 8 / 1024) as u32).clamp(64 * 1024, 256 * 1024);
        let mut k = Self::with_cost(cap, 1);
        let start = std::time::Instant::now();
        let _ = k.key("calibration");
        let once = start.elapsed().as_secs_f64().max(0.001);
        k.passes = ((0.5 / once).round() as u32).clamp(2, 8);
        k
    }

    fn check(&self) -> Result<()> {
        let ok = (Self::MIN_MEMORY_KIB..=Self::MAX_MEMORY_KIB).contains(&self.memory_kib)
            && (1..=16).contains(&self.passes)
            && (1..=16).contains(&self.lanes);
        ok.then_some(()).ok_or_else(|| Error::new(Code::FormatUnsupported, "the passphrase settings are outside the safe range"))
    }

    pub fn key(&self, passphrase: &str) -> Result<Key> {
        self.check()?;
        let params = Params::new(self.memory_kib, self.passes, self.lanes, Some(32))
            .map_err(|_| Error::corrupt("the passphrase settings are not valid"))?;
        let mut out = [0; 32];
        // Windows keyboards can produce the same letter in two ways. Trimming or normalising
        // would weaken nothing, but it must be the same everywhere, so the bytes are used as typed.
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(passphrase.as_bytes(), &self.salt, &mut out)
            .map_err(|_| Error::new(Code::Unknown, "there was not enough memory to open the backup"))?;
        let k = Key(out);
        out.zeroize();
        Ok(k)
    }
}

/// The kinds of encrypted object. Part of what is authenticated, so one cannot pose as another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Pack = 1,
    Index = 2,
    Snapshot = 3,
    Mark = 4,
    Vault = 5,
    WrappedKey = 6,
}

pub(crate) const HEADER: usize = 4 + 2 + 1 + 32;

pub(crate) fn header(kind: Kind, id: &[u8; 32]) -> [u8; HEADER] {
    let mut h = [0; HEADER];
    h[..4].copy_from_slice(&MAGIC);
    h[4..6].copy_from_slice(&VERSION.to_le_bytes());
    h[6] = kind as u8;
    h[7..].copy_from_slice(id);
    h
}

pub(crate) fn check_header(data: &[u8], kind: Kind, id: &[u8; 32]) -> Result<[u8; HEADER]> {
    let h: [u8; HEADER] = data.get(..HEADER).and_then(|h| h.try_into().ok()).ok_or_else(|| Error::corrupt("the file is cut short"))?;
    if h[..4] != MAGIC {
        return Err(Error::corrupt("this is not part of a backup"));
    }
    let version = u16::from_le_bytes([h[4], h[5]]);
    check_version(version)?;
    if h[6] != kind as u8 || h[7..] != id[..] {
        return Err(Error::corrupt("the file was swapped with another one"));
    }
    Ok(h)
}

pub(crate) fn check_version(v: u16) -> Result<()> {
    if v == 0 || v > VERSION {
        return Err(Error::new(Code::FormatUnsupported, format!("this backup uses format {v}, which is newer than this version understands. Update first. Nothing was changed")));
    }
    Ok(())
}

pub(crate) fn object_key(root: &Key, kind: Kind, id: &[u8; 32]) -> Key {
    let mut tag = [0; 33];
    tag[0] = kind as u8;
    tag[1..].copy_from_slice(id);
    root.derive("pcbk 1 object key", &tag)
}

/// A whole object in one piece: header, then one sealed and compressed record.
pub(crate) fn seal_object(root: &Key, kind: Kind, id: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    let h = header(kind, id);
    let mut out = h.to_vec();
    out.extend(object_key(root, kind, id).seal(0, &h, &squeeze(plain)));
    out
}

pub(crate) fn open_object(root: &Key, kind: Kind, id: &[u8; 32], data: &[u8]) -> Result<Vec<u8>> {
    let h = check_header(data, kind, id)?;
    unsqueeze(&object_key(root, kind, id).open(0, &h, &data[HEADER..])?)
}

/// First byte says how the rest is stored: 0 as it is, 1 Zstandard.
pub(crate) fn squeeze(plain: &[u8]) -> Vec<u8> {
    if plain.len() > 64
        && let Ok(z) = zstd::bulk::compress(plain, 3)
        && z.len() < plain.len() - plain.len() / 32
    {
        let mut out = Vec::with_capacity(z.len() + 1);
        out.push(1);
        out.extend(z);
        return out;
    }
    let mut out = Vec::with_capacity(plain.len() + 1);
    out.push(0);
    out.extend_from_slice(plain);
    out
}

pub(crate) fn unsqueeze(data: &[u8]) -> Result<Vec<u8>> {
    match data.split_first() {
        Some((0, rest)) => Ok(rest.to_vec()),
        Some((1, rest)) => {
            let mut out = Vec::new();
            zstd::Decoder::new(rest)?.take(MAX_RECORD as u64 + 1).read_to_end(&mut out).map_err(|_| Error::corrupt("a record could not be unpacked"))?;
            if out.len() > MAX_RECORD {
                return Err(Error::corrupt("a record is larger than allowed"));
            }
            Ok(out)
        }
        _ => Err(Error::corrupt("a record uses an unknown compression")),
    }
}

pub fn hex(b: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(b)
}
pub fn unhex(s: &str) -> Result<[u8; 32]> {
    data_encoding::HEXLOWER.decode(s.as_bytes()).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| Error::corrupt("a name in the backup is not valid"))
}

pub mod hex32 {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(b: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&super::hex(b))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        super::unhex(&String::deserialize(d)?).map_err(D::Error::custom)
    }
}

/// Bytes as text inside JSON records.
pub mod b64 {
    use data_encoding::BASE64;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&BASE64.encode(b))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        BASE64.decode(String::deserialize(d)?.as_bytes()).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_byte_is_always_noticed() {
        let (k, id) = (Key::random(), random());
        let sealed = seal_object(&k, Kind::Snapshot, &id, b"hello hello hello");
        assert_eq!(open_object(&k, Kind::Snapshot, &id, &sealed).unwrap(), b"hello hello hello");
        for i in 0..sealed.len() {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert!(open_object(&k, Kind::Snapshot, &id, &bad).is_err(), "byte {i}");
        }
    }

    #[test]
    fn an_object_cannot_pose_as_another() {
        let (k, a, b) = (Key::random(), random(), random());
        let sealed = seal_object(&k, Kind::Index, &a, b"x");
        assert!(open_object(&k, Kind::Snapshot, &a, &sealed).is_err());
        assert!(open_object(&k, Kind::Index, &b, &sealed).is_err());
        // Even when the visible header is edited to match.
        let mut forged = sealed.clone();
        forged[..HEADER].copy_from_slice(&header(Kind::Snapshot, &a));
        assert!(open_object(&k, Kind::Snapshot, &a, &forged).is_err());
    }

    #[test]
    fn weak_or_absurd_passphrase_settings_are_refused() {
        for (m, t) in [(8, 1), (Kdf::MAX_MEMORY_KIB + 1, 2), (Kdf::MIN_MEMORY_KIB, 0), (Kdf::MIN_MEMORY_KIB, 99)] {
            assert_eq!(Kdf::with_cost(m, t).key("x").unwrap_err().code, Code::FormatUnsupported);
        }
    }

    #[test]
    fn a_newer_format_is_refused_with_a_reason() {
        let (k, id) = (Key::random(), random());
        let mut s = seal_object(&k, Kind::Index, &id, b"x");
        s[4] = 9;
        assert_eq!(open_object(&k, Kind::Index, &id, &s).unwrap_err().code, Code::FormatUnsupported);
    }

    #[test]
    fn a_compression_bomb_stops_at_the_limit() {
        let bomb = zstd::bulk::compress(&vec![0u8; MAX_RECORD + 10], 1).unwrap();
        let mut r = vec![1];
        r.extend(bomb);
        assert!(unsqueeze(&r).is_err());
    }
}
