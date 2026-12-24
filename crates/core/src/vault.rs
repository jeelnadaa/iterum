//! Notes, passwords and codes. The file format lives in the format crate; this is everything
//! around it: locking, adding many accounts at once, imports, exports and what is not yet in a backup.
//! Nothing in here is ever logged, and no value is changed on its way in or out.

use crate::db::Db;
use crate::win;
use iterum_format::crypto::{Kdf, Key};
use iterum_format::keys::RecoveryKey;
use iterum_format::vault::{Contents, Entry, EntryKind, Field, FieldKind, Opened, Secret, Vault, Version};
use iterum_format::{Code, Error, Result, crypto, now};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub const FILE: &str = "vault.dat";

struct Open {
    vault: Vault,
    opened: Opened,
    used: Instant,
    /// When the password was last really typed. Export and print want that to be recent.
    proven: Instant,
}

pub struct Service {
    path: PathBuf,
    open: Mutex<Option<Open>>,
    /// Zero means: only when Windows locks or sleeps.
    pub limit: Mutex<Duration>,
}

/// An entry without its secrets, for lists.
#[derive(Clone, Debug, Serialize)]
pub struct Line {
    pub id: String,
    pub kind: EntryKind,
    pub title: String,
    pub user: String,
    pub folder: String,
    pub tags: Vec<String>,
    pub favourite: bool,
    pub colour: String,
    pub about: String,
    pub changed: i64,
    pub saved: bool,
    pub fields: Vec<Shown>,
    pub versions: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Shown {
    pub name: String,
    pub kind: FieldKind,
    /// Empty for hidden fields.
    pub value: String,
    pub hidden: bool,
    pub filled: bool,
}

/// What the person typed into the editor. Hidden fields that were not touched keep their value.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub id: String,
    pub kind: Option<EntryKind>,
    pub title: String,
    pub fields: Vec<DraftField>,
    pub folder: String,
    pub tags: Vec<String>,
    pub favourite: bool,
    pub colour: String,
    pub about: String,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DraftField {
    pub name: String,
    pub kind: Option<FieldKind>,
    pub value: String,
    /// Leave the stored value as it is; `value` is ignored.
    pub unchanged: bool,
}

fn hidden(k: FieldKind) -> bool {
    matches!(k, FieldKind::Hidden | FieldKind::File)
}
fn locked() -> Error {
    Error::new(Code::AuthRequired, "the vault is locked")
}

impl Service {
    pub fn new(data: &Path) -> Self {
        Self { path: data.join(FILE), open: Mutex::new(None), limit: Mutex::new(Duration::from_secs(300)) }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn exists(&self) -> bool {
        self.path.exists()
    }
    pub fn is_open(&self) -> bool {
        self.tick();
        self.open.lock().unwrap().is_some()
    }
    pub fn lock(&self) {
        *self.open.lock().unwrap() = None;
    }
    /// Locks when nobody used it for a while. Returns whether it just locked.
    pub fn tick(&self) -> bool {
        let limit = *self.limit.lock().unwrap();
        let mut g = self.open.lock().unwrap();
        if !limit.is_zero() && g.as_ref().is_some_and(|o| o.used.elapsed() > limit) {
            *g = None;
            return true;
        }
        false
    }

    pub fn create(&self, password: &str, kdf: Kdf) -> Result<RecoveryKey> {
        let rk = RecoveryKey::random();
        self.create_with(password, kdf, &rk)?;
        Ok(rk)
    }
    pub fn create_with(&self, password: &str, kdf: Kdf, rk: &RecoveryKey) -> Result<()> {
        if self.exists() {
            return Err(Error::new(Code::PreexistingItem, "there is already a vault on this PC"));
        }
        if password.chars().count() < 8 {
            return Err(Error::new(Code::PolicyBlocked, "a vault password needs at least 8 characters"));
        }
        let (vault, opened) = Vault::create(&self.path, password, kdf, rk)?;
        self.hold(vault, opened);
        Ok(())
    }
    fn hold(&self, vault: Vault, opened: Opened) {
        *self.open.lock().unwrap() = Some(Open { vault, opened, used: Instant::now(), proven: Instant::now() });
    }
    fn load(&self) -> Result<Vault> {
        Vault::load(&self.path)?.ok_or_else(|| Error::new(Code::NeverSeen, "there is no vault on this PC yet"))
    }
    pub fn unlock(&self, password: &str) -> Result<()> {
        let v = self.load()?;
        let o = v.open(password)?;
        self.hold(v, o);
        Ok(())
    }
    pub fn unlock_with_recovery(&self, rk: &RecoveryKey) -> Result<()> {
        let v = self.load()?;
        let o = v.open_with_recovery(rk)?;
        self.hold(v, o);
        Ok(())
    }
    /// For Windows Hello: the key itself, which the caller seals for this Windows account.
    pub fn key(&self) -> Result<Key> {
        self.with(|o| Ok(o.opened.key().clone()))
    }
    pub fn unlock_with_key(&self, key: Key) -> Result<()> {
        let v = self.load()?;
        let o = v.open_with_key(key)?;
        self.hold(v, o);
        Ok(())
    }
    /// Asks for the password again before anything leaves the vault in readable form.
    pub fn prove(&self, password: &str) -> Result<()> {
        self.with(|o| {
            o.vault.open(password)?;
            o.proven = Instant::now();
            Ok(())
        })
    }
    pub fn is_proven(&self) -> bool {
        self.open.lock().unwrap().as_ref().is_some_and(|o| o.proven.elapsed() < Duration::from_secs(120))
    }
    fn must_be_proven(&self) -> Result<()> {
        if self.is_proven() { Ok(()) } else { Err(Error::new(Code::AuthRequired, "type the vault password once more first")) }
    }
    pub fn set_password(&self, new: &str, kdf: Kdf) -> Result<()> {
        self.must_be_proven()?;
        self.with(|o| o.vault.set_password(&o.opened, new, kdf))
    }
    pub fn set_recovery(&self, rk: &RecoveryKey) -> Result<()> {
        self.must_be_proven()?;
        self.with(|o| o.vault.set_recovery(&o.opened, rk))
    }
    pub fn check_recovery(&self, rk: &RecoveryKey) -> Result<()> {
        self.load()?.open_with_recovery(rk).map(|_| ())
    }

    fn with<T>(&self, f: impl FnOnce(&mut Open) -> Result<T>) -> Result<T> {
        self.tick();
        let mut g = self.open.lock().unwrap();
        let o = g.as_mut().ok_or_else(locked)?;
        o.used = Instant::now();
        f(o)
    }
    pub fn read<T>(&self, f: impl FnOnce(&Contents) -> T) -> Result<T> {
        self.with(|o| Ok(f(&o.opened.contents)))
    }
    /// Changes the contents and writes them before returning. On an error nothing has changed.
    pub fn change<T>(&self, db: &Db, f: impl FnOnce(&mut Contents) -> Result<T>) -> Result<T> {
        self.with(|o| {
            let before = o.opened.contents.clone();
            let r = f(&mut o.opened.contents).and_then(|t| o.vault.save(&o.opened).map(|()| t));
            match r {
                Ok(t) => {
                    // Random names only, so this list says nothing about what is inside.
                    db.set("vault_now", &revisions(&o.opened.contents))?;
                    Ok(t)
                }
                Err(e) => {
                    o.opened.contents = before;
                    Err(e)
                }
            }
        })
    }

    pub fn list(&self, db: &Db) -> Result<Vec<Line>> {
        let saved: BTreeMap<String, String> = db.get("vault_saved")?.unwrap_or_default();
        self.read(|c| {
            let mut v: Vec<Line> = c.entries.iter().map(|e| line(e, saved.get(&e.id) == Some(&e.now.rev))).collect();
            v.sort_by_key(|l| (!l.favourite, l.title.to_lowercase()));
            v
        })
    }
    pub fn save(&self, db: &Db, d: Draft) -> Result<String> {
        let kind = d.kind.unwrap_or(EntryKind::Note);
        if d.title.trim().is_empty() {
            return Err(Error::new(Code::FormatUnsupported, "give it a name first"));
        }
        self.change(db, |c| {
            let old = c.get(&d.id).cloned();
            let fields = d
                .fields
                .iter()
                .filter(|f| !f.name.trim().is_empty() || !f.value.is_empty())
                .map(|f| {
                    let was = old.as_ref().and_then(|o| o.now.fields.iter().find(|x| x.name == f.name));
                    let value = if f.unchanged { was.map(|w| w.value.expose().to_string()).unwrap_or_default() } else { f.value.clone() };
                    Field { name: f.name.clone(), kind: f.kind.or(was.map(|w| w.kind)).unwrap_or(FieldKind::Text), value: Secret::new(value) }
                })
                .collect();
            let mut e = old.unwrap_or_default();
            e.kind = kind;
            e.now = Version { title: d.title.clone(), fields, ..Default::default() };
            (e.folder, e.tags, e.favourite, e.colour, e.about) = (d.folder.clone(), d.tags.clone(), d.favourite, d.colour.clone(), d.about.clone());
            Ok(c.save(e))
        })
    }
    pub fn field(&self, id: &str, name: &str) -> Result<Zeroizing<String>> {
        self.with(|o| o.opened.contents.get(id).and_then(|e| e.field(name)).map(|v| Zeroizing::new(v.to_string())).ok_or_else(|| Error::new(Code::NeverSeen, "that entry is no longer there")))
    }
    pub fn delete(&self, db: &Db, id: &str) -> Result<()> {
        self.change(db, |c| {
            c.delete(id);
            Ok(())
        })
    }
    /// Copies a value so that it stays out of clipboard history, and clears it after a while.
    pub fn copy(&self, id: &str, name: &str, clear: Duration) -> Result<()> {
        copy_for(&self.field(id, name)?, clear)
    }

    // ---- backups -----------------------------------------------------------------------

    /// The sealed file as it is. It goes into every backup and opens only with its own password.
    pub fn sealed(&self) -> Result<Option<Vec<u8>>> {
        if self.exists() { Ok(Some(std::fs::read(&self.path)?)) } else { Ok(None) }
    }
    pub fn mark_saved(&self, db: &Db, bytes: &[u8]) -> Result<()> {
        db.set("vault_saved", &db.get::<BTreeMap<String, String>>("vault_now")?.unwrap_or_default())?;
        db.set("vault_saved_as", &fingerprint(bytes))
    }
    /// Works while locked: only compares the sealed file with the last one that was backed up.
    pub fn is_saved(&self, db: &Db) -> bool {
        match self.sealed() {
            Ok(Some(b)) => db.get::<String>("vault_saved_as").ok().flatten().is_some_and(|s| s == fingerprint(&b)),
            _ => true,
        }
    }
    /// Takes in a vault from a backup. With none here it is used as it is; otherwise both are
    /// merged, and where both sides changed an entry, both versions stay. Returns those names.
    pub fn bring_in(&self, db: &Db, sealed: &[u8], password: &str) -> Result<Vec<String>> {
        let tmp = self.path.with_extension("incoming");
        std::fs::write(&tmp, sealed)?;
        let r = (|| {
            let v = Vault::load(&tmp)?.ok_or_else(|| Error::corrupt("the vault in this backup is empty"))?;
            let o = match RecoveryKey::parse(password) {
                Ok(rk) => v.open_with_recovery(&rk).or_else(|_| v.open(password))?,
                Err(_) => v.open(password)?,
            };
            if !self.exists() {
                std::fs::copy(&tmp, &self.path)?;
                let v = self.load()?;
                let o = v.open_with_key(o.key().clone())?;
                db.set("vault_now", &revisions(&o.contents))?;
                self.hold(v, o);
                self.mark_saved(db, sealed)?;
                return Ok(vec![]);
            }
            let other = o.contents.clone();
            self.change(db, |c| Ok(c.merge(other)))
        })();
        let _ = std::fs::remove_file(&tmp);
        r
    }

    // ---- many at once ------------------------------------------------------------------

    pub fn add_all(&self, db: &Db, rows: Vec<Entry>) -> Result<usize> {
        self.change(db, |c| {
            let n = rows.len();
            for e in rows {
                c.save(e);
            }
            Ok(n)
        })
    }
    /// How each new login compares with what is there already.
    pub fn compare(&self, rows: &[Entry]) -> Result<Vec<Twin>> {
        self.read(|c| rows.iter().map(|r| twin(c, r)).collect())
    }
    /// Password files for a browser, never more than its limit per file, and what it cannot take.
    pub fn browser_csv(&self, ids: Option<&HashSet<String>>, per_file: usize) -> Result<(Vec<Zeroizing<Vec<u8>>>, Vec<String>)> {
        self.must_be_proven()?;
        self.with(|o| {
            let (mut rows, mut left) = (vec![], vec![]);
            for e in o.opened.contents.entries.iter().filter(|e| e.kind == EntryKind::Login && ids.is_none_or(|i| i.contains(&e.id))) {
                let get = |n: &[&str]| n.iter().find_map(|n| e.field(n)).unwrap_or("").to_string();
                let (url, user, pass) = (get(&["Website", "url"]), get(&["Username", "Email"]), get(&["Password"]));
                if url.is_empty() || pass.is_empty() {
                    left.push(format!("{}: {}", e.now.title, if url.is_empty() { "it has no website" } else { "it has no password" }));
                    continue;
                }
                if e.now.fields.iter().any(|f| !f.value.expose().is_empty() && !matches!(f.name.as_str(), "Website" | "url" | "Username" | "Email" | "Password" | "Notes")) {
                    left.push(format!("{}: its extra fields stay in the vault", e.now.title));
                }
                rows.push([e.now.title.clone(), url, user, pass, get(&["Notes"])]);
            }
            let files = rows
                .chunks(per_file.max(1))
                .map(|c| {
                    let mut w = csv::Writer::from_writer(vec![]);
                    w.write_record(["name", "url", "username", "password", "note"]).map_err(bad_csv)?;
                    for r in c {
                        w.write_record(r).map_err(bad_csv)?;
                    }
                    w.into_inner().map(Zeroizing::new).map_err(|e| Error::new(Code::Unknown, e.to_string()))
                })
                .collect::<Result<_>>()?;
            Ok((files, left))
        })
    }
    /// Chosen entries with their secrets, for printing or a plain export. Needs a fresh password.
    pub fn reveal(&self, ids: &HashSet<String>) -> Result<Vec<Entry>> {
        self.must_be_proven()?;
        self.read(|c| c.entries.iter().filter(|e| ids.contains(&e.id)).cloned().collect())
    }
}

pub fn copy_for(text: &str, clear: Duration) -> Result<()> {
    win::copy_secret(text)?;
    let turn = win::clipboard_turn();
    std::thread::spawn(move || {
        std::thread::sleep(clear);
        win::clear_clipboard_if(turn);
    });
    Ok(())
}
fn fingerprint(b: &[u8]) -> String {
    crypto::hex(blake3::hash(b).as_bytes())
}
fn revisions(c: &Contents) -> BTreeMap<String, String> {
    c.entries.iter().map(|e| (e.id.clone(), e.now.rev.clone())).collect()
}
fn line(e: &Entry, saved: bool) -> Line {
    Line {
        id: e.id.clone(),
        kind: e.kind,
        title: e.now.title.clone(),
        user: ["Username", "Email", "Network", "Account"].iter().find_map(|n| e.field(n)).unwrap_or("").into(),
        folder: e.folder.clone(),
        tags: e.tags.clone(),
        favourite: e.favourite,
        colour: e.colour.clone(),
        about: e.about.clone(),
        changed: e.now.time,
        saved,
        fields: e.now.fields.iter().map(|f| Shown { name: f.name.clone(), kind: f.kind, value: if hidden(f.kind) { String::new() } else { f.value.expose().into() }, hidden: hidden(f.kind), filled: !f.value.expose().is_empty() }).collect(),
        versions: e.before.len(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Twin {
    New,
    /// Everything about it is known already.
    Same,
    /// The same account with another password. The person decides.
    Differs,
}
fn host(u: &str) -> String {
    url::Url::parse(u).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_lowercase())).unwrap_or_else(|| u.trim().to_lowercase())
}
fn twin(c: &Contents, r: &Entry) -> Twin {
    let k = |e: &Entry| (host(e.field("Website").unwrap_or("")), ["Username", "Email"].iter().find_map(|n| e.field(n)).unwrap_or("").to_lowercase(), e.now.title.to_lowercase());
    let (site, user, title) = k(r);
    let mut out = Twin::New;
    for e in &c.entries {
        let (s, u, t) = k(e);
        if u == user && s == site && (!site.is_empty() || t == title) {
            if e.field("Password") == r.field("Password") {
                return Twin::Same;
            }
            out = Twin::Differs;
        }
    }
    out
}

// ---- pasted accounts -------------------------------------------------------------------

/// One pasted line. `sure` is false where the columns could be read in more than one way.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pasted {
    pub user: String,
    pub password: String,
    pub more: Vec<String>,
    pub sure: bool,
    pub note: String,
}

/// Separates `name@example.com password`, one account per line. A password is taken exactly as
/// written, spaces and commas included; what is unclear is marked and never guessed away.
pub fn pasted(text: &str) -> Vec<Pasted> {
    let mail = |s: &str| s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.ends_with('.')) && !s.contains(char::is_whitespace);
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let l = l.trim_start();
            if l.contains('\t') {
                // Copied from a table: the columns are certain.
                let mut c = l.split('\t');
                let (user, password) = (c.next().unwrap_or("").trim().to_string(), c.next().unwrap_or("").to_string());
                let more: Vec<String> = c.map(Into::into).collect();
                let sure = !user.is_empty() && !password.is_empty();
                return Pasted { note: if sure { "" } else { "A column is empty." }.into(), user, password, more, sure };
            }
            let Some(at) = l.find(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '|')) else {
                return Pasted { user: l.into(), password: String::new(), more: vec![], sure: false, note: "No password found on this line.".into() };
            };
            let sep = l[at..].chars().next().expect("found above");
            let mut rest = &l[at + sep.len_utf8()..];
            let user = &l[..at];
            // `name, password` and `name : password`: the space belongs to the separator.
            if !sep.is_whitespace() {
                rest = rest.strip_prefix(' ').unwrap_or(rest);
            } else {
                let t = rest.trim_start();
                rest = match t.chars().next() {
                    Some(c @ (':' | '|' | '-' | '=')) if t[c.len_utf8()..].starts_with(' ') => &t[c.len_utf8() + 1..],
                    _ => t,
                };
            }
            let note = if rest.is_empty() {
                "No password found on this line."
            } else if !mail(user) {
                "The first part doesn’t look like an email address."
            } else if rest.contains(char::is_whitespace) {
                "There is a space in the password, or another column behind it."
            } else if sep.is_whitespace() || !rest.contains(sep) {
                ""
            } else {
                "The separator appears again. Check where the password ends."
            };
            Pasted { user: user.into(), password: rest.into(), more: vec![], sure: note.is_empty(), note: note.into() }
        })
        .collect()
}

