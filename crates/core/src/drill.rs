//! Practises a restore. Reading a backup shows that its bytes are whole. This shows that files come
//! out of it: a sample is really restored into a folder of Iterum's own, compared and taken away again.

use crate::backup::Control;
use crate::db::{Db, sql};
use crate::files::{self, Choice, Choices, Restore};
use crate::machine::Machine;
use crate::win;
use iterum_format::repo::{Root, Snapshot};
use iterum_format::tree::{Node, NodeKind, Tree};
use iterum_format::{Code, Error, Repo, Result, crypto, now};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bad {
    pub path: String,
    pub why: String,
}
/// How one practice went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drill {
    pub time: i64,
    pub place: String,
    pub snapshot: String,
    /// When that backup was made.
    pub made: i64,
    pub files: u64,
    pub bytes: u64,
    /// How many of the chosen folders the sample came from, and how many there are.
    pub folders: u64,
    pub of: u64,
    /// Files that are unchanged on this PC and were the same there, too.
    pub same: u64,
    pub bad: Vec<Bad>,
}
impl Drill {
    pub fn is_good(&self) -> bool {
        self.files > 0 && self.bad.is_empty()
    }
}

pub const FILES: usize = 200;
pub const BYTES: u64 = 300 << 20;

struct Pick<'a> {
    root: &'a Root,
    path: String,
    node: Node,
}

/// Walks down from the top at random, so that also a huge backup answers quickly. Every folder that
/// was chosen has its turn before one has a second.
fn sample<'a>(repo: &Repo, s: &'a Snapshot, files: usize, bytes: u64, bad: &mut Vec<Bad>) -> Result<Vec<Pick<'a>>> {
    let mut trees: HashMap<_, Tree> = HashMap::new();
    let dice = |n: usize| (u64::from_le_bytes(crypto::random::<8>()) % n.max(1) as u64) as usize;
    let mut out: BTreeMap<(usize, String), Pick> = BTreeMap::new();
    let mut left = bytes;
    let mut roots: Vec<usize> = (0..s.roots.len()).filter(|i| s.roots[*i].files > 0).collect();
    for i in (1..roots.len()).rev() {
        roots.swap(i, dice(i + 1));
    }
    'all: for _ in 0..12 {
        for r in &roots {
            if out.len() >= files {
                break 'all;
            }
            let root = &s.roots[*r];
            let (mut at, mut path) = (root.tree, String::new());
            // Empty folders and files that are too large lead nowhere. A few more tries, then the next one.
            for _ in 0..64 {
                let tree = match trees.entry(at) {
                    Entry::Occupied(e) => e.into_mut(),
                    Entry::Vacant(e) => match repo.tree(&at) {
                        Ok(t) => e.insert(t),
                        // A list of files that can't be read is the worst thing a practice can find.
                        Err(x) if is_damage(&x) => {
                            let path = if path.is_empty() { root.name.clone() } else { format!("{}/{path}", root.name) };
                            if !bad.iter().any(|b| b.path == path) {
                                bad.push(Bad { path, why: x.message });
                            }
                            break;
                        }
                        Err(x) => return Err(x),
                    },
                };
                let l: Vec<&Node> = tree.nodes.iter().filter(|n| (n.kind == NodeKind::Dir && n.tree.is_some()) || (n.kind == NodeKind::File && n.is_saved() && n.hash.is_some() && n.size <= bytes / 2)).collect();
                if l.is_empty() {
                    (at, path) = (root.tree, String::new());
                    continue;
                }
                let n = l[dice(l.len())];
                let below = if path.is_empty() { n.name.clone() } else { format!("{path}/{}", n.name) };
                match n.tree {
                    Some(t) if n.kind == NodeKind::Dir => (at, path) = (t, below),
                    _ if n.size > left || out.contains_key(&(*r, below.clone())) => (at, path) = (root.tree, String::new()),
                    _ => {
                        left -= n.size;
                        out.insert((*r, below.clone()), Pick { root, path: below, node: n.clone() });
                        break;
                    }
                }
            }
        }
    }
    Ok(out.into_values().collect())
}

fn untouched(p: &Path, n: &Node) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(win::verbatim(p)).is_ok_and(|m| m.is_file() && m.len() == n.size && m.last_write_time() == n.modified && !win::is_cloud_only(m.file_attributes()))
}

/// The backup is at fault, not the line or the drive that is just not there.
pub fn is_damage(e: &Error) -> bool {
    matches!(e.code, Code::DataCorrupt | Code::NeverSeen | Code::VerifyFailed)
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(win::verbatim(&self.0));
    }
}

