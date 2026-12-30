//! The places backups live in: a folder on a drive, a network folder, a `.iterum` file or an
//! S3 bucket. A drive is recognised by the backup on it, never by its letter.

use crate::dav;
use crate::db::Db;
use crate::machine::Machine;
use crate::win;
use iterum_format::archive::Archive;
use iterum_format::store::{LocalDir, Storage};
use iterum_format::{Code, Error, Repo, Result, crypto};
use object_store::aws::{AmazonS3, AmazonS3Builder};
use object_store::{ObjectStore, ObjectStoreExt, PutMode, PutOptions, PutPayload};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Where {
    Folder { path: PathBuf },
    /// A single `.iterum` file. It can be looked into and restored from, not added to.
    File { path: PathBuf },
    S3(Bucket),
    Dav(dav::Folder),
}
impl Where {
    /// Reached over the internet, with a secret that Windows keeps.
    pub fn is_online(&self) -> bool {
        matches!(self, Where::S3(_) | Where::Dav(_))
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bucket {
    /// Empty for Amazon itself.
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub key_id: String,
    /// Bytes per second, 0 for no limit.
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub at: Where,
    /// The backup's own number, which is on every copy of it.
    #[serde(default)]
    pub repo: String,
    /// The drive it is on, so it is found again under another letter.
    #[serde(default)]
    pub volume: String,
    /// “OneDrive”, “Google Drive”: the folder is copied to an account that needs its own password.
    #[serde(default)]
    pub cloud: String,
    #[serde(default)]
    pub last_backup: i64,
    #[serde(default)]
    pub last_verified: i64,
    #[serde(default)]
    pub last_good: bool,
    /// Snapshots seen last time. Fewer than that means an old copy took its place.
    #[serde(default)]
    pub seen: Vec<String>,
    /// The person kept the key in Windows for scheduled backups.
    #[serde(default)]
    pub remembered: bool,
    /// Taken over from another PC's settings: credentials and a look are needed first.
    #[serde(default)]
    pub imported: bool,
    /// Nothing is ever deleted there, not even old backups. For storage that keeps every version.
    #[serde(default)]
    pub add_only: bool,
}

pub fn list(db: &Db) -> Result<Vec<Place>> {
    Ok(db.get("places")?.unwrap_or_default())
}
pub fn get(db: &Db, id: &str) -> Result<Place> {
    list(db)?.into_iter().find(|p| p.id == id).ok_or_else(|| Error::new(Code::NeverSeen, "that backup place is no longer on the list"))
}
pub fn put(db: &Db, p: &Place) -> Result<()> {
    let mut all = list(db)?;
    match all.iter_mut().find(|x| x.id == p.id) {
        Some(x) => *x = p.clone(),
        None => all.push(p.clone()),
    }
    db.set("places", &all)
}
/// Takes it off the list. The backup itself stays where it is.
pub fn forget(db: &Db, id: &str) -> Result<()> {
    let all: Vec<Place> = list(db)?.into_iter().filter(|p| p.id != id).collect();
    db.unset(&format!("key:{id}"))?;
    db.unset(&format!("secret:{id}"))?;
    db.set("places", &all)
}
pub fn new_id() -> String {
    crypto::hex(&crypto::random::<6>())
}

/// Folders that a sync program copies online.
pub fn cloud_of(m: &Machine, p: &Path) -> String {
    if m.folder("onedrive").is_some_and(|o| crate::machine::starts_with(p, o)) {
        return "OneDrive".into();
    }
    let all: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    for (word, name) in [("onedrive", "OneDrive"), ("google drive", "Google Drive"), ("my drive", "Google Drive"), ("dropbox", "Dropbox"), ("icloud", "iCloud Drive"), ("nextcloud", "Nextcloud"), ("proton drive", "Proton Drive"), ("pcloud", "pCloud"), ("mega", "MEGA")] {
        if all.iter().any(|c| c == word || (word.len() > 5 && c.starts_with(word))) {
            return name.into();
        }
    }
    String::new()
}

/// Where a folder is now. The drive may have another letter than last time.
pub fn locate(m: &Machine, p: &Place) -> Option<PathBuf> {
    let (Where::Folder { path } | Where::File { path }) = &p.at else { return None };
    let is_it = |at: &Path| match &p.at {
        Where::File { .. } => at.is_file(),
        _ => p.repo.is_empty() && at.is_dir() || Repo::read_lock(&LocalDir::new(at)).is_ok_and(|l| crypto::hex(&l.id) == p.repo),
    };
    if is_it(path) {
        return Some(path.clone());
    }
    let rest: PathBuf = path.components().skip(2).collect(); // without `X:` and `\`
    let mut drives: Vec<_> = m.volumes.iter().collect();
    drives.sort_by_key(|d| d.volume.identity() != p.volume);
    drives.into_iter().map(|d| d.mount.join(&rest)).find(|c| is_it(c))
}

pub fn open_store(db: &Db, m: &Machine, p: &Place) -> Result<Arc<dyn Storage>> {
    let missing = || Error::new(Code::VolumeLocked, format!("“{}” is not connected. Connect it and try again", p.name));
    let s: Arc<dyn Storage> = match &p.at {
        Where::Folder { .. } => Arc::new(LocalDir::new(locate(m, p).ok_or_else(missing)?)),
        Where::File { .. } => Arc::new(Archive::open(&locate(m, p).ok_or_else(missing)?)?),
        Where::S3(b) => Arc::new(S3::new(b, &secret(db, &p.id)?, p.add_only)?),
        Where::Dav(f) => Arc::new(dav::Dav::new(f, &secret(db, &p.id)?)?),
    };
    Ok(if p.add_only { Arc::new(AddOnly(s)) } else { s })
}

/// A place where Iterum only adds. The storage itself has to refuse deleting and keep old versions:
/// this makes sure that Iterum gets along with that, and never tries.
pub struct AddOnly(pub Arc<dyn Storage>);
/// Left in the lock when it can't be deleted.
const FREE: &[u8] = b"free";
impl Storage for AddOnly {
    fn put(&self, name: &str, data: &[u8]) -> Result<()> {
        self.0.put(name, data)
    }
    fn put_new(&self, name: &str, data: &[u8]) -> Result<bool> {
        if self.0.put_new(name, data)? {
            return Ok(true);
        }
        let free = name == "lock" && self.0.get(name)? == FREE;
        if free {
            self.0.put(name, data)?;
        }
        Ok(free)
    }
    fn get(&self, name: &str) -> Result<Vec<u8>> {
        self.0.get(name)
    }
    fn get_range(&self, name: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        self.0.get_range(name, offset, len)
    }
    fn get_fresh(&self, name: &str) -> Result<Vec<u8>> {
        self.0.get_fresh(name)
    }
    fn list(&self, prefix: &str) -> Result<Vec<(String, u64)>> {
        self.0.list(prefix)
    }
    fn delete(&self, name: &str) -> Result<()> {
        if name == "lock" { self.0.put(name, FREE) } else { Err(only_adds()) }
    }
    fn is_remote(&self) -> bool {
        self.0.is_remote()
    }
    fn free_space(&self) -> Option<u64> {
        self.0.free_space()
    }
    fn describe(&self) -> String {
        self.0.describe()
    }
}
pub fn only_adds() -> Error {
    Error::new(Code::PolicyBlocked, "you chose that nothing is ever deleted in this place. You can change that in Settings, Storage")
}

/// Storage passwords are sealed for this Windows account and never leave this PC.
pub fn keep_secret(db: &Db, id: &str, s: &str) -> Result<()> {
    db.set(&format!("secret:{id}"), &crypto::hex(&win::protect(s.as_bytes())?))
}
fn secret(db: &Db, id: &str) -> Result<String> {
    let s: String = db.get(&format!("secret:{id}"))?.ok_or_else(|| Error::new(Code::AuthRequired, "type the secret key for this storage again"))?;
    String::from_utf8(win::unprotect(&unhex(&s)?)?).map_err(|_| Error::corrupt("the saved storage key is not readable"))
}
pub fn keep_key(db: &Db, id: &str, k: &crypto::Key) -> Result<()> {
    db.set(&format!("key:{id}"), &crypto::hex(&win::protect(k.expose())?))
}
pub fn kept_key(db: &Db, id: &str) -> Result<Option<crypto::Key>> {
    let Some(s) = db.get::<String>(&format!("key:{id}"))? else { return Ok(None) };
    let b = win::unprotect(&unhex(&s)?)?;
    Ok(<[u8; 32]>::try_from(b.as_slice()).ok().map(crypto::Key::from_bytes))
}
fn unhex(s: &str) -> Result<Vec<u8>> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2).unwrap_or(""), 16).map_err(|_| Error::corrupt("a saved key is not readable"))).collect()
}

