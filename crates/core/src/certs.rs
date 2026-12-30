//! Certificates with private keys that Windows keeps for this account, and moving them to another PC.

use crate::win::wide;
use iterum_format::{Code, Error, Result, crypto};
use std::ffi::c_void;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Security::OBJECT_SECURITY_INFORMATION;
use windows::core::{BOOL, PCWSTR, w};
use zeroize::Zeroizing;

/// Opens files that Windows encrypted for this account.
pub const EFS: &str = "1.3.6.1.4.1.311.10.3.4";
/// Signs programs.
pub const CODE: &str = "1.3.6.1.5.5.7.3.3";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cert {
    pub name: String,
    pub friendly: String,
    pub issuer: String,
    pub thumb: String,
    pub ends: i64,
    pub uses: Vec<String>,
    /// Windows gives its private key out.
    pub movable: bool,
    /// The key lies in a security chip or on a card.
    pub hardware: bool,
}
impl Cert {
    pub fn has(&self, usage: &str) -> bool {
        self.uses.iter().any(|u| u == usage)
    }
    /// Work accounts and Windows put these here by themselves and do it again on the next PC.
    pub fn is_managed(&self) -> bool {
        ["MS-Organization", "Microsoft Intune", "SC_Online", "Communications Server", "Adobe Intermediate", "Adobe Content"].iter().any(|w| self.issuer.starts_with(w))
    }
    /// Made by developer tools for this PC only.
    pub fn is_test(&self) -> bool {
        self.friendly.starts_with("ASP.NET Core") || self.friendly.starts_with("IIS Express") || (self.name == self.issuer && self.name.eq_ignore_ascii_case("localhost"))
    }
}

fn failed(e: windows::core::Error, what: &str) -> Error {
    Error::new(Code::ExportUnavailable, format!("{what}. {}", e.message().trim()))
}

struct Store(HCERTSTORE);
impl Drop for Store {
    fn drop(&mut self) {
        let _ = unsafe { CertCloseStore(Some(self.0), 0) };
    }
}
impl Store {
    fn mine() -> Result<Self> {
        unsafe { CertOpenSystemStoreW(None, w!("MY")) }.map(Self).map_err(|e| failed(e, "Windows didn’t open its certificates"))
    }
    /// Goes through all of them until `f` has an answer.
    fn each<T>(&self, mut f: impl FnMut(*const CERT_CONTEXT) -> Option<T>) -> Option<T> {
        let mut at: *const CERT_CONTEXT = std::ptr::null();
        loop {
            // Gives the one before back by itself.
            at = unsafe { CertEnumCertificatesInStore(self.0, (!at.is_null()).then_some(at)) };
            if at.is_null() {
                return None;
            }
            if let Some(x) = f(at) {
                let _ = unsafe { CertFreeCertificateContext(Some(at)) };
                return Some(x);
            }
        }
    }
}

