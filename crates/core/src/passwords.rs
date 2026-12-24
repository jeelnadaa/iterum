//! Moving passwords between a Chromium browser and the vault. The browser only does this for the
//! person, so Iterum opens the page, waits for the file, seals it into the vault, reads it back and
//! deletes it. A file left by a crash is found at the next start.

use crate::db::Db;
use crate::extras::CHROMIUM;
use crate::hands::Hands;
use crate::items::count;
use crate::machine::{Hive, Machine, starts_with};
use crate::vault::{Service, Twin, read_csv};
use crate::{storage, win};
use iterum_format::vault::Vault;
use iterum_format::{Code, Error, Result, crypto, now};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Google's own limit for one file.
const PER_FILE: usize = 3000;
const KEY: &str = "password-work";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub id: String,
    /// `take` (browser → vault) or `give` (vault → browser).
    pub way: String,
    pub browser: String,
    /// “Google Chrome, Work”
    pub name: String,
    pub profile: String,
    pub exe: PathBuf,
    /// Typed into the address bar when the browser does not open it by itself.
    pub page: String,
    /// Private folder for the file.
    pub folder: PathBuf,
    pub started: i64,
    pub files: Vec<PathBuf>,
    pub entries: u64,
    /// What the browser cannot take over.
    pub left: Vec<String>,
}

/// Where the browser's program is.
pub fn program(m: &Machine, browser: &str) -> Result<PathBuf> {
    let b = CHROMIUM.iter().find(|b| b.0 == browser).ok_or_else(|| Error::new(Code::ToolUnrecognised, "Iterum does not know this browser"))?;
    let path = format!(r"Microsoft\Windows\CurrentVersion\App Paths\{}", b.5);
    [(Hive::User, format!(r"Software\{path}")), (Hive::Software, path.clone()), (Hive::Software32, path)]
        .into_iter()
        .filter_map(|(h, p)| Some(PathBuf::from(m.key(h, &p)?.get_value::<String, _>("").ok()?.trim_matches('"'))))
        .find(|p| p.is_file())
        .ok_or_else(|| Error::new(Code::NeverSeen, format!("{} is not installed here", b.1)))
}

pub fn list(db: &Db) -> Result<Vec<Work>> {
    Ok(db.get(KEY)?.unwrap_or_default())
}
fn keep(db: &Db, w: &Work) -> Result<()> {
    let mut all: Vec<Work> = list(db)?.into_iter().filter(|x| x.id != w.id).collect();
    all.push(w.clone());
    db.set(KEY, &all)
}
fn get(db: &Db, id: &str) -> Result<Work> {
    list(db)?.into_iter().find(|w| w.id == id).ok_or_else(|| Error::new(Code::NeverSeen, "that export is over already"))
}

/// Only this account can open it, and Windows does not index it.
fn private_folder(m: &Machine, data: &Path) -> Result<PathBuf> {
    let p = data.join("drop").join(crypto::hex(&crypto::random::<6>()));
    std::fs::create_dir_all(&p)?;
    if let Some(sid) = win::my_sid() {
        win::set_security(&p, &format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)"))?;
    }
    win::set_attributes(&p, 0x2000)?;
    let cloud = storage::cloud_of(m, &p);
    if !cloud.is_empty() {
        let _ = std::fs::remove_dir_all(&p);
        return Err(Error::new(Code::PolicyBlocked, format!("Iterum’s folder is copied to {cloud}, so passwords are not written there")));
    }
    Ok(p)
}

