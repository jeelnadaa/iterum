//! Puts files back, and takes that back again. Every change is announced in the journal
//! before it happens, so a run that was cut off can look at what is really there and go on.

use crate::backup::{Control, Problem};
use crate::db::{Db, sql};
use crate::machine::Machine;
use crate::{guard, quarantine, win};
use iterum_format::repo::Root;
use iterum_format::tree::{ChunkId, Node, NodeKind};
use iterum_format::{Code, Error, Repo, Result, crypto, safe};
use rayon::prelude::*;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Keep,
    Replace,
    Both,
}

/// What to do when a different file is already there. Nothing is assumed: without an answer it stays.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub all: Option<Choice>,
    pub each: BTreeMap<String, Choice>,
    /// Parts of the folder that are left out or go somewhere else.
    pub without: Vec<String>,
    /// Only this one file.
    pub only: Option<String>,
    /// What this one file is called here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
impl Choices {
    fn apply(&self, work: &mut Vec<Work>) {
        work.retain(|w| !self.leaves_out(&w.rel));
        if let (Some(n), [w]) = (&self.name, work.as_mut_slice())
            && !w.node.is_dir()
            && safe::check_name(n).is_ok()
        {
            w.target.set_file_name(n);
        }
    }
    pub fn leaves_out(&self, rel: &str) -> bool {
        self.only.as_ref().is_some_and(|o| o != rel) || self.without.iter().any(|w| rel == w || rel.strip_prefix(w.as_str()).is_some_and(|r| r.starts_with('/')))
    }
    pub fn of(&self, rel: &str) -> Option<Choice> {
        self.each.get(rel).copied().or(self.all)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clash {
    pub path: String,
    pub saved_size: u64,
    pub saved_time: i64,
    pub here_size: u64,
    pub here_time: i64,
    pub here_is_newer: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    pub create: u64,
    pub same: u64,
    pub bytes: u64,
    pub clashes: Vec<Clash>,
    /// Names Windows would not accept, and what they become.
    pub renamed: Vec<(String, String)>,
    /// In the backup by name only.
    pub not_saved: Vec<(String, Code)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub created: u64,
    pub replaced: u64,
    pub same: u64,
    pub kept: u64,
    pub bytes: u64,
    pub problems: Vec<Problem>,
    /// Restored, but not exactly as it was: another name, no permissions, a link left out.
    pub differences: Vec<String>,
}

/// Test runs end the process at the n-th journal boundary, as a power cut would.
pub fn boundary() {
    #[cfg(debug_assertions)]
    {
        use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
        static LEFT: std::sync::LazyLock<AtomicI64> = std::sync::LazyLock::new(|| AtomicI64::new(std::env::var("ITERUM_FAULT_AFTER").ok().and_then(|n| n.parse().ok()).unwrap_or(i64::MAX)));
        if LEFT.fetch_sub(1, SeqCst) == 0 {
            std::process::abort();
        }
    }
}

struct Work {
    rel: String,
    target: PathBuf,
    node: Node,
}

pub struct Restore<'a> {
    pub repo: &'a Repo,
    pub db: &'a Db,
    pub m: &'a Machine,
    pub data: &'a Path,
    pub run: &'a str,
    pub step: &'a str,
    pub ctl: &'a Control,
    /// Where an old absolute path is now, for links.
    pub moved: &'a (dyn Fn(&str) -> Option<PathBuf> + Sync),
    /// Old account → this account, in permission lists.
    pub old_sid: Option<String>,
}

/// What to restore for a place in a snapshot, so that it ends up at `to`: the tree, the folder it
/// goes into, and the choices. A single file is its folder and its name.
pub fn locate(repo: &Repo, root: &Root, path: &str, to: &Path, choices: &Choices) -> Result<(ChunkId, PathBuf, Choices)> {
    let gone = || Error::new(Code::NeverSeen, format!("“{path}” is not in this backup"));
    let up = || to.parent().map(Into::into).ok_or_else(|| Error::new(Code::DestinationAmbiguous, "a file needs a folder to go to"));
    let name = || to.file_name().map(|n| n.to_string_lossy().into_owned());
    if path.is_empty() {
        return Ok(if root.single { (root.tree, up()?, Choices { name: name(), ..choices.clone() }) } else { (root.tree, to.into(), choices.clone()) });
    }
    let n = repo.find(&root.tree, path)?.ok_or_else(gone)?;
    if let Some(t) = n.tree {
        return Ok((t, to.into(), choices.clone()));
    }
    let t = repo.find(&root.tree, path.rsplit_once('/').map_or("", |x| x.0))?.and_then(|n| n.tree).ok_or_else(gone)?;
    Ok((t, up()?, Choices { only: Some(n.name), name: name(), ..choices.clone() }))
}

fn target_name(n: &Node) -> (OsString, bool) {
    if safe::check_name(&n.name).is_ok() {
        // A name that is not valid text still comes back exactly, when nothing in it is dangerous.
        return (n.raw_name.as_deref().filter(|r| String::from_utf16_lossy(r) == n.name).map(OsString::from_wide).unwrap_or_else(|| n.name.clone().into()), false);
    }
    (safe::safe_name(&n.name).into(), true)
}

/// Lists everything below `tree` with its place on this PC. Names are made safe, and two names
/// that differ only in case get different ones.
fn lay_out(repo: &Repo, tree: &ChunkId, dest: &Path, renamed: &mut Vec<(String, String)>, out: &mut Vec<Work>) -> Result<()> {
    fn go(repo: &Repo, tree: &ChunkId, dest: &Path, rel: &str, depth: usize, renamed: &mut Vec<(String, String)>, out: &mut Vec<Work>) -> Result<()> {
        if depth > 512 {
            return Err(Error::corrupt("the folders are nested too deeply"));
        }
        let mut used = HashSet::new();
        for node in repo.tree(tree).map_err(|e| e.at(rel))?.nodes {
            let r = if rel.is_empty() { node.name.clone() } else { format!("{rel}/{}", node.name) };
            let (mut name, mut changed) = target_name(&node);
            let mut n = 2;
            while !used.insert(name.to_string_lossy().to_lowercase()) {
                name = with_suffix(Path::new(&name), &format!(" ({n})")).into();
                (n, changed) = (n + 1, true);
            }
            if changed {
                renamed.push((r.clone(), name.to_string_lossy().into_owned()));
            }
            let target = dest.join(&name);
            let sub = node.tree;
            out.push(Work { rel: r.clone(), target: target.clone(), node });
            if let Some(t) = sub {
                go(repo, &t, &target, &r, depth + 1, renamed, out)?;
            }
        }
        Ok(())
    }
    go(repo, tree, dest, "", 0, renamed, out)
}

fn with_suffix(p: &Path, s: &str) -> PathBuf {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    p.with_file_name(format!("{stem}{s}{ext}"))
}
fn free_name(p: &Path) -> PathBuf {
    let mut t = with_suffix(p, " (from backup)");
    let mut n = 2;
    while fs::symlink_metadata(win::verbatim(&t)).is_ok() {
        t = with_suffix(p, &format!(" (from backup {n})"));
        n += 1;
    }
    t
}

pub fn hash_file(p: &Path) -> Result<ChunkId> {
    let mut h = blake3::Hasher::new();
    h.update_reader(win::open_shared(p)?)?;
    Ok(ChunkId(*h.finalize().as_bytes()))
}
/// Same size first, then the same content. Times alone prove nothing.
fn is_same(p: &Path, meta: &fs::Metadata, n: &Node) -> bool {
    meta.is_file() && meta.len() == n.size && n.hash.is_some_and(|h| hash_file(p).is_ok_and(|x| x == h))
}

pub fn preview(repo: &Repo, tree: &ChunkId, dest: &Path, choices: &Choices) -> Result<Preview> {
    let (mut p, mut work) = (Preview::default(), vec![]);
    lay_out(repo, tree, dest, &mut p.renamed, &mut work)?;
    choices.apply(&mut work);
    enum Is {
        New(u64),
        Same,
        Clash(Clash),
        Gone(String, Code),
        Nothing,
    }
    let all: Vec<Is> = work
        .par_iter()
        .map(|w| {
            let n = &w.node;
            if n.is_dir() {
                return n.problem.map(|c| Is::Gone(w.rel.clone(), c)).unwrap_or(Is::Nothing);
            }
            if !n.is_saved() {
                return Is::Gone(w.rel.clone(), n.problem.unwrap_or(Code::NeverSeen));
            }
            let Ok(m) = fs::symlink_metadata(win::verbatim(&w.target)) else { return Is::New(n.size) };
            if n.kind != NodeKind::File || is_same(&w.target, &m, n) {
                return Is::Same;
            }
            Is::Clash(Clash { path: w.rel.clone(), saved_size: n.size, saved_time: win::unix(n.modified), here_size: m.len(), here_time: win::unix(m.last_write_time()), here_is_newer: m.last_write_time() > n.modified })
        })
        .collect();
    for i in all {
        match i {
            Is::New(b) => (p.create, p.bytes) = (p.create + 1, p.bytes + b),
            Is::Same => p.same += 1,
            Is::Clash(c) => {
                p.bytes += c.saved_size;
                p.clashes.push(c);
            }
            Is::Gone(r, c) => p.not_saved.push((r, c)),
            Is::Nothing => {}
        }
    }
    Ok(p)
}

#[derive(Clone, Debug)]
struct Row {
    seq: i64,
    target: PathBuf,
    action: String,
    state: String,
    temp: Option<PathBuf>,
    old: Option<PathBuf>,
    hash: Option<String>,
    size: u64,
}

const BATCH: usize = 128;

impl Restore<'_> {
    fn rows(&self) -> Result<Vec<Row>> {
        let c = self.db.lock();
        let mut q = sql(c.prepare("select seq, target, action, state, temp, old, hash, size from files where run = ?1 and step = ?2 order by seq"))?;
        let r = sql(q.query_map([self.run, self.step], |r| {
            let p = |i: usize| -> rusqlite::Result<Option<PathBuf>> { Ok(r.get::<_, Option<String>>(i)?.map(Into::into)) };
            Ok(Row { seq: r.get(0)?, target: p(1)?.unwrap_or_default(), action: r.get(2)?, state: r.get(3)?, temp: p(4)?, old: p(5)?, hash: r.get(6)?, size: r.get::<_, i64>(7)? as u64 })
        }))?;
        sql(r.collect())
    }
    fn write_rows(&self, rows: &[Row]) -> Result<()> {
        let mut c = self.db.lock();
        let t = sql(c.transaction())?;
        for r in rows {
            let s = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned());
            sql(t.execute(
                "insert or replace into files (run, step, seq, target, action, state, temp, old, hash, size) values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![self.run, self.step, r.seq, r.target.to_string_lossy(), r.action, r.state, s(&r.temp), s(&r.old), r.hash, r.size as i64],
            ))?;
        }
        sql(t.commit())
    }

    /// Restores a folder. Safe to call again after it was stopped or cut off: finished files are left alone.
    pub fn folder(&self, tree: &ChunkId, dest: &Path, choices: &Choices, tell: &(dyn Fn(u64, u64, &str) + Sync)) -> Result<Outcome> {
        let _awake = win::Awake::new();
        let (mut renamed, mut work) = (vec![], vec![]);
        lay_out(self.repo, tree, dest, &mut renamed, &mut work)?;
        choices.apply(&mut work);
        let mut before: HashMap<String, Row> = self.rows()?.into_iter().map(|r| (r.target.to_string_lossy().to_lowercase(), r)).collect();
        let mut seq = before.values().map(|r| r.seq).max().unwrap_or(0);
        let mut out = Outcome { differences: renamed.iter().map(|(a, b)| format!("{a} is now called {b}, because Windows does not allow the old name")).collect(), ..Default::default() };
        self.make_dir(dest, &mut seq)?;

        // Folders first and in order, so a file never comes before its folder.
        let (mut blocked, mut dirs) = (Vec::<PathBuf>::new(), vec![]);
        let mut todo: Vec<(Work, Row)> = Vec::new();
        let linked: Mutex<HashMap<u64, PathBuf>> = Mutex::default();
        for w in work {
            if blocked.iter().any(|b| w.target.starts_with(b)) {
                continue;
            }
            if w.node.is_dir() {
                match self.make_dir(&w.target, &mut seq).and_then(|()| guard::no_links_between(dest, &w.target)) {
                    Ok(()) => dirs.push(w),
                    Err(e) => {
                        blocked.push(w.target.clone());
                        out.problems.push(problem(&w.rel, &e));
                    }
                }
                continue;
            }
            if !w.node.is_saved() {
                if w.node.problem != Some(Code::ExcludedByUser) {
                    let e = if w.node.kind == NodeKind::CloudOnly { Error::new(Code::NeverSeen, "it was only online when the backup was made. Sign in to that service to get it") } else { Error::new(w.node.problem.unwrap_or(Code::NeverSeen), "its content was not saved") };
                    out.problems.push(problem(&w.rel, &e));
                }
                continue;
            }
            if let Some(r) = before.remove(&w.target.to_string_lossy().to_lowercase()) {
                match self.settle(r, &w)? {
                    Settled::Done(r) => {
                        if let Some(l) = w.node.hard_link {
                            linked.lock().unwrap().insert(l, r.target.clone());
                        }
                        out.count(&r);
                        continue;
                    }
                    Settled::Again(r) => {
                        todo.push((w, r));
                        continue;
                    }
                }
            }
            seq += 1;
            let row = Row { seq, target: w.target.clone(), action: "create".into(), state: "intent".into(), temp: None, old: None, hash: w.node.hash.map(|h| crypto::hex(&h.0)), size: w.node.size };
            todo.push((w, row));
        }

        let total: u64 = todo.iter().map(|t| t.0.node.size).sum();
        let done = std::sync::atomic::AtomicU64::new(0);
        // Further names of one file wait until its first name is there to link to.
        let mut groups = HashSet::new();
        let (first, twins): (Vec<_>, Vec<_>) = todo.into_iter().partition(|(w, _)| w.node.hard_link.is_none_or(|l| !linked.lock().unwrap().contains_key(&l) && groups.insert(l)));
        let mut lists = [first.into_iter().peekable(), twins.into_iter().peekable()];
        while let Some(list) = lists.iter_mut().find_map(|l| l.peek().is_some().then_some(l)) {
            self.ctl.check()?;
            let mut batch: Vec<(Work, Row)> = list.take(BATCH).collect();
            let need: u64 = batch.iter().map(|b| b.0.node.size).sum();
            let (free, _) = win::free_space(dest)?;
            if free < need + (64 << 20) {
                return Err(Error::new(Code::InsufficientSpace, format!("this drive has {} MB free and the next files need {} MB", free >> 20, need >> 20)));
            }
            for (w, r) in &mut batch {
                self.decide(w, r, choices)?;
            }
            // A stored name may differ from the planned one, so the journal gets the final rows.
            self.write_rows(&batch.iter().map(|b| b.1.clone()).collect::<Vec<_>>())?;
            boundary();
            let results: Vec<(Row, Option<Error>, Vec<String>)> = batch
                .into_par_iter()
                .map(|(w, mut r)| {
                    let mut notes = vec![];
                    let e = if self.ctl.is_stopped() {
                        return (r, None, notes); // stays an intent
                    } else if r.state == "intent" {
                        self.write(&w, &r, &linked, &mut notes).err()
                    } else {
                        None
                    };
                    if r.state == "intent" {
                        r.state = if e.is_some() { "failed" } else { "done" }.into();
                    }
                    let so_far = done.fetch_add(w.node.size, std::sync::atomic::Ordering::Relaxed) + w.node.size;
                    tell(so_far, total, &w.rel);
                    let e = e.or_else(|| (r.state == "asked").then(|| Error::new(Code::ModifiedSince, "a different file is already there")));
                    (r, e.map(|e| e.at(&w.rel)), notes)
                })
                .collect();
            boundary();
            self.write_rows(&results.iter().map(|r| r.0.clone()).collect::<Vec<_>>())?;
            boundary();
            for (r, e, notes) in results {
                out.differences.extend(notes);
                match e {
                    Some(e) => {
                        let rel = r.target.strip_prefix(dest).unwrap_or(&r.target).to_string_lossy().replace('\\', "/");
                        out.problems.push(Problem { location: String::new(), path: rel, code: e.code, message: e.message, size: r.size });
                    }
                    None => out.count(&r),
                }
            }
        }
        self.ctl.check()?;
        // Contents changed the folders' own times, so these come last, deepest first.
        for w in dirs.iter().rev() {
            self.finish_facts(&w.target, &w.node, &mut out.differences);
        }
        Ok(out)
    }

    fn make_dir(&self, p: &Path, seq: &mut i64) -> Result<()> {
        if let Ok(m) = fs::metadata(win::verbatim(p)) {
            return if m.is_dir() { Ok(()) } else { Err(Error::new(Code::PreexistingItem, format!("{} is a file, not a folder", p.display()))) };
        }
        if let Some(d) = p.parent() {
            self.make_dir(d, seq)?;
        }
        *seq += 1;
        self.write_rows(&[Row { seq: *seq, target: p.into(), action: "folder".into(), state: "done".into(), temp: None, old: None, hash: None, size: 0 }])?;
        boundary();
        match fs::create_dir(win::verbatim(p)) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(Error::from(e).at(p.display())),
            _ => Ok(()),
        }
    }

    /// Looks at what an earlier, unfinished attempt really left behind.
    fn settle(&self, mut r: Row, w: &Work) -> Result<Settled> {
        if let Some(t) = &r.temp {
            let _ = fs::remove_file(win::verbatim(t));
        }
        if r.state == "done" || r.state == "same" || r.state == "kept" {
            return Ok(Settled::Done(r));
        }
        if r.state == "intent" {
            let here = fs::symlink_metadata(win::verbatim(&r.target));
            if here.as_ref().is_ok_and(|m| w.node.kind != NodeKind::File || is_same(&r.target, m, &w.node)) {
                // It got as far as the swap. Only the details may be missing.
                self.finish_facts(&r.target, &w.node, &mut vec![]);
                r.state = "done".into();
                self.write_rows(std::slice::from_ref(&r))?;
                return Ok(Settled::Done(r));
            }
        }
        r.state = "intent".into();
        Ok(Settled::Again(r))
    }

    /// Chooses what happens to one file, looking at what is there right now.
    fn decide(&self, w: &Work, r: &mut Row, choices: &Choices) -> Result<()> {
        r.temp = Some(w.target.with_file_name(format!(".{}.iterum-part", crypto::hex(&crypto::random::<8>()))));
        if r.old.is_some() {
            return Ok(()); // The old file was already moved aside by the attempt before this one.
        }
        let Ok(m) = fs::symlink_metadata(win::verbatim(&r.target)) else {
            r.action = "create".into();
            return Ok(());
        };
        if r.action == "both" {
            r.target = free_name(&w.target);
            return Ok(());
        }
        if w.node.kind == NodeKind::File && is_same(&r.target, &m, &w.node) || w.node.kind != NodeKind::File {
            r.state = "same".into();
            return Ok(());
        }
        match choices.of(&w.rel) {
            Some(Choice::Replace) if m.is_file() => {
                r.action = "replace".into();
                let store = quarantine::store_for(self.m, self.data, &r.target)?.join("originals").join(self.run);
                fs::create_dir_all(&store)?;
                r.old = Some(store.join(format!("{}-{}", crypto::hex(&crypto::random::<4>()), r.target.file_name().unwrap_or_default().to_string_lossy())));
            }
            Some(Choice::Both) => {
                r.action = "both".into();
                r.target = free_name(&w.target);
            }
            Some(Choice::Keep) => r.state = "kept".into(),
            Some(Choice::Replace) | None => r.state = "asked".into(),
        }
        Ok(())
    }

    fn write(&self, w: &Work, r: &Row, linked: &Mutex<HashMap<u64, PathBuf>>, notes: &mut Vec<String>) -> Result<()> {
        let n = &w.node;
        let to = win::verbatim(&r.target);
        if matches!(n.kind, NodeKind::Link | NodeKind::Junction) {
            return self.link(w, &r.target, notes);
        }
        let tmp = win::verbatim(r.temp.as_deref().expect("every write has a temporary name"));
        let twin = n.hard_link.and_then(|l| linked.lock().unwrap().get(&l).cloned());
        let done = (|| -> Result<()> {
            if twin.is_none_or(|t| fs::hard_link(win::verbatim(&t), &tmp).is_err()) {
                let mut f = fs::File::create_new(&tmp)?;
                self.repo.read_file(n, &mut f)?; // proves the content against its fingerprint
                f.sync_all()?;
                drop(f);
                for s in &n.streams {
                    let mut data = Vec::with_capacity(s.size as usize);
                    for c in &s.content {
                        data.extend(self.repo.chunk(c)?);
                    }
                    let mut p = tmp.clone().into_os_string();
                    p.push(format!(":{}", s.name));
                    if s.name.contains(['\\', '/', ':']) || fs::write(&p, data).is_err() {
                        notes.push(format!("{}: extra data “{}” could not be kept on this drive", w.rel, s.name));
                    }
                }
            }
            boundary();
            if let Some(old) = &r.old
                && fs::symlink_metadata(win::verbatim(old)).is_err()
                && fs::symlink_metadata(&to).is_ok()
            {
                fs::rename(&to, win::verbatim(old))?;
            }
            boundary();
            // Never over something that turned up in the meantime.
            if fs::symlink_metadata(&to).is_ok() {
                return Err(Error::new(Code::ModifiedSince, "another file appeared there during the restore"));
            }
            fs::rename(&tmp, &to)?;
            Ok(())
        })();
        if let Err(e) = done {
            let _ = fs::remove_file(&tmp);
            // Put the original back rather than leave a hole.
            if let Some(old) = &r.old
                && fs::symlink_metadata(&to).is_err()
            {
                let _ = fs::rename(win::verbatim(old), &to);
            }
            return Err(e);
        }
        self.finish_facts(&r.target, n, notes);
        if let Some(l) = n.hard_link {
            linked.lock().unwrap().entry(l).or_insert_with(|| r.target.clone());
        }
        Ok(())
    }

    fn finish_facts(&self, p: &Path, n: &Node, notes: &mut Vec<String>) {
        if let Some(s) = &n.security {
            let (list, dropped) = portable_security(s, self.old_sid.as_deref(), win::my_sid().as_deref());
            if dropped {
                notes.push(format!("{}: permissions of accounts from the old PC were left out", n.name));
            }
            if let Some(l) = list
                && win::set_security(p, &l).is_err()
            {
                notes.push(format!("{}: its permissions could not be set", n.name));
            }
        }
        let _ = win::set_times(p, n.created, n.modified);
        if n.kind == NodeKind::File && n.attributes & 1 != 0 || n.attributes & (win::HIDDEN | win::SYSTEM) != 0 {
            let _ = win::set_attributes(p, n.attributes);
        }
    }

    fn link(&self, w: &Work, at: &Path, notes: &mut Vec<String>) -> Result<()> {
        let t = w.node.target.as_deref().ok_or_else(|| Error::corrupt("this link has no target"))?;
        let to = (self.moved)(t).unwrap_or_else(|| t.into());
        if w.node.kind == NodeKind::Junction {
            if !to.is_dir() {
                notes.push(format!("{}: this link points to {}, which is not here yet", w.rel, to.display()));
            }
            return junction::create(&to, at).map_err(Into::into);
        }
        let folder = w.node.attributes & 0x10 != 0;
        let r = if folder { std::os::windows::fs::symlink_dir(&to, at) } else { std::os::windows::fs::symlink_file(&to, at) };
        r.map_err(|e| if e.raw_os_error() == Some(1314) { Error::new(Code::AdminRequired, format!("Windows only lets administrators, or PCs in Developer Mode, create this link to {}", to.display())) } else { e.into() })
    }

    /// Takes back what [`Restore::folder`] did, newest first. Files changed since stay, unless listed in `also`.
    pub fn undo(&self, also: &HashSet<PathBuf>) -> Result<Undone> {
        let mut out = Undone::default();
        for mut r in self.rows()?.into_iter().rev() {
            self.ctl.check()?;
            if !matches!(r.state.as_str(), "done" | "changed" | "undo") {
                continue;
            }
            match self.undo_one(&mut r, also) {
                Ok(true) => out.reversed += 1,
                Ok(false) => out.left.push(Problem { location: String::new(), path: r.target.display().to_string(), code: Code::ModifiedSince, message: if r.action == "folder" { "it holds things that Iterum did not put there" } else { "it was changed after the restore" }.into(), size: r.size }),
                Err(e) => out.left.push(Problem { location: String::new(), path: r.target.display().to_string(), code: e.code, message: e.message, size: r.size }),
            }
        }
        Ok(out)
    }

    fn undo_one(&self, r: &mut Row, also: &HashSet<PathBuf>) -> Result<bool> {
        let here = fs::symlink_metadata(win::verbatim(&r.target)).ok();
        let finish = |r: &mut Row, s: &str| {
            r.state = s.into();
            self.write_rows(std::slice::from_ref(r))
        };
        if r.action == "folder" {
            let gone = match fs::remove_dir(win::verbatim(&r.target)) {
                Ok(()) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
                Err(_) => false, // not empty, so it is not only ours any more
            };
            finish(r, if gone { "undone" } else { "changed" })?;
            return Ok(gone);
        }
        if let Some(m) = &here {
            let ours = m.is_symlink() || r.hash.as_ref().is_none_or(|h| m.len() == r.size && hash_file(&r.target).is_ok_and(|x| crypto::hex(&x.0) == *h));
            // Cut off between the two moves: the original is already back.
            let restored = r.state == "undo" && r.old.as_ref().is_some_and(|o| !o.exists());
            if restored {
                finish(r, "undone")?;
                return Ok(true);
            }
            if !ours && !also.contains(&r.target) {
                finish(r, "changed")?;
                return Ok(false);
            }
            finish(r, "undo")?;
            boundary();
            if m.is_symlink() {
                // The link itself, never what it points to.
                fs::remove_dir(win::verbatim(&r.target)).or_else(|_| fs::remove_file(win::verbatim(&r.target)))?;
            } else {
                quarantine::Quarantine { db: self.db, m: self.m, data: self.data }.take(&r.target, "restored by Iterum, then undone", Some(self.run))?;
            }
        }
        boundary();
        if let Some(old) = &r.old
            && old.exists()
        {
            quarantine::move_path(old, &r.target)?;
        }
        boundary();
        finish(r, "undone")?;
        Ok(true)
    }
}

