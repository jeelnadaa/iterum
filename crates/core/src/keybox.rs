//! Keys on their way into the vault and back to where they belong. Only on the person's word.

use crate::items::Item;
use crate::keys::{self, Files, Key, Kept, Sort, Weight};
use crate::machine::{Machine, starts_with};
use crate::quarantine::Quarantine;
use crate::vault::{self, Service};
use crate::{certs, db::Db, guard, win};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use iterum_format::vault::{Contents, Entry, EntryKind, Field, FieldKind, Secret, Version};
use iterum_format::{Code, Error, Result, crypto, safe};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use zeroize::Zeroizing;

const WHAT: &str = "What it is";
const USED: &str = "Used for";
const PRINT: &str = "Fingerprint";
const FROM: &str = "From the PC";
const PLACE: &str = "Belongs in";
const PASS: &str = "Password of the file";

pub struct Keybox<'a> {
    pub m: &'a Machine,
    pub db: &'a Db,
    pub data: &'a Path,
    pub vault: &'a Service,
}

/// How a key in the vault compares with this PC.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Back {
    pub entry: String,
    pub key: String,
    pub title: String,
    pub what: String,
    pub sort: Sort,
    pub weight: Weight,
    pub from: String,
    pub print: String,
    /// Where it goes on this PC. Empty when that place doesn't exist here.
    pub to: PathBuf,
    pub files: Vec<String>,
    /// `missing`, `here` or `differs`.
    pub state: String,
    /// Files with this name but other content on this PC.
    pub differs: Vec<String>,
    pub notes: Vec<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Nothing that is there is touched; the answer names what differs.
    #[default]
    Ask,
    /// What is there moves to the quarantine first.
    Replace,
    /// The one from the vault gets the name of its old PC.
    Both,
}

fn text(name: &str, v: impl Into<String>) -> Field {
    Field { name: name.into(), kind: FieldKind::Text, value: Secret::new(v) }
}
/// `key|<id>|<sort>|<weight>|<place>`. Old versions of Iterum show it as an entry with files.
fn about(e: &Entry) -> Option<(String, Sort, Weight, String)> {
    let mut p = e.about.strip_prefix("key|")?.splitn(4, '|');
    let word = |s: &str| serde_json::Value::String(s.into());
    let (id, sort, weight, place) = (p.next()?, p.next()?, p.next()?, p.next()?);
    Some((id.into(), serde_json::from_value(word(sort)).ok()?, serde_json::from_value(word(weight)).ok()?, place.into()))
}
fn files_of(e: &Entry) -> Result<Files> {
    e.now.fields.iter().filter(|f| f.kind == FieldKind::File).map(|f| Ok((f.name.clone(), Zeroizing::new(B64.decode(f.value.expose()).map_err(|_| Error::corrupt("a file in the vault is not readable"))?)))).collect()
}
fn is_cert(id: &str) -> bool {
    id.starts_with("key:cert-")
}
fn sum_in(e: &Entry, id: &str, sort: Sort) -> Option<String> {
    if is_cert(id) { e.field(PRINT).map(Into::into) } else { Some(keys::sum_of(sort, &files_of(e).ok()?)) }
}

/// Which keys the vault holds, for a time when it is locked.
pub fn kept(vault: &Service, db: &Db) -> Result<Kept> {
    if !vault.is_open() {
        return Ok(db.get("keys_kept")?.unwrap_or_default());
    }
    let k = vault.read(|c| {
        let mut k = Kept::new();
        for e in &c.entries {
            if let Some((id, sort, ..)) = about(e)
                && let Some(s) = sum_in(e, &id, sort)
            {
                k.entry(id).or_default().push(s);
            }
        }
        k
    })?;
    db.set("keys_kept", &k)?;
    Ok(k)
}

