//! Backup places, looking at a PC, making backups, checking them, looking inside, copies,
//! schedules, warnings and the question whether a reset is safe.

use super::*;
use crate::backup::Progress;
use crate::look::{Compared, compare, compare_with_disk};
use crate::save::{self, Manifest};
use crate::storage::{Bucket, Place, Where};
use crate::watch::{self, Schedule};
use crate::wipe::{self, DriveFacts, Export, Newest, Sheet};
use crate::{admin, alarm, backup, dav, env, files, hardware, keybox, keys, usb, vault, web};
use iterum_format::archive::{self, Archive};
use iterum_format::repo::{Depth, Keep, Verdict};
use iterum_format::store::{LocalDir, Storage};
use iterum_format::{Snapshot, shares};

const DAY: i64 = 86_400;

/// What is known about a backup without opening its place.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Known {
    pub id: String,
    pub time: i64,
    pub name: String,
    pub computer: String,
    pub user: String,
    pub files: u64,
    pub bytes: u64,
    pub problems: u64,
    /// Made between two whole backups.
    pub quick: bool,
}
impl Known {
    fn of(s: &Snapshot) -> Self {
        Self { id: s.hex(), time: s.time, name: s.name.clone(), computer: s.computer.clone(), user: s.user.clone(), files: s.stats.files, bytes: s.stats.bytes, problems: s.stats.problems, quick: s.is_quick() }
    }
    /// The same backup in another place has another number, but the same moment and PC.
    fn same(&self, o: &Known) -> bool {
        self.time == o.time && self.computer == o.computer && self.user == o.user
    }
}

/// How much to read back.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum How {
    /// What was never read back.
    New,
    /// That, and the twelfth that was not read for the longest time.
    Part,
    Full,
}

#[derive(Default, Serialize)]
struct At {
    stage: &'static str,
    done: u64,
    total: u64,
    now: String,
}

/// What the person changed about single things.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Touch {
    /// `reference` or `full`, for repositories.
    mode: Option<String>,
    policy: Option<Policy>,
    /// Folders that belong to it, although nobody could know.
    folders: Vec<PathBuf>,
    /// Its installer, picked by the person.
    installer: Option<PathBuf>,
}

/// The last backup this PC made, for “what is saved?”.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Last {
    snapshot: String,
    place: String,
    items: scan::Saved,
}

pub fn date(t: i64) -> String {
    let local = time::OffsetDateTime::from_unix_timestamp(t + win::ahead_of_utc()).unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    format!("{} {} {}, {:02}:{:02}", local.day(), local.month(), local.year(), local.hour(), local.minute())
}

impl Engine {
    pub(super) fn keep(self: &Arc<Self>, cmd: &str, a: &Args) -> Option<Result<Value>> {
        let r = (|| match cmd {
            // ---- places
            "places" => {
                let m = self.look_again();
                out(storage::list(&self.db)?.iter().map(|p| self.place_row(&m, p)).collect::<Result<Vec<_>>>()?)
            }
            "place_look" => self.place_look(a),
            "place_new" => self.place_new(a),
            "place_open" => self.place_open(a),
            "place_forget" => {
                let id = a.s("id")?;
                self.repos.lock().unwrap().remove(&id);
                self.with_settings(|s| s.schedules.retain(|x| x.place != id))?;
                for k in ["known", "packs", "damaged", "reread"] {
                    self.db.unset(&format!("{k}:{id}"))?;
                }
                storage::forget(&self.db, &id)?;
                NOTHING
            }
            "place_change" => {
                let mut p = storage::get(&self.db, &a.s("id")?)?;
                if let Some(n) = a.opt::<String>("name")?.filter(|n| !n.trim().is_empty()) {
                    p.name = n;
                }
                if let (Where::S3(b), Some(l)) = (&mut p.at, a.opt("limit")?) {
                    b.limit = l;
                    self.repos.lock().unwrap().remove(&p.id);
                }
                if let Some(on) = a.opt::<bool>("add_only")? {
                    p.add_only = on;
                    self.repos.lock().unwrap().remove(&p.id);
                }
                storage::put(&self.db, &p)?;
                NOTHING
            }
            "place_remember" => {
                let mut p = storage::get(&self.db, &a.s("id")?)?;
                p.remembered = a.get("on")?;
                if p.remembered {
                    storage::keep_key(&self.db, &p.id, self.repo(&p.id)?.key())?;
                } else {
                    self.db.unset(&format!("key:{}", p.id))?;
                }
                storage::put(&self.db, &p)?;
                NOTHING
            }
            // An old copy took the place of a newer one, and the person knows why.
            "place_accept" => {
                let mut p = storage::get(&self.db, &a.s("id")?)?;
                p.seen = self.repo(&p.id)?.all_snapshots()?.0.iter().map(Snapshot::hex).collect();
                storage::put(&self.db, &p)?;
                NOTHING
            }
            "place_passphrase" => {
                let r = self.repo(&a.s("id")?)?;
                r.check_passphrase(&a.s("old")?)?;
                let new = a.s("new")?;
                long_enough(&new)?;
                r.change_passphrase(&new, self.cost())?;
                self.db.set(&format!("proven:{}", r.id()), &now())?;
                NOTHING
            }
            "place_repair" => self.place_repair(a),
            // ---- backups
            "backups" => self.backups(a),
            "pin" => {
                self.repo(&a.s("place")?)?.pin(&a.s("id")?, a.get("on")?)?;
                NOTHING
            }
            "trash" | "untrash" => {
                let (place, id) = (a.s("place")?, a.s("id")?);
                if storage::get(&self.db, &place)?.add_only {
                    return Err(storage::only_adds());
                }
                let r = self.repo(&place)?;
                if cmd == "trash" { r.trash(&id)? } else { r.untrash(&id)? }
                self.fresh(&mut storage::get(&self.db, &place)?, &r)?;
                NOTHING
            }
            "beyond" => {
                let keep: Keep = own::get(&self.db)?.backup.keep.into();
                out(self.repo(&a.s("place")?)?.beyond(&keep)?.iter().map(Known::of).collect::<Vec<_>>())
            }
            "cleanup" => self.cleanup(a),
            "alarm" => out(self.alarm()?),
            "alarm_over" => self.all_is_well(),
            "verify" => self.verify(a),
            // ---- looking at this PC
            "drives" => self.drives(),
            "drives_set" => self.drives_set(a),
            "scan" => {
                let packages = a.opt::<bool>("packages")?;
                self.start("scan", "Looking at this PC", "", move |e, r| {
                    let s = e.scan(r, packages)?;
                    out(json!({ "items": s.scan.items.len(), "seconds": s.scan.seconds }))
                })
            }
            "found" => self.found(a),
            "choose" => self.choose(a),
            "touch" => {
                let (id, t) = (a.s("id")?, a.get::<Touch>("with")?);
                let mut all: HashMap<String, Touch> = self.db.get("touched")?.unwrap_or_default();
                all.insert(id, t);
                self.db.set("touched", &all)?;
                self.again(a)?;
                NOTHING
            }
            "add_item" => {
                let path: PathBuf = a.get("path")?;
                let seen = self.seen(a)?;
                let i = scan::by_hand(&seen.machine, &path)?;
                let mut all: Vec<PathBuf> = self.db.get("by_hand")?.unwrap_or_default();
                if !all.contains(&path) {
                    all.push(path);
                    self.db.set("by_hand", &all)?;
                }
                self.pick(a, std::slice::from_ref(&i.id), true)?;
                self.again(a)?;
                out(i)
            }
            "preview_backup" => {
                let seen = self.seen(a)?;
                let (roots, files, bytes) = save::preview(&seen.machine, &seen.scan, &self.choices(a, &seen)?);
                out(json!({ "files": files, "bytes": bytes, "roots": roots, "things": seen.scan.items.iter().filter(|i| i.selected).count() }))
            }
            "backup" => {
                let a = Args(a.0.clone());
                let p = storage::get(&self.db, &a.s("place")?)?;
                self.repo(&p.id)?;
                self.start("backup", &format!("Backup to {}", p.name), &p.id, move |e, r| e.recorded("backup", &p.name, r, |_| e.backup(&a, r, false)))
            }
            // ---- looking inside
            "look" => out(look::list(&*self.repo(&a.s("place")?)?, &self.snap(a)?, &a.or::<String>("location")?, &a.or::<String>("path")?)?),
            "look_about" => {
                let (r, s) = (self.repo(&a.s("place")?)?, self.snap(a)?);
                let man: Manifest = r.record(&s, "manifest")?;
                let problems: Vec<backup::Problem> = r.record(&s, "problems")?;
                out(json!({ "backup": self.backup_row(&s, &a.s("place")?, &r)?, "manifest": man, "problems": problems, "roots": s.roots, "made_with": s.made_with, "vault": s.records.contains_key("vault"), "settings": s.records.contains_key("settings") }))
            }
            "look_search" => out(look::search(&*self.repo(&a.s("place")?)?, &self.snap(a)?, &a.s("text")?, 300)?),
            "look_preview" => {
                let p = look::preview(&*self.repo(&a.s("place")?)?, &self.snap(a)?, &a.s("location")?, &a.s("path")?)?;
                use base64::Engine as _;
                out(json!({ "kind": p.kind, "text": p.text, "mime": p.mime, "cut": p.cut, "why": p.why, "bytes": base64::engine::general_purpose::STANDARD.encode(&p.bytes) }))
            }
            "look_versions" => out(look::versions(&*self.repo(&a.s("place")?)?, &a.s("location")?, &a.s("path")?)?),
            "look_out" => self.look_out(a),
            "compare" => self.compare(a),
            // ---- more copies
            "copy" => self.copy(a),
            "archive" => self.archive(a),
            "usb" => self.usb(a),
            // ---- by itself
            "schedules" => self.schedules(),
            "schedule_set" => self.schedule_set(a),
            "schedule_remove" => {
                let id = a.s("id")?;
                self.with_settings(|s| s.schedules.retain(|x| x.id != id))?;
                NOTHING
            }
            "warnings" => out(self.warnings()?),
            "warning_later" => {
                let mut l: BTreeMap<String, i64> = self.db.get("later")?.unwrap_or_default();
                l.insert(a.s("id")?, now() + a.or::<i64>("days")?.clamp(1, 365) * DAY);
                self.db.set("later", &l)?;
                NOTHING
            }
            "warning_off" => {
                let (id, on) = (a.s("id")?, a.or::<bool>("on")?);
                self.with_settings(|s| {
                    s.warnings.off.retain(|o| *o != id);
                    if !on {
                        s.warnings.off.push(id);
                    }
                })?;
                NOTHING
            }
            // ---- before a reset
            "wipe" => out(self.db.get::<wipe::Verdict>("wipe")?),
            "wipe_check" => self.start("wipe", "Checking whether a reset is safe", "", |e, r| out(e.wipe_check(r)?)),
            "accept" => {
                let mut all: HashSet<String> = self.db.get("accepted")?.unwrap_or_default();
                for id in a.get::<Vec<String>>("ids")? {
                    if a.or::<bool>("off")? {
                        all.remove(&id);
                    } else {
                        all.insert(id);
                    }
                }
                self.db.set("accepted", &all)?;
                NOTHING
            }
            "prove" => {
                let r = self.repo(&a.s("place")?)?;
                r.check_passphrase(&a.s("passphrase")?)?;
                self.db.set(&format!("proven:{}", r.id()), &now())?;
                NOTHING
            }
            "sheet" => out(self.sheet(&a.or::<HashSet<String>>("entries")?)?),
            _ => Err(Error::new(Code::Unknown, "\0")),
        })();
        Some(r).filter(|r| !r.as_ref().is_err_and(|e| e.message == "\0"))
    }