fn name(c: *const CERT_CONTEXT, kind: u32, flags: u32) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { CertGetNameStringW(c, kind, flags, None, Some(&mut b)) } as usize;
    String::from_utf16_lossy(&b[..n.saturating_sub(1)])
}
fn property(c: *const CERT_CONTEXT, id: u32) -> Option<Vec<u8>> {
    let mut n = 0;
    unsafe { CertGetCertificateContextProperty(c, id, None, &mut n) }.ok()?;
    let mut b = vec![0u8; n as usize];
    unsafe { CertGetCertificateContextProperty(c, id, Some(b.as_mut_ptr().cast()), &mut n) }.ok()?;
    b.truncate(n as usize);
    Some(b)
}
fn thumb(c: *const CERT_CONTEXT) -> String {
    property(c, CERT_SHA1_HASH_PROP_ID).map(|b| crypto::hex(&b).to_uppercase()).unwrap_or_default()
}
fn has_key(c: *const CERT_CONTEXT) -> bool {
    property(c, CERT_KEY_PROV_INFO_PROP_ID).is_some()
}
fn uses(c: *const CERT_CONTEXT) -> Vec<String> {
    let mut n = 0;
    unsafe {
        if CertGetEnhancedKeyUsage(c, 0, None, &mut n).is_err() || n == 0 {
            return vec![];
        }
        // The answer starts with a structure of pointers, so its place has to be aligned for them.
        let mut b = vec![0u64; (n as usize).div_ceil(8)];
        let u: *mut CTL_USAGE = b.as_mut_ptr().cast();
        if CertGetEnhancedKeyUsage(c, 0, Some(u), &mut n).is_err() || (*u).rgpszUsageIdentifier.is_null() {
            return vec![];
        }
        std::slice::from_raw_parts((*u).rgpszUsageIdentifier, (*u).cUsageIdentifier as usize).iter().filter_map(|s| s.to_string().ok()).collect()
    }
}
/// `(gives it out, lies in hardware)`. Never shows a window.
fn movable(c: *const CERT_CONTEXT) -> (bool, bool) {
    let (mut h, mut spec, mut free) = (HCRYPTPROV_OR_NCRYPT_KEY_HANDLE::default(), CERT_KEY_SPEC::default(), BOOL(0));
    unsafe {
        if CryptAcquireCertificatePrivateKey(c, CRYPT_ACQUIRE_SILENT_FLAG | CRYPT_ACQUIRE_ALLOW_NCRYPT_KEY_FLAG, None, &mut h, Some(&mut spec), Some(&mut free)).is_err() {
            return (false, false);
        }
        if spec == CERT_NCRYPT_KEY_SPEC {
            let number = |p: PCWSTR| {
                let (mut b, mut n) = ([0u8; 4], 0);
                let known = NCryptGetProperty(NCRYPT_HANDLE(h.0), p, Some(&mut b), &mut n, OBJECT_SECURITY_INFORMATION(0)).is_ok();
                if known { u32::from_le_bytes(b) } else { 0 }
            };
            let (may, kind) = (number(NCRYPT_EXPORT_POLICY_PROPERTY), number(NCRYPT_IMPL_TYPE_PROPERTY));
            if free.as_bool() {
                let _ = NCryptFreeObject(NCRYPT_HANDLE(h.0));
            }
            (may & (NCRYPT_ALLOW_EXPORT_FLAG | NCRYPT_ALLOW_PLAINTEXT_EXPORT_FLAG) != 0, kind & NCRYPT_IMPL_HARDWARE_FLAG != 0)
        } else {
            let (mut k, mut may, mut n) = (0usize, 0u32, 4u32);
            if CryptGetUserKey(h.0, spec.0, &mut k).is_ok() {
                let _ = CryptGetKeyParam(k, KP_PERMISSIONS, Some((&raw mut may).cast()), &mut n, 0);
                let _ = CryptDestroyKey(k);
            }
            if free.as_bool() {
                let _ = CryptReleaseContext(h.0, 0);
            }
            (may & CRYPT_EXPORT != 0, false)
        }
    }
}

pub fn list() -> Vec<Cert> {
    let mut out = vec![];
    let Ok(s) = Store::mine() else { return out };
    s.each(|c| {
        if has_key(c) {
            let (movable, hardware) = movable(c);
            let ends = unsafe { (*(*c).pCertInfo).NotAfter };
            let t = thumb(c);
            let n = name(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0);
            out.push(Cert {
                name: if n.is_empty() { format!("Certificate {}", &t[..t.len().min(8)]) } else { n },
                friendly: property(c, CERT_FRIENDLY_NAME_PROP_ID).map(|b| String::from_utf16_lossy(&b.chunks_exact(2).map(|x| u16::from_le_bytes([x[0], x[1]])).take_while(|x| *x != 0).collect::<Vec<_>>())).unwrap_or_default(),
                issuer: name(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_NAME_ISSUER_FLAG),
                thumb: t,
                ends: crate::win::unix((ends.dwHighDateTime as u64) << 32 | ends.dwLowDateTime as u64),
                uses: uses(c),
                movable,
                hardware,
            });
        }
        None::<()>
    });
    out.dedup_by(|a, b| a.thumb == b.thumb);
    out
}
pub fn is_here(t: &str) -> bool {
    Store::mine().is_ok_and(|s| s.each(|c| (has_key(c) && thumb(c).eq_ignore_ascii_case(t)).then_some(())).is_some())
}