pub struct Desk<'a> {
    pub m: &'a Machine,
    pub db: &'a Db,
    pub data: &'a Path,
    pub vault: &'a Service,
    pub hands: &'a dyn Hands,
}
impl Desk<'_> {
    fn work(&self, way: &str, browser: &str, profile: &str, name: &str) -> Result<Work> {
        let b = CHROMIUM.iter().find(|b| b.0 == browser).ok_or_else(|| Error::new(Code::ToolUnrecognised, "Iterum does not know this browser"))?;
        if profile.contains(['"', '\\', '/']) || profile.starts_with('-') {
            return Err(Error::new(Code::PolicyBlocked, "that is not the name of a browser profile"));
        }
        let exe = program(self.m, browser)?;
        Ok(Work { id: crypto::hex(&crypto::random::<6>()), way: way.into(), browser: browser.into(), name: if name.is_empty() { b.1.into() } else { name.into() }, profile: profile.into(), exe, page: b.6.into(), folder: private_folder(self.m, self.data)?, started: now(), ..Default::default() })
    }

    /// Opens the browser at its password page. Some versions ignore the address, so it is also shown.
    pub fn show_page(&self, id: &str) -> Result<()> {
        let w = get(self.db, id)?;
        let args = [format!("--profile-directory={}", w.profile), w.page.clone()];
        let args = if w.profile.is_empty() { &args[1..] } else { &args[..] };
        self.hands.run(&w.exe.display().to_string(), args, None, Duration::from_secs(10)).map(|_| ()).or_else(|e| if e.message.contains("time") { Ok(()) } else { Err(e) })
    }

    pub fn begin_take(&self, browser: &str, profile: &str, name: &str) -> Result<Work> {
        self.vault.key()?;
        let w = self.work("take", browser, profile, name)?;
        keep(self.db, &w)?;
        Ok(w)
    }

    /// Looks for the exported file: in the private folder, and in Downloads for as long as this lasts.
    pub fn found(&self, id: &str) -> Result<Vec<Seen>> {
        let w = get(self.db, id)?;
        let mut out = vec![];
        let downloads = self.m.folder("downloads").map(Path::to_path_buf);
        for (dir, own) in [(Some(w.folder.clone()), true), (downloads, false)].into_iter().filter_map(|(d, o)| Some((d?, o))) {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                let new = e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0 && m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|t| t.as_secs() as i64 >= w.started - 2));
                if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("csv")) || (!own && !new) {
                    continue;
                }
                // Still being written, or something else: it is looked at again in a moment.
                let Ok(rows) = std::fs::read(&p).map_err(Into::into).and_then(|b| read_csv(&zeroize::Zeroizing::new(b))) else { continue };
                out.push(Seen { count: rows.entries.len() as u64, skipped: rows.skipped.len() as u64, private: own, cloud: storage::cloud_of(self.m, &p), path: p });
            }
        }
        Ok(out)
    }

    /// Seals the file into the vault, reads it back from the disk, and only then deletes it.
    pub fn take(&self, id: &str, file: &Path) -> Result<Taken> {
        let w = get(self.db, id)?;
        let allowed = starts_with(file, &w.folder) || self.m.folder("downloads").is_some_and(|d| starts_with(file, d));
        if !allowed {
            return Err(Error::new(Code::PolicyBlocked, "that file is not part of this export"));
        }
        let r = self.import(file, &w.name, true)?;
        self.end(id)?;
        self.db.note("passwords", &format!("took {} from {}", count(r.new + r.differs, "entry", "entries"), w.browser), false);
        Ok(r)
    }
    /// The same for a file the person picked, such as the export of a password manager. That one
    /// is theirs, so it stays unless `delete` is asked for.
    pub fn import(&self, file: &Path, folder: &str, delete: bool) -> Result<Taken> {
        let bytes = zeroize::Zeroizing::new(std::fs::read(file)?);
        let mut x = read_csv(&bytes)?;
        let twins = self.vault.compare(&x.entries)?;
        let mut t = Taken { found: x.entries.len() as u64, skipped: x.skipped.iter().map(|(n, w)| format!("Line {n}: {w}")).collect(), ..Default::default() };
        let mut n = twins.iter();
        x.entries.retain_mut(|e| {
            if e.folder.is_empty() {
                e.folder = folder.into();
            }
            match n.next() {
                Some(Twin::Same) => {
                    t.same += 1;
                    false
                }
                Some(Twin::Differs) => {
                    t.differs += 1;
                    true
                }
                _ => {
                    t.new += 1;
                    true
                }
            }
        });
        let want: Vec<(String, String)> = x.entries.iter().map(|e| (e.field("Username").unwrap_or("").to_string(), e.field("Password").unwrap_or("").to_string())).collect();
        self.vault.add_all(self.db, x.entries)?;
        // From the file on the disk, not from memory.
        let disk = Vault::load(self.vault.path())?.ok_or_else(|| Error::new(Code::VerifyFailed, "the vault file is gone"))?.open_with_key(self.vault.key()?)?;
        let have: HashSet<(String, String)> = disk.contents.entries.iter().map(|e| (e.field("Username").unwrap_or("").to_string(), e.field("Password").unwrap_or("").to_string())).collect();
        if want.iter().any(|x| !have.contains(x)) {
            return Err(Error::new(Code::VerifyFailed, "not every password arrived in the vault, so the file was kept"));
        }
        t.cloud = storage::cloud_of(self.m, file);
        if delete {
            match shred(file) {
                Ok(()) => t.deleted = true,
                Err(e) => t.left = Some(format!("{}: {}", file.display(), e.message)),
            }
        }
        Ok(t)
    }

    /// Writes files a browser can import. The vault must have been unlocked afresh.
    pub fn begin_give(&self, browser: &str, profile: &str, name: &str, ids: Option<&HashSet<String>>) -> Result<Work> {
        let (files, left) = self.vault.browser_csv(ids, PER_FILE)?;
        if files.is_empty() {
            return Err(Error::new(Code::NeverSeen, "there is no entry with a website and a password"));
        }
        let mut w = self.work("give", browser, profile, name)?;
        w.left = left;
        // Written down before the first secret is on the disk, so a crash cannot leave it unnoticed.
        keep(self.db, &w)?;
        for (n, f) in files.iter().enumerate() {
            let p = w.folder.join(format!("passwords-{}-of-{}.csv", n + 1, files.len()));
            let mut o = std::fs::File::create_new(&p)?;
            o.write_all(f)?;
            o.sync_all()?;
            w.entries += read_csv(f)?.entries.len() as u64;
            w.files.push(p);
        }
        keep(self.db, &w)?;
        Ok(w)
    }
    /// Deletes the files and the folder, whatever happened to the import.
    pub fn end(&self, id: &str) -> Result<()> {
        let w = get(self.db, id)?;
        clear(&w.folder)?;
        let all: Vec<Work> = list(self.db)?.into_iter().filter(|x| x.id != id).collect();
        self.db.set(KEY, &all)
    }
}