enum Settled {
    Done(Row),
    Again(Row),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Undone {
    pub reversed: u64,
    pub left: Vec<Problem>,
}

impl Outcome {
    fn count(&mut self, r: &Row) {
        match (r.state.as_str(), r.action.as_str()) {
            ("same", _) => self.same += 1,
            ("kept", _) => self.kept += 1,
            ("done", "folder") => {}
            ("done", "replace") => (self.replaced, self.bytes) = (self.replaced + 1, self.bytes + r.size),
            ("done", _) => (self.created, self.bytes) = (self.created + 1, self.bytes + r.size),
            _ => {}
        }
    }
}

fn problem(rel: &str, e: &Error) -> Problem {
    Problem { location: String::new(), path: rel.into(), code: e.code, message: e.message.clone(), size: 0 }
}

/// Keeps entries for accounts every Windows has, turns the old user into the new one and drops the rest.
/// The second value says whether anything was dropped.
pub fn portable_security(sddl: &str, old: Option<&str>, new: Option<&str>) -> (Option<String>, bool) {
    let mut dropped = false;
    let head = sddl.split('(').next().unwrap_or("D:");
    let mut aces = Vec::new();
    for a in sddl.split('(').skip(1) {
        let a = a.trim_end_matches(')');
        let f: Vec<&str> = a.split(';').collect();
        if f.len() < 6 || f[1].as_bytes().chunks(2).any(|c| c == b"ID") {
            continue; // inherited entries return by themselves
        }
        let who = f[5];
        let sid = if Some(who) == old { new.unwrap_or(who) } else { who };
        // Two letters, or a SID outside the S-1-5-21 range, mean the same on every PC.
        if sid.starts_with("S-1-5-21-") && Some(sid) != new {
            dropped = true;
            continue;
        }
        aces.push(format!("({};{sid})", f[..5].join(";")));
    }
    if aces.is_empty() {
        // An empty protected list would lock everybody out, including its owner.
        return (None, dropped);
    }
    (Some(format!("{head}{}", aces.concat())), dropped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_move_to_the_new_account() {
        let (old, new) = ("S-1-5-21-1-2-3-1001", "S-1-5-21-9-9-9-1001");
        let (s, dropped) = portable_security(&format!("D:PAI(A;;FA;;;{old})(A;;FR;;;S-1-5-21-1-2-3-1002)(A;;FA;;;SY)(A;ID;FA;;;BA)"), Some(old), Some(new));
        assert_eq!(s.unwrap(), format!("D:PAI(A;;FA;;;{new})(A;;FA;;;SY)"));
        assert!(dropped);
        assert_eq!(portable_security(&format!("D:P(A;;FA;;;{old})"), None, Some(new)), (None, true));
    }
}
