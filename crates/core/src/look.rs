//! Looking into backups without restoring: browse, search, preview, earlier versions, what changed
//! between two moments, and “Where is it?”.

use crate::db::{Db, sql};
use crate::items::*;
use crate::save::Manifest;
use crate::win;
use iterum_format::repo::Root;
use iterum_format::tree::{Change, ChunkId, Node, NodeKind};
use iterum_format::{Code, Error, Repo, Result, Snapshot};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// One line in a folder of a backup.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub name: String,
    pub location: String,
    /// Below the location, with `/`.
    pub path: String,
    /// `folder`, `file`, `link`, `online` (only its name is saved).
    pub kind: String,
    pub size: u64,
    /// Unix time.
    pub modified: i64,
    pub files: u64,
    pub problem: Option<Code>,
    pub was: String,
}

fn root<'a>(s: &'a Snapshot, location: &str) -> Result<&'a Root> {
    s.roots.iter().find(|r| r.location == location).ok_or_else(|| Error::new(Code::NeverSeen, "that folder is not in this backup"))
}
fn line(r: &Root, path: &str, n: &Node) -> Line {
    let was = if r.single { r.original.clone() } else { format!(r"{}\{}", r.original.trim_end_matches('\\'), path.replace('/', "\\")) };
    let kind = match n.kind {
        NodeKind::Dir => "folder",
        NodeKind::Link | NodeKind::Junction => "link",
        NodeKind::CloudOnly => "online",
        NodeKind::File => "file",
    };
    Line { name: n.name.clone(), location: r.location.clone(), path: path.into(), kind: kind.into(), size: n.size, modified: win::unix(n.modified), files: 0, problem: n.problem, was }
}

/// The folders of a backup, or what is in one of them.
pub fn list(repo: &Repo, s: &Snapshot, location: &str, path: &str) -> Result<Vec<Line>> {
    if location.is_empty() {
        let mut v: Vec<Line> = s.roots.iter().map(|r| Line { name: r.name.clone(), location: r.location.clone(), kind: if r.single { "file" } else { "folder" }.into(), size: r.bytes, modified: s.time, files: r.files, was: r.original.clone(), ..Default::default() }).collect();
        v.sort_by_key(|l| l.name.to_lowercase());
        return Ok(v);
    }
    let r = root(s, location)?;
    let tree = if path.is_empty() {
        r.tree
    } else {
        let n = repo.find(&r.tree, path)?.ok_or_else(|| Error::new(Code::NeverSeen, "that folder is not in this backup"))?;
        n.tree.ok_or_else(|| Error::new(n.problem.unwrap_or(Code::NeverSeen), "this folder could not be read when the backup was made"))?
    };
    let mut v: Vec<Line> = repo.tree(&tree)?.nodes.iter().map(|n| line(r, &if path.is_empty() { n.name.clone() } else { format!("{path}/{}", n.name) }, n)).collect();
    v.sort_by_key(|l| (l.kind != "folder", l.name.to_lowercase()));
    Ok(v)
}

