//! Private keys, wherever they lie: for servers, for signing, for encrypted files and backups. They are
//! known by what is in them, not by their names. A scan notes what a key is for and what its loss would
//! mean, and never a part of the key itself. Nothing here goes into the vault without a yes.

use crate::items::*;
use crate::machine::{Machine, starts_with};
use crate::walk::Found;
use crate::{certs, projects, win};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as B64, STANDARD_NO_PAD as B64N};
use iterum_format::{Code, Error, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;
use zeroize::Zeroizing;

/// What one key opens or proves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    Signing,
    Encryption,
    Wallet,
    #[default]
    Ssh,
    Gpg,
    Certificate,
    Codes,
    Vpn,
    Token,
}

/// How bad it is when it is gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    /// Nobody can make it again, and something stays closed or can't go on.
    Never,
    /// A new one takes real work with other people or services.
    #[default]
    Hard,
    /// Sign in again and there is a new one.
    Easy,
}

/// What the content of a file says about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub sort: Sort,
    pub weight: Weight,
    /// “SSH key”, “App update signing key”.
    pub what: String,
    pub loss: &'static str,
    /// Its public fingerprint, if there is one.
    pub print: String,
    /// Text of its public half, to find out who relies on it.
    pub public: String,
    /// Whether it asks for a password. `None` when only opening it would tell.
    pub protected: Option<bool>,
    /// The real key is in a security key or card. The file alone opens nothing.
    pub hardware: bool,
    pub old: Option<&'static str>,
    pub comment: String,
}

/// Everything about a key that a scan writes down. Kept in `facts.key` of its item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    pub sort: Sort,
    pub weight: Weight,
    pub what: String,
    pub loss: String,
    pub print: String,
    pub protected: Option<bool>,
    pub hardware: bool,
    /// Projects, servers and services that rely on it.
    pub uses: Vec<String>,
    /// The folder all its files lie in, and the files below it, the key itself first.
    pub root: PathBuf,
    pub files: Vec<String>,
    /// Further places with the very same key.
    pub copies: Vec<PathBuf>,
    /// Files with a password beside it.
    pub beside: Vec<String>,
    /// In Windows' own store: its thumbprint.
    pub thumb: String,
    /// Why it can't be taken along. Empty when it can.
    pub stuck: String,
    /// What to do about it, most urgent first.
    pub advice: Vec<String>,
}

/// Larger than any key, smaller than most other files.
const MOST: u64 = 64 << 10;
/// For everything one key consists of. GPG keeps many public keys beside its own.
pub const MOST_ALL: u64 = 6 << 20;

const LOSS_SSH: &str = "Without it you can’t log in to these servers until they learn a new key.";
const LOSS_SIGN: &str = "Without it you can’t prove that a new version comes from you.";
const LOSS_UPDATE: &str = "Without it, installed copies can’t be updated any more. Nobody can make this key again.";
const LOSS_OPEN: &str = "Without it, what was encrypted with it stays closed for good.";
const LOSS_CERT: &str = "Without it the certificate is useless, and you have to order a new one.";
const LOSS_WALLET: &str = "Without it the money is gone. Nobody can bring it back.";
const LOSS_TOKEN: &str = "You sign in again and get a new one.";
const LOSS_CODES: &str = "They let you in when your phone is gone.";
const LOSS_VPN: &str = "You ask for a new one.";
const LOSS_GPG: &str = "Without it you can’t read what others encrypted for you, or sign as yourself.";

// ---- by content ------------------------------------------------------------------------

/// Files worth opening. Everything else stays closed during a scan.
pub fn may_be_key(l: &str, len: u64) -> bool {
    if len == 0 || len > 1 << 20 {
        return false;
    }
    let ext = l.rsplit_once('.').map_or("", |x| x.1);
    if matches!(ext, "jks" | "keystore" | "bks" | "pfx" | "p12") || l == "wallet.dat" {
        return true;
    }
    if len > MOST || ext == "pub" || ext == "lock" {
        return false;
    }
    let says = |w: &[&str]| w.iter().any(|w| l.contains(w));
    matches!(ext, "key" | "keyx" | "pem" | "ppk" | "p8" | "pk8" | "snk" | "pvk" | "age" | "minisign" | "asc" | "sec")
        || (matches!(ext, "conf") && len < 16 << 10)
        || (matches!(ext, "" | "txt" | "json" | "gpg") && says(&["key", "id_rsa", "id_ed25519", "id_ecdsa", "id_dsa", "secret", "bitlocker", "service-account", "service_account", "credentials"]))
        || (matches!(ext, "" | "txt") && is_codes(l))
        || l.starts_with("utc--")
}
fn is_codes(l: &str) -> bool {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(recovery|backup|2fa|mfa|emergency)[ _-]?codes?").expect("valid"));
    R.is_match(l)
}

fn text(b: &[u8]) -> Zeroizing<String> {
    Zeroizing::new(match b {
        [0xff, 0xfe, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        b => String::from_utf8_lossy(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).into_owned(),
    })
}
/// The Base64 between a BEGIN and an END line, without header lines.
fn pem_body(t: &str) -> Option<Zeroizing<Vec<u8>>> {
    let i = t.find("-----BEGIN ")?;
    let b: Zeroizing<String> = Zeroizing::new(t[i..].lines().skip(1).take_while(|l| !l.starts_with("-----END")).filter(|l| !l.contains(':')).map(str::trim).collect());
    B64.decode(b.as_bytes()).ok().map(Zeroizing::new)
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn n(&mut self) -> Option<usize> {
        let (a, r) = self.0.split_at_checked(4)?;
        self.0 = r;
        Some(u32::from_be_bytes(a.try_into().ok()?) as usize)
    }
    fn s(&mut self) -> Option<&'a [u8]> {
        let n = self.n()?;
        let (a, r) = self.0.split_at_checked(n)?;
        self.0 = r;
        Some(a)
    }
}
/// Name of the algorithm, fingerprint as `ssh-keygen -l` shows it, and what is outdated about it.
fn ssh_public(blob: &[u8]) -> Option<(String, String, Option<&'static str>)> {
    let mut r = Reader(blob);
    let kind = std::str::from_utf8(r.s()?).ok()?.to_string();
    let print = format!("SHA256:{}", B64N.encode(Sha256::digest(blob)));
    let old = match kind.as_str() {
        "ssh-dss" => Some("DSA keys are no longer safe, and new servers refuse them."),
        "ssh-rsa" => {
            r.s()?;
            let bits = r.s()?.iter().skip_while(|b| **b == 0).count() * 8;
            (bits < 2040).then_some("This RSA key is too short by today’s standards.")
        }
        _ => None,
    };
    Some((kind, print, old))
}
fn ssh_public_line(l: &str) -> Option<(String, String, String, Option<&'static str>)> {
    let mut w = l.split_whitespace();
    let (_, b) = (w.next()?, w.next()?);
    let (kind, print, old) = ssh_public(&B64.decode(b).ok()?)?;
    Some((kind, print, w.collect::<Vec<_>>().join(" "), old))
}