/// An exported file that is waiting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub path: PathBuf,
    pub count: u64,
    pub skipped: u64,
    /// In Iterum's own folder. Elsewhere the person is asked before it is used.
    pub private: bool,
    pub cloud: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Taken {
    pub found: u64,
    pub new: u64,
    pub same: u64,
    /// The same account with another password. Both are kept.
    pub differs: u64,
    pub skipped: Vec<String>,
    pub deleted: bool,
    /// The file could not be deleted.
    pub left: Option<String>,
    /// It was in a folder that is copied online, where a copy may remain.
    pub cloud: String,
}

/// Overwrites and deletes, past the Recycle Bin. On an SSD the old data can still exist for a while.
pub fn shred(p: &Path) -> Result<()> {
    let n = std::fs::metadata(p)?.len();
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(p) {
        let zeros = vec![0u8; 64 * 1024];
        let mut left = n;
        while left > 0 {
            let k = left.min(zeros.len() as u64) as usize;
            f.write_all(&zeros[..k])?;
            left -= k as u64;
        }
        f.sync_all()?;
    }
    std::fs::remove_file(p).map_err(|e| Error::from(e).at(p.display()))
}
fn clear(folder: &Path) -> Result<()> {
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        shred(&e.path())?;
    }
    if folder.exists() {
        std::fs::remove_dir(folder)?;
    }
    Ok(())
}

/// Files with passwords that a crash left behind.
pub fn left_behind(db: &Db, data: &Path) -> Result<Vec<PathBuf>> {
    let mut out = vec![];
    for d in std::fs::read_dir(data.join("drop")).into_iter().flatten().flatten() {
        let files: Vec<PathBuf> = std::fs::read_dir(d.path()).into_iter().flatten().flatten().map(|e| e.path()).collect();
        if files.is_empty() && !list(db)?.iter().any(|w| w.folder == d.path()) {
            let _ = std::fs::remove_dir(d.path());
        }
        out.extend(files);
    }
    Ok(out)
}
/// Files written for a browser are only copies of the vault, so they simply go. An export *from* a
/// browser may be the only copy; the person decides about that one.
pub fn tidy(db: &Db) -> Result<usize> {
    let (give, take): (Vec<Work>, Vec<Work>) = list(db)?.into_iter().partition(|w| w.way == "give");
    let mut n = 0;
    for w in &give {
        n += std::fs::read_dir(&w.folder).map(|d| d.count()).unwrap_or(0);
        clear(&w.folder)?;
    }
    db.set(KEY, &take)?;
    Ok(n)
}