/// Every file and folder whose name holds the text, up to a limit.
pub fn search(repo: &Repo, s: &Snapshot, text: &str, limit: usize) -> Result<Vec<Line>> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(Into::into).collect();
    let mut out = vec![];
    if words.is_empty() {
        return Ok(out);
    }
    for r in &s.roots {
        repo.walk(&r.tree, &mut |p, n| {
            let l = n.name.to_lowercase();
            if out.len() < limit && words.iter().all(|w| l.contains(w)) {
                out.push(line(r, p, n));
            }
            Ok(out.len() < limit)
        })?;
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// What can be shown of a file without starting anything.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preview {
    /// `text`, `image`, `pdf` or `none`.
    pub kind: String,
    pub text: String,
    /// For images and PDF: the type decided by the content, never by the name.
    pub mime: String,
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub cut: bool,
    pub why: String,
}
pub fn preview(repo: &Repo, s: &Snapshot, location: &str, path: &str) -> Result<Preview> {
    const TEXT: usize = 256 * 1024;
    const PICTURE: u64 = 24 << 20;
    let n = node(repo, s, location, path)?;
    if n.kind != NodeKind::File || !n.is_saved() {
        return Err(Error::new(n.problem.unwrap_or(Code::NeverSeen), "only the name of this file is in the backup"));
    }
    let head = repo.peek(&n, TEXT)?;
    let mime = match head.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [b'B', b'M', ..] if n.name.to_lowercase().ends_with(".bmp") => "image/bmp",
        [b'%', b'P', b'D', b'F', ..] => "application/pdf",
        _ => "",
    };
    let none = |why: &str| Preview { kind: "none".into(), why: why.into(), ..Default::default() };
    if !mime.is_empty() {
        if n.size > PICTURE {
            return Ok(none("It is too large to show here. Copy it out to open it."));
        }
        let mut bytes = vec![];
        repo.read_file(&n, &mut bytes)?;
        return Ok(Preview { kind: if mime.starts_with("image") { "image" } else { "pdf" }.into(), mime: mime.into(), bytes, ..Default::default() });
    }
    let cut = n.size > head.len() as u64;
    let text = match head.as_slice() {
        [0xff, 0xfe, r @ ..] => Some(String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())),
        b if b.contains(&0) => None,
        b => match std::str::from_utf8(b) {
            Ok(t) => Some(t.into()),
            // A letter can be cut in half at the end.
            Err(e) if cut && b.len() - e.valid_up_to() < 4 => Some(String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned()),
            Err(_) if b.iter().filter(|c| c.is_ascii_graphic() || c.is_ascii_whitespace()).count() * 10 > b.len() * 9 => Some(b.iter().map(|c| *c as char).collect()),
            Err(_) => None,
        },
    };
    Ok(text.map_or_else(|| none("This kind of file can’t be shown here. Copy it out to open it."), |t| Preview { kind: "text".into(), text: t.trim_start_matches('\u{feff}').into(), cut, ..Default::default() }))
}
pub fn node(repo: &Repo, s: &Snapshot, location: &str, path: &str) -> Result<Node> {
    let r = root(s, location)?;
    let n = if path.is_empty() && r.single { repo.tree(&r.tree)?.nodes.into_iter().next() } else { repo.find(&r.tree, path)? };
    n.ok_or_else(|| Error::new(Code::NeverSeen, "that file is not in this backup"))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Earlier {
    pub snapshot: String,
    pub time: i64,
    pub modified: i64,
    pub size: u64,
}
/// The different contents a file had, newest first. Backups in which it did not change are left out.
pub fn versions(repo: &Repo, location: &str, path: &str) -> Result<Vec<Earlier>> {
    let mut all = repo.snapshots()?;
    all.sort_by_key(|s| s.time);
    let (mut out, mut last): (Vec<Earlier>, Option<Option<ChunkId>>) = (vec![], None);
    for s in &all {
        let Ok(n) = node(repo, s, location, path) else { continue };
        if n.kind == NodeKind::File && n.is_saved() && last != Some(n.hash) {
            last = Some(n.hash);
            out.push(Earlier { snapshot: s.hex(), time: s.time, modified: win::unix(n.modified), size: n.size });
        }
    }
    out.reverse();
    Ok(out)
}

// ---- compare ---------------------------------------------------------------------------

/// One difference between two moments. A clue, not a proof of a cause.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diff {
    /// `apps`, `tools`, `path`, `variables`, `settings`, `drivers`, `startup`, `files`, `other`.
    pub group: String,
    /// `added`, `removed`, `changed`, `moved`.
    pub change: String,
    pub name: String,
    pub before: String,
    pub after: String,
    pub bytes: i64,
    pub item: String,
    pub location: String,
    pub path: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Compared {
    pub rows: Vec<Diff>,
    /// Group → how many there are in all. File lists are cut.
    pub counts: BTreeMap<String, u64>,
}
impl Compared {
    fn add(&mut self, d: Diff) {
        let n = self.counts.entry(d.group.clone()).or_default();
        *n += 1;
        if *n <= 2000 {
            self.rows.push(d);
        }
    }
}

fn group_of(i: &Item) -> &'static str {
    match i.kind {
        Kind::App | Kind::MyApp | Kind::Browser => "apps",
        Kind::Tool => "tools",
        Kind::Driver => "drivers",
        Kind::Windows if i.id.contains("task") || i.id.contains("startup") => "startup",
        Kind::Windows | Kind::Settings => "settings",
        _ => "other",
    }
}
/// Apps, versions, PATH, variables, settings and drivers.
pub fn compare_lists(a: &Manifest, b: &Manifest, out: &mut Compared) {
    // The number in an id depends on the place. A tool that moved is still the same tool.
    let key = |i: &Item| (group_of(i), i.name.to_lowercase(), if i.kind == Kind::Tool { crate::tools::tool(i.fact("tool")).map_or(String::new(), |t| crate::tools::line_of(t, &i.version)) } else { String::new() }, i.arch.clone());
    let of = |m: &Manifest| {
        let mut h: HashMap<_, Vec<Item>> = HashMap::new();
        for i in m.items.iter().filter(|i| i.group != Group::Junk && !matches!(i.kind, Kind::Folder | Kind::File | Kind::Project | Kind::Variables)) {
            h.entry(key(i)).or_default().push(i.clone());
        }
        h
    };
    let (x, y) = (of(a), of(b));
    let mut keys: Vec<_> = x.keys().chain(y.keys()).collect::<HashSet<_>>().into_iter().cloned().collect();
    keys.sort();
    for k in keys {
        let none = vec![];
        let (p, q) = (x.get(&k).unwrap_or(&none), y.get(&k).unwrap_or(&none));
        for n in 0..p.len().max(q.len()) {
            let d = |i: &Item, change: &str| Diff { group: k.0.into(), change: change.into(), name: i.name.clone(), item: i.id.clone(), ..Default::default() };
            match (p.get(n), q.get(n)) {
                (Some(p), Some(q)) if p.version != q.version => out.add(Diff { before: p.version.clone(), after: q.version.clone(), ..d(q, "changed") }),
                (Some(p), Some(q)) if p.location != q.location && p.kind == Kind::Tool => out.add(Diff { before: p.location.display().to_string(), after: q.location.display().to_string(), ..d(q, "moved") }),
                (Some(p), Some(q)) if p.facts["values"] != q.facts["values"] => {
                    let of = |i: &Item| i.facts["values"].as_array().into_iter().flatten().map(|v| (v["name"].as_str().unwrap_or("").to_string(), v["text"].as_str().map_or_else(|| v["number"].to_string(), str::to_string))).collect::<BTreeMap<_, _>>();
                    let (a, b) = (of(p), of(q));
                    for (n, v) in b.iter().filter(|(n, v)| a.get(*n) != Some(v)) {
                        out.add(Diff { name: format!("{}: {n}", q.name), before: a.get(n).cloned().unwrap_or_default(), after: v.clone(), ..d(q, "changed") });
                    }
                }
                (Some(p), None) => out.add(Diff { before: p.version.clone(), bytes: -(p.bytes as i64), ..d(p, "removed") }),
                (None, Some(q)) => out.add(Diff { after: q.version.clone(), bytes: q.bytes as i64, ..d(q, "added") }),
                _ => {}
            }
        }
    }
    let vars = |m: &Manifest| m.environment.variables.iter().filter(|v| !v.name.eq_ignore_ascii_case("path")).map(|v| ((v.scope.clone(), v.name.clone()), if v.secret { "hidden".to_string() } else { v.value.clone() })).collect::<BTreeMap<_, _>>();
    let (x, y) = (vars(a), vars(b));
    for k in x.keys().chain(y.keys()).collect::<std::collections::BTreeSet<_>>() {
        let (p, q) = (x.get(k), y.get(k));
        if p != q {
            let change = if p.is_none() { "added" } else if q.is_none() { "removed" } else { "changed" };
            out.add(Diff { group: "variables".into(), change: change.into(), name: k.1.clone(), before: p.cloned().unwrap_or_default(), after: q.cloned().unwrap_or_default(), ..Default::default() });
        }
    }
    let paths = |m: &Manifest| m.environment.path.iter().map(|p| p.path.clone()).collect::<Vec<_>>();
    let (x, y) = (paths(a), paths(b));
    for p in x.iter().filter(|p| !y.contains(p)) {
        out.add(Diff { group: "path".into(), change: "removed".into(), name: p.clone(), ..Default::default() });
    }
    for p in y.iter().filter(|p| !x.contains(p)) {
        out.add(Diff { group: "path".into(), change: "added".into(), name: p.clone(), ..Default::default() });
    }
    // Entries that are on both lists in another order can change which program starts.
    let both = |v: &[String], w: &[String]| v.iter().filter(|p| w.contains(p)).cloned().collect::<Vec<_>>();
    let (p, q) = (both(&x, &y), both(&y, &x));
    if p != q
        && let Some(first) = q.iter().zip(&p).find(|(a, b)| a != b).map(|(a, _)| a)
    {
        out.add(Diff { group: "path".into(), change: "moved".into(), name: first.clone(), after: "It is searched earlier now.".into(), ..Default::default() });
    }
}