/// Free space, where it can be known, and warnings that belong to the kind of place.
pub fn warnings(m: &Machine, p: &Place) -> Vec<String> {
    let mut out = vec![];
    if let Some(d) = locate(m, p).as_deref().and_then(|p| m.drive_of(p)) {
        let v = &d.volume;
        if v.is_windows {
            out.push("This is the Windows drive. A reset erases it.".into());
        }
        if v.total > 0 && v.free < v.total / 20 {
            out.push(format!("Only {} are free here.", crate::items::human(v.free)));
        }
        if v.kind == "removable" {
            out.push("Use “Safely remove” before you unplug it.".into());
        }
        if v.bitlocker == "on" && !v.is_windows {
            out.push("BitLocker is on. Keep its recovery key somewhere else.".into());
        }
    }
    if !p.cloud.is_empty() {
        out.push(format!("After a reset you need your {} password to reach it.", p.cloud));
    }
    out
}

/// On this PC or in the home network, where an address without encryption is fine.
pub fn is_near(u: &url::Url) -> bool {
    match u.host() {
        Some(url::Host::Domain(h)) => h == "localhost",
        Some(url::Host::Ipv4(i)) => i.is_loopback() || i.is_private(),
        Some(url::Host::Ipv6(i)) => i.is_loopback(),
        None => false,
    }
}

