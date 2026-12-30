//! Reads chosen folders into a snapshot. One unreadable file never stops the rest, and never
//! goes unmentioned.

use crate::machine::Machine;
use crate::win;
use iterum_format::repo::{Blob, Root, Snapshot, Stats, Writer};
use iterum_format::tree::{ChunkId, Node, NodeKind, Stream, Tree};
use iterum_format::{Code, Error, Repo, Result, now};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Pause, resume and stop, shared between the window and a run.
#[derive(Clone, Default)]
pub struct Control(Arc<(Mutex<(bool, bool)>, Condvar)>);
impl Control {
    pub fn pause(&self, on: bool) {
        self.0.0.lock().unwrap().0 = on;
        self.0.1.notify_all();
    }
    pub fn stop(&self) {
        self.0.0.lock().unwrap().1 = true;
        self.0.1.notify_all();
    }
    pub fn is_paused(&self) -> bool {
        self.0.0.lock().unwrap().0
    }
    pub fn is_stopped(&self) -> bool {
        self.0.0.lock().unwrap().1
    }
    /// Waits while paused. An error means the run was stopped.
    pub fn check(&self) -> Result<()> {
        let mut g = self.0.0.lock().unwrap();
        while g.0 && !g.1 {
            g = self.0.1.wait(g).unwrap();
        }
        if g.1 { Err(stopped()) } else { Ok(()) }
    }
}
pub fn stopped() -> Error {
    Error::new(Code::ExcludedByUser, "stopped")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Progress {
    pub files: u64,
    pub bytes: u64,
    /// Bytes that did not have to be read again.
    pub unchanged: u64,
    pub total_files: u64,
    pub total_bytes: u64,
    pub now: String,
    pub root: String,
    pub added: u64,
    pub problems: u64,
}

/// Something that could not be saved, or not perfectly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub location: String,
    pub path: String,
    pub code: Code,
    pub message: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Exclude {
    /// Folder or file names, `*` and `?` allowed: `*.tmp`, `node_modules`.
    pub names: Vec<String>,
    /// Whole paths.
    pub paths: Vec<PathBuf>,
    /// Leave out what tools can build again, such as `node_modules` beside a `package.json`.
    pub rebuildable: bool,
    /// Files above this size, in bytes. 0 means no limit.
    pub larger_than: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct JobRoot {
    pub location: String,
    pub name: String,
    pub path: PathBuf,
    pub known_folder: Option<String>,
    /// When given, only these patterns below `path`: `settings.json`, `snippets/**`.
    pub include: Vec<String>,
    pub exclude: Exclude,
}

#[derive(Default)]
pub struct Job {
    pub name: String,
    pub roots: Vec<JobRoot>,
    /// Extra records by name: `manifest`, `coverage`, `settings`.
    pub records: BTreeMap<String, Vec<u8>>,
    /// Download files that only exist online.
    pub download_cloud: bool,
    /// Read everything again, even files that look unchanged.
    pub reread: bool,
    pub total_files: u64,
    pub total_bytes: u64,
    /// Drive mount → the same drive as it was a moment ago, for files that are in use.
    pub shadows: HashMap<PathBuf, PathBuf>,
    /// What already went wrong while the job was prepared.
    pub early: Vec<Problem>,
}

/// What changed since the last backup, as far as Windows told.
#[derive(Clone, Debug, Default)]
pub struct Touched {
    /// Something was missed, so everything is looked at. That is still quick: unchanged files are not read.
    pub all: bool,
    /// Folders that have to be listed again: those with a change in them, and all above.
    ways: HashSet<String>,
    /// Folders that are new or were swapped. Nothing below them is taken for granted.
    deep: HashSet<PathBuf>,
}
impl Touched {
    fn key(p: &Path) -> String {
        p.to_string_lossy().replace('/', "\\").trim_start_matches(r"\\?\").trim_end_matches('\\').to_lowercase()
    }
    pub fn everything() -> Self {
        Self { all: true, ..Default::default() }
    }
    pub fn is_empty(&self) -> bool {
        !self.all && self.ways.is_empty()
    }
    /// `whole`: the name itself is new, gone or another one now, not only what is in it.
    pub fn add(&mut self, p: &Path, whole: bool) {
        if self.all {
            return;
        }
        for a in p.ancestors() {
            if !self.ways.insert(Self::key(a)) && a != p {
                break;
            }
        }
        if whole {
            self.deep.insert(p.into());
        }
        if self.ways.len() > 50_000 || self.deep.len() > 5000 {
            *self = Self::everything();
        }
    }
    pub fn join(&mut self, o: Self) {
        if self.all || o.all {
            return *self = Self::everything();
        }
        self.ways.extend(o.ways);
        self.deep.extend(o.deep);
    }
    fn has(&self, dir: &Path) -> bool {
        self.all || self.ways.contains(&Self::key(dir)) || self.deep.iter().any(|d| crate::machine::starts_with(dir, d))
    }
}

/// Changed files above this wait for the next whole backup: disks of virtual machines, mail stores.
const LARGE: u64 = 1 << 30;

struct Run<'a> {
    /// Only for a quick backup. What is not touched stays as the backup before has it.
    touched: Option<&'a Touched>,
    /// Files and bytes of the old lists that were gone through again.
    before: Mutex<(u64, u64)>,
    /// What could not be read right now. The version from before stays, and it is tried again.
    later: Mutex<Vec<PathBuf>>,
    w: &'a Writer<'a>,
    job: &'a Job,
    ctl: &'a Control,
    tell: &'a (dyn Fn(&Progress) + Sync),
    p: Mutex<(Progress, Instant)>,
    stats: Mutex<Stats>,
    problems: Mutex<Vec<Problem>>,
    links: Mutex<HashMap<u64, u64>>,
    /// Bytes read so far of the file being worked on, so large files show movement.
    live: AtomicU64,
}

pub fn run(repo: &Arc<Repo>, m: &Machine, job: &Job, ctl: &Control, tell: &(dyn Fn(&Progress) + Sync)) -> Result<(Snapshot, Vec<Problem>)> {
    let started = Instant::now();
    let _awake = win::Awake::new();
    let guard = repo.write_lock(&format!("Iterum on {}", m.computer))?;
    let before = repo.snapshots()?.into_iter().rfind(|s| s.computer == m.computer && s.user == m.user);
    let w = Writer::new(repo);
    let r = Run {
        touched: None,
        before: Mutex::default(),
        later: Mutex::default(),
        w: &w,
        job,
        ctl,
        tell,
        p: Mutex::new((Progress { total_files: job.total_files, total_bytes: job.total_bytes, ..Default::default() }, Instant::now() - Duration::from_secs(1))),
        stats: Mutex::default(),
        problems: Mutex::new(job.early.clone()),
        links: Mutex::default(),
        live: AtomicU64::new(0),
    };
    let mut roots = Vec::new();
    for root in &job.roots {
        ctl.check()?;
        r.p.lock().unwrap().0.root = root.name.clone();
        let old = before.as_ref().and_then(|s| s.roots.iter().find(|o| o.location == root.location)).map(|o| o.tree);
        let was = r.stats.lock().unwrap().clone();
        let tree = match std::fs::symlink_metadata(win::verbatim(&root.path)) {
            Ok(meta) if meta.is_dir() => match r.folder(root, &root.path, "", old.as_ref()) {
                Ok(t) => t,
                Err(e) if fatal(&e) => return Err(e),
                Err(e) => {
                    r.problem(root, "", &e, 0);
                    continue;
                }
            },
            // A single file is kept in a folder of its own.
            Ok(meta) => {
                let old = old.map(|t| repo.tree(&t)).transpose().unwrap_or(None).and_then(|t| t.nodes.into_iter().next());
                let name = root.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let n = r.node(root, &root.path, &name, &name, &meta, old.as_ref())?;
                w.tree(&Tree { nodes: n.into_iter().collect() })?
            }
            Err(e) => {
                r.problem(root, "", &e.into(), 0);
                continue;
            }
        };
        let s = r.stats.lock().unwrap();
        roots.push(Root {
            location: root.location.clone(),
            name: root.name.clone(),
            original: root.path.display().to_string(),
            known_folder: root.known_folder.clone(),
            volume: m.drive_of(&root.path).map(|d| serde_json::to_value(&d.volume)).transpose()?.unwrap_or_default(),
            tree,
            single: !root.path.is_dir(),
            files: s.files - was.files,
            bytes: s.bytes - was.bytes,
        });
    }
    ctl.check()?;
    let problems = r.problems.into_inner().unwrap();
    let mut stats = r.stats.into_inner().unwrap();
    stats.problems = problems.len() as u64;
    stats.seconds = started.elapsed().as_secs();
    let mut records: BTreeMap<String, Blob> = job.records.iter().map(|(n, b)| Ok((n.clone(), w.blob(b)?))).collect::<Result<_>>()?;
    records.insert("problems".into(), w.record(&problems)?);
    let s = Snapshot {
        time: now(),
        parent: before.map(|b| ChunkId(b.id)),
        name: job.name.clone(),
        computer: m.computer.clone(),
        user: m.user.clone(),
        made_with: format!("Iterum {}", env!("CARGO_PKG_VERSION")),
        roots,
        stats,
        records,
        ..Default::default()
    };
    Ok((repo.commit(&guard, &w, s)?, problems))
}

/// A backup of what changed, on top of `last`. Everything else is taken over from there as it is.
#[derive(Default)]
pub struct Quick {
    /// `None` when nothing in the files is different.
    pub snapshot: Option<Snapshot>,
    pub changed: u64,
    /// Files that were in use. They belong to the next one.
    pub later: Vec<PathBuf>,
}
pub fn quick(repo: &Arc<Repo>, m: &Machine, last: &Snapshot, roots: &[JobRoot], touched: &Touched, vault: Option<&[u8]>, ctl: &Control, tell: &(dyn Fn(&Progress) + Sync)) -> Result<Quick> {
    let started = Instant::now();
    let guard = repo.write_lock(&format!("Iterum on {}", m.computer))?;
    let w = Writer::new(repo);
    let job = Job::default();
    let r = Run { touched: Some(touched), before: Mutex::default(), later: Mutex::default(), w: &w, job: &job, ctl, tell, p: Mutex::new((Progress::default(), Instant::now())), stats: Mutex::default(), problems: Mutex::default(), links: Mutex::default(), live: AtomicU64::new(0) };
    let (mut now_, mut changed) = (last.roots.clone(), 0);
    for root in roots.iter().filter(|x| touched.has(&x.path)) {
        ctl.check()?;
        // A folder that moved or is new belongs into a whole backup.
        let Some(at) = now_.iter_mut().find(|o| o.location == root.location && crate::machine::same_path(Path::new(&o.original), &root.path)) else { continue };
        let Ok(meta) = std::fs::symlink_metadata(win::verbatim(&root.path)) else { continue };
        if meta.is_dir() == at.single {
            continue;
        }
        let (was, gone) = (r.stats.lock().unwrap().clone(), *r.before.lock().unwrap());
        let tree = if meta.is_dir() {
            match r.folder(root, &root.path, "", Some(&at.tree)) {
                Ok(t) => t,
                Err(e) if fatal(&e) => return Err(e),
                Err(_) => {
                    r.later.lock().unwrap().push(root.path.clone());
                    continue;
                }
            }
        } else {
            let old = repo.tree(&at.tree)?.nodes.into_iter().next();
            if let Some(o) = &old {
                r.listed(o);
            }
            let name = root.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let n = r.node(root, &root.path, &name, &name, &meta, old.as_ref())?;
            w.tree(&Tree { nodes: n.into_iter().collect() })?
        };
        w.flush()?;
        // The time of a folder also changes when a program puts a file in and takes it out again.
        let n = repo.compare(Some(&at.tree), Some(&tree))?.len() as u64;
        if n == 0 {
            continue;
        }
        changed += n;
        let (s, g) = (r.stats.lock().unwrap(), r.before.lock().unwrap());
        at.files = (at.files + s.files - was.files).saturating_sub(g.0 - gone.0);
        at.bytes = (at.bytes + s.bytes - was.bytes).saturating_sub(g.1 - gone.1);
        at.tree = tree;
    }
    ctl.check()?;
    let later = std::mem::take(&mut *r.later.lock().unwrap());
    if changed == 0 && vault.is_none() {
        return Ok(Quick { later, ..Default::default() });
    }
    let mut records = last.records.clone();
    if let Some(v) = vault {
        records.insert("vault".into(), w.blob(v)?);
    }
    let seen = r.stats.lock().unwrap().clone();
    let mut other = last.other.clone();
    other.insert("quick".into(), true.into());
    let s = Snapshot {
        time: now(),
        parent: Some(ChunkId(last.id)),
        computer: m.computer.clone(),
        user: m.user.clone(),
        made_with: format!("Iterum {}", env!("CARGO_PKG_VERSION")),
        stats: Stats { files: now_.iter().map(|r| r.files).sum(), bytes: now_.iter().map(|r| r.bytes).sum(), new_files: seen.new_files, changed_files: seen.changed_files, seconds: started.elapsed().as_secs(), added: 0, ..last.stats.clone() },
        roots: now_,
        records,
        other,
        ..Default::default()
    };
    Ok(Quick { snapshot: Some(repo.commit(&guard, &w, s)?), changed, later })
}

/// Errors about the storage or the whole run, as opposed to one file.
fn fatal(e: &Error) -> bool {
    e.message.starts_with(STORAGE) || e.message == "stopped"
}
const STORAGE: &str = "The backup drive: ";

impl Run<'_> {
    fn problem(&self, root: &JobRoot, path: &str, e: &Error, size: u64) {
        self.problems.lock().unwrap().push(Problem { location: root.location.clone(), path: path.into(), code: e.code, message: e.message.clone(), size });
        self.p.lock().unwrap().0.problems += 1;
    }
    fn step(&self, now: &str, files: u64, bytes: u64, unchanged: u64) {
        let mut g = self.p.lock().unwrap();
        let (p, last) = &mut *g;
        p.files += files;
        p.bytes += bytes;
        p.unchanged += unchanged;
        if last.elapsed() > Duration::from_millis(120) {
            *last = Instant::now();
            p.now = now.into();
            p.added = self.w.added();
            let mut q = p.clone();
            drop(g);
            q.bytes += self.live.load(Relaxed);
            (self.tell)(&q);
        }
    }

    fn folder(&self, root: &JobRoot, dir: &Path, rel: &str, old: Option<&ChunkId>) -> Result<ChunkId> {
        self.ctl.check()?;
        let old = old.and_then(|o| self.w.repo().tree(o).ok()).unwrap_or_default().nodes;
        let entries: Vec<_> = std::fs::read_dir(win::verbatim(dir))?.collect();
        if self.touched.is_some() {
            let here: HashSet<String> = entries.iter().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            old.iter().filter(|o| o.kind != NodeKind::Dir || !here.contains(&o.name)).for_each(|o| self.listed(o));
        }
        let old: HashMap<String, Node> = old.into_iter().map(|n| (n.name.clone(), n)).collect();
        let names: Vec<String> = entries.iter().flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
        let nodes: Vec<Option<Node>> = entries
            .into_par_iter()
            .map(|e| {
                let e = match e {
                    Ok(e) => e,
                    Err(e) => {
                        self.problem(root, rel, &e.into(), 0);
                        return Ok(None);
                    }
                };
                let raw = e.file_name();
                let name = raw.to_string_lossy().into_owned();
                let path = dir.join(&raw);
                let below = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
                let meta = match win::true_metadata(&e) {
                    Ok(m) => m,
                    Err(e) => {
                        self.problem(root, &below, &e.into(), 0);
                        return Ok(None);
                    }
                };
                if excluded(&root.exclude, &path, &name, &names, meta.is_dir(), meta.file_size()) {
                    // The name stays, so “Where is it?” can say that it was skipped.
                    let kind = if meta.is_dir() { NodeKind::Dir } else { NodeKind::File };
                    return Ok(Some(Node { name, kind, size: if meta.is_dir() { 0 } else { meta.file_size() }, problem: Some(Code::ExcludedByUser), ..Default::default() }));
                }
                if !root.include.is_empty() && !wanted(&root.include, &below, meta.is_dir()) {
                    return Ok(None);
                }
                let mut n = self.node(root, &path, &name, &below, &meta, old.get(&name))?;
                if let Some(n) = &mut n
                    && raw.to_str().is_none()
                {
                    n.raw_name = Some(raw.encode_wide().collect());
                }
                Ok(n)
            })
            .collect::<Result<_>>()?;
        self.w.tree(&Tree { nodes: nodes.into_iter().flatten().collect() }).map_err(|e| Error::new(e.code, format!("{STORAGE}{}", e.message)))
    }

    /// Everything about one name. `None` when even that could not be read.
    fn node(&self, root: &JobRoot, path: &Path, name: &str, rel: &str, meta: &std::fs::Metadata, old: Option<&Node>) -> Result<Option<Node>> {
        self.ctl.check()?;
        let a = meta.file_attributes();
        let mut n = Node { name: name.into(), attributes: a & (win::KEEP_ATTRIBUTES | win::ENCRYPTED), modified: meta.last_write_time(), created: meta.creation_time(), ..Default::default() };
        let t = meta.file_type();
        if t.is_symlink() || t.is_symlink_dir() || t.is_symlink_file() {
            let junction = junction::exists(path).unwrap_or(false);
            n.kind = if junction { NodeKind::Junction } else { NodeKind::Link };
            let to = if junction { junction::get_target(path).ok() } else { std::fs::read_link(path).ok() };
            n.target = to.map(|t| t.to_string_lossy().into_owned());
            n.attributes |= a & 0x10; // whether it points to a folder
            return Ok(Some(n));
        }
        if t.is_dir() {
            if let (Some(t), Some(o)) = (self.touched, old)
                && !t.has(path)
                && o.kind == NodeKind::Dir
                && o.tree.is_some()
                && o.is_saved()
            {
                return Ok(Some(o.clone()));
            }
            n.kind = NodeKind::Dir;
            n.security = win::own_security(path);
            n.streams = self.streams(path).unwrap_or_default();
            match self.folder(root, path, rel, old.and_then(|o| o.tree.as_ref())) {
                Ok(t) => n.tree = Some(t),
                Err(e) if fatal(&e) => return Err(e),
                Err(_) if self.touched.is_some() && old.is_some_and(|o| o.tree.is_some()) => {
                    self.later.lock().unwrap().push(path.into());
                    return Ok(old.cloned());
                }
                Err(e) => {
                    self.problem(root, rel, &e, 0);
                    n.problem = Some(e.code);
                }
            }
            self.stats.lock().unwrap().folders += 1;
            return Ok(Some(n));
        }
        n.size = meta.file_size();
        if win::is_cloud_only(a) && !self.job.download_cloud {
            n.kind = NodeKind::CloudOnly;
            self.step(rel, 1, 0, 0);
            return Ok(Some(n));
        }
        if let Some(o) = old
            && !self.job.reread
            && o.kind == NodeKind::File
            && o.is_saved()
            && (o.size, o.modified, o.created) == (n.size, n.modified, n.created)
            && self.w.repo().has_all(&o.content)
            && o.streams.iter().all(|s| self.w.repo().has_all(&s.content))
        {
            let same = Node { attributes: n.attributes, name: n.name, ..o.clone() };
            self.count(&same, false, false);
            self.step(rel, 1, same.size, same.size);
            return Ok(Some(same));
        }
        let good = old.filter(|o| self.touched.is_some() && o.kind == NodeKind::File && o.is_saved());
        if let Some(o) = good.filter(|_| n.size > LARGE) {
            self.count(o, false, false);
            return Ok(Some(o.clone()));
        }
        let read = self.read(path, &mut n);
        if self.touched.is_some() && !matches!(read, Ok(true)) {
            read.map(|_| ()).or_else(|e| if fatal(&e) { Err(e) } else { Ok(()) })?;
            // The good version from before is worth more than none, or than an uneven new one.
            self.later.lock().unwrap().push(path.into());
            let Some(o) = good else { return Ok(None) };
            self.count(o, false, false);
            return Ok(Some(o.clone()));
        }
        match read {
            Ok(steady) => {
                self.count(&n, old.is_none(), true);
                if !steady {
                    self.problem(root, rel, &Error::new(Code::FileInUse, "it kept changing while it was read, so the copy may be uneven"), n.size);
                }
            }
            Err(e) if fatal(&e) => return Err(e),
            Err(e) => {
                let who = if e.code == Code::FileInUse { win::who_uses(path) } else { vec![] };
                let e = if who.is_empty() { e } else { Error::new(e.code, format!("open in {}", who.join(", "))) };
                self.problem(root, rel, &e, n.size);
                n.problem = Some(e.code);
                n.content.clear();
            }
        }
        self.step(rel, 1, n.size, 0);
        Ok(Some(n))
    }

    /// Something the backup before had here. Whatever is still there is counted again.
    fn listed(&self, o: &Node) {
        let add = |n: &Node| {
            if n.kind == NodeKind::File && n.is_saved() {
                let mut g = self.before.lock().unwrap();
                (g.0, g.1) = (g.0 + 1, g.1 + n.size);
            }
        };
        match &o.tree {
            Some(t) if o.kind == NodeKind::Dir => {
                let _ = self.w.repo().walk(t, &mut |_, n| {
                    add(n);
                    Ok(true)
                });
            }
            _ => add(o),
        }
    }
    fn count(&self, n: &Node, new: bool, read: bool) {
        let mut s = self.stats.lock().unwrap();
        s.files += 1;
        s.bytes += n.size;
        s.new_files += u64::from(new);
        s.changed_files += u64::from(read && !new);
    }

    /// Fills in the content. `Ok(false)` when the file would not hold still.
    fn read(&self, path: &Path, n: &mut Node) -> Result<bool> {
        let mut last = Error::new(Code::Unknown, "");
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(150 * attempt));
            }
            let f = match win::open_shared(path).map_err(Error::from).or_else(|e| self.from_shadow(path, e)) {
                Ok(f) => f,
                Err(e) if e.code == Code::FileInUse => {
                    last = e;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let before = win::facts(&f)?;
            n.content.clear();
            let content = &mut n.content;
            let mut source = None;
            let r = self.w.stream(Marked(&f, &mut source), &mut |bytes, ids| {
                content.extend(ids);
                self.live.fetch_add(bytes, Relaxed);
                self.step("", 0, 0, 0);
                self.ctl.check()
            });
            self.live.store(0, Relaxed);
            let (size, hash) = match (r, source) {
                (Ok(r), _) => r,
                (Err(_), Some(e)) if e.code == Code::FileInUse => {
                    last = e; // part of it is locked
                    continue;
                }
                (Err(_), Some(e)) => return Err(e),
                (Err(e), None) if e.message == "stopped" => return Err(e),
                (Err(e), None) => return Err(Error::new(e.code, format!("{STORAGE}{}", e.message))),
            };
            let after = win::facts(&f)?;
            (n.size, n.hash, n.file_id, n.modified) = (size, Some(hash), after.id, after.modified);
            if after.links > 1 {
                n.hard_link = Some(*self.links.lock().unwrap().entry(after.id).or_insert(after.id));
            }
            if before == after && size == after.size {
                n.streams = self.streams(path)?;
                n.security = win::own_security(path);
                return Ok(true);
            }
            last = Error::new(Code::FileInUse, "changing");
        }
        if n.hash.is_some() { Ok(false) } else { Err(last) }
    }

    /// The same file in a snapshot of the drive, for when another program has it locked.
    fn from_shadow(&self, path: &Path, e: Error) -> Result<std::fs::File> {
        if e.code == Code::FileInUse
            && let Some((mount, shadow)) = self.job.shadows.iter().find(|(m, _)| crate::machine::starts_with(path, m))
        {
            return Ok(std::fs::File::open(shadow.join(crate::machine::below(path, mount)))?);
        }
        Err(e)
    }

    fn streams(&self, path: &Path) -> Result<Vec<Stream>> {
        win::streams(path)
            .into_iter()
            .filter(|(_, size)| *size < 64 << 20)
            .map(|(name, size)| {
                let mut p = win::verbatim(path).into_os_string();
                p.push(format!(":{name}"));
                let b = std::fs::read(&p)?;
                Ok(Stream { name, size, content: self.w.blob(&b)?.content })
            })
            .collect()
    }
}