fn word(c: Change) -> &'static str {
    match c {
        Change::Added => "added",
        Change::Removed => "removed",
        Change::Changed => "changed",
        Change::Moved => "moved",
    }
}
pub fn compare(repo: &Repo, a: &Snapshot, b: &Snapshot) -> Result<Compared> {
    let mut out = Compared::default();
    compare_lists(&repo.record(a, "manifest").unwrap_or_default(), &repo.record(b, "manifest").unwrap_or_default(), &mut out);
    let all: std::collections::BTreeSet<&str> = a.roots.iter().chain(&b.roots).map(|r| r.location.as_str()).collect();
    for l in all {
        let (x, y) = (a.roots.iter().find(|r| r.location == l), b.roots.iter().find(|r| r.location == l));
        let r = y.or(x).expect("it is in one of them");
        for d in repo.compare(x.map(|r| &r.tree), y.map(|r| &r.tree))?.into_iter().filter(|d| !d.dir) {
            out.add(Diff { group: "files".into(), change: word(d.change).into(), name: format!(r"{}\{}", r.original.trim_end_matches('\\'), d.path.replace('/', "\\")), before: d.from.unwrap_or_default(), bytes: d.after as i64 - d.before as i64, location: l.into(), path: d.path, ..Default::default() });
        }
    }
    if a.records.get("vault") != b.records.get("vault") {
        out.add(Diff { group: "other".into(), change: "changed".into(), name: "Vault".into(), after: "Unlock it to see which entries.".into(), ..Default::default() });
    }
    Ok(out)
}