/// Says what a file is. Only private halves count; public keys and signatures are `None`.
pub fn recognise(name: &str, b: &[u8]) -> Option<Seen> {
    let l = name.to_lowercase();
    let ext = l.rsplit_once('.').map_or("", |x| x.1);
    let new = |sort, weight, what: &str, loss| Seen { sort, weight, what: what.into(), loss, ..Default::default() };
    // Binary kinds first.
    match b {
        [0xfe, 0xed, 0xfe, 0xed, ..] | [0xce, 0xce, 0xce, 0xce, ..] => return Some(Seen { protected: Some(true), ..store(&l) }),
        [0x1e, 0xf1, 0xb5, 0xb0, ..] => return Some(new(Sort::Signing, Weight::Hard, "Code-signing key", LOSS_SIGN)),
        _ => {}
    }
    if b.first() == Some(&0x30) {
        return match ext {
            "jks" | "keystore" | "bks" => Some(store(&l)),
            "pfx" | "p12" => Some(new(Sort::Certificate, Weight::Hard, "Certificate with its private key", LOSS_CERT)),
            "p8" | "pk8" | "key" => Some(new(Sort::Certificate, Weight::Hard, "Private key", LOSS_CERT)),
            _ => None,
        };
    }
    if b.starts_with(&[7, 2, 0, 0]) && b.get(8..12) == Some(b"RSA2") {
        return Some(new(Sort::Signing, Weight::Never, "Strong-name key", "Without it, programs that rely on your library don’t accept a new version."));
    }
    if l == "wallet.dat" && (b.get(12..16).is_some_and(|m| m == [0x62, 0x31, 5, 0]) || b.starts_with(b"SQLite format 3")) {
        return Some(new(Sort::Wallet, Weight::Never, "Crypto wallet", LOSS_WALLET));
    }
    let t = text(b);
    let t = t.as_str();
    if t.contains("-----BEGIN OPENSSH PRIVATE KEY-----") {
        let mut s = new(Sort::Ssh, Weight::Hard, "SSH key", LOSS_SSH);
        if let Some(d) = pem_body(t)
            && let Some(r) = d.strip_prefix(b"openssh-key-v1\0")
        {
            let mut r = Reader(r);
            let mut read = || Some((r.s()?, r.s()?, r.s()?, r.n()?, r.s()?));
            if let Some((cipher, _, _, _, public)) = read() {
                s.protected = Some(cipher != b"none");
                if let Some((kind, print, old)) = ssh_public(public) {
                    s.hardware = kind.starts_with("sk-");
                    (s.print, s.old, s.public) = (print, old, B64.encode(public));
                }
            }
        }
        return Some(s);
    }
    if t.starts_with("PuTTY-User-Key-File-") {
        let line = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
        let mut s = Seen { protected: Some(line("Encryption:") != "none"), comment: line("Comment:"), ..new(Sort::Ssh, Weight::Hard, "SSH key for PuTTY", LOSS_SSH) };
        let n: usize = line("Public-Lines:").parse().unwrap_or(0);
        let public: String = t.lines().skip_while(|l| !l.starts_with("Public-Lines:")).skip(1).take(n).map(str::trim).collect();
        if let Some((_, print, old)) = B64.decode(&public).ok().and_then(|p| ssh_public(&p)) {
            (s.print, s.old, s.public) = (print, old, public);
        }
        return Some(s);
    }
    if t.contains("-----BEGIN PGP PRIVATE KEY BLOCK-----") {
        return Some(new(Sort::Gpg, Weight::Never, "Exported GPG key", LOSS_GPG));
    }
    if t.contains("COSIGN PRIVATE KEY-----") || t.contains("SIGSTORE PRIVATE KEY-----") {
        return Some(Seen { protected: Some(true), ..new(Sort::Signing, Weight::Hard, "Cosign signing key", LOSS_SIGN) });
    }
    if t.contains("PRIVATE KEY-----") && t.contains("-----BEGIN ") {
        let protected = Some(t.contains("BEGIN ENCRYPTED") || t.contains("Proc-Type: 4,ENCRYPTED"));
        return Some(Seen {
            protected,
            ..if ext == "p8" || l.starts_with("authkey_") || l.starts_with("apikey_") || l.starts_with("subscriptionkey_") {
                new(Sort::Signing, Weight::Hard, "Apple developer key", "Apple lets you download it only once. Without it you have to make a new one and change every place that uses it.")
            } else {
                new(Sort::Certificate, Weight::Hard, "Private key", LOSS_CERT)
            }
        });
    }
    if t.contains("AGE-SECRET-KEY-") || t.contains("AGE-PLUGIN-") {
        let public = t.lines().find_map(|l| l.trim().strip_prefix("# public key:")).unwrap_or("").trim().to_string();
        let hardware = !t.contains("AGE-SECRET-KEY-");
        return Some(Seen { protected: Some(false), print: public.clone(), public, hardware, ..new(Sort::Encryption, Weight::Never, "age encryption key", LOSS_OPEN) });
    }
    if t.starts_with("BORG_KEY ") || t.starts_with("BORG_KEYFILE") {
        return Some(Seen { protected: Some(true), ..new(Sort::Encryption, Weight::Never, "Key of a Borg backup", "Without it nobody can open that backup.") });
    }
    if t.contains("<KeyFile>") && t.contains("<Data") {
        return Some(Seen { protected: Some(false), ..new(Sort::Encryption, Weight::Never, "KeePass key file", "Without it your password file stays closed, even with the right password.") });
    }
    if let Some(s) = minisign(t) {
        return Some(s);
    }
    static BITLOCKER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|\D)\d{6}(?:-\d{6}){7}(?:\D|$)").expect("valid"));
    if BITLOCKER.is_match(t) {
        return Some(new(Sort::Encryption, Weight::Never, "BitLocker recovery key", "Without it a locked drive stays locked."));
    }
    if t.trim_start().starts_with('{')
        && let Ok(j) = serde_json::from_str::<serde_json::Value>(t)
    {
        let c = if j["crypto"].is_object() { &j["crypto"] } else { &j["Crypto"] };
        if c["ciphertext"].is_string() && !c["kdf"].is_null() {
            let print = j["address"].as_str().map(|a| format!("0x{}", a.trim_start_matches("0x"))).unwrap_or_default();
            return Some(Seen { protected: Some(true), print, ..new(Sort::Wallet, Weight::Never, "Crypto wallet", LOSS_WALLET) });
        }
        if j["type"] == "service_account" && j["private_key"].is_string() {
            return Some(Seen { print: j["client_email"].as_str().unwrap_or("").into(), protected: Some(false), ..new(Sort::Token, Weight::Easy, "Google Cloud service key", "You make a new one in Google Cloud and change the places that use it.") });
        }
        return None;
    }
    if t.contains("[Interface]") && t.lines().any(|l| l.trim_start().starts_with("PrivateKey")) {
        return Some(Seen { protected: Some(false), ..new(Sort::Vpn, Weight::Hard, "WireGuard connection", LOSS_VPN) });
    }
    if matches!(ext, "" | "txt") && is_codes(&l) {
        return Some(Seen { protected: Some(false), ..new(Sort::Codes, Weight::Hard, "Recovery codes", LOSS_CODES) });
    }
    None
}
fn store(l: &str) -> Seen {
    if l == "debug.keystore" {
        return Seen { sort: Sort::Signing, weight: Weight::Easy, what: "Android test key".into(), loss: "Android Studio makes a new one.", ..Default::default() };
    }
    Seen { sort: Sort::Signing, weight: Weight::Never, what: "Android or Java signing key".into(), loss: "Without it you can’t publish updates of your app, unless a store keeps the signing key for you.", ..Default::default() }
}
/// Minisign, signify and Tauri, which wraps the same text in Base64 once more.
fn minisign(t: &str) -> Option<Seen> {
    let inner = B64.decode(t.trim()).ok().map(|b| text(&b));
    let (t, tauri) = match &inner {
        Some(i) if i.starts_with("untrusted comment:") => (i.as_str(), true),
        _ if t.starts_with("untrusted comment:") => (t, false),
        _ => return None,
    };
    let b = Zeroizing::new(B64.decode(t.lines().nth(1)?.trim()).ok()?);
    // Public keys have 42 bytes and signatures 74.
    if !b.starts_with(b"Ed") || b.len() < 100 {
        return None;
    }
    let what = if tauri { "App update signing key" } else { "Minisign signing key" };
    Some(Seen { sort: Sort::Signing, weight: Weight::Never, what: what.into(), loss: LOSS_UPDATE, protected: Some(b.get(2..4) != Some(&[0, 0])), ..Default::default() })
}

