//! Quick unlock with Windows Hello. Windows makes a key that only answers after a fingerprint, a
//! face or the PIN. Its answer to a fixed question is always the same, and seals the vault's key.
//! The vault password keeps working, and is the only way on every other PC.

use iterum_format::crypto::{Key, hex, unhex};
use iterum_format::{Code, Error, Result, keys};
use windows::Security::Credentials::{KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::core::{Array, HSTRING};

const NAME: &str = "Iterum vault";

pub fn is_there() -> bool {
    KeyCredentialManager::IsSupportedAsync().and_then(|a| a.join()).unwrap_or(false)
}
fn status(s: KeyCredentialStatus) -> Result<()> {
    match s {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => Err(Error::new(Code::AuthRequired, "Windows Hello was cancelled")),
        KeyCredentialStatus::NotFound => Err(Error::new(Code::NeverSeen, "Windows no longer has the key for this. Use your password and turn it on again")),
        KeyCredentialStatus::SecurityDeviceLocked => Err(Error::new(Code::SecurityBlocked, "Windows Hello is locked for now. Use your password")),
        _ => Err(Error::new(Code::ExportUnavailable, "Windows Hello did not answer")),
    }
}
fn win(e: windows::core::Error) -> Error {
    Error::new(Code::ExportUnavailable, format!("Windows Hello: {}", e.message()))
}

/// Asks the person, then turns the answer into a key. `question` differs for every vault.
fn key(question: &[u8; 32], make: bool) -> Result<Key> {
    let name = HSTRING::from(NAME);
    let r = if make { KeyCredentialManager::RequestCreateAsync(&name, KeyCredentialCreationOption::ReplaceExisting) } else { KeyCredentialManager::OpenAsync(&name) }.and_then(|a| a.join()).map_err(win)?;
    status(r.Status().map_err(win)?)?;
    let ask = CryptographicBuffer::CreateFromByteArray(question).map_err(win)?;
    let sign = || -> Result<Vec<u8>> {
        let s = r.Credential().and_then(|c| c.RequestSignAsync(&ask)).and_then(|a| a.join()).map_err(win)?;
        status(s.Status().map_err(win)?)?;
        let mut b = Array::<u8>::new();
        CryptographicBuffer::CopyToByteArray(&s.Result().map_err(win)?, &mut b).map_err(win)?;
        Ok(b.to_vec())
    };
    let a = sign()?;
    // Some devices add chance to their signatures. Then this could never open anything again.
    if make && sign()? != a {
        return Err(Error::new(Code::IncompatibleHardware, "Windows Hello on this PC works in a way that Iterum can’t use for this"));
    }
    if a.len() < 64 {
        return Err(Error::new(Code::ExportUnavailable, "Windows Hello gave no usable answer"));
    }
    Ok(Key::from_bytes(blake3::derive_key("iterum 1 hello", &a)))
}

/// What is kept on this PC: the question and the sealed key. Useless without the answer.
pub fn turn_on(vault: &Key) -> Result<(String, String)> {
    let q = iterum_format::crypto::random::<32>();
    let k = key(&q, true)?;
    Ok((hex(&q), keys::keep(&k, vault).iter().map(|b| format!("{b:02x}")).collect()))
}
pub fn answer(kept: &(String, String)) -> Result<Key> {
    let sealed: Vec<u8> = (0..kept.1.len() / 2).filter_map(|i| u8::from_str_radix(kept.1.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    keys::kept(&key(&unhex(&kept.0)?, false)?, &sealed)
}
pub fn turn_off() {
    let _ = KeyCredentialManager::DeleteAsync(&HSTRING::from(NAME)).and_then(|a| a.join());
}