/// A backup against the folders as they are now. Size and time decide, nothing is read.
pub fn compare_with_disk(repo: &Repo, a: &Snapshot, now: &Manifest) -> Result<Compared> {
    let mut out = Compared::default();
    compare_lists(&repo.record(a, "manifest").unwrap_or_default(), now, &mut out);
    for r in a.roots.iter().filter(|r| !r.single) {
        let base = Path::new(&r.original);
        if base.is_dir() {
            against(repo, r, &r.tree, base, "", &mut out)?;
        }
    }
    Ok(out)
}
fn against(repo: &Repo, r: &Root, tree: &ChunkId, at: &Path, rel: &str, out: &mut Compared) -> Result<()> {
    let t = repo.tree(tree)?;
    let mut here: HashMap<String, std::fs::DirEntry> = std::fs::read_dir(at).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().to_lowercase(), e)).collect();
    let d = |name: &str, change: &str, bytes: i64| {
        let path = if rel.is_empty() { name.to_string() } else { format!("{rel}/{name}") };
        Diff { group: "files".into(), change: change.into(), name: at.join(name).display().to_string(), bytes, location: r.location.clone(), path, ..Default::default() }
    };
    for n in &t.nodes {
        let e = here.remove(&n.name.to_lowercase());
        match (&e, n.kind) {
            (None, NodeKind::Dir | NodeKind::File) => out.add(d(&n.name, "removed", -(n.size as i64))),
            (Some(e), NodeKind::Dir) => {
                if let (Some(t), true) = (&n.tree, e.file_type().is_ok_and(|t| t.is_dir())) {
                    against(repo, r, t, &e.path(), &d(&n.name, "", 0).path, out)?;
                }
            }
            (Some(e), NodeKind::File) => {
                use std::os::windows::fs::MetadataExt;
                if let Ok(m) = win::true_metadata(e)
                    && (m.file_size() != n.size || m.last_write_time() / 20_000_000 != n.modified / 20_000_000)
                {
                    out.add(d(&n.name, "changed", m.file_size() as i64 - n.size as i64));
                }
            }
            _ => {}
        }
    }
    // Folders a backup leaves out on purpose are no news.
    let beside: Vec<String> = t.nodes.iter().map(|n| n.name.to_lowercase()).collect();
    for e in here.values() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !crate::backup::rebuildable(&name.to_lowercase(), &beside) && !matches!(name.to_lowercase().as_str(), "desktop.ini" | "thumbs.db") {
            out.add(d(&name, "added", e.metadata().map(|m| m.len() as i64).unwrap_or(0)));
        }
    }
    Ok(())
}