// ---- where they lie --------------------------------------------------------------------

/// Files in which tools keep a sign-in: `(below which folder, path, who, how to get a new one)`.
const TOKENS: [(&str, &str, &str); 20] = [
    ("profile", r".aws\credentials", "Amazon Web Services"),
    ("profile", r".kube\config", "Kubernetes"),
    ("profile", r".docker\config.json", "Docker"),
    ("profile", ".npmrc", "npm"),
    ("profile", ".yarnrc.yml", "Yarn"),
    ("profile", ".pypirc", "Python packages"),
    ("profile", r".cargo\credentials.toml", "Rust packages"),
    ("profile", r".gem\credentials", "Ruby packages"),
    ("profile", ".git-credentials", "Git"),
    ("profile", "_netrc", "Git and curl"),
    ("profile", ".netrc", "Git and curl"),
    ("profile", r".m2\settings.xml", "Maven"),
    ("profile", r".gradle\gradle.properties", "Gradle"),
    ("roaming_app_data", r"GitHub CLI\hosts.yml", "GitHub CLI"),
    ("roaming_app_data", r"gcloud\application_default_credentials.json", "Google Cloud"),
    ("roaming_app_data", r"terraform.d\credentials.tfrc.json", "Terraform"),
    ("roaming_app_data", r"rclone\rclone.conf", "rclone"),
    ("roaming_app_data", r"NuGet\NuGet.Config", "NuGet"),
    ("roaming_app_data", "terraform.rc", "Terraform"),
    ("profile", r".config\rclone\rclone.conf", "rclone"),
];
/// These files also hold plain settings. They only count with a secret in them.
fn holds_token(t: &str) -> bool {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?im)_authToken|npmAuthToken|aws_secret_access_key|client-key-data|\btoken\b\s*[:=]|"auth"\s*:\s*"|oauth_token|password|https?://[^/\s:]+:[^@\s]+@|"token"|refresh_token|<password>|ClearTextPassword|^\s*(pass|secret_access_key|token)\s*="#).expect("valid"));
    R.is_match(t)
}

struct Raw {
    seen: Seen,
    at: PathBuf,
    bytes: u64,
    modified: i64,
    print: [u8; 32],
}
fn small(p: &Path, most: u64) -> Option<(Zeroizing<Vec<u8>>, i64)> {
    let m = fs::symlink_metadata(win::verbatim(p)).ok()?;
    // Reading a file that is only online would download it.
    if !m.is_file() || m.len() > most || win::is_cloud_only(m.file_attributes()) {
        return None;
    }
    Some((Zeroizing::new(fs::read(win::verbatim(p)).ok()?), win::unix(m.last_write_time())))
}
fn raw(p: &Path) -> Option<Raw> {
    let (b, modified) = small(p, 1 << 20)?;
    let mut seen = recognise(&p.file_name()?.to_string_lossy(), &b)?;
    // The public half beside it knows more: who made it, and what others know it by.
    let mut side = p.as_os_str().to_owned();
    side.push(".pub");
    if let Some((t, _)) = small(Path::new(&side), MOST) {
        let t = text(&t);
        if let Some((kind, print, comment, old)) = ssh_public_line(&t) {
            seen.hardware |= kind.starts_with("sk-");
            (seen.print, seen.comment, seen.old) = (print, comment, old);
            if seen.sort == Sort::Certificate {
                (seen.sort, seen.what, seen.loss) = (Sort::Ssh, "SSH key".into(), LOSS_SSH);
            }
        } else if seen.sort == Sort::Signing {
            seen.public = t.trim().to_string();
        }
    }
    Some(Raw { print: *blake3::hash(&b).as_bytes(), bytes: b.len() as u64, at: p.into(), modified, seen })
}
/// Keys that come with samples and tests protect nothing.
fn is_sample(p: &Path) -> bool {
    p.parent().is_some_and(|d| {
        d.components().any(|c| {
            let c = c.as_os_str().to_string_lossy().to_lowercase();
            matches!(c.as_str(), "test" | "tests" | "testdata" | "test-data" | "testing" | "fixtures" | "fixture" | "example" | "examples" | "sample" | "samples" | "vendor" | "third_party" | "mocks" | "__tests__" | "spec" | "specs" | "node_modules" | "site-packages")
        })
    })
}
fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn below(p: &Path, root: &Path) -> String {
    crate::machine::below(p, root).to_string_lossy().replace('\\', "/")
}
/// Every file below a folder, when there are few and small ones only.
fn whole(d: &Path, most: usize) -> Option<Vec<String>> {
    let mut out = vec![];
    let mut sum = 0;
    let mut todo = vec![d.to_path_buf()];
    while let Some(x) = todo.pop() {
        for e in fs::read_dir(win::verbatim(&x)).ok()?.flatten() {
            let m = e.metadata().ok()?;
            let p = x.join(e.file_name());
            if m.file_type().is_symlink() || win::is_cloud_only(m.file_attributes()) {
                return None;
            }
            if m.is_dir() {
                todo.push(p);
            } else {
                sum += m.len();
                out.push(below(&p, d));
            }
            if out.len() + todo.len() > most || sum > 1 << 20 {
                return None;
            }
        }
    }
    out.sort();
    Some(out)
}
fn is_password_file(l: &str) -> bool {
    ["password", "passphrase", "passwort", "contrasena", "mot de passe", "mdp"].iter().any(|w| l.contains(w)) && matches!(l.rsplit_once('.').map_or("", |x| x.1), "" | "txt" | "md" | "pass" | "password")
}