// ---- files from browsers and password managers -----------------------------------------

#[derive(Debug, Default)]
pub struct Imported {
    pub entries: Vec<Entry>,
    /// Which program seems to have written it.
    pub from: String,
    /// Rows without a password or name, by line number.
    pub skipped: Vec<(usize, String)>,
}
fn bad_csv(e: csv::Error) -> Error {
    Error::new(Code::FormatUnsupported, format!("this file could not be read as a table: {e}"))
}

/// Reads the CSV files of browsers and password managers by their column names.
pub fn read_csv(bytes: &[u8]) -> Result<Imported> {
    let text = match bytes {
        [0xff, 0xfe, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xef, 0xbb, 0xbf, r @ ..] => String::from_utf8_lossy(r).into_owned(),
        b => String::from_utf8(b.to_vec()).map_err(|_| Error::new(Code::FormatUnsupported, "this file is not text in UTF-8, so letters could be damaged. Export it again as CSV (UTF-8)"))?,
    };
    let text = Zeroizing::new(text);
    let first = text.lines().next().unwrap_or("");
    let sep = [',', ';', '\t'].into_iter().max_by_key(|s| first.matches(*s).count()).unwrap_or(',');
    let mut r = csv::ReaderBuilder::new().delimiter(sep as u8).flexible(true).from_reader(text.as_bytes());
    let head: Vec<String> = r.headers().map_err(bad_csv)?.iter().map(|h| h.trim().trim_matches('"').to_string()).collect();
    let low: Vec<String> = head.iter().map(|h| h.to_lowercase().replace(['_', '-'], " ")).collect();
    let col = |n: &[&str]| n.iter().find_map(|n| low.iter().position(|h| h == n));
    let user = col(&["username", "login username", "login name", "user name", "user", "login", "email", "e mail"]);
    let pass = col(&["password", "login password", "passwort", "mot de passe", "pass"]).ok_or_else(|| Error::new(Code::FormatUnsupported, "this file has no column called “password”. Export it again and choose CSV"))?;
    let site = col(&["url", "login uri", "web site", "website", "urls", "website url", "site", "uri"]);
    let title = col(&["name", "title", "account", "item name"]);
    let notes = col(&["note", "notes", "comments", "extra", "description"]);
    let group = col(&["folder", "group", "grouping", "category", "vault"]);
    let totp = col(&["login totp", "totp", "otpauth", "otp", "authenticator key"]);
    let from = if low.iter().any(|h| h == "formactionorigin") {
        "Firefox"
    } else if low.iter().any(|h| h == "login uri") {
        "Bitwarden"
    } else if low.iter().any(|h| h == "grouping") {
        "LastPass"
    } else if low.iter().any(|h| h == "login name") {
        "KeePass"
    } else if low.starts_with(&["name".into(), "url".into(), "username".into(), "password".into()]) {
        "Chrome, Edge or another Chromium browser"
    } else {
        "a password manager"
    };
    let mut out = Imported { from: from.into(), ..Default::default() };
    for (n, row) in r.records().enumerate() {
        let row = row.map_err(bad_csv)?;
        let get = |i: Option<usize>| i.and_then(|i| row.get(i)).unwrap_or("").to_string();
        let (u, p, s) = (get(user), get(Some(pass)), get(site));
        if p.is_empty() {
            out.skipped.push((n + 2, "It has no password.".into()));
            continue;
        }
        let name = [get(title), host(&s), u.clone()].into_iter().find(|t| !t.trim().is_empty()).unwrap_or_else(|| format!("Row {}", n + 2));
        let mut fields = vec![f("Username", FieldKind::Text, u), f("Password", FieldKind::Hidden, p)];
        if !s.is_empty() {
            fields.push(f("Website", FieldKind::Link, s));
        }
        for (i, label, k) in [(notes, "Notes", FieldKind::Text), (totp, "2-step key", FieldKind::Hidden)] {
            let v = get(i);
            if !v.is_empty() {
                fields.push(f(label, k, v));
            }
        }
        // Columns nobody planned for are kept under their own names.
        for (i, h) in head.iter().enumerate() {
            let known = [user, Some(pass), site, title, notes, group, totp].contains(&Some(i));
            let v = row.get(i).unwrap_or("");
            if !known && !v.is_empty() && !["guid", "timecreated", "timelastused", "timepasswordchanged", "formactionorigin", "httprealm", "favorite", "fav", "type", "reprompt"].contains(&low[i].as_str()) {
                fields.push(f(h, FieldKind::Hidden, v.into()));
            }
        }
        out.entries.push(Entry { kind: EntryKind::Login, now: Version { title: name, fields, ..Default::default() }, folder: get(group), created: now(), ..Default::default() });
    }
    Ok(out)
}
fn f(n: &str, k: FieldKind, v: String) -> Field {
    Field { name: n.into(), kind: k, value: Secret::new(v) }
}
pub fn account(service: &str, p: &Pasted, columns: &[String]) -> Entry {
    let mut fields = vec![f("Email", FieldKind::Email, p.user.clone()), f("Password", FieldKind::Hidden, p.password.clone())];
    for (i, v) in p.more.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
        fields.push(f(columns.get(i).map_or("More", String::as_str), FieldKind::Text, v.clone()));
    }
    Entry { kind: EntryKind::Login, now: Version { title: if service.is_empty() { p.user.clone() } else { format!("{service}: {}", p.user) }, fields, ..Default::default() }, folder: service.into(), created: now(), ..Default::default() }
}