/// Remembers a problem with the file being read, to tell it apart from one with the backup drive.
struct Marked<'a>(&'a std::fs::File, &'a mut Option<Error>);
impl std::io::Read for Marked<'_> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(b).inspect_err(|e| *self.1 = Some(std::io::Error::from_raw_os_error(e.raw_os_error().unwrap_or(0)).into()))
    }
}

// ---- what to leave out -----------------------------------------------------------------

/// `*` and `?`, without case. Both sides are single names.
pub fn matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some('?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) => a == b && go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    let c = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    // Runs of stars are one star, so a hostile recipe cannot make this slow.
    let mut p = c(pattern);
    p.dedup_by(|a, b| *a == '*' && *b == '*');
    go(&p, &c(name))
}

/// Path patterns with `/`, where `**` stands for any number of folders.
pub fn wanted(patterns: &[String], rel: &str, is_dir: bool) -> bool {
    fn go(p: &[&str], r: &[&str], partial: bool) -> bool {
        match (p.first(), r.first()) {
            (None, None) => true,
            (Some(&"**"), None) => go(&p[1..], r, partial),
            (_, None) => partial, // a folder on the way to something wanted
            (Some(&"**"), Some(_)) => go(&p[1..], r, partial) || go(p, &r[1..], partial),
            (Some(a), Some(b)) => matches(a, b) && go(&p[1..], &r[1..], partial),
            (None, Some(_)) => false,
        }
    }
    let r: Vec<&str> = rel.split('/').collect();
    patterns.iter().any(|p| go(&p.split('/').collect::<Vec<_>>(), &r, is_dir))
}