/// An id that is the same on another PC, as long as the file lies in the same kind of place.
fn id_for(m: &Machine, p: &Path) -> String {
    let at = m.known_for(p).map_or_else(|| p.to_string_lossy().into_owned(), |(n, r)| format!("{n}|{}", r.display()));
    format!("key:{}", iterum_format::crypto::hex(&blake3::hash(at.to_lowercase().as_bytes()).as_bytes()[..6]))
}
/// Where it belongs, in words that fit another PC too: `profile|.ssh`, or a full path.
pub fn place_of(m: &Machine, root: &Path) -> String {
    m.known_for(root).map_or_else(|| root.display().to_string(), |(n, r)| format!("{n}|{}", r.display()))
}

fn item(m: &Machine, name: String, k: Key, bytes: u64, modified: i64) -> Item {
    let at = k.files.first().filter(|_| k.thumb.is_empty()).map_or_else(|| k.root.clone(), |f| k.root.join(f.replace('/', "\\")));
    let easy = k.weight == Weight::Easy;
    let mut i = Item {
        id: if k.thumb.is_empty() { id_for(m, &at) } else { format!("key:cert-{}", k.thumb[..k.thumb.len().min(12)].to_lowercase()) },
        kind: Kind::Keys,
        tab: Tab::Files,
        name,
        detail: k.what.clone(),
        location: if k.thumb.is_empty() { at.clone() } else { PathBuf::new() },
        drive: m.drive_of(&at).map(|d| d.volume.letter.clone()).unwrap_or_default(),
        bytes,
        files: k.files.len().max(1) as u64,
        last_used: (modified > 0).then_some(modified),
        group: if easy { Group::Again } else { Group::Only },
        returns: Return::Help,
        support: Support::Full,
        adapter: "core.key".into(),
        why: vec![k.loss.clone()],
        forgotten: !easy,
        ..Default::default()
    };
    if !k.uses.is_empty() {
        i.why.push(format!("Used by {}.", k.uses.join(", ")));
    }
    if !k.stuck.is_empty() {
        i.returns = Return::Own;
        i.limits.push(Limit { code: Some(Code::HardwareBound), text: k.stuck.clone() });
    }
    i.limits.extend(k.advice.iter().map(|a| Limit { code: None, text: a.clone() }));
    i.facts = json!({ "key": k });
    i
}
pub fn of(i: &Item) -> Option<Key> {
    (i.kind == Kind::Keys).then(|| serde_json::from_value(i.facts["key"].clone()).ok()).flatten()
}