fn entry(m: &Machine, i: &Item, k: &Key) -> Result<Entry> {
    let mut f = vec![text(WHAT, &k.what)];
    if !k.uses.is_empty() {
        f.push(text(USED, k.uses.join(", ")));
    }
    if !k.print.is_empty() {
        f.push(text(PRINT, &k.print));
    }
    f.push(text(FROM, &m.computer));
    let place = if k.thumb.is_empty() {
        f.push(text(PLACE, k.root.display().to_string()));
        for (n, b) in keys::read(k)? {
            f.push(Field { name: n, kind: FieldKind::File, value: Secret::new(B64.encode(&*b)) });
        }
        keys::place_of(m, &k.root)
    } else {
        if !k.stuck.is_empty() {
            return Err(Error::new(Code::HardwareBound, k.stuck.clone()));
        }
        let pass = vault::generate(24, false);
        let pfx = certs::export(&k.thumb, &pass)?;
        f.push(text(PLACE, "Windows, under Certificates, Personal"));
        f.push(Field { name: format!("{}.pfx", safe::safe_name(&i.name)), kind: FieldKind::File, value: Secret::new(B64.encode(&*pfx)) });
        f.push(Field { name: PASS.into(), kind: FieldKind::Hidden, value: Secret::new(pass.to_string()) });
        String::new()
    };
    let word = |v: serde_json::Value| v.as_str().unwrap_or("").to_string();
    Ok(Entry {
        kind: EntryKind::File,
        now: Version { title: i.name.clone(), fields: f, ..Default::default() },
        folder: "Keys".into(),
        tags: vec!["key".into()],
        about: format!("key|{}|{}|{}|{place}", i.id, word(serde_json::to_value(k.sort)?), word(serde_json::to_value(k.weight)?)),
        ..Default::default()
    })
}

/// Adds a key, or brings the entry of the same PC up to date. Its old content stays in its history.
fn add(c: &mut Contents, mut e: Entry) {
    let (id, from) = (about(&e).map(|a| a.0), e.field(FROM).map(str::to_string));
    if let Some(old) = c.entries.iter().find(|o| about(o).map(|a| a.0) == id && o.field(FROM).map(str::to_string) == from) {
        // Whatever the person added by hand stays.
        let mine: Vec<Field> = old.now.fields.iter().filter(|f| f.kind != FieldKind::File && ![WHAT, USED, PRINT, FROM, PLACE, PASS].contains(&f.name.as_str())).cloned().collect();
        e.now.fields.extend(mine);
        e = Entry { id: old.id.clone(), folder: old.folder.clone(), tags: old.tags.clone(), favourite: old.favourite, colour: old.colour.clone(), now: Version { title: old.now.title.clone(), ..e.now }, ..e };
    }
    c.save(e);
}

/// Allowed for this account, Windows and administrators. SSH refuses keys that others can read.
fn only_me() -> Option<String> {
    win::my_sid().map(|s| format!("D:P(A;;FA;;;{s})(A;;FA;;;SY)(A;;FA;;;BA)"))
}
fn is_public(n: &str) -> bool {
    let l = n.to_lowercase();
    [".pub", ".crt", ".cer", "known_hosts", "allowed_signers", "-cert.pem"].iter().any(|x| l.ends_with(x))
}
/// Lists that can be joined line by line.
fn is_list(n: &str) -> bool {
    matches!(n, "known_hosts" | "authorized_keys" | "allowed_signers")
}
/// Writes next to the place first, closed to others before anything is in it, and then moves it there.
fn write(to: &Path, b: &[u8], private: bool) -> Result<()> {
    let e = |e: std::io::Error| Error::from(e).at(to.display());
    let dir = to.parent().unwrap_or(to);
    fs::create_dir_all(win::verbatim(dir)).map_err(e)?;
    let tmp = dir.join(format!(".iterum-{}", crypto::hex(&crypto::random::<6>())));
    let r = (|| {
        let mut f = fs::File::create_new(win::verbatim(&tmp)).map_err(e)?;
        if private && let Some(s) = only_me() {
            // Sticks and network drives have no permissions to set.
            let _ = win::set_security(&tmp, &s);
        }
        std::io::Write::write_all(&mut f, b).and_then(|()| f.sync_all()).map_err(e)?;
        drop(f);
        if fs::symlink_metadata(win::verbatim(to)).is_ok() {
            return Err(Error::new(Code::ModifiedSince, format!("{} appeared in the meantime", to.display())));
        }
        fs::rename(win::verbatim(&tmp), win::verbatim(to)).map_err(e)
    })();
    if r.is_err() {
        let _ = fs::remove_file(win::verbatim(&tmp));
    }
    r
}
fn lines(b: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(b).lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect()
}
fn equal(name: &str, here: &[u8], kept: &[u8]) -> bool {
    here == kept || (is_list(name) && {
        let h = lines(here);
        lines(kept).iter().all(|l| h.contains(l))
    })
}
/// `id_work.pub` of OLD-PC becomes `id_work-old-pc.pub`, so that both halves still fit together.
fn beside(rel: &str, from: &str) -> String {
    let tail = crate::items::slug(if from.is_empty() { "old" } else { from });
    let (dir, n) = rel.rsplit_once('/').map_or((String::new(), rel), |(d, n)| (format!("{d}/"), n));
    match n.rsplit_once('.').filter(|x| !x.0.is_empty()) {
        Some((s, x)) => format!("{dir}{s}-{tail}.{x}"),
        None => format!("{dir}{n}-{tail}"),
    }
}