// ---- small helpers ---------------------------------------------------------------------

/// A random password. Every character is equally likely.
pub fn generate(length: usize, symbols: bool) -> Zeroizing<String> {
    // Letters that look alike are left out, because people do copy these from paper.
    let set: Vec<u8> = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789".iter().chain(if symbols { &b"!#$%&*+-=?@_"[..] } else { b"" }).copied().collect();
    let length = length.clamp(8, 128);
    let limit = 256 - 256 % set.len();
    loop {
        let mut s = Zeroizing::new(String::with_capacity(length));
        while s.len() < length {
            for b in crypto::random::<64>() {
                if (b as usize) < limit && s.len() < length {
                    s.push(set[b as usize % set.len()] as char);
                }
            }
        }
        let has = |f: fn(&u8) -> bool| s.as_bytes().iter().any(|b| f(b));
        if has(u8::is_ascii_lowercase) && has(u8::is_ascii_uppercase) && has(u8::is_ascii_digit) && (!symbols || has(u8::is_ascii_punctuation)) {
            return s;
        }
    }
}

/// Whether an ordinary note seems to hold a password, so the vault can be suggested.
pub fn note_holds_secret(text: &str) -> bool {
    static R: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?im)\b(password|passwort|passwd|pwd|pin|passcode|secret|recovery code|cvv|iban)\b\s*(is|[:=])?\s*\S{4,}").expect("valid"));
    R.is_match(text) || text.split_whitespace().any(|w| crate::env::looks_secret("", w))
}