/// `repo` should be opened for this alone, so that nothing from memory helps.
pub fn run(repo: &Repo, db: &Db, m: &Machine, data: &Path, s: &Snapshot, ctl: &Control, tell: &dyn Fn(u64, u64, &str)) -> Result<Drill> {
    // It never fills the drive: at most a tenth of what is free.
    let room = m.drive_of(data).map(|d| d.volume.free).filter(|f| *f > 0);
    let most = room.map_or(BYTES, |f| BYTES.min(f / 10));
    if most < 1 << 20 {
        return Err(Error::new(Code::InsufficientSpace, "there is no room on this PC to restore even a few files"));
    }
    let mut bad = vec![];
    let picks = sample(repo, s, FILES, most, &mut bad)?;
    if picks.is_empty() && bad.is_empty() {
        return Err(Error::new(Code::NeverSeen, "there are no files in this backup to practise with"));
    }
    let run = format!("drill-{}", crypto::hex(&crypto::random::<6>()));
    let at = Folder(data.join("staging").join(&run));
    std::fs::create_dir_all(&at.0)?;
    let mut d = Drill { time: now(), snapshot: s.hex(), made: s.time, of: s.roots.iter().filter(|r| r.files > 0).count() as u64, bad, ..Default::default() };
    let mut from = std::collections::HashSet::new();
    let total = picks.len() as u64;
    for (i, p) in picks.iter().enumerate() {
        ctl.check()?;
        let shown = format!("{}/{}", p.root.name, p.path);
        tell(i as u64, total, &shown);
        let to = at.0.join(i.to_string()).join("file");
        let step = i.to_string();
        let one = || -> Result<()> {
            let (tree, folder, c) = if p.root.single { (p.root.tree, at.0.join(i.to_string()), Choices { name: Some("file".into()), ..Default::default() }) } else { files::locate(repo, p.root, &p.path, &to, &Choices { all: Some(Choice::Both), ..Default::default() })? };
            let r = Restore { repo, db, m, data, run: &run, step: &step, ctl, moved: &|_| None, old_sid: None };
            let o = r.folder(&tree, &folder, &c, &|_, _, _| {})?;
            if let Some(x) = o.problems.first() {
                return Err(Error::new(x.code, x.message.clone()));
            }
            if std::fs::metadata(win::verbatim(&to))?.len() != p.node.size || Some(files::hash_file(&to)?) != p.node.hash {
                return Err(Error::new(Code::VerifyFailed, "what came out is not what went in"));
            }
            Ok(())
        };
        match one() {
            Ok(()) => {
                d.files += 1;
                d.bytes += p.node.size;
                from.insert(p.root.location.clone());
                // The original, when nobody has touched it since.
                let here = if p.root.single { PathBuf::from(&p.root.original) } else { Path::new(&p.root.original).join(p.path.replace('/', "\\")) };
                // One that is open in a program right now proves nothing either way.
                if untouched(&here, &p.node)
                    && let Ok(h) = files::hash_file(&here)
                {
                    if Some(h) == p.node.hash {
                        d.same += 1;
                    } else if untouched(&here, &p.node) {
                        d.bad.push(Bad { path: shown, why: "It came back, but the file on this PC is different, although its date says that nothing changed. The drive may be failing.".into() });
                    }
                }
            }
            Err(e) if ctl.is_stopped() => return Err(e),
            Err(e) if e.code.stops_everything() || e.code == Code::NetworkUnavailable => return Err(e),
            Err(e) => d.bad.push(Bad { path: shown, why: e.message }),
        }
        let _ = std::fs::remove_dir_all(win::verbatim(&at.0.join(i.to_string())));
    }
    sql(db.lock().execute("delete from files where run = ?1", [&run]))?;
    d.folders = from.len() as u64;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{self, Job, JobRoot};
    use iterum_format::{crypto::Kdf, store::LocalDir};
    use std::fs;
    use std::sync::Arc;

    #[test]
    fn a_sample_really_comes_back_and_damage_is_named() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(&d.path().join("pc"), "sam");
        let docs = m.folder("documents").unwrap().to_path_buf();
        for n in 0..300 {
            let at = docs.join(format!("year {}/month {}", n % 5, n % 11));
            fs::create_dir_all(&at).unwrap();
            fs::write(at.join(format!("{n}.txt")), format!("letter number {n} ").repeat(400)).unwrap();
        }
        fs::create_dir_all(docs.join("empty/more empty")).unwrap();
        let note = m.profile().join("one note.txt");
        fs::write(&note, "a single file").unwrap();
        let store = d.path().join("b");
        let repo = Arc::new(Repo::init(Arc::new(LocalDir::new(&store)), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
        let root = |l: &str, p: &Path| JobRoot { location: l.into(), name: l[4..].into(), path: p.into(), ..Default::default() };
        let j = Job { roots: vec![root("loc:documents", &docs), root("loc:note", &note)], ..Default::default() };
        let (s, problems) = backup::run(&repo, &m, &j, &Default::default(), &|_| {}).unwrap();
        assert!(problems.is_empty());
        let data = d.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let db = Db::open(&data.join("x.db")).unwrap();
        let go = || { let r = Repo::open(Arc::new(LocalDir::new(&store)), "p").unwrap(); run(&r, &db, &m, &data, &s, &Default::default(), &|_, _, _| {}) };
        let before = fs::read_dir(&docs).unwrap().count();
        let x = go().unwrap();
        assert!(x.is_good() && x.files >= 10 && x.files == x.same && (x.folders, x.of) == (2, 2), "{x:?}");
        assert_eq!((fs::read_dir(data.join("staging")).unwrap().count(), fs::read_dir(&docs).unwrap().count()), (0, before), "nothing stays behind, and nothing of the person was touched");
        assert_eq!(db.lock().query_row("select count(*) from files", [], |r| r.get::<_, i64>(0)).unwrap(), 0);

        // The same date and size, but other content: that is a drive that forgets.
        let t = fs::metadata(&note).unwrap().modified().unwrap();
        fs::write(&note, "a singlf file").unwrap();
        fs::File::options().write(true).open(&note).unwrap().set_modified(t).unwrap();
        let x = go().unwrap();
        assert!(!x.is_good() && x.bad.len() == 1 && x.bad[0].path.ends_with("one note.txt"), "{x:?}");

        // Every pack is spoiled a little.
        for e in walk(&store.join("packs")) {
            let mut b = fs::read(&e).unwrap();
            let n = b.len() / 3;
            b[n] ^= 0x40;
            let mut p = fs::metadata(&e).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            fs::set_permissions(&e, p).unwrap();
            fs::write(&e, b).unwrap();
        }
        let x = go().unwrap();
        assert!(!x.is_good() && !x.bad.is_empty(), "a damaged backup is a result, not a mishap: {x:?}");
    }
    fn walk(p: &Path) -> Vec<PathBuf> {
        fs::read_dir(p).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
    }
}
