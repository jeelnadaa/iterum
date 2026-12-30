//! Notices when a program encrypts or ruins somebody's files, by comparing two backups. What a file
//! says about itself in its first bytes is the best sign: a photo that no longer starts like a photo.

use iterum_format::tree::{Change, Difference, NodeKind};
use iterum_format::{Repo, Result, Snapshot};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
    pub time: i64,
    pub place: String,
    pub place_name: String,
    /// The last backup from before it happened. It is kept until the person says that all is well.
    pub before: String,
    pub after: String,
    pub pinned: bool,
    pub files: u64,
    /// `ruined`, `renamed` or `many`. Only the first two are a sure sign.
    pub kind: String,
    /// What was added to the names, such as `.locked`.
    pub ending: String,
    /// The same new text file in many folders.
    pub note: String,
    pub examples: Vec<String>,
}
impl Alarm {
    pub fn is_sure(&self) -> bool {
        matches!(self.kind.as_str(), "ruined" | "renamed")
    }
}

/// Fewer than this can be somebody at work.
const FEW: usize = 20;
/// That many are looked into. Enough to tell, and quick.
const SAMPLE: usize = 80;

/// What a file of this kind starts with.
fn starts(ext: &str) -> Option<&'static [&'static [u8]]> {
    Some(match ext {
        "jpg" | "jpeg" => &[b"\xFF\xD8\xFF"],
        "png" => &[b"\x89PNG"],
        "gif" => &[b"GIF8"],
        "pdf" => &[b"%PDF"],
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "zip" | "epub" | "jar" => &[b"PK"],
        "doc" | "xls" | "ppt" | "msg" => &[b"\xD0\xCF\x11\xE0"],
        "7z" => &[b"7z\xBC\xAF"],
        "rar" => &[b"Rar!"],
        "psd" => &[b"8BPS"],
        "sqlite" | "sqlite3" => &[b"SQLite format 3"],
        "flac" => &[b"fLaC"],
        "tif" | "tiff" | "nef" | "cr2" | "arw" | "dng" => &[b"II", b"MM"],
        _ => return None,
    })
}
fn ext(path: &str) -> String {
    let n = path.rsplit('/').next().unwrap_or("");
    n.rsplit_once('.').filter(|x| !x.0.is_empty()).map(|x| x.1.to_lowercase()).unwrap_or_default()
}