/// The certificate and its key as a `.pfx` file, closed with a password.
pub fn export(t: &str, password: &str) -> Result<Zeroizing<Vec<u8>>> {
    let mine = Store::mine()?;
    let only = Store(unsafe { CertOpenStore(CERT_STORE_PROV_MEMORY, CERT_QUERY_ENCODING_TYPE(0), None, CERT_OPEN_STORE_FLAGS(0), None) }.map_err(|e| failed(e, "Windows made no room for the certificate"))?);
    let added = mine.each(|c| thumb(c).eq_ignore_ascii_case(t).then(|| unsafe { CertAddCertificateContextToStore(Some(only.0), c, CERT_STORE_ADD_ALWAYS, None) }));
    added.ok_or_else(|| Error::new(Code::NeverSeen, "this certificate is no longer in Windows"))?.map_err(|e| failed(e, "The certificate could not be copied"))?;
    let pass = Zeroizing::new(wide(password));
    let mut alg = wide("AES256-SHA256");
    let how = PKCS12_PBES2_EXPORT_PARAMS { dwSize: size_of::<PKCS12_PBES2_EXPORT_PARAMS>() as u32, hNcryptDescriptor: std::ptr::null_mut(), pwszPbes2Alg: windows::core::PWSTR(alg.as_mut_ptr()) };
    let flags = EXPORT_PRIVATE_KEYS | REPORT_NO_PRIVATE_KEY | REPORT_NOT_ABLE_TO_EXPORT_PRIVATE_KEY | PKCS12_INCLUDE_EXTENDED_PROPERTIES.0 | PKCS12_EXPORT_SILENT | PKCS12_EXPORT_PBES2_PARAMS;
    let mut b = CRYPT_INTEGER_BLOB::default();
    let go = |b: &mut CRYPT_INTEGER_BLOB| unsafe { PFXExportCertStoreEx(only.0, b, PCWSTR(pass.as_ptr()), (&raw const how).cast::<c_void>(), flags) }.map_err(|e| failed(e, "Windows doesn’t give this key out"));
    go(&mut b)?;
    let mut out = Zeroizing::new(vec![0u8; b.cbData as usize]);
    b.pbData = out.as_mut_ptr();
    go(&mut b)?;
    out.truncate(b.cbData as usize);
    Ok(out)
}

/// Puts a `.pfx` into Windows for this account. The key can be taken out again later.
pub fn import(pfx: &[u8], password: &str) -> Result<Vec<String>> {
    let pass = Zeroizing::new(wide(password));
    let b = CRYPT_INTEGER_BLOB { cbData: pfx.len() as u32, pbData: pfx.as_ptr().cast_mut() };
    let flags = CRYPT_EXPORTABLE | CRYPT_USER_KEYSET | PKCS12_INCLUDE_EXTENDED_PROPERTIES | CRYPT_KEY_FLAGS(PKCS12_IMPORT_SILENT);
    let s = Store(unsafe { PFXImportCertStore(&b, PCWSTR(pass.as_ptr()), flags) }.map_err(|e| failed(e, "Windows could not open this certificate file"))?);
    let mine = Store::mine()?;
    let mut done = vec![];
    let r = s.each(|c| {
        // Certificates of the issuer come along sometimes. Trusting them is not decided here.
        if !has_key(c) {
            return None;
        }
        match unsafe { CertAddCertificateContextToStore(Some(mine.0), c, CERT_STORE_ADD_REPLACE_EXISTING, None) } {
            Ok(()) => {
                done.push(thumb(c));
                None
            }
            Err(e) => Some(failed(e, "Windows didn’t take the certificate")),
        }
    });
    match r {
        Some(e) => Err(e),
        None if done.is_empty() => Err(Error::new(Code::FormatUnsupported, "there is no private key in this file")),
        None => Ok(done),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_own_certificates_are_told_apart() {
        let c = |n: &str, i: &str, f: &str| Cert { name: n.into(), issuer: i.into(), friendly: f.into(), ..Default::default() };
        assert!(c("a", "MS-Organization-Access", "").is_managed() && !c("Sam", "Example CA", "").is_managed());
        assert!(c("localhost", "localhost", "").is_test() && c("x", "x", "ASP.NET Core HTTPS development certificate").is_test() && !c("Sam", "Sam", "").is_test());
    }
    /// Only looks. Making and moving one is tried on throwaway PCs.
    #[test]
    fn listing_shows_no_window_and_bad_files_are_refused() {
        for c in list() {
            assert_eq!(c.thumb.len(), 40);
        }
        assert!(import(b"not a pfx", "x").is_err());
        assert_eq!(export(&"0".repeat(40), "x").unwrap_err().code, Code::NeverSeen);
    }
}