/// Traps that lock people out of their own backup. See SPEC 6.9.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Trap {
    pub id: String,
    pub blocks: bool,
    pub title: String,
    pub text: String,
}
pub struct TrapInput<'a> {
    /// Names of cloud services that hold the only copies, such as “Google Drive”.
    pub cloud: &'a [String],
    pub saved: bool,
    pub windows_account: Option<&'a str>,
}
pub fn traps(c: Option<&Contents>, x: &TrapInput) -> Vec<Trap> {
    let mut out = vec![];
    let t = |id: &str, blocks, title: &str, text: String| Trap { id: id.into(), blocks, title: title.into(), text };
    for s in x.cloud {
        let word = s.split(' ').next().unwrap_or(s).to_lowercase();
        let inside = c.is_none_or(|c| c.entries.iter().any(|e| [Some(e.now.title.as_str()), e.field("Website"), e.field("Email")].into_iter().flatten().any(|v| v.to_lowercase().contains(&word) || (word == "google" && v.contains("gmail")))));
        if inside {
            out.push(t(&format!("cloud:{}", crate::items::slug(s)), true, &format!("Your backup is in {s}"), format!("After the reset you need your {s} password to reach it. Make sure it exists somewhere besides this backup, for example on your phone.")));
        }
    }
    if let Some(c) = c {
        let own = |v: &str| {
            let v = v.to_lowercase();
            v.contains("iterum") || v.contains("backup passphrase") || v.contains("recovery key")
        };
        if let Some(e) = c.entries.iter().find(|e| own(&e.now.title) || e.now.fields.iter().any(|f| RecoveryKey::parse(f.value.expose()).is_ok())) {
            out.push(t("own-key", true, "The key to this backup is inside it", format!("“{}” seems to hold the passphrase or recovery key. A backup can’t open itself. Write it on paper too.", e.now.title)));
        }
        if let Some(a) = x.windows_account.filter(|a| c.entries.iter().any(|e| e.now.fields.iter().any(|f| f.value.expose().eq_ignore_ascii_case(a)))) {
            out.push(t("windows-account", false, "Windows will ask for your Microsoft account first", format!("Setup asks for {a} before Iterum can run. Keep its password on your phone or on paper.")));
        }
        if c.entries.iter().any(|e| e.now.fields.iter().any(|f| f.name.to_lowercase().contains("2-step") && f.value.expose().to_lowercase().contains("this pc"))) {
            out.push(t("two-step", true, "A second step depends on this PC", "One of your accounts confirms sign-ins on this PC. Add another way first, such as your phone.".into()));
        }
    }
    if !x.saved {
        out.push(t("unsaved", true, "The vault changed after the last backup", "Back it up once more. It takes one click.".into()));
    }
    out
}