/// Everything that is a key on this PC, and what has to be said about it.
pub fn find(m: &Machine, f: &Found, projects: &[PathBuf]) -> (Vec<Item>, Vec<Limit>) {
    let (mut out, mut notes) = (vec![], vec![]);
    let ssh = m.profile().join(".ssh");
    let mut paths: Vec<PathBuf> = f.notable.lock().unwrap().iter().filter(|n| n.kind == "key").map(|n| n.path.clone()).collect();
    paths.extend(fs::read_dir(&ssh).into_iter().flatten().flatten().map(|e| e.path()));
    for (d, p) in [("roaming_app_data", r"sops\age\keys.txt"), ("profile", r".config\sops\age\keys.txt"), ("profile", r".android\debug.keystore")] {
        paths.extend(m.folder(d).map(|x| x.join(p)));
    }
    for (d, p) in [("profile", r".config\borg\keys"), ("roaming_app_data", r"borg\keys"), ("roaming_app_data", r"Ethereum\keystore")] {
        paths.extend(m.folder(d).into_iter().flat_map(|x| fs::read_dir(x.join(p)).into_iter().flatten().flatten().map(|e| e.path())));
    }
    paths.sort();
    paths.dedup();

    // The same key in two places is one key with a copy. The more telling place comes first.
    let gpg = gpg_home(m);
    let (mut raws, mut samples): (Vec<Raw>, u64) = (vec![], 0);
    let mut copies: HashMap<[u8; 32], Vec<PathBuf>> = HashMap::new();
    for p in &paths {
        if gpg.as_ref().is_some_and(|g| starts_with(p, g)) || ["program_files", "program_files_x86", "windows", "program_data"].iter().any(|d| m.folder(d).is_some_and(|w| starts_with(p, w))) {
            continue;
        }
        let Some(r) = raw(p) else { continue };
        // What lies above the profile or the drive says nothing about the file.
        let below = p.strip_prefix(m.profile()).ok().or_else(|| m.volumes.iter().find_map(|v| p.strip_prefix(&v.mount).ok())).unwrap_or(p);
        // Apps and their extensions bring certificates of their own, and those come back with the app.
        let apps = ["roaming_app_data", "local_app_data", "local_low"].iter().any(|d| m.folder(d).is_some_and(|w| starts_with(p, w))) || below.components().any(|c| { let c = c.as_os_str().to_string_lossy(); c.len() > 2 && c.starts_with('.') && c != ".ssh" });
        if apps && !matches!(r.seen.sort, Sort::Ssh | Sort::Signing | Sort::Encryption | Sort::Wallet) {
            continue;
        }
        if is_sample(p) {
            samples += 1;
            continue;
        }
        match raws.iter().find(|x| x.print == r.print) {
            Some(_) => copies.entry(r.print).or_default().push(r.at),
            None => raws.push(r),
        }
    }
    let configs = project_files(projects);
    let hosts = ssh_hosts(&ssh);
    let remotes = remotes_by_ssh(projects);
    let signs = git_signing(m);
    let mut taken: Vec<PathBuf> = vec![];
    for r in &raws {
        if taken.contains(&r.at) {
            continue;
        }
        let dir = r.at.parent().unwrap_or(&r.at).to_path_buf();
        let n = name_of(&r.at);
        let project = projects.iter().filter(|p| starts_with(&r.at, p)).max_by_key(|p| p.components().count());
        let mut k = Key { sort: r.seen.sort, weight: r.seen.weight, what: r.seen.what.clone(), loss: r.seen.loss.into(), print: r.seen.print.clone(), protected: r.seen.protected, hardware: r.seen.hardware, root: dir.clone(), copies: copies.remove(&r.print).unwrap_or_default(), ..Default::default() };
        // A folder that holds nothing else belongs together: the key, its public half, its password.
        let known = m.folders.values().any(|x| crate::machine::same_path(x, &dir)) || m.volumes.iter().any(|v| crate::machine::same_path(&v.mount, &dir));
        let together = if known || project.is_some() || crate::machine::same_path(&dir, &ssh) { None } else { whole(&dir, 12) };
        k.files = vec![n.clone()];
        match together {
            Some(all) => {
                // Two keys in one folder stay two, unless the other is a part of this one.
                let others: Vec<String> = raws.iter().filter(|o| o.at != r.at && o.at.parent() == Some(&dir) && o.seen.sort != Sort::Codes).map(|o| name_of(&o.at)).collect();
                k.files.extend(all.into_iter().filter(|f| *f != n && !others.contains(f)));
            }
            None => k.files.extend(companions(&dir, &n)),
        }
        k.beside = k.files.iter().filter(|f| is_password_file(&f.to_lowercase())).cloned().collect();
        taken.extend(k.files.iter().map(|f| dir.join(f)));
        // ---- who relies on it
        match k.sort {
            Sort::Ssh => {
                let named = hosts.iter().filter(|h| h.1.iter().any(|f| f.eq_ignore_ascii_case(&n))).map(|h| h.0.clone());
                k.uses.extend(named);
                // Without a line in the settings, SSH offers these names everywhere.
                if matches!(n.as_str(), "id_ed25519" | "id_rsa" | "id_ecdsa" | "id_dsa") && crate::machine::same_path(&dir, &ssh) {
                    k.uses.extend(remotes.iter().filter(|h| !hosts.iter().any(|x| x.0 == **h)).cloned());
                }
                if signs.as_ref().is_some_and(|s| s.contains(&n) || (!r.seen.public.is_empty() && s.contains(&r.seen.public))) {
                    k.uses.push("your signed commits".into());
                }
            }
            Sort::Signing | Sort::Encryption | Sort::Certificate => {
                let words: Vec<&str> = [r.seen.public.as_str(), if matches!(n.rsplit_once('.').map_or("", |x| x.1), "jks" | "keystore" | "snk" | "pfx" | "p12") { &n } else { "" }].into_iter().filter(|w| w.len() > 4).collect();
                k.uses.extend(configs.iter().filter(|c| words.iter().any(|w| c.1.contains(w))).map(|c| c.0.clone()));
                k.uses.extend(project.filter(|_| k.uses.is_empty()).map(|p| name_of(p)));
            }
            _ => k.uses.extend(project.map(|p| name_of(p))),
        }
        k.uses.sort();
        k.uses.dedup();
        k.uses.truncate(8);
        // ---- what to do about it
        if let Some(p) = project
            && projects::git(p, &["ls-files", "--error-unmatch", "--", &below(&r.at, p)], 20).is_some()
        {
            k.advice.push("It is checked in to Git, so everybody with that repository has it. Make a new one and keep it out.".into());
        }
        if k.hardware {
            k.advice.push("The real key is in your security key. Keep that safe; this file only points to it.".into());
        }
        if let Some(o) = r.seen.old {
            k.advice.push(o.into());
        }
        if !k.beside.is_empty() {
            k.advice.push(format!("Its password lies right beside it, in {}. In the vault both are behind your vault password.", k.beside[0]));
        } else if k.protected == Some(false) && !k.hardware && k.weight != Weight::Easy && !matches!(k.sort, Sort::Codes | Sort::Vpn) {
            k.advice.push("It has no password. Whoever copies the file can use it.".into());
        }
        let name = if k.sort == Sort::Codes || k.what == "BitLocker recovery key" || r.seen.comment.is_empty() || r.seen.comment.contains(&n) { n.clone() } else { format!("{n} ({})", r.seen.comment) };
        let bytes = k.files.iter().filter_map(|f| fs::metadata(dir.join(f)).ok()).map(|m| m.len()).sum::<u64>().max(r.bytes);
        out.push(item(m, name, k, bytes, r.modified));
    }
    // Which server is which, and whom to trust. Not secret, but a nuisance to lose.
    let extra: Vec<String> = ["config", "known_hosts", "authorized_keys", "allowed_signers"].iter().filter(|n| ssh.join(n).is_file()).map(|n| n.to_string()).collect();
    if !extra.is_empty() {
        let (bytes, t) = extra.iter().filter_map(|f| fs::metadata(ssh.join(f)).ok()).fold((0, 0), |a, m| (a.0 + m.len(), a.1.max(win::unix(m.last_write_time()))));
        let k = Key { sort: Sort::Ssh, what: "SSH settings".into(), loss: "The names of your servers, and which ones you already trust.".into(), root: ssh.clone(), files: extra, protected: None, uses: hosts.iter().map(|h| h.0.clone()).take(8).collect(), ..Default::default() };
        out.push(item(m, "SSH settings and known servers".into(), k, bytes, t));
    }
    out.extend(gpg.and_then(|g| gpg_item(m, &g)));
    out.extend(tokens(m));
    if m.live {
        out.extend(from_windows(m));
        out.extend(only_in_agent(m, &raws));
    }
    if samples > 0 {
        notes.push(Limit { code: None, text: format!("{} in folders for tests and examples {} left out.", count(samples, "key", "keys"), if samples == 1 { "was" } else { "were" }) });
    }
    out.sort_by_key(|i| of(i).map(|k| (k.weight, k.sort)));
    out.truncate(300);
    (out, notes)
}

/// The public half, the certificate and a password file with the same name.
fn companions(dir: &Path, n: &str) -> Vec<String> {
    let stem = n.rsplit_once('.').map_or(n, |x| x.0);
    let mut v: Vec<String> = [format!("{n}.pub"), format!("{stem}.pub"), format!("{n}-cert.pub"), format!("{stem}.crt"), format!("{stem}.cer"), format!("{stem}-cert.pem"), format!("{stem}.password"), format!("{stem}-password.txt"), format!("{stem} password.txt")].into_iter().filter(|c| c != n && dir.join(c).is_file()).collect();
    v.dedup();
    v
}