pub fn look(repo: &Repo, before: &Snapshot, after: &Snapshot) -> Result<Option<Alarm>> {
    let (mut ruined, mut tested, mut changed) = (vec![], 0, 0);
    let mut endings: HashMap<String, Vec<String>> = HashMap::new();
    let mut notes: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    for b in &after.roots {
        let Some(a) = before.roots.iter().find(|r| r.location == b.location) else { continue };
        let all: Vec<Difference> = repo.compare(Some(&a.tree), Some(&b.tree))?;
        let show = |p: &str| format!("{}/{p}", b.name);
        let gone: HashSet<&str> = all.iter().filter(|d| !d.dir && d.change == Change::Removed).map(|d| d.path.as_str()).collect();
        for d in all.iter().filter(|d| !d.dir) {
            match d.change {
                // `cat.jpg` became `cat.jpg.locked`.
                Change::Added | Change::Moved => {
                    let was = d.path.rfind('.').map(|i| d.path.split_at(i)).filter(|(old, _)| gone.contains(old) || d.from.as_deref() == Some(*old));
                    if let Some((_, e)) = was {
                        endings.entry(e.to_lowercase()).or_default().push(show(&d.path));
                    } else if d.change == Change::Added && matches!(ext(&d.path).as_str(), "txt" | "html" | "htm" | "hta" | "rtf") {
                        let (folder, name) = d.path.rsplit_once('/').unwrap_or(("", &d.path));
                        notes.entry(name.to_lowercase()).or_default().insert(show(folder));
                    }
                }
                Change::Changed => changed += 1,
                Change::Removed => {}
            }
        }
        // Spread over all of them, not only the first folder.
        let known: Vec<&Difference> = all.iter().filter(|d| !d.dir && d.change == Change::Changed && d.after > 0 && starts(&ext(&d.path)).is_some()).collect();
        for d in known.iter().step_by(known.len().div_ceil(SAMPLE).max(1)) {
            let first = |t| -> Result<Option<Vec<u8>>> {
                let n = repo.find(t, &d.path)?.filter(|n| n.kind == NodeKind::File && n.is_saved());
                n.map(|n| repo.peek(&n, 16)).transpose()
            };
            let (Some(old), Some(new)) = (first(&a.tree)?, first(&b.tree)?) else { continue };
            let fits = |x: &[u8]| starts(&ext(&d.path)).is_some_and(|s| s.iter().any(|s| x.starts_with(s)));
            if fits(&old) {
                tested += 1;
                if !fits(&new) {
                    ruined.push(show(&d.path));
                }
            }
        }
    }
    let note = notes.into_iter().filter(|n| n.1.len() >= 5).max_by_key(|n| n.1.len()).map(|n| n.0).unwrap_or_default();
    let renamed = endings.into_iter().max_by_key(|e| e.1.len()).unwrap_or_default();
    let mut a = Alarm { before: before.hex(), after: after.hex(), time: after.time, note, ..Default::default() };
    let st = &after.stats;
    let some = |v: &[String]| v.iter().step_by(v.len().div_ceil(4).max(1)).cloned().collect::<Vec<_>>();
    if renamed.1.len() >= FEW || (renamed.1.len() >= 5 && !a.note.is_empty()) {
        (a.kind, a.files, a.ending, a.examples) = ("renamed".into(), renamed.1.len() as u64, renamed.0, some(&renamed.1));
    } else if ruined.len() * 2 > tested && (ruined.len() >= FEW || (ruined.len() >= 5 && !a.note.is_empty())) {
        (a.kind, a.files, a.examples) = ("ruined".into(), changed, some(&ruined));
    } else if st.changed_files > 1000 && st.changed_files * 2 > st.files {
        (a.kind, a.files) = ("many".into(), st.changed_files);
    } else {
        return Ok(None);
    }
    Ok(Some(a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{self, Job, JobRoot};
    use crate::machine::Machine;
    use iterum_format::{crypto::Kdf, store::LocalDir};
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    fn noise(n: usize) -> Vec<u8> {
        (0..200u32).map(|i| (blake3::hash(&[n as u8, i as u8]).as_bytes()[0]) & 0x7F).collect()
    }
    /// Forty photos and ten letters, changed by `f`, and what the guard says to that.
    fn after(f: impl Fn(&Path)) -> Option<Alarm> {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(&d.path().join("pc"), "sam");
        let docs = m.folder("documents").unwrap().to_path_buf();
        for n in 0..50 {
            let dir = docs.join(format!("folder {}", n % 7));
            fs::create_dir_all(&dir).unwrap();
            let (name, head) = if n < 40 { (format!("{n}.jpg"), &b"\xFF\xD8\xFF\xE0"[..]) } else { (format!("{n}.txt"), &b"Dear "[..]) };
            fs::write(dir.join(name), [head, &noise(n)].concat()).unwrap();
        }
        let repo = Arc::new(Repo::init(Arc::new(LocalDir::new(d.path().join("b"))), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
        let j = Job { roots: vec![JobRoot { location: "loc:documents".into(), name: "Documents".into(), path: docs.clone(), ..Default::default() }], reread: true, ..Default::default() };
        let save = || backup::run(&repo, &m, &j, &Default::default(), &|_| {}).unwrap().0;
        let a = save();
        f(&docs);
        look(&repo, &a, &save()).unwrap()
    }
    fn each(docs: &Path, f: impl Fn(&Path)) {
        for d in fs::read_dir(docs).unwrap().flatten() {
            for e in fs::read_dir(d.path()).unwrap().flatten() {
                f(&e.path());
            }
        }
    }

    #[test]
    fn encrypted_files_are_noticed_and_work_is_not() {
        let a = after(|d| each(d, |p| fs::write(p, noise(p.to_string_lossy().len() + 100)).unwrap())).unwrap();
        assert!(a.kind == "ruined" && a.files == 50 && a.examples[0].starts_with("Documents/folder") && a.is_sure(), "{a:?}");
        let a = after(|d| each(d, |p| { fs::write(p, noise(1)).unwrap(); fs::rename(p, format!("{}.locked", p.display())).unwrap() })).unwrap();
        assert_eq!((a.kind.as_str(), a.files, a.ending.as_str()), ("renamed", 50, ".locked"));
        // Only renamed, with the content as it was.
        assert_eq!(after(|d| each(d, |p| fs::rename(p, format!("{}.xyz", p.display())).unwrap())).unwrap().ending, ".xyz");
        // A few files, but a letter with a demand in every folder.
        let a = after(|d| {
            for n in 0..7 {
                let f = d.join(format!("folder {n}"));
                fs::write(f.join("HOW TO GET THEM BACK.txt"), "pay").unwrap();
                fs::write(f.join(format!("{n}.jpg")), noise(3)).unwrap();
            }
        }).unwrap();
        assert_eq!((a.kind.as_str(), a.note.as_str()), ("ruined", "how to get them back.txt"));

        // Editing every photo, moving all of them, or deleting them is somebody's own business.
        assert_eq!(after(|d| each(d, |p| fs::write(p, [&fs::read(p).unwrap()[..], b"edited"].concat()).unwrap())), None);
        assert_eq!(after(|d| fs::rename(d.join("folder 1"), d.join("Holiday")).unwrap()), None);
        assert_eq!(after(|d| each(d, |p| fs::remove_file(p).unwrap())), None);
        assert_eq!(after(|d| each(d, |p| if p.to_string_lossy().ends_with("3.jpg") { fs::write(p, "broken").unwrap() })), None);
    }
}
