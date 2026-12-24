//! Notes and personal vault. One sealed file with its own password and recovery key.
//! Backups carry it as it is, so opening a backup never opens the vault.

use crate::crypto::{self, Kdf, Key, Kind};
use crate::keys::{Lock, RecoveryKey};
use crate::{Code, Error, Result, now};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const START: &[u8; 8] = b"PCBKVLT1";
/// Small documents only. Larger files belong in the backup itself.
pub const MAX_FILE: usize = 10 * 1024 * 1024;

/// Text that is wiped from memory when dropped and never shows up in a log.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(Zeroizing<String>);
impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Self(Zeroizing::new(s.into()))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(hidden)")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Login,
    RecoveryCodes,
    Code,
    Wifi,
    Licence,
    Card,
    Contact,
    File,
    SetupNote,
    Checklist,
    #[default]
    Note,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    #[default]
    Text,
    Hidden,
    Number,
    Date,
    Link,
    Email,
    Phone,
    YesNo,
    List,
    File,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(default)]
    pub kind: FieldKind,
    /// For a file, its bytes as Base64.
    pub value: Secret,
}

/// What an entry said at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub rev: String,
    pub time: i64,
    pub title: String,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub kind: EntryKind,
    #[serde(flatten)]
    pub now: Version,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favourite: bool,
    #[serde(default)]
    pub colour: String,
    /// The app, project or drive a note belongs to.
    #[serde(default)]
    pub about: String,
    pub created: i64,
    /// Older wordings, newest first.
    #[serde(default)]
    pub before: Vec<Version>,
}

impl Entry {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.now.fields.iter().find(|f| f.name.eq_ignore_ascii_case(name)).map(|f| f.value.expose())
    }
    fn knows(&self, rev: &str) -> bool {
        self.now.rev == rev || self.before.iter().any(|v| v.rev == rev)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    pub entries: Vec<Entry>,
    /// Deleted entries, with every wording they had, so an old copy does not bring them back.
    #[serde(default)]
    pub deleted: BTreeMap<String, Vec<String>>,
    /// The person's own field combinations, by name.
    #[serde(default)]
    pub templates: BTreeMap<String, Vec<Field>>,
}

fn new_id() -> String {
    crypto::hex(&crypto::random::<16>())
}

impl Contents {
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }
    /// Adds or changes. The old wording is kept. Returns the id.
    pub fn save(&mut self, mut e: Entry) -> String {
        e.now.time = now();
        e.now.rev = new_id();
        match self.entries.iter_mut().find(|o| o.id == e.id && !e.id.is_empty()) {
            Some(old) => {
                let same = old.now.title == e.now.title && old.now.fields == e.now.fields;
                e.created = old.created;
                e.before = std::mem::take(&mut old.before);
                if same {
                    e.now = old.now.clone();
                } else {
                    e.before.insert(0, old.now.clone());
                    e.before.truncate(50);
                }
                *old = e;
                old.id.clone()
            }
            None => {
                e.id = new_id();
                e.created = e.now.time;
                e.before.clear();
                self.entries.push(e);
                self.entries.last().expect("just added").id.clone()
            }
        }
    }
    /// Goes back to an older wording. The current one becomes history.
    pub fn revert(&mut self, id: &str, rev: &str) -> Result<()> {
        let e = self.entries.iter_mut().find(|e| e.id == id).ok_or_else(|| Error::new(Code::NeverSeen, "that entry no longer exists"))?;
        let old = e.before.iter().find(|v| v.rev == rev).cloned().ok_or_else(|| Error::new(Code::NeverSeen, "that older version no longer exists"))?;
        let next = Entry { now: old, ..e.clone() };
        self.save(next);
        Ok(())
    }
    pub fn delete(&mut self, id: &str) {
        if let Some(i) = self.entries.iter().position(|e| e.id == id) {
            let e = self.entries.remove(i);
            self.deleted.insert(e.id, std::iter::once(e.now.rev).chain(e.before.into_iter().map(|v| v.rev)).collect());
        }
    }

    /// Joins the vault of another PC into this one. When both changed the same entry, both stay.
    /// Returns the ids of the second copies.
    pub fn merge(&mut self, other: Contents) -> Vec<String> {
        let mut twins = Vec::new();
        for (id, revs) in other.deleted {
            // Gone there. It goes here too, unless it was changed here since.
            if let Some(e) = self.get(&id) {
                if revs.contains(&e.now.rev) {
                    self.delete(&id);
                }
            } else {
                self.deleted.entry(id).or_default().extend(revs);
            }
        }
        for theirs in other.entries {
            if self.deleted.get(&theirs.id).is_some_and(|revs| revs.contains(&theirs.now.rev)) {
                continue;
            }
            match self.entries.iter_mut().find(|e| e.id == theirs.id) {
                None => {
                    self.deleted.remove(&theirs.id);
                    self.entries.push(theirs);
                }
                Some(mine) if mine.now.rev == theirs.now.rev || mine.knows(&theirs.now.rev) => {}
                Some(mine) if theirs.knows(&mine.now.rev) => *mine = theirs,
                Some(mine) if mine.now.title == theirs.now.title && mine.now.fields == theirs.now.fields => {}
                Some(_) => {
                    let mut twin = theirs;
                    twin.id = new_id();
                    twin.now.title += " (from the other PC)";
                    twins.push(twin.id.clone());
                    self.entries.push(twin);
                }
            }
        }
        for (name, t) in other.templates {
            self.templates.entry(name).or_insert(t);
        }
        twins
    }
}