fn ssh_hosts(ssh: &Path) -> Vec<(String, Vec<String>)> {
    let t = fs::read_to_string(ssh.join("config")).unwrap_or_default();
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for l in t.lines().map(str::trim) {
        let Some((k, v)) = l.split_once([' ', '\t', '=']) else { continue };
        let v = v.trim().trim_matches('"');
        match k.to_lowercase().as_str() {
            "host" => out.push((v.split_whitespace().next().unwrap_or("").into(), vec![])),
            "identityfile" => {
                if let Some(h) = out.last_mut() {
                    h.1.push(v.rsplit(['/', '\\']).next().unwrap_or(v).into());
                }
            }
            _ => {}
        }
    }
    out.retain(|h| !h.0.is_empty() && !h.0.contains(['*', '?', '!']));
    out
}
/// Servers that projects talk to with a key instead of a password.
fn remotes_by_ssh(projects: &[PathBuf]) -> Vec<String> {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*(?:push)?url\s*=\s*(?:ssh://)?[A-Za-z0-9._-]+@([A-Za-z0-9.-]+)[:/]").expect("valid"));
    let mut v: Vec<String> = projects.iter().filter_map(|p| fs::read_to_string(p.join(".git/config")).ok()).flat_map(|t| R.captures_iter(&t).map(|c| c[1].to_string()).collect::<Vec<_>>()).collect();
    v.sort();
    v.dedup();
    v
}
fn git_signing(m: &Machine) -> Option<String> {
    let t = fs::read_to_string(m.profile().join(".gitconfig")).ok()?;
    t.lines().map(str::trim).find_map(|l| l.to_lowercase().starts_with("signingkey").then(|| l.split_once('=').map(|x| x.1.trim().to_string())).flatten())
}
/// Small files in which a project names the keys it relies on.
fn project_files(projects: &[PathBuf]) -> Vec<(String, String)> {
    fn go(d: &Path, depth: u8, out: &mut String) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let (n, Ok(t)) = (e.file_name().to_string_lossy().to_lowercase(), e.file_type()) else { continue };
            if t.is_dir() && depth > 0 && !n.starts_with('.') && !matches!(n.as_str(), "node_modules" | "target" | "dist" | "build" | "vendor" | "venv") {
                go(&e.path(), depth - 1, out);
            } else if t.is_file() && ((n.starts_with("tauri") && n.ends_with(".json")) || matches!(n.as_str(), ".sops.yaml" | "key.properties" | "keystore.properties" | "signing.properties" | "build.gradle" | "build.gradle.kts" | "electron-builder.yml" | "electron-builder.json" | "package.json" | "app.json") || n.ends_with(".csproj")) && e.metadata().is_ok_and(|m| m.len() < 512 << 10) {
                out.push_str(&fs::read_to_string(e.path()).unwrap_or_default());
                out.push('\n');
            }
        }
    }
    projects
        .iter()
        .map(|p| {
            let mut t = String::new();
            go(p, 3, &mut t);
            (name_of(p), t)
        })
        .collect()
}

// ---- GPG -------------------------------------------------------------------------------

pub fn gpg_home(m: &Machine) -> Option<PathBuf> {
    [m.roaming().join("gnupg"), m.profile().join(".gnupg")].into_iter().find(|d| has_gpg_keys(d))
}
pub fn has_gpg_keys(d: &Path) -> bool {
    fs::read_dir(d.join("private-keys-v1.d")).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x == "key"))
}
/// What makes up somebody's GPG: keys, who they trust, settings and the paper to revoke a key.
pub fn gpg_files(d: &Path) -> Vec<String> {
    let mut v = vec![];
    for (sub, ext) in [("private-keys-v1.d", "key"), ("openpgp-revocs.d", "rev"), ("", "kbx"), ("", "gpg"), ("", "conf"), ("public-keys.d", "db")] {
        let at = if sub.is_empty() { d.to_path_buf() } else { d.join(sub) };
        for e in fs::read_dir(&at).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
            if e.path().extension().is_some_and(|x| x == ext) {
                v.push(below(&e.path(), d));
            }
        }
    }
    v
}
pub fn gpg_program() -> Option<PathBuf> {
    win::find_program("gpg.exe".as_ref()).or_else(|| [r"C:\Program Files\GnuPG\bin\gpg.exe", r"C:\Program Files (x86)\GnuPG\bin\gpg.exe", r"C:\Program Files\Git\usr\bin\gpg.exe"].iter().map(PathBuf::from).find(|p| p.is_file()))
}
/// How this GPG wants a folder written. The one that comes with Git takes `C:/` for a name in the current folder.
pub fn gpg_path(gpg: &Path, p: &Path) -> String {
    let s = p.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
    let unix = gpg.to_string_lossy().to_lowercase().contains(r"\usr\bin\");
    match s.split_once(":/") {
        Some((d, rest)) if unix && d.len() == 1 => format!("/{}/{rest}", d.to_lowercase()),
        _ => s,
    }
}
pub(crate) fn gpg_item(m: &Machine, d: &Path) -> Option<Item> {
    let files = gpg_files(d);
    let mut k = Key { sort: Sort::Gpg, weight: Weight::Never, what: "GPG keys".into(), loss: LOSS_GPG.into(), root: d.into(), files, ..Default::default() };
    let mut name = "GPG keys".to_string();
    if m.live
        && let Some(r) = gpg_program().and_then(|g| win::run(&g, &["--homedir", &gpg_path(&g, d), "--batch", "--list-secret-keys", "--with-colons"], Duration::from_secs(30)).ok())
    {
        let field = |l: &str, n: usize| l.split(':').nth(n).unwrap_or("").to_string();
        let who: Vec<String> = r.out.lines().filter(|l| l.starts_with("uid:")).map(|l| field(l, 9)).collect();
        k.print = r.out.lines().find(|l| l.starts_with("fpr:")).map(|l| field(l, 9)).unwrap_or_default();
        if let Some(w) = who.first() {
            name = format!("GPG key of {w}");
        }
        // “>” marks a key whose secret part is on a card.
        k.hardware = r.out.lines().filter(|l| l.starts_with("sec")).all(|l| field(l, 14) != "+") && r.out.contains("\nsec");
    }
    if let Some(s) = git_signing(m)
        && !s.contains(['/', '\\'])
        && !s.starts_with("ssh-")
    {
        k.uses.push("your signed commits".into());
    }
    let (bytes, t) = k.files.iter().filter_map(|f| fs::metadata(d.join(f)).ok()).fold((0, 0), |a, m| (a.0 + m.len(), a.1.max(win::unix(m.last_write_time()))));
    Some(item(m, name, k, bytes, t))
}

// ---- sign-ins of tools -----------------------------------------------------------------

fn tokens(m: &Machine) -> Vec<Item> {
    let mut out = vec![];
    for (d, p, who) in TOKENS {
        let Some(at) = m.folder(d).map(|x| x.join(p)) else { continue };
        let Some((b, t)) = small(&at, 1 << 20) else { continue };
        if !holds_token(&text(&b)) {
            continue;
        }
        let k = Key { sort: Sort::Token, weight: Weight::Easy, what: "Sign-in of a tool".into(), loss: LOSS_TOKEN.into(), root: at.parent().unwrap_or(&at).into(), files: vec![name_of(&at)], protected: Some(false), ..Default::default() };
        // An encrypted remote has its password only here. That is more than a sign-in.
        if who == "rclone" && text(&b).lines().any(|l| l.split_once('=').is_some_and(|(a, v)| a.trim() == "type" && v.trim() == "crypt")) {
            let k = Key { sort: Sort::Encryption, weight: Weight::Never, what: "Passwords of an encrypted rclone storage".into(), loss: LOSS_OPEN.into(), ..k };
            out.push(item(m, "rclone settings".into(), k, b.len() as u64, t));
            continue;
        }
        out.push(item(m, format!("Sign-in for {who}"), k, b.len() as u64, t));
    }
    out
}

// ---- what Windows keeps ----------------------------------------------------------------

fn from_windows(m: &Machine) -> Vec<Item> {
    certs::list()
        .into_iter()
        .filter(|c| !c.is_managed())
        .map(|c| {
            let efs = c.has(certs::EFS);
            let signs = c.has(certs::CODE);
            let test = c.is_test();
            let mut k = Key {
                sort: if efs { Sort::Encryption } else if signs { Sort::Signing } else { Sort::Certificate },
                weight: if efs { Weight::Never } else if test { Weight::Easy } else { Weight::Hard },
                what: if efs { "Key for files Windows encrypted" } else if signs { "Code-signing certificate" } else if test { "Test certificate for this PC" } else { "Certificate in Windows" }.into(),
                loss: if efs { "Without it, files you encrypted in Windows can’t be opened after a reset." } else if test { "Your developer tools make a new one." } else { LOSS_CERT }.into(),
                print: c.thumb.clone(),
                thumb: c.thumb.clone(),
                ..Default::default()
            };
            if !c.movable {
                k.stuck = if c.hardware { "It is locked to this PC’s security chip or a card, so it can’t move. Order or make a new one there." } else { "Windows was told never to give this key out, so it can’t move. Import it again from its original file, or order a new one." }.into();
            }
            if c.ends > 0 && c.ends < iterum_format::now() {
                k.advice.push("It has expired. You may still need it to open old files.".into());
            }
            if !c.issuer.is_empty() && c.issuer != c.name {
                k.uses.push(format!("{} (issued it)", c.issuer));
            }
            let mut i = item(m, c.name.clone(), k, 0, 0);
            i.drive = m.windows_drive().map(|d| d.volume.letter.clone()).unwrap_or_default();
            i.why.retain(|w| !w.starts_with("Used by"));
            if !c.issuer.is_empty() && c.issuer != c.name {
                i.why.push(format!("Issued by {}.", c.issuer));
            }
            i
        })
        .collect()
}
/// Keys that were added to the SSH agent and then deleted as files. Nothing gives those out again.
fn only_in_agent(m: &Machine, files: &[Raw]) -> Vec<Item> {
    let exe = win::system_folder().join(r"OpenSSH\ssh-add.exe");
    if !Path::new(r"\\.\pipe\openssh-ssh-agent").exists() || !exe.is_file() {
        return vec![];
    }
    let Ok(r) = win::run(exe, &["-L"], Duration::from_secs(10)) else { return vec![] };
    r.out
        .lines()
        .filter_map(ssh_public_line)
        .filter(|(kind, print, ..)| !kind.starts_with("sk-") && !files.iter().any(|f| f.seen.print == *print))
        .map(|(_, print, comment, _)| {
            let k = Key { sort: Sort::Ssh, what: "SSH key in an agent".into(), loss: LOSS_SSH.into(), print: print.clone(), thumb: print.trim_start_matches("SHA256:").replace(['/', '+'], "-"), stuck: "It exists only inside your SSH agent, which never gives a key out. If a password manager holds it, it comes back with that. Otherwise make a second key and add it to your servers now.".into(), ..Default::default() };
            item(m, if comment.is_empty() { "SSH key without a file".into() } else { comment }, k, 0, 0)
        })
        .collect()
}

// ---- what is safe ----------------------------------------------------------------------

/// Fingerprints of what the vault holds, by the key's id. Lets a locked vault still say what is missing
/// from it. Two PCs can have a key with the same name, so there can be several.
pub type Kept = BTreeMap<String, Vec<String>>;
/// Files of keys that the last backup holds as ordinary files, with a hash of what was saved.
pub type Filed = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// In the vault, and that vault is in a backup.
    Safe,
    /// In the vault, but no backup has that vault yet.
    Vault,
    /// The key changed after it was put there.
    Changed,
    /// In the backup as an ordinary file of a folder.
    File,
    /// It can't leave this PC.
    Stuck,
    #[default]
    Nowhere,
}