// ---- where is it? ----------------------------------------------------------------------

/// One answer to “Where is it?”.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    pub name: String,
    /// `here`, `restored`, `backup`, `skipped`, `impossible`.
    pub state: String,
    /// A whole sentence.
    pub text: String,
    pub path: String,
    pub time: i64,
    pub place: String,
    pub snapshot: String,
    pub location: String,
    pub rel: String,
    pub item: String,
}

/// What Iterum's own records and the last scan know.
pub fn in_records(db: &Db, scan: Option<&Scan>, text: &str) -> Result<Vec<Found>> {
    let t = text.trim().to_lowercase();
    let mut out = vec![];
    if t.is_empty() {
        return Ok(out);
    }
    for i in scan.iter().flat_map(|s| &s.items).filter(|i| i.name.to_lowercase().contains(&t) || i.location.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&t))).take(30) {
        out.push(Found { name: i.name.clone(), state: "here".into(), text: "On this PC now.".into(), path: i.location.display().to_string(), item: i.id.clone(), ..Default::default() });
    }
    let c = db.lock();
    let like = format!("%{}%", t.replace('\\', r"\\").replace('%', r"\%").replace('_', r"\_"));
    let mut q = sql(c.prepare(r"select f.target, r.started from files f join runs r on r.id = f.run where f.target like ?1 escape '\' and f.state = 'done' and r.kind = 'restore' order by r.started desc limit 30"))?;
    let rows = sql(q.query_map([like], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))))?;
    for r in rows {
        let (path, time) = sql(r)?;
        let name = Path::new(&path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.to_lowercase().contains(&t) {
            let there = Path::new(&path).exists();
            out.push(Found { name, state: "restored".into(), text: if there { "Restored to this folder.".into() } else { "It was restored here, but it is no longer there.".into() }, path, time, ..Default::default() });
        }
    }
    Ok(out)
}
/// What one backup knows, also about things that were left out.
pub fn in_backup(repo: &Repo, s: &Snapshot, place: &str, text: &str) -> Result<Vec<Found>> {
    let t = text.trim().to_lowercase();
    let m: Manifest = repo.record(s, "manifest").unwrap_or_default();
    let mut out: Vec<Found> = m
        .items
        .iter()
        .filter(|i| !t.is_empty() && i.name.to_lowercase().contains(&t))
        .take(30)
        .map(|i| {
            let limit = i.limits.iter().find(|l| l.code.is_some());
            let (state, text) = if !i.selected {
                ("skipped", "You left it out of this backup.".to_string())
            } else if m.at.contains_key(&i.id) || i.returns != Return::None {
                ("backup", limit.map_or("In this backup.".into(), |l| format!("In this backup. {}", l.text)))
            } else {
                ("impossible", limit.map_or("Only its name is saved.".into(), |l| l.text.clone()))
            };
            Found { name: i.name.clone(), state: state.into(), text, path: i.location.display().to_string(), time: s.time, place: place.into(), snapshot: s.hex(), item: i.id.clone(), ..Default::default() }
        })
        .collect();
    for l in search(repo, s, text, 100)? {
        let text = l.problem.map_or("In this backup.".to_string(), |_| "Its name is in this backup, but its content could not be saved.".into());
        out.push(Found { name: l.name, state: if l.problem.is_some() { "impossible" } else { "backup" }.into(), text, path: l.was, time: s.time, place: place.into(), snapshot: s.hex(), location: l.location, rel: l.path, ..Default::default() });
    }
    Ok(out)
}

/// When a snapshot was last restored on this PC.
pub fn last_restore(db: &Db) -> Result<Option<(String, i64)>> {
    sql(db.lock().query_row("select id, started from runs where kind = 'restore' order by started desc limit 1", [], |r| Ok((r.get(0)?, r.get(1)?))).optional())
}
