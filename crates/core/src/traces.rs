//! What an installation leaves on a PC: seen before and after, graded by how sure it is, and used
//! to review leftovers once the app is gone.

use crate::apps::{self, Entry};
use crate::items::slug;
use crate::machine::{Hive, Machine, same_path, starts_with};
use crate::{env, guard, quarantine, recipes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Places where installers put things, looked at one level deep.
const PLACES: [&str; 8] = ["program_files", "program_files_x86", "program_data", "local_app_data", "roaming_app_data", "start_menu", "common_start_menu", "desktop"];
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Names only, so it is quick and small.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marks {
    pub entries: BTreeSet<String>,
    pub files: BTreeSet<PathBuf>,
    pub startup: BTreeSet<String>,
    pub path: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grade {
    /// Iterum made it, or the app's own record names it.
    Owned,
    /// It came during the installation and carries the app's name.
    Likely,
    /// It came at the same time, but may belong to something else.
    #[default]
    Uncertain,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trace {
    /// `folder`, `file`, `startup`, `path`, `entry`.
    pub kind: String,
    pub path: PathBuf,
    pub grade: Grade,
    pub why: String,
    pub bytes: u64,
    /// Holds things a person may have made or set.
    pub personal: bool,
}

fn entry_id(e: &Entry) -> String {
    format!("{}:{}", e.hive, e.key)
}
pub fn look(m: &Machine) -> Marks {
    let mut files = BTreeSet::new();
    let mut add = |d: &Path| files.extend(std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()));
    for p in PLACES.iter().filter_map(|p| m.folder(p)) {
        add(p);
    }
    add(&m.local().join("Programs"));
    let startup = m.key(Hive::User, RUN).iter().flat_map(|k| k.enum_values().flatten().map(|v| v.0).collect::<Vec<_>>()).collect();
    let path = env::read(m, &[]).path.into_iter().map(|p| format!("{}:{}", p.scope, p.path)).collect();
    Marks { entries: apps::entries(m).iter().map(entry_id).collect(), files, startup, path }
}

/// Entries that were not there before.
pub fn new_entries(m: &Machine, before: &Marks) -> Vec<Entry> {
    apps::entries(m).into_iter().filter(|e| !before.entries.contains(&entry_id(e))).collect()
}

/// What came since `before`, with its grade.
pub fn since(m: &Machine, before: &Marks, name: &str, publisher: &str, entry: Option<&Entry>) -> Vec<Trace> {
    let now = look(m);
    let words: Vec<String> = [slug(&recipes::strip_version(name)), slug(publisher)].into_iter().filter(|w| w.len() > 2).collect();
    let first: Vec<&str> = words.iter().filter_map(|w| w.split('-').next()).filter(|w| w.len() > 3 && !matches!(*w, "microsoft" | "windows")).collect();
    let named = |p: &str| {
        let s = slug(p);
        words.iter().any(|w| s == *w || s.starts_with(&format!("{w}-"))) || first.iter().any(|w| s.starts_with(w))
    };
    let mut out = vec![];
    for p in now.files.difference(&before.files) {
        let n = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let own = entry.is_some_and(|e| e.location.components().count() > 2 && starts_with(&e.location, p));
        let grade = if own { Grade::Owned } else if named(&n) { Grade::Likely } else { Grade::Uncertain };
        let data = ["roaming_app_data", "local_app_data", "program_data"].iter().any(|d| m.folder(d).is_some_and(|d| p.parent().is_some_and(|x| same_path(x, d))));
        out.push(Trace {
            kind: if p.is_dir() { "folder" } else { "file" }.into(),
            why: match grade {
                Grade::Owned => "The app’s own folder.",
                Grade::Likely => "It appeared during the installation and has the app’s name.",
                Grade::Uncertain => "It appeared at the same time. Something else may have made it.",
            }
            .into(),
            path: p.clone(),
            grade,
            personal: data && !own,
            bytes: 0,
        });
    }
    out.extend(now.startup.difference(&before.startup).map(|s| Trace { kind: "startup".into(), path: s.into(), grade: if named(s) { Grade::Likely } else { Grade::Uncertain }, why: "Starts with Windows.".into(), ..Default::default() }));
    out.extend(now.path.difference(&before.path).map(|s| {
        let own = entry.is_some_and(|e| e.location.components().count() > 2 && starts_with(Path::new(s.split_once(':').map_or("", |x| x.1)), &e.location));
        Trace { kind: "path".into(), path: s.into(), grade: if own { Grade::Owned } else { Grade::Uncertain }, why: "Added to PATH.".into(), ..Default::default() }
    }));
    if let Some(e) = entry {
        out.push(Trace { kind: "entry".into(), path: entry_id(e).into(), grade: Grade::Owned, why: "Its line in Installed apps.".into(), ..Default::default() });
    }
    out.sort_by_key(|t| t.grade);
    out
}

/// Which of the traces are still there, now that the app should be gone. Empty means a clean removal.
pub fn remaining(m: &Machine, traces: &[Trace]) -> Vec<Trace> {
    let now = look(m);
    traces
        .iter()
        .filter(|t| match t.kind.as_str() {
            "startup" => now.startup.contains(&*t.path.to_string_lossy()),
            "path" => now.path.contains(&*t.path.to_string_lossy()),
            "entry" => now.entries.contains(&*t.path.to_string_lossy()),
            _ => t.path.exists() && guard::may_remove(m, &t.path).is_ok(),
        })
        .cloned()
        .map(|mut t| {
            if matches!(t.kind.as_str(), "folder" | "file") {
                t.bytes = quarantine::size_of(&t.path);
            }
            t
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_are_graded_by_evidence() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let pf = m.folder("program_files").unwrap().to_path_buf();
        std::fs::create_dir_all(pf.join("Old App")).unwrap();
        let before = look(&m);
        for p in [pf.join("Acme Editor"), m.roaming().join("Acme"), m.local().join("Something Else")] {
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("x"), "12345").unwrap();
        }
        let e = Entry { name: "Acme Editor 3".into(), location: pf.join("Acme Editor"), ..Default::default() };
        let t = since(&m, &before, "Acme Editor 3", "Acme Inc.", Some(&e));
        let grade = |n: &str| t.iter().find(|t| t.path.ends_with(n)).map(|t| (t.grade, t.personal));
        assert_eq!(grade("Acme Editor"), Some((Grade::Owned, false)));
        assert_eq!(grade("Acme"), Some((Grade::Likely, true)));
        assert_eq!(grade("Something Else"), Some((Grade::Uncertain, true)));
        assert_eq!(grade("Old App"), None);
        std::fs::remove_dir_all(pf.join("Acme Editor")).unwrap();
        let left = remaining(&m, &t);
        assert_eq!(left.len(), 2);
        assert_eq!(left[0].bytes, 5);
    }
}