pub type Files = Vec<(String, Zeroizing<Vec<u8>>)>;
pub fn full(root: &Path, rel: &str) -> PathBuf {
    root.join(rel.replace('/', "\\"))
}
/// Reads every file of a key. One that can't be read stops it, because half a key is none.
pub fn read(k: &Key) -> Result<Files> {
    let (mut out, mut all) = (vec![], 0);
    for f in &k.files {
        let p = full(&k.root, f);
        let e = |e: std::io::Error| Error::from(e).at(p.display());
        let m = fs::symlink_metadata(win::verbatim(&p)).map_err(e)?;
        if win::is_cloud_only(m.file_attributes()) {
            return Err(Error::new(Code::NetworkUnavailable, format!("{} is only online. Open it once, so that it is on this PC", p.display())));
        }
        all += m.len();
        if all > MOST_ALL {
            return Err(Error::new(Code::FormatUnsupported, "this is too large for the vault. Put its folder into the backup, which is encrypted too"));
        }
        out.push((f.clone(), Zeroizing::new(fs::read(win::verbatim(&p)).map_err(e)?)));
    }
    Ok(out)
}
/// One number for all files of a key.
pub fn sum_of(sort: Sort, files: &[(String, Zeroizing<Vec<u8>>)]) -> String {
    // GPG writes to its lists all the time without a key changing.
    let counts = |f: &str| sort != Sort::Gpg || f.starts_with("private-keys") || f.starts_with("openpgp-revocs");
    let mut l: Vec<_> = files.iter().filter(|f| counts(&f.0)).collect();
    l.sort_by(|a, b| a.0.cmp(&b.0));
    let mut h = blake3::Hasher::new();
    for (n, b) in l {
        h.update(&(n.len() as u64).to_le_bytes()).update(n.as_bytes()).update(&(b.len() as u64).to_le_bytes()).update(b);
    }
    h.finalize().to_hex().to_string()
}
pub fn hash(p: &Path) -> Option<String> {
    Some(blake3::hash(&Zeroizing::new(fs::read(win::verbatim(p)).ok()?)).to_hex().to_string())
}