impl Keybox<'_> {
    /// Puts these into the vault. One that can't be read doesn't hold up the others.
    pub fn keep(&self, items: &[&Item]) -> Result<Vec<(String, Option<Error>)>> {
        // Before anything is read: a locked vault takes nothing.
        self.vault.read(|_| ())?;
        let (mut good, mut out) = (vec![], vec![]);
        for i in items {
            let Some(k) = keys::of(i) else { continue };
            match entry(self.m, i, &k) {
                Ok(e) => {
                    good.push(e);
                    out.push((i.id.clone(), None));
                }
                Err(e) => out.push((i.id.clone(), Some(e))),
            }
        }
        let n = good.len();
        if n > 0 {
            self.vault.change(self.db, |c| {
                good.into_iter().for_each(|e| add(c, e));
                Ok(())
            })?;
            self.db.note("keys", &format!("{} put into the vault", crate::items::count(n as u64, "key was", "keys were")), false);
        }
        kept(self.vault, self.db)?;
        Ok(out)
    }

    /// Where a key goes on this PC. What the vault says is checked like everything from a backup.
    fn place(&self, place: &str) -> Result<PathBuf> {
        let p = match place.split_once('|') {
            Some((n, rel)) => {
                for c in rel.split(['\\', '/']).filter(|c| !c.is_empty()) {
                    safe::check_name(c)?;
                }
                self.m.folder(n).ok_or_else(|| Error::new(Code::DestinationAmbiguous, "its old folder doesn’t exist on this PC. Choose one"))?.join(rel)
            }
            None => PathBuf::from(place),
        };
        self.may(&p)?;
        Ok(p)
    }
    fn may(&self, p: &Path) -> Result<()> {
        if !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) || self.m.drive_of(p).is_none() {
            return Err(Error::new(Code::DestinationAmbiguous, "its old folder doesn’t exist on this PC. Choose one"));
        }
        if ["windows", "program_files", "program_files_x86", "program_data", "startup", "common_startup", "start_menu", "common_start_menu"].iter().any(|n| self.m.folder(n).is_some_and(|f| starts_with(p, f))) {
            return Err(Error::new(Code::PolicyBlocked, "keys don’t belong into folders of Windows or programs. Choose another"));
        }
        Ok(())
    }

    fn compare(&self, e: &Entry) -> Option<Back> {
        let (id, sort, weight, place) = about(e)?;
        let get = |n: &str| e.field(n).unwrap_or("").to_string();
        let mut b = Back { entry: e.id.clone(), title: e.now.title.clone(), what: get(WHAT), from: get(FROM), print: get(PRINT), sort, weight, files: e.now.fields.iter().filter(|f| f.kind == FieldKind::File).map(|f| f.name.clone()).collect(), key: id, state: "missing".into(), ..Default::default() };
        if is_cert(&b.key) {
            if self.m.live && certs::is_here(&b.print) {
                b.state = "here".into();
            }
            return Some(b);
        }
        match self.place(&place) {
            Ok(p) => b.to = p,
            Err(e) => {
                b.notes.push(e.message);
                return Some(b);
            }
        }
        let (mut same, mut there) = (0, 0);
        let files = files_of(e).ok()?;
        for (n, kept) in &files {
            let Ok(here) = fs::read(win::verbatim(&keys::full(&b.to, n))).map(Zeroizing::new) else { continue };
            there += 1;
            // The name of a GPG key file comes from the key, so the same name is the same key.
            if equal(n, &here, kept) || (sort == Sort::Gpg && n.starts_with("private-keys")) {
                same += 1;
            } else if sort != Sort::Gpg {
                b.differs.push(n.clone());
            }
        }
        let gpg = sort == Sort::Gpg && files.iter().filter(|f| f.0.starts_with("private-keys")).all(|f| keys::full(&b.to, &f.0).is_file());
        b.state = if gpg || (same == files.len() && there > 0) { "here" } else if !b.differs.is_empty() { "differs" } else { "missing" }.into();
        Some(b)
    }
    /// Every key in the vault, and whether this PC has it.
    pub fn list(&self) -> Result<Vec<Back>> {
        let mut v = self.vault.read(|c| c.entries.iter().filter_map(|e| self.compare(e)).collect::<Vec<_>>())?;
        v.sort_by_key(|a| (a.weight, a.sort, a.title.to_lowercase()));
        Ok(v)
    }

    /// Puts one key back. Nothing that is there is overwritten without `how` saying so.
    pub fn put_back(&self, id: &str, to: Option<&Path>, how: How) -> Result<Back> {
        let e = self.vault.read(|c| c.get(id).cloned())?.ok_or_else(|| Error::new(Code::NeverSeen, "that entry is no longer in the vault"))?;
        let mut b = self.compare(&e).ok_or_else(|| Error::new(Code::FormatUnsupported, "that entry is not a key Iterum put there"))?;
        let files = files_of(&e)?;
        if is_cert(&b.key) {
            if b.state == "here" {
                return Ok(b);
            }
            if !self.m.live {
                return Err(Error::new(Code::PolicyBlocked, "certificates can only go into the Windows that is running"));
            }
            let f = files.first().ok_or_else(|| Error::corrupt("this entry has lost its file"))?;
            let done = certs::import(&f.1, e.field(PASS).unwrap_or(""))?;
            if !done.iter().any(|t| t.eq_ignore_ascii_case(&b.print)) {
                return Err(Error::new(Code::VerifyFailed, "Windows took the file, but the certificate is not there"));
            }
            self.db.note("keys", &format!("the certificate {} was put back", b.title), false);
            b.state = "here".into();
            return Ok(b);
        }
        if let Some(t) = to {
            self.may(t)?;
            b.to = t.into();
        }
        if b.to.as_os_str().is_empty() {
            return Err(Error::new(Code::DestinationAmbiguous, b.notes.first().cloned().unwrap_or_else(|| "choose a folder for it".into())));
        }
        for (n, _) in &files {
            for c in n.split(['/', '\\']) {
                safe::check_name(c)?;
            }
            let ext = n.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase());
            if matches!(ext.as_str(), "exe" | "com" | "bat" | "cmd" | "ps1" | "psm1" | "lnk" | "url" | "js" | "jse" | "vbs" | "vbe" | "wsf" | "hta" | "scr" | "dll" | "msi" | "reg" | "cpl") {
                return Err(Error::new(Code::SecurityBlocked, format!("{n} is a program, not a key. Save it from the vault by hand if you trust it")));
            }
            guard::no_links_between(&b.to, &keys::full(&b.to, n))?;
        }
        (b.differs, b.notes) = (vec![], vec![]);
        if b.sort == Sort::Gpg {
            self.gpg(&b.to, &files, &mut b.notes)?;
        } else {
            // First a look at all of them, so that a question never leaves half of a key behind.
            let mut todo: Vec<(String, &Zeroizing<Vec<u8>>)> = vec![];
            for (n, kept) in &files {
                match fs::read(win::verbatim(&keys::full(&b.to, n))).map(Zeroizing::new) {
                    Ok(here) if equal(n, &here, kept) => {}
                    Ok(_) if !is_list(n) => {
                        b.differs.push(n.clone());
                        todo.push((n.clone(), kept));
                    }
                    Ok(_) => todo.push((n.clone(), kept)),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => todo.push((n.clone(), kept)),
                    Err(e) => return Err(Error::from(e).at(n)),
                }
            }
            if !b.differs.is_empty() && how == How::Ask {
                b.state = "differs".into();
                return Ok(b);
            }
            // When one half gets a new name, the other one has to follow it.
            let rename = !b.differs.is_empty() && how == How::Both;
            if rename {
                todo = files.iter().filter(|f| !is_list(&f.0)).map(|(n, k)| (beside(n, &b.from), k)).chain(todo.into_iter().filter(|t| is_list(&t.0))).collect();
            }
            let q = Quarantine { db: self.db, m: self.m, data: self.data };
            for (n, kept) in todo {
                let at = keys::full(&b.to, &n);
                let here = fs::read(win::verbatim(&at)).ok().map(Zeroizing::new);
                let joined = here.as_ref().filter(|_| is_list(&n)).map(|h| {
                    let have = lines(h);
                    let mut t = have.join("\n");
                    lines(kept).into_iter().filter(|l| !have.contains(l)).for_each(|l| {
                        t.push('\n');
                        t.push_str(&l);
                    });
                    Zeroizing::new((t.trim_start().to_string() + "\n").into_bytes())
                });
                if here.as_ref().is_some_and(|h| **h == **kept) {
                    continue;
                }
                if here.is_some() {
                    q.take(&at, "replaced by a key from your vault", None)?;
                }
                write(&at, joined.as_ref().unwrap_or(kept), !is_public(&n))?;
                if rename && !is_list(&n) && !is_public(&n) {
                    b.notes.push(format!("It is now called {n}, because there was another one with its name."));
                }
            }
        }
        self.db.note("keys", &format!("{} was put back into {}", b.title, b.to.display()), false);
        (b.state, b.differs) = ("here".into(), vec![]);
        Ok(b)
    }

    fn gpg(&self, home: &Path, files: &Files, notes: &mut Vec<String>) -> Result<()> {
        let used = ["pubring.kbx", "pubring.gpg", "public-keys.d/pubring.db"].iter().any(|f| keys::full(home, f).exists()) || keys::has_gpg_keys(home);
        if !used {
            fs::create_dir_all(win::verbatim(home))?;
            if let Some(s) = only_me() {
                // Whatever is made in it later is private as well.
                let _ = win::set_security(home, &s.replace("(A;;", "(A;OICI;"));
            }
        }
        for (n, b) in files.iter().filter(|f| !used || f.0.starts_with("private-keys") || f.0.starts_with("openpgp-revocs")) {
            let at = keys::full(home, n);
            if !at.exists() {
                write(&at, b, true)?;
            }
        }
        if !used {
            return Ok(());
        }
        // There is a GPG here already. The other half of each key and the trust in people join its own.
        let Some(gpg) = keys::gpg_program().filter(|_| self.m.live) else {
            notes.push("The secret keys are back. Install GnuPG and put them back once more, so their public halves come along.".into());
            return Ok(());
        };
        let tmp = self.data.join("staging").join(format!("gpg-{}", crypto::hex(&crypto::random::<4>())));
        fs::create_dir_all(&tmp)?;
        let r = (|| {
            if let Some(s) = only_me() {
                let _ = win::set_security(&tmp, &s.replace("(A;;", "(A;OICI;"));
            }
            for (n, b) in files.iter().filter(|f| !f.0.starts_with("private-keys")) {
                write(&keys::full(&tmp, n), b, true)?;
            }
            let path = |p: &Path| keys::gpg_path(&gpg, p);
            let run = |home: &Path, a: &[&str]| -> Result<String> {
                let h = path(home);
                let r = win::run(&gpg, &[&["--homedir", &h, "--batch", "--yes"], a].concat(), Duration::from_secs(60))?;
                if r.ok() { Ok(r.out.clone()) } else { Err(Error::new(Code::Unknown, format!("GnuPG said: {}", crate::admin::tail(&r.both())))) }
            };
            let (keys, trust) = (tmp.join("all.pgp"), tmp.join("trust.txt"));
            run(&tmp, &["--output", &path(&keys), "--export-options", "backup", "--export"])?;
            if keys.is_file() {
                run(home, &["--import-options", "restore", "--import", &path(&keys)])?;
            }
            fs::write(&trust, run(&tmp, &["--export-ownertrust"])?)?;
            run(home, &["--import-ownertrust", &path(&trust)]).map(|_| ())
        })();
        let _ = fs::remove_dir_all(&tmp);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::State;
    use crate::keys::tests::{ssh_key, update_key};
    use crate::walk::Found;
    use iterum_format::crypto::Kdf;
    use std::collections::BTreeMap;

    struct Pc {
        d: tempfile::TempDir,
        m: Machine,
        db: Db,
        vault: Service,
    }
    impl Pc {
        fn new(name: &str) -> Self {
            let d = tempfile::tempdir().unwrap();
            let mut m = Machine::made_up(&d.path().join("pc"), "sam");
            m.computer = name.into();
            let data = d.path().join("data");
            fs::create_dir_all(&data).unwrap();
            let vault = Service::new(&data);
            vault.create("four random words here", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap();
            Self { m, db: Db::open(&data.join("iterum.db")).unwrap(), vault, d }
        }
        fn put(&self, p: &str, b: impl AsRef<[u8]>) {
            let p = self.m.profile().join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b).unwrap();
        }
        fn read(&self, p: &str) -> String {
            fs::read_to_string(self.m.profile().join(p)).unwrap()
        }
        fn find(&self) -> Vec<Item> {
            let f = Found::default();
            let c = crate::backup::Control::default();
            crate::walk::Walk { m: &self.m, ctl: &c, skip: vec![], found: &f, tell: &|_, _| {} }.run(&self.d.path().join("pc/C")).unwrap();
            let p = f.projects.lock().unwrap().clone();
            // The quarantine lies on the same drive. A real scan leaves it out.
            keys::find(&self.m, &f, &p).0.into_iter().filter(|i| starts_with(&i.location, &self.m.profile())).collect()
        }
        fn hold<T>(&self, f: impl FnOnce(&Keybox) -> T) -> T {
            f(&Keybox { m: &self.m, db: &self.db, data: &self.d.path().join("data"), vault: &self.vault })
        }
        fn states(&self, l: &[Item], saved: bool) -> BTreeMap<String, State> {
            let s = keys::states(l, &kept(&self.vault, &self.db).unwrap(), saved, &Default::default());
            l.iter().map(|i| (i.name.clone(), s[&i.id])).collect()
        }
        fn to(&self, other: &Pc) {
            let b = self.vault.sealed().unwrap().unwrap();
            other.vault.bring_in(&other.db, &b, "four random words here").unwrap();
        }
    }

    #[test]
    fn keys_survive_a_new_pc_with_their_meaning_and_place() {
        let a = Pc::new("OLD-PC");
        let (ssh, public) = ssh_key("none", "ssh-ed25519");
        a.put(".ssh/work", &ssh);
        a.put(".ssh/work.pub", &public);
        a.put(".ssh/config", "Host build\n  HostName 192.0.2.1\n  IdentityFile ~/.ssh/work\nHost *\n  Compression yes\n");
        a.put(".ssh/known_hosts", "one\ntwo\n");
        let (update, up) = update_key(false);
        a.put("app keys/app.key", &update);
        a.put("app keys/app.key.pub", &up);
        a.put("app keys/password.txt", "made up");
        a.put("Documents/shop/package.json", "{}");
        a.put("Documents/shop/src-tauri/tauri.conf.json", format!(r#"{{"plugins":{{"updater":{{"pubkey":"{up}"}}}}}}"#));
        a.put("Documents/shop/tests/fixtures/x.pem", &ssh);
        a.put(".npmrc", "//registry.npmjs.org/:_authToken=made-up");
        a.put(".kube/config", "clusters: []");
        let l = a.find();
        let by = |n: &str| l.iter().find(|i| i.name.starts_with(n)).unwrap_or_else(|| panic!("{n} is missing from {:?}", l.iter().map(|i| &i.name).collect::<Vec<_>>()));
        let key = |n: &str| keys::of(by(n)).unwrap();
        assert_eq!(l.len(), 4, "{:?}", l.iter().map(|i| &i.name).collect::<Vec<_>>());
        assert_eq!((key("work").uses, key("work").files), (vec!["build".to_string()], vec!["work".to_string(), "work.pub".to_string()]));
        assert!(by("work").name.contains("sam@old-pc") && key("work").advice.iter().any(|a| a.contains("no password")));
        assert_eq!((key("app.key").uses, key("app.key").weight, key("app.key").files.len(), key("app.key").beside), (vec!["shop".to_string()], Weight::Never, 3, vec!["password.txt".to_string()]));
        assert_eq!(key("Sign-in for npm").weight, Weight::Easy);
        let everything = serde_json::to_string(&l).unwrap();
        assert!(!everything.contains("made-up") && !everything.contains(ssh.lines().nth(1).unwrap()) && !everything.contains(&update), "a scan holds no part of a key");

        assert!(a.states(&l, true).values().all(|s| *s == State::Nowhere));
        assert!(a.hold(|k| k.keep(&l.iter().collect::<Vec<_>>())).unwrap().iter().all(|r| r.1.is_none()));
        assert!(a.states(&l, false).values().all(|s| *s == State::Vault) && a.states(&l, true).values().all(|s| *s == State::Safe));
        // Known while the vault is locked, and again after the key changed.
        a.vault.lock();
        assert_eq!(a.hold(|k| k.keep(&[by("work")])).unwrap_err().code, Code::AuthRequired);
        a.put(".ssh/work", ssh_key("aes256-ctr", "ssh-ed25519").0);
        assert_eq!(a.states(&l, true)[&by("work").name], State::Changed);
        a.put(".ssh/work", &ssh);

        let b = Pc::new("NEW-PC");
        b.put(".ssh/known_hosts", "two\nthree\n");
        a.to(&b);
        let back = b.hold(|k| k.list()).unwrap();
        assert!(back.len() == 4 && back.iter().all(|x| x.state != "here"), "{back:#?}");
        for x in &back {
            assert_eq!(b.hold(|k| k.put_back(&x.entry, None, How::Ask)).unwrap().state, "here", "{x:#?}");
        }
        assert_eq!((b.read(".ssh/work"), b.read(".ssh/work.pub"), b.read("app keys/app.key"), b.read("app keys/password.txt")), (ssh.clone(), public, update, "made up".into()));
        assert_eq!(b.read(".ssh/known_hosts"), "two\nthree\none\n", "lists are joined");
        assert!(b.hold(|k| k.list()).unwrap().iter().all(|x| x.state == "here"));
        let acl = win::own_security(&b.m.profile().join(".ssh/work")).unwrap();
        assert!(acl.starts_with("D:P") && acl.matches("(A;").count() == 3 && !acl.contains(";WD)") && !acl.contains(";BU)"), "{acl}");
    }

    /// Uses the GPG of this PC, but only on folders of its own.
    #[test]
    fn gpg_keys_join_the_ones_that_are_here() {
        let Some(gpg) = keys::gpg_program() else { return println!("NOT TESTED: there is no GPG here") };
        let run = |p: &Pc, a: &[&str]| {
            let r = win::run(&gpg, &[&["--homedir", &keys::gpg_path(&gpg, &p.m.profile().join(".gnupg")), "--batch", "--pinentry-mode", "loopback", "--passphrase", ""], a].concat(), Duration::from_secs(120)).unwrap();
            assert!(r.ok(), "{a:?} {r:?}");
            r.out
        };
        let make = |p: &Pc, who: &str| {
            fs::create_dir_all(p.m.profile().join(".gnupg")).unwrap();
            run(p, &["--quick-generate-key", who, "default", "default", "never"]);
        };
        let who = |p: &Pc| run(p, &["--list-secret-keys", "--with-colons"]).lines().filter(|l| l.starts_with("uid:u")).map(|l| l.split(':').nth(9).unwrap().to_string()).collect::<std::collections::BTreeSet<_>>();
        let a = Pc::new("OLD-PC");
        make(&a, "Sam <sam@example.com>");
        let home = a.m.profile().join(".gnupg");
        let live = Machine { live: true, ..a.m.clone() };
        assert_eq!(keys::gpg_item(&live, &home).unwrap().name, "GPG key of Sam <sam@example.com>");
        a.hold(|k| k.keep(&a.find().iter().collect::<Vec<_>>())).unwrap();
        // Once to a PC without any, once to one with somebody else's.
        for other in [false, true] {
            let mut b = Pc::new("NEW-PC");
            if other {
                make(&b, "Robin <robin@example.com>");
            }
            a.to(&b);
            b.m.live = true;
            let id = b.hold(|k| k.list()).unwrap()[0].entry.clone();
            let r = b.hold(|k| k.put_back(&id, None, How::Ask)).unwrap();
            assert_eq!(r.state, "here", "{r:?}");
            let now = who(&b);
            assert!(now.contains("Sam <sam@example.com>") && now.len() == 1 + usize::from(other), "trusted as before, and nobody lost: {now:?}");
            fs::write(b.d.path().join("note"), "x").unwrap();
            run(&b, &["--local-user", "sam@example.com", "--detach-sign", &keys::gpg_path(&gpg, &b.d.path().join("note"))]);
        }
    }

    #[test]
    fn another_key_with_the_same_name_is_never_overwritten() {
        let (a, b) = (Pc::new("OLD-PC"), Pc::new("NEW-PC"));
        let (one, two) = (ssh_key("none", "ssh-ed25519").0, ssh_key("aes256-ctr", "ssh-ed25519").0);
        a.put(".ssh/id_ed25519", &one);
        a.put(".ssh/id_ed25519.pub", "old half");
        b.put(".ssh/id_ed25519", &two);
        a.hold(|k| k.keep(&a.find().iter().collect::<Vec<_>>())).unwrap();
        a.to(&b);
        let id = b.hold(|k| k.list()).unwrap()[0].entry.clone();
        let r = b.hold(|k| k.put_back(&id, None, How::Ask)).unwrap();
        assert_eq!((r.state.as_str(), r.differs.as_slice(), b.read(".ssh/id_ed25519")), ("differs", &["id_ed25519".to_string()][..], two.clone()));
        assert!(!b.m.profile().join(".ssh/id_ed25519.pub").exists(), "not half of it either");
        b.hold(|k| k.put_back(&id, None, How::Both)).unwrap();
        assert_eq!((b.read(".ssh/id_ed25519"), b.read(".ssh/id_ed25519-old-pc"), b.read(".ssh/id_ed25519-old-pc.pub")), (two.clone(), one.clone(), "old half".into()));
        b.hold(|k| k.put_back(&id, None, How::Replace)).unwrap();
        assert_eq!(b.read(".ssh/id_ed25519"), one);
        let held = b.hold(|k| Quarantine { db: k.db, m: k.m, data: k.data }.list()).unwrap();
        assert_eq!((held.len(), fs::read_to_string(&held[0].stored).unwrap()), (1, two));

        // The same name from two PCs gives two entries, and the newer one of the same PC takes its place.
        let c = b.find();
        b.hold(|k| k.keep(&c.iter().collect::<Vec<_>>())).unwrap();
        assert_eq!(b.hold(|k| k.list()).unwrap().len(), 2);
        b.put(".ssh/id_ed25519", ssh_key("none", "ssh-rsa").0);
        b.hold(|k| k.keep(&b.find().iter().collect::<Vec<_>>())).unwrap();
        assert_eq!(b.hold(|k| k.list()).unwrap().len(), 3, "the renamed one is a key of its own now");
    }

    #[test]
    fn a_vault_can_not_write_where_keys_do_not_belong() {
        let b = Pc::new("NEW-PC");
        let add = |place: &str, file: &str| {
            let e = Entry { now: Version { title: "x".into(), fields: vec![Field { name: file.into(), kind: FieldKind::File, value: Secret::new(B64.encode("x")) }], ..Default::default() }, about: format!("key|key:1|ssh|hard|{place}"), ..Default::default() };
            let id = b.vault.change(&b.db, |c| Ok(c.save(e))).unwrap();
            b.hold(|k| k.put_back(&id, None, How::Replace)).unwrap_err().code
        };
        let windows = b.m.folder("windows").unwrap().display().to_string();
        assert_eq!(add(r"profile|..\..\Windows", "a"), Code::DestinationAmbiguous);
        assert_eq!(add(&windows, "a"), Code::DestinationAmbiguous);
        assert_eq!(add("startup|", "a"), Code::DestinationAmbiguous);
        assert_eq!(add(r"Q:\keys", "a"), Code::DestinationAmbiguous);
        assert_eq!(add("profile|.ssh", "../../evil"), Code::DataCorrupt);
        assert_eq!(add("profile|.ssh", "evil.bat"), Code::SecurityBlocked);
    }
}