/// The vault file. Knows how to open and save itself; holds nothing readable while locked.
pub struct Vault {
    path: PathBuf,
    lock: Lock,
}

/// An open vault. Dropping it locks it again.
pub struct Opened {
    key: Key,
    pub contents: Contents,
}

pub fn read_parts(data: &[u8]) -> Result<(Lock, &[u8])> {
    let short = || Error::corrupt("the vault file is cut short");
    if data.get(..8) != Some(START) {
        return Err(Error::corrupt("this is not a vault"));
    }
    let n = u32::from_le_bytes(data.get(8..12).ok_or_else(short)?.try_into().expect("4 bytes")) as usize;
    let lock: Lock = serde_json::from_slice(data.get(12..12 + n).ok_or_else(short)?)?;
    crypto::check_version(lock.format)?;
    Ok((lock, &data[12 + n..]))
}

fn seal(lock: &Lock, key: &Key, c: &Contents) -> Result<Vec<u8>> {
    let l = serde_json::to_vec(lock)?;
    // A fresh name for every save gives a fresh key for every save.
    let id = crypto::random();
    let plain = Zeroizing::new(serde_json::to_vec(c)?);
    let mut out = START.to_vec();
    out.extend((l.len() as u32).to_le_bytes());
    out.extend(l);
    out.extend(id);
    out.extend(crypto::seal_object(key, Kind::Vault, &id, &plain));
    Ok(out)
}

/// Opens vault bytes with a key that [`Lock`] gave out. Used for files and for copies in a backup.
pub fn unseal(body: &[u8], key: &Key) -> Result<Contents> {
    let (id, sealed) = body.split_at_checked(32).ok_or_else(|| Error::corrupt("the vault file is cut short"))?;
    let plain = Zeroizing::new(crypto::open_object(key, Kind::Vault, id.try_into().expect("32 bytes"), sealed)?);
    Ok(serde_json::from_slice(&plain)?)
}

impl Vault {
    pub fn create(path: &Path, password: &str, kdf: Kdf) -> Result<(Self, Opened, RecoveryKey)> {
        if path.exists() {
            return Err(Error::new(Code::PreexistingItem, "there is already a vault on this PC"));
        }
        let (lock, key, rk) = Lock::create(password, kdf)?;
        let v = Self { path: path.into(), lock };
        let o = Opened { key, contents: Contents::default() };
        v.save(&o)?;
        Ok((v, o, rk))
    }
    /// Reads only the open part at the start. `None` when there is no vault yet.
    pub fn load(path: &Path) -> Result<Option<Self>> {
        match std::fs::read(path) {
            Ok(b) => Ok(Some(Self { path: path.into(), lock: read_parts(&b)?.0 })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn lock(&self) -> &Lock {
        &self.lock
    }
    pub fn bytes(&self) -> Result<Vec<u8>> {
        Ok(std::fs::read(&self.path)?)
    }
    pub fn open(&self, password: &str) -> Result<Opened> {
        let key = self.lock.open(password).map_err(|e| if e.code == Code::AuthRequired { Error::new(e.code, "that password does not open the vault") } else { e })?;
        self.open_with_key(key)
    }
    pub fn open_with_recovery(&self, rk: &RecoveryKey) -> Result<Opened> {
        self.open_with_key(self.lock.open_with_recovery(rk)?)
    }
    pub fn open_with_key(&self, key: Key) -> Result<Opened> {
        let b = self.bytes()?;
        Ok(Opened { contents: unseal(read_parts(&b)?.1, &key)?, key })
    }
    /// Writes beside the old file, reads it back, then swaps. A crash leaves the old or the new vault.
    pub fn save(&self, o: &Opened) -> Result<()> {
        use std::io::Write;
        let data = seal(&self.lock, &o.key, &o.contents)?;
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = self.path.with_extension("part");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
        drop(f);
        let back = std::fs::read(&tmp)?;
        unseal(read_parts(&back)?.1, &o.key).map_err(|e| e.at("the vault could not be saved"))?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
    pub fn set_password(&mut self, o: &Opened, new: &str, kdf: Kdf) -> Result<()> {
        self.lock.set_passphrase(&o.key, new, kdf)?;
        self.save(o)
    }
    pub fn replace_recovery(&mut self, o: &Opened) -> Result<RecoveryKey> {
        let rk = self.lock.replace_recovery(&o.key);
        self.save(o)?;
        Ok(rk)
    }
}
impl Opened {
    pub fn key(&self) -> &Key {
        &self.key
    }
}