pub fn states(items: &[Item], kept: &Kept, vault_is_saved: bool, filed: &Filed) -> HashMap<String, State> {
    let in_backup = |p: &Path| filed.get(&crate::walk::key(p)).is_some_and(|h| hash(p).is_some_and(|n| n == *h));
    items
        .iter()
        .filter_map(|i| Some((i, of(i)?)))
        .map(|(i, k)| {
            let same = |v: &Vec<String>| if k.thumb.is_empty() { read(&k).is_ok_and(|f| v.contains(&sum_of(k.sort, &f))) } else { v.contains(&k.thumb) };
            let in_vault = kept.get(&i.id).map(same);
            let s = if in_vault == Some(true) {
                if vault_is_saved { State::Safe } else { State::Vault }
            } else if !k.stuck.is_empty() {
                State::Stuck
            } else if k.thumb.is_empty() && !k.files.is_empty() && k.files.iter().all(|f| in_backup(&full(&k.root, f))) {
                State::File
            } else if in_vault == Some(false) {
                State::Changed
            } else {
                State::Nowhere
            };
            (i.id.clone(), s)
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn string(b: &[u8]) -> Vec<u8> {
        [&(b.len() as u32).to_be_bytes()[..], b].concat()
    }
    /// Built here, so that no file in this repository looks like a real key.
    pub fn ssh_key(cipher: &str, kind: &str) -> (String, String) {
        let public = [string(kind.as_bytes()), string(&[7; 32])].concat();
        let body = [b"openssh-key-v1\0".to_vec(), string(cipher.as_bytes()), string(b"none"), string(b""), 1u32.to_be_bytes().to_vec(), string(&public), string(&[9; 40])].concat();
        let w = ["PRIVATE", "KEY"].join(" ");
        (format!("-----BEGIN OPENSSH {w}-----\n{}\n-----END OPENSSH {w}-----\n", B64.encode(body)), format!("{kind} {} sam@old-pc\n", B64.encode(&public)))
    }
    pub fn update_key(open: bool) -> (String, String) {
        let mut b = b"Ed".to_vec();
        b.extend(if open { [0, 0] } else { *b"Sc" });
        b.extend([5; 154]);
        let public = B64.encode(format!("untrusted comment: minisign public key\n{}\n", B64.encode([&b"Ed"[..], &[3; 40]].concat())));
        (B64.encode(format!("untrusted comment: rsign encrypted secret key\n{}\n", B64.encode(b))), public)
    }

    #[test]
    fn each_gpg_gets_its_folders_its_way() {
        let p = Path::new(r"C:\Users\sam\.gnupg");
        assert_eq!(gpg_path(Path::new(r"C:\Program Files\Git\usr\bin\gpg.exe"), p), "/c/Users/sam/.gnupg");
        assert_eq!(gpg_path(Path::new(r"C:\Program Files\GnuPG\bin\gpg.exe"), p), "C:/Users/sam/.gnupg");
    }

    #[test]
    fn a_key_is_known_by_what_is_in_it() {
        let w = ["PRIVATE", "KEY"].join(" ");
        let see = |n: &str, b: &[u8]| recognise(n, b).map(|s| (s.sort, s.weight, s.protected));
        let (open, public) = ssh_key("none", "ssh-ed25519");
        let s = recognise("anything", open.as_bytes()).unwrap();
        assert_eq!((s.sort, s.protected, s.hardware), (Sort::Ssh, Some(false), false));
        assert_eq!(s.print, ssh_public_line(&public).unwrap().1);
        assert_eq!(see("x", ssh_key("aes256-ctr", "ssh-ed25519").0.as_bytes()), Some((Sort::Ssh, Weight::Hard, Some(true))));
        assert!(recognise("x", ssh_key("none", "sk-ssh-ed25519@openssh.com").0.as_bytes()).unwrap().hardware);
        assert_eq!(see("app.key", update_key(false).0.as_bytes()), Some((Sort::Signing, Weight::Never, Some(true))));
        assert_eq!(see("app.key", update_key(true).0.as_bytes()).unwrap().2, Some(false));
        assert_eq!(see("server.key", format!("-----BEGIN ENCRYPTED {w}-----\nx").as_bytes()), Some((Sort::Certificate, Weight::Hard, Some(true))));
        assert_eq!(see("AuthKey_1.p8", format!("-----BEGIN {w}-----\nx").as_bytes()).unwrap().0, Sort::Signing);
        assert_eq!(see("keys.txt", b"# public key: age1xyz\nAGE-SECRET-KEY-1MADEUP").unwrap(), (Sort::Encryption, Weight::Never, Some(false)));
        let keepass = "<?xml version=\"1.0\"?><KeyFile><Meta><Version>2.0</Version></Meta><Key><Data Hash=\"00000000\">made up</Data></Key></KeyFile>";
        assert_eq!(see("passwords.keyx", keepass.as_bytes()).unwrap(), (Sort::Encryption, Weight::Never, Some(false)));
        assert_eq!(see("release.jks", &[0xfe, 0xed, 0xfe, 0xed, 0, 0]).unwrap(), (Sort::Signing, Weight::Never, Some(true)));
        assert_eq!(see("debug.keystore", &[0xfe, 0xed, 0xfe, 0xed, 0, 0]).unwrap().1, Weight::Easy);
        assert_eq!(see("cert.pfx", &[0x30, 0x82, 1]).unwrap().0, Sort::Certificate);
        let bit: Vec<u8> = [0xff, 0xfe].into_iter().chain("Kennung\r\n111111-222222-333333-444444-555555-666666-777777-888888\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(see("BitLocker-Schlüssel.txt", &bit).unwrap(), (Sort::Encryption, Weight::Never, None));
        assert_eq!(see("UTC--2020", br#"{"address":"ab","crypto":{"ciphertext":"x","kdf":"scrypt"}}"#).unwrap().0, Sort::Wallet);
        assert_eq!(see("wg0.conf", b"[Interface]\nPrivateKey = made-up\n").unwrap().0, Sort::Vpn);
        assert_eq!(see("github-recovery-codes.txt", b"aaaa-bbbb").unwrap().0, Sort::Codes);
    }

    #[test]
    fn public_halves_signatures_and_other_files_are_no_keys() {
        let (_, public) = update_key(false);
        let sign = B64.encode(format!("untrusted comment: signature\n{}\ntrusted comment: x\n", B64.encode([&b"Ed"[..], &[1; 72]].concat())));
        for (n, b) in [("a.pub", public.as_bytes()), ("a.sig", sign.as_bytes()), ("id.pub", ssh_key("none", "ssh-ed25519").1.as_bytes()), ("talk.key", b"PK\x03\x04 a presentation"), ("ca.pem", b"-----BEGIN CERTIFICATE-----\nx"), ("nginx.conf", b"server { listen 80; }"), ("key.json", br#"{"key":"value"}"#), ("keyboard.txt", b"qwertz"), ("phone.txt", b"123456-123456")] {
            assert_eq!(recognise(n, b), None, "{n}");
        }
        assert!(may_be_key("iterum-update.key", 400) && may_be_key("id_work", 0x100) == may_be_key("id_work", 0x100) && !may_be_key("keynote.key", 5 << 20) && !may_be_key("song.mp3", 100));
    }

    #[test]
    fn short_and_old_ssh_keys_are_called_that() {
        let rsa = |n: usize| [string(b"ssh-rsa"), string(&[1, 0, 1]), string(&[&[0][..], &vec![0xff; n / 8]].concat())].concat();
        assert!(ssh_public(&rsa(1024)).unwrap().2.is_some() && ssh_public(&rsa(4096)).unwrap().2.is_none());
        assert!(ssh_public(&[string(b"ssh-dss"), string(&[1])].concat()).unwrap().2.is_some());
        assert!(ssh_public(&[0, 0, 0, 200, 1]).is_none(), "cut short");
    }
}