// ---- S3 --------------------------------------------------------------------------------

static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("iterum-net").enable_all().build().expect("Windows gives a program its threads"));

pub struct S3 {
    c: AmazonS3,
    b: Bucket,
    /// When the next upload may start, for the speed limit.
    next: Mutex<Instant>,
}
impl S3 {
    /// `sums` sends a checksum along, which storage with an object lock insists on.
    pub fn new(b: &Bucket, secret: &str, sums: bool) -> Result<Self> {
        if b.bucket.is_empty() || b.key_id.is_empty() {
            return Err(Error::new(Code::FormatUnsupported, "a bucket name and an access key are needed"));
        }
        let mut s = AmazonS3Builder::new().with_bucket_name(&b.bucket).with_access_key_id(&b.key_id).with_secret_access_key(secret).with_region(if b.region.is_empty() { "us-east-1" } else { &b.region });
        if sums {
            s = s.with_checksum_algorithm(object_store::aws::Checksum::SHA256);
        }
        if !b.endpoint.is_empty() {
            let local = url::Url::parse(&b.endpoint).is_ok_and(|u| is_near(&u));
            if b.endpoint.starts_with("http://") && !local {
                return Err(Error::new(Code::PolicyBlocked, "this address has no encryption. Use one that starts with https://"));
            }
            s = s.with_endpoint(b.endpoint.trim_end_matches('/')).with_allow_http(local);
        }
        let c = s.build().map_err(net)?;
        Ok(Self { c, b: b.clone(), next: Mutex::new(Instant::now()) })
    }
    fn at(&self, name: &str) -> object_store::path::Path {
        let p = self.b.prefix.trim_matches('/');
        if p.is_empty() { name.into() } else { format!("{p}/{name}").into() }
    }
    fn pace(&self, bytes: usize) {
        if self.b.limit == 0 {
            return;
        }
        let wait = {
            let mut n = self.next.lock().unwrap();
            let start = (*n).max(Instant::now());
            *n = start + Duration::from_secs_f64(bytes as f64 / self.b.limit as f64);
            start
        };
        std::thread::sleep(wait.saturating_duration_since(Instant::now()));
    }
}
fn net(e: object_store::Error) -> Error {
    use object_store::Error as E;
    let text = e.to_string();
    let code = match &e {
        E::NotFound { .. } => Code::NeverSeen,
        E::PermissionDenied { .. } | E::Unauthenticated { .. } => Code::AuthRequired,
        E::AlreadyExists { .. } | E::Precondition { .. } => Code::PreexistingItem,
        E::Generic { .. } if ["SignatureDoesNotMatch", "InvalidAccessKeyId", "AccessDenied"].iter().any(|w| text.contains(w)) => Code::AuthRequired,
        E::Generic { .. } => Code::NetworkUnavailable,
        _ => Code::Unknown,
    };
    Error::new(code, match code {
        Code::AuthRequired => "the storage refused the key. Check the access key, the secret key and its rights".into(),
        // The library's own text can hold addresses with signatures in them.
        Code::NetworkUnavailable => "the storage could not be reached".into(),
        _ => text.lines().next().unwrap_or("").split("https://").next().unwrap_or("").to_string(),
    })
}
impl Storage for S3 {
    fn put(&self, name: &str, data: &[u8]) -> Result<()> {
        self.pace(data.len());
        RUNTIME.block_on(self.c.put(&self.at(name), PutPayload::from(data.to_vec()))).map_err(|e| net(e).at(name))?;
        // What arrived is as long as what was sent.
        let m = RUNTIME.block_on(self.c.head(&self.at(name))).map_err(|e| net(e).at(name))?;
        if m.size != data.len() as u64 {
            return Err(Error::corrupt(format!("{name} arrived incomplete")));
        }
        Ok(())
    }
    fn put_new(&self, name: &str, data: &[u8]) -> Result<bool> {
        match RUNTIME.block_on(self.c.put_opts(&self.at(name), PutPayload::from(data.to_vec()), PutOptions { mode: PutMode::Create, ..Default::default() })) {
            Ok(_) => Ok(true),
            Err(object_store::Error::AlreadyExists { .. } | object_store::Error::Precondition { .. }) => Ok(false),
            Err(e) => Err(net(e).at(name)),
        }
    }
    fn get(&self, name: &str) -> Result<Vec<u8>> {
        RUNTIME.block_on(async { self.c.get(&self.at(name)).await?.bytes().await }).map(|b| b.to_vec()).map_err(|e| net(e).at(name))
    }
    fn get_range(&self, name: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        let b = RUNTIME.block_on(self.c.get_range(&self.at(name), offset..offset + len as u64)).map_err(|e| net(e).at(name))?;
        if b.len() != len {
            return Err(Error::corrupt(format!("{name} is cut short")));
        }
        Ok(b.to_vec())
    }
    fn list(&self, prefix: &str) -> Result<Vec<(String, u64)>> {
        use futures_util::TryStreamExt;
        let base = self.at(prefix.trim_end_matches('/'));
        let all: Vec<_> = RUNTIME.block_on(self.c.list(if base.as_ref().is_empty() { None } else { Some(&base) }).try_collect()).map_err(net)?;
        let cut = self.b.prefix.trim_matches('/');
        let mut v: Vec<(String, u64)> = all.into_iter().map(|o| (o.location.as_ref().strip_prefix(cut).unwrap_or("").trim_start_matches('/').to_string(), o.size)).filter(|(n, _)| iterum_format::store::valid_name(n)).collect();
        v.sort();
        Ok(v)
    }
    fn delete(&self, name: &str) -> Result<()> {
        match RUNTIME.block_on(self.c.delete(&self.at(name))) {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(net(e).at(name)),
        }
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        format!("{}/{}", self.b.bucket, self.b.prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iterum_format::crypto::Kdf;

    #[test]
    fn a_drive_with_another_letter_is_found_again() {
        let d = tempfile::tempdir().unwrap();
        let mut m = Machine::made_up(d.path(), "sam");
        let at = m.volumes[1].mount.join("Backups");
        let r = Repo::init(Arc::new(LocalDir::new(&at)), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0;
        // In the test the drive root is a temporary folder, so the path is built the same way `X:\…` is.
        let p = Place { id: "x".into(), name: "Stick".into(), at: Where::Folder { path: r"Q:\Backups".into() }, repo: r.id(), volume: m.volumes[1].volume.identity(), cloud: String::new(), last_backup: 0, last_verified: 0, last_good: false, seen: vec![], remembered: false, imported: false, add_only: false };
        assert_eq!(locate(&m, &p), Some(at.clone()));
        assert_eq!(locate(&m, &Place { repo: "00".into(), ..p.clone() }), None, "another backup in the same folder is not it");
        m.volumes.pop();
        assert_eq!(open_store(&Db::open(&d.path().join("x.db")).unwrap(), &m, &p).err().unwrap().code, Code::VolumeLocked);
    }

    #[test]
    fn a_place_that_only_adds_takes_backup_after_backup() {
        let d = tempfile::tempdir().unwrap();
        let s: Arc<dyn Storage> = Arc::new(AddOnly(Arc::new(LocalDir::new(d.path().join("b")))));
        let r = Arc::new(Repo::init(s.clone(), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
        for _ in 0..3 {
            let g = r.write_lock("me").unwrap();
            assert_eq!(r.write_lock("other").err().unwrap().code, Code::FileInUse);
            drop(g);
        }
        s.put("packs/aa/aabb", b"x").unwrap();
        assert_eq!(s.delete("packs/aa/aabb").unwrap_err().code, Code::PolicyBlocked);
        assert_eq!(s.get("packs/aa/aabb").unwrap(), b"x");
    }

    #[test]
    fn keys_are_sealed_for_this_account() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("x.db")).unwrap();
        keep_secret(&db, "a", "Planted-Storage-Key").unwrap();
        assert_eq!(secret(&db, "a").unwrap(), "Planted-Storage-Key");
        assert!(!db.get::<String>("secret:a").unwrap().unwrap().contains(&crypto::hex(b"Planted")));
        let k = crypto::Key::random();
        keep_key(&db, "a", &k).unwrap();
        assert_eq!(kept_key(&db, "a").unwrap().unwrap().expose(), k.expose());
        forget(&db, "a").unwrap();
        assert!(kept_key(&db, "a").unwrap().is_none() && secret(&db, "a").is_err());
    }

    #[test]
    fn unencrypted_addresses_are_refused_outside_the_home_network() {
        let b = |e: &str| Bucket { endpoint: e.into(), bucket: "b".into(), key_id: "k".into(), ..Default::default() };
        assert!(S3::new(&b("http://storage.example.com"), "s", false).is_err());
        assert!(S3::new(&b("http://192.168.1.4:9000"), "s", false).is_ok() && S3::new(&b("https://storage.example.com"), "s", true).is_ok());
        let m = Machine::default();
        assert_eq!((cloud_of(&m, Path::new(r"C:\Users\sam\OneDrive - Work\B")), cloud_of(&m, Path::new(r"G:\My Drive\B")), cloud_of(&m, Path::new(r"D:\Megabackups"))), ("OneDrive".into(), "Google Drive".into(), String::new()));
    }
}