/// Turns a list of entries into names for templates in the editor.
pub fn templates(c: &Contents) -> HashMap<String, Vec<(String, FieldKind)>> {
    c.templates.iter().map(|(n, f)| (n.clone(), f.iter().map(|f| (f.name.clone(), f.kind)).collect())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn service() -> (tempfile::TempDir, Service, Db) {
        let d = tempfile::tempdir().unwrap();
        let s = Service::new(d.path());
        let db = Db::open(&d.path().join("iterum.db")).unwrap();
        (d, s, db)
    }
    fn cheap() -> Kdf {
        Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)
    }
    fn login(title: &str, site: &str, user: &str, pass: &str) -> Entry {
        Entry { kind: EntryKind::Login, now: Version { title: title.into(), fields: vec![f("Username", FieldKind::Text, user.into()), f("Password", FieldKind::Hidden, pass.into()), f("Website", FieldKind::Link, site.into())], ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn pasted_accounts_are_separated_and_never_guessed() {
        let p = pasted("a@example.com hunter2\nb@example.com:p:a:ss\nc@example.com, comma,inside\nd@example.com\t two words \tMain\nsam pass\ne@example.com\n\nf@example.com  - naïve“quote”\ng@example.com correct horse battery");
        let v: Vec<_> = p.iter().map(|p| (p.user.as_str(), p.password.as_str(), p.sure)).collect();
        assert_eq!(
            v,
            [
                ("a@example.com", "hunter2", true),
                ("b@example.com", "p:a:ss", false),
                ("c@example.com", "comma,inside", false),
                ("d@example.com", " two words ", true),
                ("sam", "pass", false),
                ("e@example.com", "", false),
                ("f@example.com", "naïve“quote”", true),
                ("g@example.com", "correct horse battery", false),
            ]
        );
        assert_eq!(p[3].more, ["Main"]);
    }

    proptest! {
        /// SPEC 23.2: no value may be changed or cut short.
        #[test]
        fn unusual_passwords_survive_paste_and_csv(pass in "[^\\s\\t\r\n][^\\t\r\n]{0,40}[^\\s\\t\r\n]") {
            let p = pasted(&format!("x@example.com\t{pass}"));
            prop_assert_eq!(&p[0].password, &pass);
            let mut w = csv::Writer::from_writer(vec![]);
            w.write_record(["name", "url", "username", "password", "note"]).unwrap();
            w.write_record(["n", "https://example.com", "x", &pass, ""]).unwrap();
            let i = read_csv(&w.into_inner().unwrap()).unwrap();
            prop_assert_eq!(i.entries[0].field("Password"), Some(pass.as_str()));
        }
    }

    #[test]
    fn files_of_common_programs_are_understood() {
        let i = read_csv(b"name,url,username,password,note\nShop,https://shop.example.com/x,sam,\"a,\"\"b\"\"\",\n,https://www.example.org,,secret,hi\nNo,https://e.example,sam,,\n").unwrap();
        assert!(i.from.contains("Chrome") && i.entries.len() == 2 && i.skipped == [(4, "It has no password.".into())]);
        assert_eq!((i.entries[0].field("Password"), i.entries[1].now.title.as_str(), i.entries[1].field("Notes")), (Some("a,\"b\""), "example.org", Some("hi")));
        let b = read_csv("\u{feff}folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\nWork,1,login,GitHub,,PIN: 1,0,https://github.com,sam,pw,otpauth://x".as_bytes()).unwrap();
        let e = &b.entries[0];
        assert_eq!((b.from.as_str(), e.folder.as_str(), e.field("2-step key"), e.field("fields")), ("Bitwarden", "Work", Some("otpauth://x"), Some("PIN: 1")));
        let k = read_csv(b"\"Account\",\"Login Name\",\"Password\",\"Web Site\",\"Comments\"\n\"Mail\",\"sam\",\"x\",\"\",\"\"").unwrap();
        assert_eq!((k.from.as_str(), k.entries[0].now.title.as_str()), ("KeePass", "Mail"));
        assert_eq!(read_csv(b"a,b\n1,2").unwrap_err().code, Code::FormatUnsupported);
        assert_eq!(read_csv(&[0x70, 0xe9, 0x2c]).unwrap_err().code, Code::FormatUnsupported);
    }

    #[test]
    fn the_vault_locks_and_nothing_readable_is_left_on_disk() {
        let (d, s, db) = service();
        let rk = s.create("a long password", cheap()).unwrap();
        let id = s.save(&db, Draft { kind: Some(EntryKind::Login), title: "Planted title".into(), fields: vec![DraftField { name: "Password".into(), kind: Some(FieldKind::Hidden), value: "Planted-Secret-77".into(), ..Default::default() }], ..Default::default() }).unwrap();
        let l = &s.list(&db).unwrap()[0];
        assert!(l.fields[0].hidden && l.fields[0].value.is_empty() && l.fields[0].filled && !l.saved);
        // Editing the title alone keeps the hidden value.
        s.save(&db, Draft { id: id.clone(), kind: Some(EntryKind::Login), title: "New title".into(), fields: vec![DraftField { name: "Password".into(), unchanged: true, ..Default::default() }], ..Default::default() }).unwrap();
        assert_eq!(s.field(&id, "Password").unwrap().as_str(), "Planted-Secret-77");
        assert_eq!(s.list(&db).unwrap()[0].versions, 1);
        let sealed = s.sealed().unwrap().unwrap();
        assert!(!s.is_saved(&db));
        s.mark_saved(&db, &sealed).unwrap();
        assert!(s.is_saved(&db) && s.list(&db).unwrap()[0].saved);

        s.lock();
        assert_eq!(s.list(&db).unwrap_err().code, Code::AuthRequired);
        assert_eq!(s.unlock("wrong password").unwrap_err().code, Code::AuthRequired);
        s.unlock_with_recovery(&rk).unwrap();
        *s.limit.lock().unwrap() = Duration::from_millis(1);
        std::thread::sleep(Duration::from_millis(5));
        assert!(!s.is_open());
        drop(db);
        for e in std::fs::read_dir(d.path()).unwrap().flatten() {
            let b = std::fs::read(e.path()).unwrap();
            for w in ["Planted", "New title"] {
                assert!(!b.windows(w.len()).any(|x| x == w.as_bytes()), "{w} is readable in {}", e.path().display());
            }
        }
    }

    #[test]
    fn two_pcs_keep_both_versions_of_a_conflict() {
        let (_d1, a, da) = service();
        a.create("password one", cheap()).unwrap();
        a.add_all(&da, vec![login("Mail", "https://mail.example.com", "sam", "one"), login("Bank", "https://bank.example.com", "sam", "b")]).unwrap();
        let (_d2, b, dbb) = service();
        assert!(b.bring_in(&dbb, &a.sealed().unwrap().unwrap(), "password one").unwrap().is_empty());
        assert!(b.is_saved(&dbb));
        for (s, db, p) in [(&a, &da, "from a"), (&b, &dbb, "from b")] {
            let id = s.list(db).unwrap().into_iter().find(|l| l.title == "Mail").unwrap().id;
            s.save(db, Draft { id, kind: Some(EntryKind::Login), title: "Mail".into(), fields: vec![DraftField { name: "Password".into(), value: p.into(), ..Default::default() }], ..Default::default() }).unwrap();
        }
        let clash = b.bring_in(&dbb, &a.sealed().unwrap().unwrap(), "password one").unwrap();
        assert_eq!(clash.len(), 1);
        let all = b.read(|c| c.entries.iter().filter(|e| e.now.title.starts_with("Mail")).map(|e| e.field("Password").unwrap().to_string()).collect::<HashSet<_>>()).unwrap();
        assert_eq!(all, ["from a".to_string(), "from b".into()].into());
        assert_eq!(b.bring_in(&dbb, &a.sealed().unwrap().unwrap(), "nope nope").unwrap_err().code, Code::AuthRequired);
    }

    #[test]
    fn exports_are_split_and_need_a_fresh_password() {
        let (_d, s, db) = service();
        s.create("password one", cheap()).unwrap();
        let mut v: Vec<Entry> = (0..7).map(|i| login(&format!("S{i}"), &format!("https://{i}.example.com"), "sam", "p\"1,")).collect();
        v.push(login("No site", "", "sam", "x"));
        assert_eq!(s.compare(&v).unwrap(), [Twin::New; 8]);
        s.add_all(&db, v.clone()).unwrap();
        assert_eq!(s.compare(&[v[0].clone(), login("S1", "https://www.1.example.com/login", "SAM", "other")]).unwrap(), [Twin::Same, Twin::Differs]);
        let (files, left) = s.browser_csv(None, 3).unwrap();
        assert_eq!((files.len(), left), (3, vec!["No site: it has no website".into()]));
        assert_eq!(read_csv(&files[0]).unwrap().entries[0].field("Password"), Some("p\"1,"));
        s.open.lock().unwrap().as_mut().unwrap().proven = Instant::now() - Duration::from_secs(600);
        assert_eq!(s.browser_csv(None, 3).unwrap_err().code, Code::AuthRequired);
        s.prove("password one").unwrap();
        assert!(s.browser_csv(None, 3).is_ok());
    }

    #[test]
    fn lockout_traps_are_noticed() {
        let c = Contents { entries: vec![login("Google", "https://accounts.google.com", "sam@gmail.com", "x"), login("Iterum recovery key", "", "", "y")], ..Default::default() };
        let ids = |v: Vec<Trap>| v.into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(traps(Some(&c), &TrapInput { cloud: &["Google Drive".into()], saved: false, windows_account: Some("SAM@gmail.com") })), ["cloud:google-drive", "own-key", "windows-account", "unsaved"]);
        assert!(traps(Some(&Contents::default()), &TrapInput { cloud: &[], saved: true, windows_account: None }).is_empty());
        assert_eq!(ids(traps(None, &TrapInput { cloud: &["OneDrive".into()], saved: true, windows_account: None })), ["cloud:onedrive"], "a locked vault cannot rule it out");
    }

    #[test]
    fn made_passwords_are_long_and_mixed() {
        let all: HashSet<String> = (0..200).map(|_| generate(20, true).to_string()).collect();
        assert_eq!(all.len(), 200);
        assert!(all.iter().all(|p| p.len() == 20 && !p.contains(['l', 'I', 'O', '0', '1'])));
        assert!(note_holds_secret("Router password: hunter22") && note_holds_secret("ghp_abcdefghijklmnopqrstuvwxyz0123") && !note_holds_secret("Plug the printer in after installing the driver."));
    }
}