    /// Changes the settings without losing what someone else changed a moment ago.
    pub(super) fn with_settings<T>(&self, f: impl FnOnce(&mut own::Settings) -> T) -> Result<T> {
        self.one_change(|| {
            let mut s = own::get(&self.db)?;
            let t = f(&mut s);
            own::put(&self.db, &s)?;
            Ok(t)
        })
    }
    pub(super) fn one_change<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        static ONE: Mutex<()> = Mutex::new(());
        let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
        f()
    }

    // ---- places ----------------------------------------------------------------------

    /// An opened place. Folders are looked for again each time, because drives come and go.
    pub(super) fn repo(&self, id: &str) -> Result<Arc<Repo>> {
        let p = storage::get(&self.db, id)?;
        let m = self.m();
        let had = self.repos.lock().unwrap().get(id).cloned();
        if let Some(r) = had {
            let same = match &p.at {
                w if w.is_online() => true,
                _ => {
                    let at = storage::locate(&m, &p).or_else(|| storage::locate(&self.look_again(), &p)).ok_or_else(|| Error::new(Code::VolumeLocked, format!("“{}” is not connected. Connect it and try again", p.name)))?;
                    r.storage().describe() == at.display().to_string()
                }
            };
            if same {
                return Ok(r);
            }
            let r = Arc::new(Repo::open_with_key(storage::open_store(&self.db, &self.m(), &p)?, r.key().clone())?);
            self.repos.lock().unwrap().insert(id.into(), r.clone());
            return Ok(r);
        }
        let store = storage::open_store(&self.db, &m, &p).or_else(|_| storage::open_store(&self.db, &self.look_again(), &p))?;
        let key = storage::kept_key(&self.db, id)?.ok_or_else(|| Error::new(Code::AuthRequired, format!("type the passphrase of “{}” first", p.name)))?;
        let r = Arc::new(Repo::open_with_key(store, key)?);
        self.repos.lock().unwrap().insert(id.into(), r.clone());
        Ok(r)
    }
    pub(super) fn snap(&self, a: &Args) -> Result<Snapshot> {
        let r = self.repo(&a.s("place")?)?;
        match a.opt::<String>("snapshot")? {
            Some(s) => r.snapshot(&s),
            None => r.snapshots()?.pop().ok_or_else(|| Error::new(Code::NeverSeen, "there is no backup in this place yet")),
        }
    }

    fn place_row(&self, m: &Machine, p: &Place) -> Result<Value> {
        let at = storage::locate(m, p);
        let drive = at.as_deref().and_then(|p| m.drive_of(p));
        let known: Vec<Known> = self.db.get(&format!("known:{}", p.id))?.unwrap_or_default();
        let open = self.repos.lock().unwrap().contains_key(&p.id);
        let online = p.at.is_online();
        let secret = online && self.db.get::<String>(&format!("secret:{}", p.id))?.is_none();
        let settings = own::get(&self.db)?;
        out(json!({
            "id": p.id, "name": p.name, "at": p.at, "cloud": p.cloud,
            "path": at, "connected": at.is_some() || (online && !secret), "open": open, "remembered": p.remembered, "imported": p.imported, "needs_secret": secret,
            "free": drive.map(|d| d.volume.free), "total": drive.map(|d| d.volume.total), "drive": drive.map(|d| json!({ "letter": d.volume.letter, "label": d.volume.label, "windows": d.volume.is_windows, "kind": d.volume.kind })),
            "erased": drive.is_some_and(|d| fate(&settings.drives, &d.volume) == Fate::Erase),
            "warnings": storage::warnings(m, p), "backups": known.len(), "newest": known.last(),
            "last_backup": p.last_backup, "last_verified": p.last_verified, "last_good": p.last_good, "add_only": p.add_only,
            "can_write": !matches!(p.at, Where::File { .. }),
            "last_quick": self.quick_times()?.get(&p.id), "drill": self.drills()?.get(&p.id).and_then(|l| l.last()),
            "schedules": settings.schedules.iter().filter(|s| s.place == p.id).count(),
        }))
    }

    /// Where a new backup in this folder would go: straight into an empty folder, or into one of its own.
    fn target(path: &Path) -> (PathBuf, bool) {
        let there = |p: &Path| Repo::exists(&LocalDir::new(p)).unwrap_or(false);
        let inner = path.join("Iterum backup");
        if there(path) {
            (path.into(), true)
        } else if there(&inner) {
            (inner, true)
        } else if path.parent().is_some() && std::fs::read_dir(path).map_or(!path.exists(), |mut d| d.next().is_none()) {
            (path.into(), false)
        } else {
            (inner, false)
        }
    }
    fn wanted_at(&self, a: &Args) -> Result<Where> {
        Ok(match a.get::<Where>("at")? {
            Where::Folder { path } => Where::Folder { path: Self::target(&path).0 },
            x => x,
        })
    }
    fn place_look(&self, a: &Args) -> Result<Value> {
        let m = self.look_again();
        let at = self.wanted_at(a)?;
        let (exists, text) = match &at {
            Where::Folder { path } => (path.is_dir() && Repo::exists(&LocalDir::new(path))?, path.display().to_string()),
            Where::File { path } => {
                Archive::open(path)?;
                (true, path.display().to_string())
            }
            Where::S3(b) => (Repo::exists(&storage::S3::new(b, &a.s("secret")?, false)?)?, format!("{}/{}", b.bucket, b.prefix)),
            Where::Dav(f) => (Repo::exists(&dav::Dav::new(f, &a.s("secret")?)?)?, f.url.clone()),
        };
        let p = self.fresh_place(&m, at, String::new());
        let drive = match &p.at {
            Where::Folder { path } | Where::File { path } => m.drive_of(path),
            Where::S3(_) | Where::Dav(_) => None,
        };
        let mine = storage::list(&self.db)?.into_iter().find(|x| x.at == p.at);
        let settings = own::get(&self.db)?;
        out(json!({
            "exists": exists, "target": text, "at": p.at, "name": p.name, "cloud": p.cloud, "known": mine.map(|p| p.id),
            "free": drive.map(|d| d.volume.free), "windows": drive.is_some_and(|d| d.volume.is_windows), "erased": drive.is_some_and(|d| fate(&settings.drives, &d.volume) == Fate::Erase),
            "same_disk": drive.is_some_and(|d| m.windows_drive().is_some_and(|w| w.volume.disks.iter().any(|x| d.volume.disks.contains(x)))),
            "warnings": if drive.is_some() { Self::warn_about(&m, &p) } else { vec![] },
        }))
    }
    /// `storage::warnings` for a folder that does not exist yet.
    fn warn_about(m: &Machine, p: &Place) -> Vec<String> {
        let Where::Folder { path } = &p.at else { return storage::warnings(m, p) };
        let there = path.ancestors().find(|p| p.is_dir()).unwrap_or(path);
        storage::warnings(m, &Place { at: Where::Folder { path: there.into() }, repo: String::new(), ..p.clone() })
    }
    fn fresh_place(&self, m: &Machine, at: Where, name: String) -> Place {
        let (mut cloud, mut volume, mut auto) = (String::new(), String::new(), String::new());
        match &at {
            Where::Folder { path } | Where::File { path } => {
                cloud = storage::cloud_of(m, path);
                if let Some(d) = m.drive_of(path) {
                    volume = d.volume.identity();
                    auto = if d.volume.label.is_empty() { format!("Drive {}", d.volume.letter) } else { d.volume.label.clone() };
                }
                if !cloud.is_empty() {
                    auto = cloud.clone();
                }
                if let Where::File { path } = &at {
                    auto = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                }
            }
            Where::S3(Bucket { bucket, .. }) => auto = bucket.clone(),
            Where::Dav(f) => auto = url::Url::parse(&f.url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default(),
        }
        let folder = match &at {
            Where::Folder { path } => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            _ => String::new(),
        };
        if auto.is_empty() {
            auto = if folder.is_empty() { "Backup".into() } else { folder.clone() };
        }
        // Two places with one name can't be told apart when it matters.
        let others = storage::list(&self.db).unwrap_or_default();
        let taken = |n: &str| others.iter().any(|o| o.at != at && o.name.eq_ignore_ascii_case(n));
        if taken(&auto) && !folder.is_empty() && !auto.contains(&folder) {
            auto = format!("{auto}, {folder}");
        }
        if taken(&auto) {
            auto = (2..).map(|n| format!("{auto} {n}")).find(|n| !taken(n)).expect("one is free");
        }
        Place { id: storage::new_id(), name: if name.trim().is_empty() { auto } else { name }, at, repo: String::new(), volume, cloud, last_backup: 0, last_verified: 0, last_good: false, seen: vec![], remembered: false, imported: false, add_only: false }
    }
    fn store_for(&self, a: &Args, m: &Machine, p: &Place) -> Result<Arc<dyn Storage>> {
        if let (true, Some(s)) = (p.at.is_online(), a.opt::<String>("secret")?) {
            storage::keep_secret(&self.db, &p.id, &s)?;
        }
        match &p.at {
            // It is not there yet, or not on the list yet, so it is not searched for.
            Where::Folder { path } if p.repo.is_empty() => Ok(Arc::new(LocalDir::new(path))),
            _ => storage::open_store(&self.db, m, p),
        }
    }
    fn settle(&self, mut p: Place, r: Repo, remember: bool) -> Result<(Place, Arc<Repo>)> {
        let r = Arc::new(r);
        (p.repo, p.imported) = (r.id(), false);
        // The same backup found again is the same place, wherever it is now. A copy of it is not,
        // while the first one is still where it was.
        let m = self.m();
        let moved = |o: &Place| match (&o.at, &p.at) {
            (a, b) if a.is_online() && b.is_online() => true,
            (Where::Folder { path: a }, Where::Folder { path: b }) => crate::machine::same_path(a, b) || storage::locate(&m, o).is_none_or(|now| crate::machine::same_path(&now, b)),
            (a, b) => a == b,
        };
        if let Some(o) = storage::list(&self.db)?.into_iter().find(|x| x.repo == p.repo && x.id != p.id && moved(x)) {
            if let Some(s) = self.db.get::<String>(&format!("secret:{}", p.id))? {
                self.db.set(&format!("secret:{}", o.id), &s)?;
                self.db.unset(&format!("secret:{}", p.id))?;
            }
            p = Place { at: p.at, volume: p.volume, cloud: p.cloud, ..o };
        }
        if remember {
            p.remembered = true;
            storage::keep_key(&self.db, &p.id, r.key())?;
        }
        storage::put(&self.db, &p)?;
        self.repos.lock().unwrap().insert(p.id.clone(), r.clone());
        self.fresh(&mut p, &r)?;
        Ok((p, r))
    }
    fn place_new(&self, a: &Args) -> Result<Value> {
        let m = self.look_again();
        let pass = a.s("passphrase")?;
        long_enough(&pass)?;
        let p = self.fresh_place(&m, self.wanted_at(a)?, a.or("name")?);
        if let Where::File { .. } = &p.at {
            return Err(Error::new(Code::DestinationUnsupported, "a single file can’t take new backups. Choose a folder"));
        }
        // One sheet of paper should open everything, which needs the open vault that knows the key.
        let kept = if self.vault.exists() && !a.or::<bool>("own_key")? { self.kept_recovery()? } else { None };
        let same = kept.is_some();
        let rk = kept.unwrap_or_else(RecoveryKey::random);
        if let Where::Folder { path } = &p.at {
            std::fs::create_dir_all(path)?;
        }
        let store = self.store_for(a, &m, &p)?;
        let r = Repo::init_with(store, &pass, self.cost(), &rk).inspect_err(|_| {
            let _ = self.db.unset(&format!("secret:{}", p.id));
        })?;
        self.db.set(&format!("proven:{}", r.id()), &now())?;
        let (p, _) = self.settle(p, r, a.or("remember")?)?;
        self.db.note("places", &format!("added {}", p.name), false);
        out(json!({ "place": self.place_row(&self.m(), &p)?, "recovery": (!same).then(|| rk.text().to_string()) }))
    }
    fn place_open(&self, a: &Args) -> Result<Value> {
        let m = self.look_again();
        let mut p = match a.opt::<String>("id")? {
            Some(id) => storage::get(&self.db, &id)?,
            None => self.fresh_place(&m, self.wanted_at(a)?, a.or("name")?),
        };
        // Another PC's settings only know the name of an access key.
        match (&mut p.at, a.opt::<String>("key_id")?) {
            (Where::S3(b), Some(k)) => b.key_id = k,
            (Where::Dav(f), Some(k)) => f.user = k,
            _ => {}
        }
        let store = self.store_for(a, &m, &p)?;
        let parts: Vec<String> = a.or("parts")?;
        let rk = match a.opt::<String>("recovery")? {
            Some(t) => Some(RecoveryKey::parse(&t)?),
            None if !parts.is_empty() => Some(shares::join(&parts.iter().map(|p| shares::Part::parse(p)).collect::<Result<Vec<_>>>()?)?),
            None => None,
        };
        let r = match &rk {
            Some(rk) => Repo::open_with_recovery(store, rk)?,
            None => Repo::open(store, &a.s("passphrase")?)?,
        };
        if rk.is_none() {
            self.db.set(&format!("proven:{}", r.id()), &now())?;
        }
        let (p, _) = self.settle(p, r, a.or("remember")?)?;
        out(json!({ "place": self.place_row(&self.m(), &p)? }))
    }

    /// Reads which backups are there now, and notices when some are missing.
    pub(super) fn fresh(&self, p: &mut Place, r: &Arc<Repo>) -> Result<(Vec<Snapshot>, usize)> {
        let (all, bad) = r.all_snapshots()?;
        let ids: Vec<String> = all.iter().map(Snapshot::hex).chain(bad).collect();
        if ids.iter().any(|i| !p.seen.contains(i)) && !p.seen.is_empty() {
            r.load_index()?; // Another PC wrote here.
        }
        let missing = p.seen.iter().filter(|i| !ids.contains(i)).count();
        if missing == 0 {
            p.seen = ids;
        }
        let trashed: HashSet<String> = r.trashed()?.iter().map(|t| crypto::hex(&t.0.0)).collect();
        let live: Vec<Known> = all.iter().map(Known::of).filter(|k| !trashed.contains(&k.id)).collect();
        self.db.set(&format!("known:{}", p.id), &live)?;
        storage::put(&self.db, p)?;
        Ok((all, missing))
    }

    // ---- backups ---------------------------------------------------------------------

    fn read_back(&self, place: &str) -> Result<BTreeMap<String, i64>> {
        Ok(self.db.get(&format!("packs:{place}"))?.unwrap_or_default())
    }
    pub(super) fn damaged(&self, place: &str) -> Result<Vec<(String, String)>> {
        Ok(self.db.get(&format!("damaged:{place}"))?.unwrap_or_default())
    }
    fn backup_row(&self, s: &Snapshot, place: &str, r: &Repo) -> Result<Value> {
        let hex = s.hex();
        let bad: Vec<String> = self.damaged(place)?.into_iter().filter(|d| d.0 == hex).map(|d| d.1).take(200).collect();
        let times = self.read_back(place)?;
        let proven = bad.is_empty() && r.packs().iter().all(|p| times.contains_key(p));
        let mut v = serde_json::to_value(Known::of(s))?;
        v["stats"] = serde_json::to_value(&s.stats)?;
        v["roots"] = json!(s.roots.len());
        v["verified"] = json!(proven);
        v["damaged"] = json!(bad);
        Ok(v)
    }
    fn backups(&self, a: &Args) -> Result<Value> {
        self.look_again();
        let only = a.opt::<String>("place")?;
        let (mut rows, mut closed, mut notes) = (vec![], vec![], vec![]);
        for mut p in storage::list(&self.db)?.into_iter().filter(|p| only.as_ref().is_none_or(|o| *o == p.id)) {
            let r = match self.repo(&p.id) {
                Ok(r) => r,
                Err(e) => {
                    closed.push(json!({ "place": p.id, "name": p.name, "error": e, "known": self.db.get::<Vec<Known>>(&format!("known:{}", p.id))?.unwrap_or_default() }));
                    continue;
                }
            };
            let (all, missing) = self.fresh(&mut p, &r)?;
            if missing > 0 {
                notes.push(json!({ "place": p.id, "kind": "missing", "text": format!("{} that Iterum saw in {} are gone. Someone deleted them, or an old copy took their place.", count(missing as u64, "backup", "backups"), p.name) }));
            }
            let (pinned, trashed) = (r.pinned()?, r.trashed()?);
            for s in &all {
                let mut v = self.backup_row(s, &p.id, &r)?;
                v["place"] = json!(p.id);
                v["place_name"] = json!(p.name);
                v["pinned"] = json!(pinned.contains(&s.hex()));
                v["trashed"] = json!(trashed.iter().find(|t| t.0.0 == s.id).map(|t| t.1));
                rows.push((Known::of(s), v));
            }
        }
        // The same moment in several places is one backup with several copies.
        let copies: Vec<usize> = rows.iter().map(|(k, v)| rows.iter().filter(|(o, w)| k.same(o) && w["trashed"].is_null()).count().max(usize::from(v["trashed"].is_null()))).collect();
        for ((_, v), n) in rows.iter_mut().zip(copies) {
            v["copies"] = json!(n);
        }
        rows.sort_by_key(|(k, _)| std::cmp::Reverse(k.time));
        out(json!({ "backups": rows.into_iter().map(|r| r.1).collect::<Vec<_>>(), "closed": closed, "notes": notes }))
    }
    fn cleanup(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let (id, ids, now_) = (a.s("place")?, a.or::<Vec<String>>("trash")?, a.or::<bool>("now")?);
        let p = storage::get(&self.db, &id)?;
        if p.add_only {
            return Err(storage::only_adds());
        }
        if self.alarm()?.is_some_and(|a| a.is_sure()) {
            return Err(Error::new(Code::PolicyBlocked, "something seems to have damaged your files. Nothing is deleted until you have looked at that on the Backups page"));
        }
        self.start("cleanup", &format!("Cleaning up {}", p.name), &id.clone(), move |e, _| {
            let r = e.repo(&id)?;
            for i in &ids {
                r.trash(i)?;
            }
            // A week to change one's mind, unless the person says that there is none.
            let c = { r.cleanup(&r.write_lock(&e.who())?, if now_ { 0 } else { 7 * DAY })? };
            let mut p = storage::get(&e.db, &id)?;
            p.seen.clear();
            e.fresh(&mut p, &r)?;
            e.db.note("cleanup", &format!("{}: removed {}, freed {}", p.name, count(c.snapshots as u64, "backup", "backups"), human(c.bytes)), false);
            out(json!({ "snapshots": c.snapshots, "bytes": c.bytes }))
        })
    }
    pub(super) fn who(&self) -> String {
        format!("Iterum on {}", self.m().computer)
    }

    /// Reads data back and remembers what was proven.
    pub(super) fn check(&self, p: &mut Place, repo: &Arc<Repo>, how: How, r: &Running) -> Result<Verdict> {
        let mut times = self.read_back(&p.id)?;
        let packs = repo.packs();
        times.retain(|k, _| packs.contains(k));
        let mut these: HashSet<String> = packs.iter().filter(|k| how == How::Full || !times.contains_key(*k)).cloned().collect();
        if how == How::Part {
            let mut old: Vec<(i64, String)> = times.iter().map(|(k, t)| (*t, k.clone())).filter(|x| now() - x.0 > DAY).collect();
            old.sort();
            these.extend(old.into_iter().take(packs.len().div_ceil(12)).map(|x| x.1));
        }
        let stop = AtomicBool::new(false);
        let _awake = win::Awake::new();
        let v = repo.verify_packs(&these, &stop, &|done, total| {
            Self::listen(&r.ctl, &stop);
            self.progress(r, At { stage: "check", done, total, now: String::new() });
        })?;
        // Files count as proven only when everything read together with them was whole.
        for k in &these {
            if v.is_good() { times.insert(k.clone(), now()) } else { times.remove(k) };
        }
        let mut bad = if how == How::Full { vec![] } else { self.damaged(&p.id)? };
        bad.extend(v.affected.iter().take(5000).cloned());
        bad.extend(v.unreadable_snapshots.iter().map(|s| (s.clone(), String::new())));
        bad.sort();
        bad.dedup();
        p.last_good = v.is_good() && bad.is_empty();
        if packs.iter().all(|k| times.contains_key(k)) {
            p.last_verified = times.values().min().copied().unwrap_or_else(now);
        } else if !p.last_good {
            p.last_verified = now();
        }
        self.db.set(&format!("packs:{}", p.id), &times)?;
        self.db.set(&format!("damaged:{}", p.id), &bad)?;
        storage::put(&self.db, p)?;
        Ok(v)
    }
    fn verify(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let how = match a.or::<String>("how")?.as_str() {
            "new" => How::New,
            "part" => How::Part,
            _ => How::Full,
        };
        let id = a.s("place")?;
        let name = storage::get(&self.db, &id)?.name;
        self.repo(&id)?;
        self.start("verify", &format!("Checking {name}"), &id.clone(), move |e, r| {
            e.recorded("verify", &name, r, |_| {
                let repo = e.repo(&id)?;
                let mut p = storage::get(&e.db, &id)?;
                e.fresh(&mut p, &repo)?;
                let v = e.check(&mut p, &repo, how, r)?;
                out(json!({ "good": p.last_good, "packs": v.packs, "bytes": v.bytes, "affected": e.damaged(&id)?.into_iter().take(500).collect::<Vec<_>>(), "place": id }))
            })
        })
    }
    /// Forgets damaged pieces, so the next backup stores them again from what is still on this PC.
    fn place_repair(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let id = a.s("place")?;
        let p = storage::get(&self.db, &id)?;
        if p.add_only {
            return Err(storage::only_adds());
        }
        self.start("repair", &format!("Preparing the repair of {}", p.name), &id.clone(), move |e, r| {
            let repo = e.repo(&id)?;
            let stop = AtomicBool::new(false);
            let v = repo.verify(Depth::Full, &stop, &|done, total| {
                Self::listen(&r.ctl, &stop);
                e.progress(r, At { stage: "check", done, total, now: String::new() });
            })?;
            repo.drop_damaged(&repo.write_lock(&e.who())?, &v)?;
            e.db.set(&format!("reread:{id}"), &true)?;
            out(json!({ "pieces": v.damaged_chunks.len(), "affected": v.affected.len() }))
        })
    }

    // ---- looking at this PC ----------------------------------------------------------

    fn drives(&self) -> Result<Value> {
        let m = self.look_again();
        let s = own::get(&self.db)?;
        let seen = self.seen.read().unwrap().clone();
        let places = storage::list(&self.db)?;
        let rows: Vec<Value> = m
            .volumes
            .iter()
            .map(|d| {
                let c = s.drives.iter().find(|c| is_it(c, &d.volume));
                let mine: Vec<&Item> = seen.iter().flat_map(|s| &s.scan.items).filter(|i| i.drive == d.volume.letter && i.selected).collect();
                json!({
                    "volume": d.volume, "identity": d.volume.identity(), "fate": fate(&s.drives, &d.volume), "asked": c.is_some(), "care": c.map(|c| c.care).unwrap_or_default(),
                    "places": places.iter().filter(|p| storage::locate(&m, p).is_some_and(|at| m.drive_of(&at).is_some_and(|x| x.volume.letter == d.volume.letter))).map(|p| &p.name).collect::<Vec<_>>(),
                    "things": mine.len(), "bytes": mine.iter().map(|i| i.bytes).sum::<u64>(),
                })
            })
            .collect();
        out(json!({ "drives": rows, "confirmed": self.drives_confirmed(&m, &s)? }))
    }
    /// The answer counts for exactly these drives. A new one has to be answered for again.
    fn fingerprint(m: &Machine, s: &own::Settings) -> Vec<(String, Fate)> {
        m.volumes.iter().filter(|d| !matches!(d.volume.kind.as_str(), "network" | "optical")).map(|d| (d.volume.identity() + &d.volume.letter, fate(&s.drives, &d.volume))).collect()
    }
    fn drives_confirmed(&self, m: &Machine, s: &own::Settings) -> Result<bool> {
        Ok(self.db.get::<Vec<(String, Fate)>>("drives_confirmed")?.is_some_and(|c| Self::fingerprint(m, s).iter().all(|x| c.contains(x))))
    }
    fn drives_set(&self, a: &Args) -> Result<Value> {
        let m = self.look_again();
        let new: Vec<DriveChoice> = a.or("drives")?;
        self.with_settings(|s| {
            for mut n in new {
                if let Some(d) = m.volumes.iter().find(|d| d.volume.letter == n.letter) {
                    n.identity = d.volume.identity();
                    s.drives.retain(|c| !is_it(c, &d.volume));
                    s.drives.push(n);
                }
            }
        })?;
        let s = own::get(&self.db)?;
        if a.or("confirmed")? {
            self.db.set("drives_confirmed", &Self::fingerprint(&m, &s))?;
        }
        self.drives()
    }

    /// Reads the drives. Everything else in Iterum works with what this found.
    fn scan(&self, r: &Running, packages: Option<bool>) -> Result<Arc<Seen>> {
        let _awake = win::Awake::new();
        let m = self.look_again();
        let mut o = self.options()?;
        o.packages = packages.unwrap_or(o.packages);
        let found = scan::run(&m, &o, &r.ctl, &|t| self.progress(r, json!({ "stage": "scan", "what": t.stage, "files": t.files, "now": t.now, "items": t.items })))?;
        self.progress(r, json!({ "stage": "scan", "what": "Reading the hardware list", "items": found.items.len() }));
        let mut s = Seen { environment: env::read(&m, &found.items), hardware: hardware::here(&m), scan: found, machine: (*m).clone() };
        s.scan.items.extend(save::more_items(&m, &s.hardware, &s.environment));
        r.ctl.check()?;
        self.apply(&mut s, true);
        self.save_seen(&s)?;
        let s = Arc::new(s);
        *self.seen.write().unwrap() = Some(s.clone());
        Ok(s)
    }
    /// Brings back what the person decided before.
    pub(super) fn apply(&self, s: &mut Seen, here: bool) {
        let choices: HashMap<String, bool> = if here { own::get(&self.db).map(|s| s.choices).unwrap_or_default() } else { self.db.get("old_choices").ok().flatten().unwrap_or_default() };
        let touched: HashMap<String, Touch> = self.db.get("touched").ok().flatten().unwrap_or_default();
        if here {
            for p in self.db.get::<Vec<PathBuf>>("by_hand").ok().flatten().unwrap_or_default() {
                if let Ok(i) = scan::by_hand(&s.machine, &p)
                    && !s.scan.items.iter().any(|x| x.id == i.id)
                {
                    s.scan.items.push(i);
                }
            }
        }
        let m = s.machine.clone();
        for i in &mut s.scan.items {
            if let Some(c) = choices.get(&i.id) {
                i.selected = *c;
            }
            let Some(t) = touched.get(&i.id) else { continue };
            if let (Some(mode), Kind::Project) = (&t.mode, i.kind) {
                i.facts["mode"] = json!(mode);
            }
            i.policy = t.policy.unwrap_or(i.policy);
            if let Some(f) = &t.installer {
                i.facts["attached"] = json!(f);
            }
            for f in t.folders.iter().filter(|f| f.is_dir()) {
                let location = format!("loc:attached-{}", tag(&f.to_string_lossy()));
                if !i.parts.iter().any(|p| p.location == location) {
                    let sum = crate::extras::measure(f);
                    i.bytes += sum.bytes;
                    i.parts.push(Part { role: "data".into(), location, path: f.clone(), known: m.known_for(f).map(|(n, r)| (n.into(), r)), bytes: sum.bytes, files: sum.files, ..Default::default() });
                }
            }
        }
    }
    /// After a change to one thing: the list in memory and the one on disk follow.
    fn again(&self, a: &Args) -> Result<()> {
        let old = a.or::<String>("from")? == "old";
        let mut s = (*self.seen(a)?).clone();
        self.apply(&mut s, !old);
        if !old {
            self.save_seen(&s)?;
        }
        self.set_seen(a, Arc::new(s))
    }
    /// Remembers what goes along and what stays. The answers survive the next scan.
    fn pick(&self, a: &Args, ids: &[String], on: bool) -> Result<()> {
        if a.or::<String>("from")? == "old" {
            let mut c: HashMap<String, bool> = self.db.get("old_choices")?.unwrap_or_default();
            c.extend(ids.iter().map(|i| (i.clone(), on)));
            return self.db.set("old_choices", &c);
        }
        self.with_settings(|s| s.choices.extend(ids.iter().map(|i| (i.clone(), on))))
    }
    fn choose(&self, a: &Args) -> Result<Value> {
        let (ids, on): (Vec<String>, bool) = (a.get("ids")?, a.get("on")?);
        self.pick(a, &ids, on)?;
        let ids: HashSet<String> = ids.into_iter().collect();
        let mut s = self.seen(a)?;
        for i in Arc::make_mut(&mut s).scan.items.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.selected = on;
        }
        self.set_seen(a, s.clone())?;
        out(json!({ "things": s.scan.items.iter().filter(|i| i.selected).count(), "bytes": s.scan.items.iter().filter(|i| i.selected).map(|i| i.bytes).sum::<u64>() }))
    }
    fn accepted(&self) -> Result<HashSet<String>> {
        Ok(self.db.get("accepted")?.unwrap_or_default())
    }
    fn report(&self, seen: &Seen, saved: &scan::Saved) -> Result<scan::Report> {
        let s = own::get(&self.db)?;
        let stays: HashSet<&str> = seen.machine.volumes.iter().filter(|d| fate(&s.drives, &d.volume) == Fate::Stay).map(|d| d.volume.letter.as_str()).collect();
        Ok(scan::coverage(&seen.scan, saved, &self.key_states(&seen.scan, None)?, &|l| !stays.contains(l), &self.accepted()?))
    }
    /// What is safe of the keys: in the vault, or in the files of the last backup.
    pub(super) fn key_states(&self, s: &Scan, filed: Option<&keys::Filed>) -> Result<HashMap<String, keys::State>> {
        let last = if filed.is_none() { self.db.get("keys_filed")?.unwrap_or_default() } else { Default::default() };
        Ok(keys::states(&s.items, &keybox::kept(&self.vault, &self.db)?, self.vault.exists() && self.vault.is_saved(&self.db), filed.unwrap_or(&last)))
    }
    fn found(&self, a: &Args) -> Result<Value> {
        let s = self.seen(a)?;
        let old = a.or::<String>("from")? == "old";
        let last: Last = if old { Last::default() } else { self.db.get("last")?.unwrap_or_default() };
        let before: HashSet<String> = self.db.get("met")?.unwrap_or_default();
        let new: Vec<&str> = if old || before.is_empty() { vec![] } else { scan::newer(&before, &s.scan).iter().map(|i| i.id.as_str()).collect() };
        out(json!({
            "time": s.scan.time, "seconds": s.scan.seconds, "computer": s.machine.computer, "user": s.machine.user, "windows": s.machine.windows,
            "items": s.scan.items, "areas": s.scan.areas, "volumes": s.machine.volumes, "notes": s.scan.notes, "no_history": s.scan.no_history,
            "hardware": s.hardware, "report": self.report(&s, &last.items)?, "new": new, "touched": self.db.get::<HashMap<String, Touch>>("touched")?.unwrap_or_default(),
        }))
    }
    pub(super) fn choices(&self, a: &Args, seen: &Seen) -> Result<save::Choices> {
        let s = own::get(&self.db)?;
        // Only what can be fetched, or what the person attached.
        let can = |i: &&Item| i.selected && matches!(i.kind, Kind::App | Kind::MyApp | Kind::Tool) && ((i.source.kind == "winget" && s.looking.online != Some(false)) || !i.fact("attached").is_empty());
        let installers = match s.backup.installers.as_str() {
            "all" => seen.scan.items.iter().filter(can).map(|i| i.id.clone()).collect(),
            "hard" => seen.scan.items.iter().filter(can).filter(|i| i.group == Group::Hard || !i.fact("attached").is_empty()).map(|i| i.id.clone()).collect(),
            _ => HashSet::new(),
        };
        Ok(save::Choices { name: a.or("name")?, exclude: s.exclude(), download_cloud: a.opt("download_cloud")?.unwrap_or(s.backup.download_cloud), reread: a.or("reread")?, installers })
    }

    // ---- making a backup -------------------------------------------------------------

    fn backup(self: &Arc<Self>, a: &Args, r: &Running, scheduled: bool) -> Result<Value> {
        let old = a.or::<String>("from")? == "old";
        // A few hundred bytes, in a second or two, and useful before anything was looked at.
        let small = a.or::<String>("only")? == "vault";
        if small && (old || !self.vault.exists()) {
            return Err(Error::new(Code::NeverSeen, "there is no vault here yet"));
        }
        let id = a.s("place")?;
        let repo = self.repo(&id)?;
        let mut p = storage::get(&self.db, &id)?;
        if matches!(p.at, Where::File { .. }) {
            return Err(Error::new(Code::DestinationUnsupported, "a single file can’t take new backups. Choose a folder"));
        }
        let fresh = !scheduled && !a.or::<bool>("scan")?;
        let mut seen = match self.seen(a) {
            _ if small => Arc::new(Seen { machine: (*self.look_again()).clone(), ..Default::default() }),
            Ok(s) if fresh || old => s,
            _ => self.scan(r, None)?,
        };
        let s = own::get(&self.db)?;
        let met: HashSet<String> = self.db.get("met")?.unwrap_or_default();
        let mut waiting = vec![];
        if scheduled && !met.is_empty() {
            // Nobody has looked at new things yet. Only the kinds the person named come along by themselves.
            let new: HashSet<String> = scan::newer(&met, &seen.scan).iter().map(|i| i.id.clone()).collect();
            for i in Arc::make_mut(&mut seen).scan.items.iter_mut().filter(|i| i.selected && new.contains(&i.id) && !s.choices.contains_key(&i.id)) {
                let kind = serde_json::to_value(i.kind)?.as_str().unwrap_or("").to_string();
                if !s.backup.include_new.contains(&kind) {
                    i.selected = false;
                    waiting.push(i.name.clone());
                }
            }
        }
        let m = if old { Arc::new(seen.machine.clone()) } else { self.m() };
        // Variables change more often than apps do.
        let environment = if old { seen.environment.clone() } else { env::read(&m, &seen.scan.items) };
        let mut c = self.choices(a, &seen)?;
        let reread = format!("reread:{id}");
        c.reread |= self.db.get(&reread)?.unwrap_or(false) && !small;
        let mut records = BTreeMap::new();
        let vault = if old { None } else { self.vault.sealed()? };
        if let Some(v) = &vault {
            records.insert("vault".to_string(), v.clone());
        }
        if s.backup.with_settings && !old && !small {
            records.insert("settings".into(), serde_json::to_vec(&own::export(&self.db)?)?);
        }
        let hoped: scan::Saved = seen.scan.items.iter().filter(|i| i.selected).map(|i| (i.id.clone(), vec![])).collect();
        records.insert("coverage".into(), serde_json::to_vec(&self.report(&seen, &hoped)?)?);
        let (shadows, ends, mut notes) = if a.or("open_files")? && !old { self.shadows(&m, &seen, &c) } else { Default::default() };
        let copied = Mutex::new(Progress::default());
        let x = save::Input { m: &m, hands: &*self.hands, scan: &seen.scan, hardware: &seen.hardware, environment: &environment, recipes: &own::own_recipes(&self.db)?, choices: &c, records, data: &self.data, shadows };
        let done = save::run(&repo, x, &r.ctl, &|t| {
            *copied.lock().unwrap() = t.clone();
            let mut v = serde_json::to_value(t).unwrap_or_default();
            v["stage"] = json!("copy");
            self.progress(r, v);
        });
        for id in ends {
            if let Err(e) = self.hands.admin(&admin::Op::ShadowEnd { id }) {
                notes.push(format!("A shadow copy is still there: {}.", e.message));
            }
        }
        let done = done?;
        let hex = done.snapshot.hex();
        // From here on the backup exists, whatever a check says about it.
        if small {
            if let Some(v) = &vault {
                self.vault.mark_saved(&self.db, v)?;
            }
        } else {
            self.db.unset(&reread)?;
        }
        if !old && !small {
            p.last_backup = done.snapshot.time;
            self.db.set("last", &Last { snapshot: hex.clone(), place: id.clone(), items: done.items })?;
            self.db.set("keys_filed", &save::filed(&repo, &done.snapshot, &seen.scan.items)?)?;
            self.db.set("met", &seen.scan.items.iter().map(|i| &i.id).chain(&met).collect::<HashSet<_>>())?;
            if let Some(v) = &vault {
                self.vault.mark_saved(&self.db, v)?;
            }
        }
        self.fresh(&mut p, &repo)?;
        let how = match a.or::<String>("check")?.as_str() {
            "none" => None,
            "full" => Some(How::Full),
            _ if c.reread => Some(How::Full),
            _ if scheduled => Some(How::Part),
            _ => Some(How::New),
        };
        let checked = how.map(|h| self.check(&mut p, &repo, h, r));
        let st = &done.snapshot.stats;
        let alarm = if old || small { None } else { self.watch_over(&repo, &p, &done.snapshot, None) };
        out(json!({
            "place": id, "place_name": p.name, "snapshot": hex, "name": done.snapshot.name, "time": done.snapshot.time, "stats": st, "unchanged": copied.lock().unwrap().unchanged,
            "problems": done.problems.iter().take(500).collect::<Vec<_>>(), "problem_count": done.problems.len(),
            "checked": checked.as_ref().is_some_and(|c| c.as_ref().is_ok_and(Verdict::is_good)), "check_error": checked.and_then(|c| c.err()), "good": p.last_good,
            "waiting": waiting, "notes": notes, "much_changed": alarm.is_some(), "vault": vault.is_some(), "scheduled": scheduled,
        }))
    }
    /// Compares with the backup before. When something seems to ruin files, that one is kept for good.
    pub(super) fn watch_over(&self, repo: &Arc<Repo>, p: &Place, now_: &Snapshot, with: Option<Snapshot>) -> Option<alarm::Alarm> {
        let look = || -> Result<Option<alarm::Alarm>> {
            let mut all = repo.snapshots()?;
            all.retain(|s| s.computer == now_.computer && s.user == now_.user && !s.roots.is_empty() && s.id != now_.id && s.time <= now_.time);
            // While an alarm is open, the last good backup is the measure, not the first bad one.
            let open = self.alarm()?.filter(|o| o.place == p.id && !o.before.is_empty());
            let good = open.as_ref().and_then(|o| all.iter().position(|s| s.hex() == o.before)).map(|n| all.swap_remove(n));
            let Some(before) = good.or(with).or_else(|| all.into_iter().max_by_key(|s| s.time)) else { return Ok(None) };
            let Some(mut a) = alarm::look(repo, &before, now_)? else { return Ok(None) };
            (a.place, a.place_name) = (p.id.clone(), p.name.clone());
            if let Some(o) = open.filter(|o| o.before == a.before) {
                a.pinned = o.pinned;
            } else {
                a.pinned = !repo.pinned()?.contains(&a.before) && repo.pin(&a.before, true).is_ok();
            }
            self.db.set("much_changed", &a)?;
            Ok(Some(a))
        };
        look().unwrap_or_else(|e| {
            self.db.note("guard", &e.to_string(), false);
            None
        })
    }
    pub(super) fn alarm(&self) -> Result<Option<alarm::Alarm>> {
        self.db.get("much_changed")
    }
    /// The person says that all is well.
    fn all_is_well(&self) -> Result<Value> {
        if let Some(a) = self.alarm()? {
            if a.pinned && let Ok(r) = self.repo(&a.place) {
                let _ = r.pin(&a.before, false);
            }
            self.db.unset("much_changed")?;
        }
        NOTHING
    }
    /// A frozen view of the drives, so files that are open can be read. Without it the backup still works.
    fn shadows(&self, m: &Machine, seen: &Seen, c: &save::Choices) -> (HashMap<PathBuf, PathBuf>, Vec<String>, Vec<String>) {
        let (mut at, mut ends, mut notes) = (HashMap::new(), vec![], vec![]);
        let (roots, ..) = save::preview(m, &seen.scan, c);
        for d in m.volumes.iter().filter(|d| d.volume.file_system == "NTFS" && roots.iter().any(|r| m.drive_of(&r.path).is_some_and(|x| x.mount == d.mount))) {
            match self.hands.admin(&admin::Op::Shadow { drive: d.volume.letter.clone() }) {
                Ok(v) => {
                    at.insert(d.mount.clone(), PathBuf::from(v["at"].as_str().unwrap_or("")));
                    ends.push(v["id"].as_str().unwrap_or("").to_string());
                }
                Err(e) => {
                    notes.push(format!("Files that are open on {} may be missing: {}.", d.volume.letter, e.message));
                    if e.code == Code::AdminRequired {
                        break; // Asking again for the next drive would only annoy.
                    }
                }
            }
        }
        (at, ends, notes)
    }

    // ---- looking inside --------------------------------------------------------------

    fn look_out(self: &Arc<Self>, a: &Args) -> Result<Value> {
        #[derive(Deserialize)]
        struct Pick {
            location: String,
            #[serde(default)]
            path: String,
        }
        let (place, picks, to, s) = (a.s("place")?, a.get::<Vec<Pick>>("picks")?, a.get::<PathBuf>("to")?, self.snap(a)?);
        self.start("out", "Copying out of a backup", &place.clone(), move |e, r| {
            e.recorded("out", &format!("Copied to {}", to.display()), r, |run| {
                let (repo, m) = (e.repo(&place)?, e.m());
                std::fs::create_dir_all(&to)?;
                let (mut sum, mut first) = (files::Outcome::default(), None);
                for (n, p) in picks.iter().enumerate() {
                    let root = s.roots.iter().find(|x| x.location == p.location).ok_or_else(|| Error::new(Code::NeverSeen, "that folder is not in this backup"))?;
                    let name = match p.path.rsplit('/').next().filter(|n| !n.is_empty()) {
                        Some(n) => n.to_string(),
                        None => Path::new(&root.original).file_name().map_or(root.name.clone(), |n| n.to_string_lossy().into_owned()),
                    };
                    // Never on top of something. The second copy gets a number.
                    let (stem, ext) = name.rsplit_once('.').filter(|x| !x.0.is_empty()).map_or((name.as_str(), String::new()), |x| (x.0, format!(".{}", x.1)));
                    let dest = (1..).map(|n| to.join(if n == 1 { name.clone() } else { format!("{stem} ({n}){ext}") })).find(|p| !p.exists()).expect("some number is free");
                    let (tree, folder, c) = files::locate(&repo, root, &p.path, &dest, &files::Choices { all: Some(files::Choice::Both), ..Default::default() })?;
                    let step = format!("out:{n}");
                    let f = files::Restore { repo: &repo, db: &e.db, m: &m, data: &e.data, run, step: &step, ctl: &r.ctl, moved: &|_| None, old_sid: None };
                    let o = f.folder(&tree, &folder, &c, &|done, total, now| e.progress(r, At { stage: "out", done, total, now: now.into() }))?;
                    first.get_or_insert(dest);
                    sum.created += o.created;
                    sum.bytes += o.bytes;
                    sum.problems.extend(o.problems);
                    sum.differences.extend(o.differences);
                }
                out(json!({ "files": sum.created, "bytes": sum.bytes, "problems": sum.problems, "differences": sum.differences, "to": to, "first": first }))
            })
        })
    }
    /// This PC, as a backup made now would describe it.
    fn as_manifest(&self, s: &Seen) -> Manifest {
        let m = &s.machine;
        Manifest { schema: save::SCHEMA, time: s.scan.time, computer: m.computer.clone(), user: m.user.clone(), sid: m.sid.clone(), windows: m.windows.clone(), build: m.build, arch: m.arch.clone(), folders: m.folders.clone(), volumes: m.volumes.clone(), hardware: s.hardware.clone(), environment: s.environment.clone(), items: s.scan.items.clone(), ..Default::default() }
    }
    fn compare(&self, a: &Args) -> Result<Value> {
        let (r, s) = (self.repo(&a.s("place")?)?, self.snap(a)?);
        let c: Compared = match a.opt::<String>("with")? {
            Some(b) if b != "now" => compare(&r, &s, &r.snapshot(&b)?)?,
            _ => self.changed(&r, &s, &*self.seen(a)?)?,
        };
        let total = c.rows.len();
        out(json!({ "rows": c.rows.into_iter().take(3000).collect::<Vec<_>>(), "counts": c.counts, "total": total }))
    }
    /// What is different now. Files a backup leaves out on purpose are no news.
    fn changed(&self, r: &Repo, s: &Snapshot, seen: &Seen) -> Result<Compared> {
        let mut c = compare_with_disk(r, s, &self.as_manifest(seen))?;
        let x = own::get(&self.db)?.exclude();
        let parts: HashMap<&str, &Part> = seen.scan.items.iter().flat_map(|i| &i.parts).map(|p| (p.location.as_str(), p)).collect();
        c.rows.retain(|d| {
            if d.group != "files" || d.change != "added" {
                return true;
            }
            let name = d.path.rsplit('/').next().unwrap_or("").to_lowercase();
            let p = parts.get(d.location.as_str());
            let named = p.is_some_and(|p| (!p.include.is_empty() && !backup::wanted(&p.include, &d.path, false)) || (!p.exclude.is_empty() && backup::wanted(&p.exclude, &d.path, false)));
            !named && !backup::excluded(&x, Path::new(&d.name), &name, &[], false, d.bytes.max(0) as u64)
        });
        c.counts.clear();
        for d in &c.rows {
            *c.counts.entry(d.group.clone()).or_default() += 1;
        }
        Ok(c)
    }

    // ---- more copies -----------------------------------------------------------------

    fn copy(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let (from, to, ids) = (a.s("place")?, a.s("to")?, a.or::<Vec<String>>("snapshots")?);
        if from == to {
            return Err(Error::new(Code::DestinationUnsupported, "choose another place for the copy"));
        }
        let (source, target) = (self.repo(&from)?, self.repo(&to)?);
        let name = storage::get(&self.db, &to)?.name;
        self.start("copy", &format!("Copy to {name}"), &to.clone(), move |e, r| {
            e.recorded("copy", &name, r, |_| {
                let _awake = win::Awake::new();
                let mine = e.m();
                let mut all = source.snapshots()?;
                if ids.is_empty() {
                    // The newest one of this PC, or simply the newest.
                    let last = all.iter().rposition(|s| s.computer == mine.computer && s.user == mine.user).or(all.len().checked_sub(1)).ok_or_else(|| Error::new(Code::NeverSeen, "there is nothing to copy yet"))?;
                    all = vec![all.swap_remove(last)];
                } else {
                    all.retain(|s| ids.contains(&s.hex()));
                }
                let there: Vec<Known> = target.snapshots()?.iter().map(Known::of).collect();
                all.retain(|s| !there.iter().any(|k| k.same(&Known::of(s))));
                let total: u64 = all.iter().map(|s| s.stats.bytes).sum();
                let done = std::cell::Cell::new(0u64);
                for s in &all {
                    r.ctl.check()?;
                    source.copy_to(&target, std::slice::from_ref(s), &e.who(), &|n| {
                        r.ctl.check()?;
                        done.set(done.get() + n);
                        e.progress(r, At { stage: "copy", done: done.get().min(total), total, now: s.name.clone() });
                        Ok(())
                    })?;
                }
                let mut p = storage::get(&e.db, &to)?;
                let (now_there, _) = e.fresh(&mut p, &target)?;
                p.last_backup = now_there.iter().filter(|s| s.computer == mine.computer && s.user == mine.user).map(|s| s.time).max().unwrap_or(p.last_backup);
                let v = e.check(&mut p, &target, How::New, r)?;
                out(json!({ "copied": all.len(), "already": ids.len().max(1) - all.len().min(ids.len().max(1)), "good": v.is_good(), "place": to }))
            })
        })
    }
    fn archive(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let (place, ids, file, split) = (a.s("place")?, a.or::<Vec<String>>("snapshots")?, a.get::<PathBuf>("file")?, a.opt::<u64>("split")?);
        let repo = self.repo(&place)?;
        let one = self.snap(a)?;
        self.start("archive", &format!("Writing {}", file.file_name().unwrap_or_default().to_string_lossy()), &place, move |e, r| {
            e.recorded("archive", &file.display().to_string(), r, |_| {
                let _awake = win::Awake::new();
                let snaps = if ids.is_empty() { vec![one] } else { ids.iter().map(|i| repo.snapshot(i)).collect::<Result<_>>()? };
                let written = archive::export(&repo, &snaps, &file, split, &|done, total| e.progress(r, At { stage: "copy", done, total, now: String::new() }))?;
                // A file that nobody has read back is only a hope.
                let back = Repo::open_with_key(Arc::new(Archive::open(&file)?), repo.key().clone())?;
                let stop = AtomicBool::new(false);
                let v = back.verify(Depth::Full, &stop, &|done, total| {
                    Self::listen(&r.ctl, &stop);
                    e.progress(r, At { stage: "check", done, total, now: String::new() });
                })?;
                if !v.is_good() {
                    return Err(Error::new(Code::VerifyFailed, "the file could not be read back whole. The drive may be failing"));
                }
                let bytes: u64 = written.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
                out(json!({ "files": written, "bytes": bytes }))
            })
        })
    }
    /// The installer that works without the internet: given by the app, next to it, or from the releases.
    fn offline_setup(&self) -> Result<PathBuf> {
        if let Some(p) = self.setup.lock().unwrap().clone().filter(|p| p.is_file()) {
            return Ok(p);
        }
        let name = "Iterum-offline-setup.exe";
        let v = env!("CARGO_PKG_VERSION");
        let dir = self.data.join("setup").join(v);
        if dir.join(name).is_file() {
            return Ok(dir.join(name));
        }
        if v == "0.0.0" {
            return Err(Error::new(Code::NeverSeen, "a development build has no installer"));
        }
        let rel = web::Release { repo: "jeelnadaa/iterum".into(), release: format!("v{v}"), file: name.into() };
        let _ = std::fs::remove_dir_all(self.data.join("setup"));
        std::fs::create_dir_all(&dir)?;
        web::fetch(&*self.hands, &rel.find(&*self.hands)?, &dir, &|_| Ok(()))
    }
    fn usb(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let to: PathBuf = a.get("to")?;
        let load: usb::Load = a.or("load")?;
        let from = match load {
            usb::Load::Without => None,
            _ => Some((self.repo(&a.s("place")?)?, self.snap(a)?)),
        };
        if a.or("only_size")? {
            let w = usb::Want { to: &to, load, setup: None, recover: None, drivers: &[], sheet: "" };
            let (need, free) = usb::need(from.as_ref().map(|f| &f.1), from.as_ref().map(|f| &*f.0), &self.m(), &w);
            return out(json!({ "need": need, "free": free }));
        }
        self.start("usb", "Making a Reset USB", "", move |e, r| {
            e.recorded("usb", &to.display().to_string(), r, |_| {
                let _awake = win::Awake::new();
                e.progress(r, At { stage: "usb", now: "Getting the installer".into(), ..Default::default() });
                let setup = e.offline_setup();
                let recover = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("iterum-recover.exe"))).filter(|p| p.is_file());
                let drivers = match e.seen.read().unwrap().clone() {
                    Some(s) => hardware::first_drivers(&s.hardware.drivers),
                    None => hardware::first_drivers(&hardware::here(&e.m()).drivers),
                };
                let sheet = e.sheet(&HashSet::new())?;
                let w = usb::Want { to: &to, load, setup: setup.as_deref().ok(), recover: recover.as_deref(), drivers: &drivers, sheet: &sheet };
                let mut made = usb::make(&e.m(), from.as_ref().map(|f| (&f.0, &f.1)), &w, &r.ctl, &|what, done, total| e.progress(r, At { stage: "usb", done, total, now: what.into() }))?;
                if let Err(x) = setup {
                    made.notes.push(format!("The installer could not be fetched: {}.", x.message));
                }
                out(made)
            })
        })
    }

    // ---- by itself -------------------------------------------------------------------

    pub(super) fn moment(&self) -> Result<watch::Moment> {
        let m = self.look_again();
        let mut n = watch::Moment::now();
        n.reachable = storage::list(&self.db)?.iter().filter(|p| p.at.is_online() || storage::locate(&m, p).is_some()).map(|p| p.id.clone()).collect();
        Ok(n)
    }
    fn schedules(&self) -> Result<Value> {
        let n = self.moment()?;
        let places = storage::list(&self.db)?;
        out(own::get(&self.db)?
            .schedules
            .iter()
            .map(|s| json!({ "schedule": s, "next": watch::next(s, &n), "due": watch::due(s, &n), "place": places.iter().find(|p| p.id == s.place).map(|p| json!({ "name": p.name, "remembered": p.remembered })) }))
            .collect::<Vec<_>>())
    }
    fn schedule_set(&self, a: &Args) -> Result<Value> {
        let mut n: Schedule = a.get("schedule")?;
        let p = storage::get(&self.db, &n.place)?;
        if n.on && !p.remembered {
            return Err(Error::new(Code::AuthRequired, "nobody is there to type the passphrase when it starts. Let Windows keep the key for this place first"));
        }
        if n.on {
            n.paused.clear();
        }
        if n.id.is_empty() {
            n.id = storage::new_id();
            n.last_try = now(); // It starts at its next time, not at once.
            n.last_good = now();
        }
        self.with_settings(|s| match s.schedules.iter_mut().find(|x| x.id == n.id) {
            Some(x) => *x = Schedule { last_try: x.last_try, last_good: x.last_good, last_error: x.last_error.clone(), ..n.clone() },
            None => s.schedules.push(n.clone()),
        })?;
        out(n)
    }
    pub(super) fn run_schedules(self: &Arc<Self>, n: &watch::Moment) -> Result<()> {
        let mut last: BTreeMap<String, i64> = self.db.get("connected")?.unwrap_or_default();
        last.extend(n.reachable.iter().map(|p| (p.clone(), n.time)));
        self.db.set("connected", &last)?;
        if self.is_busy() {
            return Ok(());
        }
        let Some(s) = own::get(&self.db)?.schedules.into_iter().find(|s| watch::due(s, n) == watch::Due::Yes) else { return Ok(()) };
        let mark = |e: &Engine, f: &dyn Fn(&mut Schedule)| e.with_settings(|x| x.schedules.iter_mut().filter(|x| x.id == s.id).for_each(f));
        mark(self, &|x| x.last_try = n.time)?;
        let place = storage::get(&self.db, &s.place).map(|p| p.name).unwrap_or_default();
        let id = s.id.clone();
        let about = s.place.clone();
        let started = self.start("backup", &format!("Backup to {place}"), &about.clone(), move |e, r| {
            let v = e.recorded("backup", &place, r, |_| e.backup(&Args(json!({ "place": about })), r, true));
            e.with_settings(|x| {
                for x in x.schedules.iter_mut().filter(|x| x.id == id) {
                    match &v {
                        Ok(_) => (x.last_good, x.last_error) = (now(), String::new()),
                        // Stopping it is a decision, not a failure.
                        Err(_) if r.ctl.is_stopped() => x.last_good = now(),
                        Err(w) => x.last_error = w.message.clone(),
                    }
                }
            })?;
            v
        });
        started.map(|_| ())
    }

    pub(super) fn warnings(&self) -> Result<Vec<watch::Warning>> {
        let (m, s) = (self.m(), own::get(&self.db)?);
        let places = storage::list(&self.db)?;
        let (mut disks, mut room) = (HashMap::new(), HashMap::new());
        for p in &places {
            if let Some(d) = storage::locate(&m, p).and_then(|at| m.drive_of(&at).cloned()) {
                disks.insert(p.id.clone(), d.volume.disks.clone());
                room.insert(p.id.clone(), (d.volume.free, d.volume.total));
            }
        }
        let last = places.iter().map(|p| p.last_backup).max().unwrap_or(0);
        let met: HashSet<String> = self.db.get("met")?.unwrap_or_default();
        let accepted = self.accepted()?;
        let newer = match self.seen.read().unwrap().as_ref() {
            Some(x) if !met.is_empty() && x.scan.time > last => scan::newer(&met, &x.scan).iter().filter(|i| i.group != Group::Junk && i.kind != Kind::Driver && !accepted.contains(&i.id)).count(),
            _ => 0,
        };
        let f = watch::Facts {
            now: now(),
            places: &places,
            schedules: &s.schedules,
            disks,
            room,
            seen: self.db.get("connected")?.unwrap_or_default(),
            windows_disks: m.windows_drive().map(|d| d.volume.disks.clone()).unwrap_or_default(),
            newer: newer as u64,
            drills: self.drills()?.into_iter().filter_map(|(p, l)| Some((p, l.last()?.bad.len() as u64))).collect(),
            lone_keys: match self.seen.read().unwrap().as_ref() {
                Some(x) => {
                    let st = self.key_states(&x.scan, None)?;
                    x.scan.items.iter().filter(|i| i.group == Group::Only && !accepted.contains(&i.id) && matches!(st.get(&i.id), Some(keys::State::Nowhere | keys::State::Changed))).count() as u64
                }
                None => 0,
            },
            vault_unsaved: last > 0 && !self.vault.is_saved(&self.db),
            sick: self.sick.lock().unwrap().1.clone(),
        };
        let later: BTreeMap<String, i64> = self.db.get("later")?.unwrap_or_default();
        let mut w = watch::warnings(&f, &s.warnings, &later);
        if let Some(c) = self.alarm()?.filter(|_| !s.warnings.off.iter().any(|o| o == "much") && later.get("much").is_none_or(|t| *t <= now())) {
            w.insert(0, watch::Warning {
                id: "much".into(),
                title: if c.is_sure() { "Something may be encrypting your files" } else { "Most of your files changed at once" }.into(),
                text: match c.kind.as_str() {
                    "renamed" => format!("{} now end in “{}”, such as {}. Programs that hold files to ransom do that. The backup from before is kept for good.", count(c.files, "file", "files"), c.ending, c.examples.first().map_or("", |e| e.rsplit('/').next().unwrap_or(""))),
                    "ruined" => "Photos and documents that opened before no longer look like photos and documents. The backup from before is kept for good.".to_string(),
                    _ => format!("The last backup to {} found {} changed. If you did not do that, something may be encrypting your files. Your older backups are untouched.", c.place_name, count(c.files, "file", "files")),
                },
                brief: if c.is_sure() { "Something may be encrypting your files. Open Iterum now." } else { "Most of your files changed at once. Look at your backup." }.into(),
                button: tasks::Button { label: "See your backups".into(), does: "page".into(), with: "backups".into() },
                bad: true,
            });
        }
        Ok(w)
    }
    /// Tells the window about warnings that were not shown lately, for a Windows notification.
    pub(super) fn new_warnings(&self) -> Result<()> {
        let ask = { let g = self.sick.lock().unwrap(); now() - g.0 > 6 * 3600 };
        if ask && self.m().live {
            let s = watch::sick_drives();
            *self.sick.lock().unwrap() = (now(), s);
        }
        let mut told: BTreeMap<String, i64> = self.db.get("told")?.unwrap_or_default();
        let all = self.warnings()?;
        let new: Vec<&watch::Warning> = all.iter().filter(|w| told.get(&w.id).is_none_or(|t| now() - t > 7 * DAY)).collect();
        if new.is_empty() {
            return Ok(());
        }
        if own::get(&self.db)?.warnings.notify {
            self.say("notify", &new.iter().map(|w| json!({ "id": w.id, "text": w.brief })).collect::<Vec<_>>());
        }
        told.extend(new.iter().map(|w| (w.id.clone(), now())));
        self.db.set("told", &told)
    }

    // ---- before a reset --------------------------------------------------------------

    fn wipe_check(self: &Arc<Self>, r: &Running) -> Result<wipe::Verdict> {
        let say = |what: &str| self.progress(r, json!({ "stage": "wipe", "what": what }));
        // Old facts would make this answer worthless, so everything is looked at again.
        let seen = self.scan(r, None)?;
        let (m, s) = (self.look_again(), own::get(&self.db)?);
        say("Looking at your backups");
        let mine = |k: &Known| k.computer == m.computer && k.user == m.user;
        let mut held: Vec<(Place, Known)> = vec![];
        for p in storage::list(&self.db)? {
            let mut p = p;
            if let Ok(repo) = self.repo(&p.id) {
                self.fresh(&mut p, &repo)?;
            }
            held.extend(self.db.get::<Vec<Known>>(&format!("known:{}", p.id))?.unwrap_or_default().into_iter().filter(mine).map(|k| (p.clone(), k)));
        }
        let newest = held.iter().filter(|h| h.1.files > 0 && !h.1.quick).max_by_key(|h| h.1.time).map(|h| h.1.clone());
        let holds: Vec<&(Place, Known)> = held.iter().filter(|h| newest.as_ref().is_some_and(|n| n.same(&h.1))).collect();
        let open = holds.iter().find_map(|h| Some((self.repo(&h.0.id).ok()?, h.1.id.clone())));
        let mut saved = scan::Saved::default();
        let mut f = wipe::Facts { now: now(), scan_time: seen.scan.time, drives_confirmed: self.drives_confirmed(&m, &s)?, vault_exists: self.vault.exists(), ..Default::default() };
        if let Some(n) = &newest {
            let gone = |v: &win::Volume| fate(&s.drives, v) == Fate::Erase;
            let at = |p: &Place| storage::locate(&m, p).and_then(|a| m.drive_of(&a).map(|d| d.volume.clone()));
            let erased_disks: HashSet<u32> = m.volumes.iter().filter(|d| gone(&d.volume)).flat_map(|d| d.volume.disks.clone()).collect();
            let shares = |v: &win::Volume| !gone(v) && v.disks.iter().any(|d| erased_disks.contains(d));
            let (mut verified, mut damaged) = (false, false);
            for (p, k) in &holds {
                if let Ok(repo) = self.repo(&p.id) {
                    let row = self.backup_row(&repo.snapshot(&k.id)?, &p.id, &repo)?;
                    verified |= row["verified"] == true;
                    damaged |= row["damaged"].as_array().is_some_and(|a| !a.is_empty());
                }
            }
            f.newest = Some(Newest {
                place: holds[0].0.id.clone(),
                name: holds.iter().map(|h| h.0.name.as_str()).collect::<Vec<_>>().join(" and "),
                time: n.time,
                problems: n.problems,
                verified,
                damaged: damaged && !verified,
                erased: holds.iter().all(|h| at(&h.0).is_some_and(|v| gone(&v))),
                same_disk: !holds.iter().any(|h| at(&h.0).is_none_or(|v| !gone(&v) && !shares(&v))),
                copies: holds.len() as u64,
            });
            f.passphrase_proven = holds.iter().any(|h| self.db.get::<i64>(&format!("proven:{}", h.0.repo)).ok().flatten().is_some_and(|t| now() - t < 7 * DAY));
        }
        if let Some((repo, hex)) = &open {
            say("Comparing your files with the backup");
            let snap = repo.snapshot(hex)?;
            let man: Manifest = repo.record(&snap, "manifest")?;
            let problems: Vec<backup::Problem> = repo.record(&snap, "problems")?;
            saved = save::by_item(&man, &problems);
            f.unread = problems.iter().take(200).map(|p| format!("{}: {}", p.path, p.message)).collect();
            let c = self.changed(repo, &snap, &seen)?;
            f.changed = c.rows.iter().filter(|d| d.group == "files").count() as u64;
            f.network_drivers = man.hardware.known.then(|| man.items.iter().any(|i| i.kind == Kind::Driver && i.selected && i.facts["driver"]["class"].as_str().is_some_and(|c| c.eq_ignore_ascii_case("net"))));
            let before: HashSet<String> = man.items.iter().map(|i| i.id.clone()).collect();
            f.newer = scan::newer(&before, &seen.scan).iter().filter(|i| i.selected).map(|i| i.name.clone()).collect();
        }
        r.ctl.check()?;
        say("Looking for what would be lost");
        f.drives = m
            .volumes
            .iter()
            .filter(|d| !matches!(d.volume.kind.as_str(), "network" | "optical"))
            // A stick with a backup on it is not asked about when nobody plans to erase it.
            .map(|d| DriveFacts { letter: d.volume.letter.clone(), label: d.volume.label.clone(), fate: serde_json::to_value(fate(&s.drives, &d.volume)).ok().and_then(|v| v.as_str().map(Into::into)).unwrap_or_default(), bitlocker: d.volume.bitlocker.clone(), is_windows: d.volume.is_windows, efs_files: seen.scan.encrypted.get(&d.volume.letter).copied().unwrap_or(0), ..Default::default() })
            .collect();
        // Judged by the backup that survives, not by the last one that was made.
        let filed = match &open {
            Some((repo, hex)) => save::filed(repo, &repo.snapshot(hex)?, &seen.scan.items)?,
            None => Default::default(),
        };
        let states = self.key_states(&seen.scan, Some(&filed))?;
        let efs = seen.scan.items.iter().filter_map(|i| Some((i, keys::of(i)?))).any(|(i, k)| k.sort == keys::Sort::Encryption && !k.thumb.is_empty() && states.get(&i.id) == Some(&keys::State::Safe));
        f.drives.iter_mut().for_each(|d| d.efs_safe = efs);
        let gone = |l: &str| !f.drives.iter().any(|d| d.fate == "stay" && d.letter == l);
        let rep = scan::coverage(&seen.scan, &saved, &states, &gone, &self.accepted()?);
        f.lost = rep.rows.into_iter().filter(|x| x.lost).collect();
        let stays: HashSet<&str> = f.drives.iter().filter(|d| d.fate == "stay").map(|d| d.letter.as_str()).collect();
        let items = &seen.scan.items;
        f.limits = items.iter().filter(|i| i.selected && matches!(i.returns, Return::Help | Return::Own)).filter_map(|i| Some((i.name.clone(), i.limits.iter().find(|l| l.code.is_some())?.text.clone()))).collect();
        let dealt: HashMap<String, i64> = self.db.get("passwords_done")?.unwrap_or_default();
        f.exports = items.iter().filter(|i| i.kind == Kind::Browser).map(|i| Export { item: i.id.clone(), name: i.name.clone(), done: i.fact("browser") == "firefox" || dealt.contains_key(&i.id) }).collect();
        let clouds: Vec<String> = holds.iter().filter(|h| holds.len() == 1 && !h.0.cloud.is_empty()).map(|h| h.0.cloud.clone()).collect();
        let x = vault::TrapInput { cloud: &clouds, saved: self.vault.is_saved(&self.db), windows_account: None };
        f.traps = if self.vault.exists() { self.vault.read(|c| vault::traps(Some(c), &x)).unwrap_or_else(|_| vault::traps(None, &x)) } else { vault::traps(None, &vault::TrapInput { saved: true, ..x }) };
        for i in items.iter().filter(|i| i.kind == Kind::Project && !stays.contains(i.drive.as_str())) {
            let Ok(g) = serde_json::from_value::<crate::projects::Repository>(i.facts["repository"].clone()) else { continue };
            if !g.is_elsewhere() && !saved.contains_key(&i.id) {
                let mut w = vec![];
                for (n, one, many) in [(g.changed + g.untracked, "changed file", "changed files"), (g.unpushed, "commit not pushed", "commits not pushed"), (g.stashes, "stash", "stashes")] {
                    if n > 0 {
                        w.push(count(n as u64, one, many));
                    }
                }
                f.repositories.push((i.name.clone(), if w.is_empty() { "it exists only here".into() } else { w.join(", ") }));
            }
        }
        f.plaintext = passwords::left_behind(&self.db, &self.data)?;
        f.large_left_out = items.iter().filter(|i| !i.selected && i.bytes > 1 << 30 && i.group != Group::Junk && !stays.contains(i.drive.as_str())).map(|i| (i.name.clone(), i.bytes)).collect();
        f.machines_left_out = items.iter().filter(|i| !i.selected && matches!(i.kind, Kind::Wsl | Kind::Docker)).map(|i| i.name.clone()).collect();
        f.licences = items.iter().filter(|i| i.limits.iter().any(|l| l.code == Some(Code::LicenseRequired))).map(|i| i.name.clone()).collect();
        f.sign_out = items.iter().filter(|i| ["itunes", "apple music", "kindle", "audible", "adobe", "ableton", "native access"].iter().any(|w| i.name.to_lowercase().starts_with(w))).map(|i| i.name.clone()).collect();
        f.passkeys = items.iter().filter(|i| i.limits.iter().any(|l| l.code == Some(Code::HardwareBound) && l.text.starts_with("Passkeys"))).map(|i| i.name.clone()).collect();
        let v = wipe::check(&f, &self.accepted()?);
        self.db.set("wipe", &v)?;
        Ok(v)
    }

    /// The page for the drawer. Entries of the vault are on it only when they were chosen.
    pub(super) fn sheet(&self, entries: &HashSet<String>) -> Result<String> {
        let (m, s) = (self.m(), own::get(&self.db)?);
        let places = storage::list(&self.db)?
            .iter()
            .filter(|p| p.last_backup > 0 || self.db.get::<Vec<Known>>(&format!("known:{}", p.id)).ok().flatten().is_some_and(|k| !k.is_empty()))
            .map(|p| {
                let at = match &p.at {
                    Where::Folder { path } | Where::File { path } => path.display().to_string(),
                    Where::S3(b) => format!("Bucket {} at {}, access key {}", b.bucket, if b.endpoint.is_empty() { "Amazon S3" } else { &b.endpoint }, b.key_id),
                    Where::Dav(f) => format!("Online folder {}, name {}", f.url, f.user),
                };
                (p.name.clone(), format!("{at}. Last backup {}.", date(p.last_backup)))
            })
            .collect();
        let limits = match self.seen.read().unwrap().as_ref() {
            Some(x) => x.scan.items.iter().filter(|i| i.selected && matches!(i.returns, Return::Help | Return::Own)).filter_map(|i| Some(format!("{}: {}", i.name, i.limits.iter().find(|l| l.code.is_some())?.text))).take(60).collect(),
            None => vec![],
        };
        let picked = if entries.is_empty() { vec![] } else { self.vault.reveal(entries)? };
        Ok(wipe::sheet(&Sheet {
            computer: m.computer.clone(),
            date: date(now()),
            places,
            has_recovery_key: true,
            shares: self.db.get("shares")?,
            drives: m.volumes.iter().filter(|d| s.drives.iter().any(|c| is_it(c, &d.volume))).map(|d| (format!("{} {}", d.volume.letter, d.volume.label), match fate(&s.drives, &d.volume) { Fate::Erase => "Is erased", Fate::Stay => "Stays. Do not touch it during setup.", Fate::Unsure => "Not decided" }.to_string())).collect(),
            tasks: tasks::open(&self.db)?.iter().map(|t| t.title.clone()).collect(),
            limits,
            entries: picked.into_iter().map(|e| (e.now.title.clone(), e.now.fields.iter().filter(|f| f.kind != iterum_format::vault::FieldKind::File).map(|f| (f.name.clone(), f.value.expose().to_string())).collect())).collect(),
        }))
    }
}

pub(super) fn long_enough(p: &str) -> Result<()> {
    if p.chars().count() < 8 { Err(Error::new(Code::PolicyBlocked, "a passphrase needs at least 8 characters. Four random words are easy to remember and hard to guess")) } else { Ok(()) }
}
fn is_it(c: &DriveChoice, v: &win::Volume) -> bool {
    let id = v.identity();
    if c.identity.is_empty() || id.is_empty() { c.letter == v.letter } else { c.identity == id }
}
/// The drive with Windows is what a reset erases, unless the person says otherwise.
pub(super) fn fate(all: &[DriveChoice], v: &win::Volume) -> Fate {
    match all.iter().find(|c| is_it(c, v)) {
        Some(c) => c.fate,
        None if v.is_windows => Fate::Erase,
        None => Fate::Unsure,
    }
}