/// Folders a tool makes again by itself, recognised by what lies beside them.
pub fn rebuildable(name: &str, beside: &[String]) -> bool {
    let has = |n: &str| beside.iter().any(|b| b == n);
    let ends = |e: &str| beside.iter().any(|b| b.ends_with(e));
    match name.to_lowercase().as_str() {
        "node_modules" | "bower_components" => has("package.json") || has("bower.json"),
        "target" => has("cargo.toml") || has("pom.xml"),
        "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" | ".tox" => true,
        ".venv" | "venv" => has("requirements.txt") || has("pyproject.toml") || has("setup.py") || has("pipfile") || has("uv.lock"),
        "bin" | "obj" => ends(".csproj") || ends(".fsproj") || ends(".vbproj"),
        "build" | ".gradle" => has("build.gradle") || has("build.gradle.kts") || has("settings.gradle") || has("settings.gradle.kts"),
        ".next" | ".nuxt" | ".turbo" | ".parcel-cache" | ".svelte-kit" | ".angular" => has("package.json"),
        ".vs" => ends(".sln") || ends(".slnx"),
        ".dart_tool" => has("pubspec.yaml"),
        ".terraform" => ends(".tf"),
        ".pnpm-store" => true,
        _ => false,
    }
}

pub fn excluded(x: &Exclude, path: &Path, name: &str, beside: &[String], is_dir: bool, size: u64) -> bool {
    (is_dir && x.rebuildable && (rebuildable(name, beside) || path.join("pyvenv.cfg").is_file() || path.join("CACHEDIR.TAG").is_file()))
        || (!is_dir && x.larger_than > 0 && size > x.larger_than)
        || x.names.iter().any(|p| matches(p, name))
        || x.paths.iter().any(|p| crate::machine::same_path(path, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_backup_sees_what_changed_and_keeps_the_rest() {
        use iterum_format::{crypto::Kdf, store::LocalDir};
        use std::fs;
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(&d.path().join("pc"), "sam");
        let docs = m.folder("documents").unwrap().to_path_buf();
        let put = |p: &str, t: &str| { let p = docs.join(p); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(&p, t).unwrap(); p };
        for n in 0..20 {
            put(&format!("a/{}/{n}.txt", n % 3), "old");
        }
        put("b/deep/er/x.txt", "x");
        put("b/gone/1.txt", "1");
        put("b/gone/below/2.txt", "22");
        put("node/package.json", "{}");
        let note = m.profile().join("note.txt");
        fs::write(&note, "one").unwrap();
        let repo = Arc::new(Repo::init(Arc::new(LocalDir::new(d.path().join("b"))), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
        let roots = vec![
            JobRoot { location: "loc:documents".into(), name: "Documents".into(), path: docs.clone(), exclude: Exclude { rebuildable: true, ..Default::default() }, ..Default::default() },
            JobRoot { location: "loc:note".into(), name: "note.txt".into(), path: note.clone(), ..Default::default() },
        ];
        let job = Job { roots: roots.clone(), records: [("manifest".to_string(), b"{}".to_vec())].into(), ..Default::default() };
        let whole = || run(&repo, &m, &job, &Default::default(), &|_| {}).unwrap().0;
        let go = |last: &Snapshot, t: &Touched| quick(&repo, &m, last, &roots, t, None, &Default::default(), &|_| {}).unwrap();
        let first = whole();
        let same = |s: &Snapshot| {
            // The one measure that counts: a whole backup right now would hold the same files.
            let w = whole();
            for (a, b) in s.roots.iter().zip(&w.roots) {
                assert_eq!(repo.compare(Some(&a.tree), Some(&b.tree)).unwrap(), vec![], "{}", a.name);
                assert_eq!((a.files, a.bytes), (b.files, b.bytes), "{}", a.name);
            }
            assert_eq!((s.stats.files, s.stats.bytes), (w.stats.files, w.stats.bytes));
        };
        assert!(go(&first, &Touched::default()).snapshot.is_none() && go(&first, &Touched::everything()).snapshot.is_none(), "nothing changed, so nothing is written");

        let mut t = Touched::default();
        t.add(&put("a/1/1.txt", "new text"), false);
        t.add(&put("a/1/fresh.txt", "fresh"), true);
        fs::remove_dir_all(docs.join("b/gone")).unwrap();
        t.add(&docs.join("b/gone"), true);
        fs::rename(docs.join("b/deep"), docs.join("b/moved")).unwrap();
        t.add(&docs.join("b/deep"), true);
        t.add(&docs.join("b/moved"), true);
        t.add(&put("node/node_modules/lib/index.js", "made again"), true);
        fs::write(&note, "two!").unwrap();
        t.add(&note, false);
        // Nobody told about this one, so it is not in it. That is what the whole backups are for.
        let quiet = put("a/2/2.txt", "changed in silence");
        let q = go(&first, &t);
        let s = q.snapshot.unwrap();
        assert!(s.is_quick() && !first.is_quick() && q.later.is_empty() && s.records.contains_key("manifest"));
        let has = |s: &Snapshot, p: &str| repo.find(&s.roots[0].tree, p).unwrap();
        assert!(has(&s, "b/moved/er/x.txt").is_some() && has(&s, "b/deep").is_none() && has(&s, "b/gone").is_none() && has(&s, "node/node_modules/lib").is_none());
        assert_eq!(has(&s, "a/2/2.txt").unwrap().size, 3);
        t.add(&quiet, false);
        same(&go(&first, &t).snapshot.unwrap());

        // A folder that was swapped for another one of the same name.
        let last = whole();
        fs::remove_dir_all(docs.join("a")).unwrap();
        put("a/0/other/y.txt", "y");
        let mut t = Touched::default();
        t.add(&docs.join("a"), true);
        same(&go(&last, &t).snapshot.unwrap());

        // Open in a program that lets nobody read: the version from before stays, and it is remembered.
        use std::os::windows::fs::OpenOptionsExt;
        let last = whole();
        let held = put("a/0/other/y.txt", "being written");
        let mut t = Touched::default();
        t.add(&held, false);
        t.add(&put("a/0/z.txt", "z"), true);
        let hold = fs::File::options().read(true).write(true).share_mode(0).open(&held).unwrap();
        let q = go(&last, &t);
        drop(hold);
        assert_eq!(q.later, [held]);
        let s = q.snapshot.unwrap();
        assert_eq!((has(&s, "a/0/other/y.txt").unwrap().size, has(&s, "a/0/z.txt").is_some()), (1, true));
    }

    #[test]
    fn patterns() {
        assert!(matches("*.TMP", "a.tmp") && !matches("*.tmp", "a.tmpx") && matches("a?c*", "abcdef") && matches("****x", "yx"));
        let p = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let w = p(&["settings.json", "snippets/**", "a/*/keys.txt"]);
        assert!(wanted(&w, "settings.json", false) && wanted(&w, "snippets", true) && wanted(&w, "snippets/x/y.json", false));
        assert!(wanted(&w, "a", true) && wanted(&w, "a/b", true) && wanted(&w, "a/b/keys.txt", false));
        assert!(!wanted(&w, "a/b/other.txt", false) && !wanted(&w, "tokens.json", false) && !wanted(&w, "cache", true));
        let w = p(&["**/Cache/**", "**/Cookies"]);
        assert!(wanted(&w, "Cache/x", false) && wanted(&w, "a/b/Cache/c/d", false) && wanted(&w, "a/Cookies", false));
        assert!(!wanted(&w, "config.ini", false) && !wanted(&w, "a/config.ini", false) && !wanted(&w, "a", false) && wanted(&w, "a", true));
    }

    #[test]
    fn only_folders_with_proof_beside_them_count_as_rebuildable() {
        let b = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(rebuildable("node_modules", &b(&["package.json"])));
        assert!(!rebuildable("node_modules", &b(&["thesis.docx"])));
        assert!(!rebuildable("target", &b(&["photo.jpg"])) && !rebuildable("bin", &b(&["tool.exe"])) && !rebuildable("build", &[]));
    }
}
