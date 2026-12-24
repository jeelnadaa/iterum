//! Where things go on this PC. Old paths are only a hint: `D:\` may be another drive today.
//! The person's own choices come first, and two plausible answers always become a question.

use crate::items::Kind;
use crate::machine::{Machine, below, same_path, starts_with};
use crate::win::Volume;
use iterum_format::{Code, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Original,
    /// Below one folder, with a subfolder for each thing.
    Folder,
    Auto,
    Ask,
}

/// One setting on one level. `target` is `all`, `kind:tool`, `family:tool-python`, `item:…` or `location:…`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub target: String,
    pub mode: Mode,
    /// May start with a role: `{largest data drive}`, `{windows drive}`, `{profile}`.
    pub path: String,
}
/// “Projects larger than 20 GB go to E:”
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub kind: Option<Kind>,
    pub larger_than: u64,
    pub name: String,
    pub path: String,
}
/// Saved destinations, such as “Developer PC”.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub policies: Vec<Policy>,
    pub rules: Vec<Rule>,
    /// Location or old path → new path.
    pub mappings: BTreeMap<String, String>,
}

/// Something from the backup that needs a place.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub id: String,
    pub name: String,
    pub item: String,
    pub family: String,
    pub kind: Kind,
    pub original: String,
    /// A folder Windows knows, and the way below it.
    pub known: Option<(String, PathBuf)>,
    pub volume: Volume,
    pub bytes: u64,
    /// Some names inside, to recognise the folder on a drive that stayed.
    pub names: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sure {
    High,
    Medium,
    #[default]
    Ask,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Resolved {
    pub id: String,
    pub name: String,
    pub was: String,
    pub now: Option<PathBuf>,
    pub how: String,
    pub sure: Sure,
    pub options: Vec<Choice>,
    /// The level a setting came from, when it was not set on this very thing.
    pub inherited: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub path: PathBuf,
    pub why: String,
}

/// `D:\x\y` as Windows wrote it, whatever this PC's drives look like.
fn split_old(p: &str) -> (String, PathBuf) {
    let path = Path::new(p);
    let mut c = path.components();
    match c.next() {
        Some(Component::Prefix(x)) => (x.as_os_str().to_string_lossy().to_uppercase(), c.filter(|c| !matches!(c, Component::RootDir)).collect()),
        _ => (String::new(), path.into()),
    }
}

/// Turns `{role}\x` or `X:\x` into a path here.
pub fn fill(m: &Machine, s: &str) -> Result<PathBuf> {
    let no = |t: String| Err(Error::new(Code::DestinationUnsupported, t));
    let p = if let Some(r) = s.strip_prefix('{') {
        let (role, rest) = r.split_once('}').unwrap_or((r, ""));
        let data = || m.volumes.iter().filter(|d| !d.volume.is_windows && d.volume.kind == "fixed" && d.volume.bitlocker != "locked").max_by_key(|d| d.volume.free);
        let base = match role {
            "largest data drive" => data().or(m.windows_drive()).map(|d| d.mount.clone()),
            "windows drive" => m.windows_drive().map(|d| d.mount.clone()),
            r => m.folder(r).map(Into::into),
        };
        let Some(b) = base else { return no(format!("this PC has no “{role}”")) };
        b.join(rest.trim_start_matches(['\\', '/']))
    } else if m.volumes.iter().any(|d| starts_with(Path::new(s), &d.mount)) {
        PathBuf::from(s)
    } else {
        let (letter, rest) = split_old(s);
        match m.volumes.iter().find(|d| d.volume.letter.eq_ignore_ascii_case(&letter)) {
            Some(d) => d.mount.join(rest),
            None if letter.starts_with(r"\\") => PathBuf::from(s),
            None => return no(format!("there is no drive {letter} on this PC")),
        }
    };
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return no("a path can’t contain “..”".into());
    }
    Ok(p.components().collect())
}

pub fn matches(p: &Policy, w: &Wanted) -> Option<u8> {
    let (level, id) = p.target.split_once(':').unwrap_or((p.target.as_str(), ""));
    let kind = || serde_json::to_value(w.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    match level {
        "location" if p.target == w.id || id == w.id => Some(4),
        "item" if p.target == format!("item:{}", w.item) => Some(3),
        "family" if id == w.family => Some(2),
        "kind" if id == kind() => Some(1),
        "all" => Some(0),
        _ => None,
    }
}
const LEVELS: [&str; 5] = ["the whole restore", "its category", "its program", "the item", "itself"];

fn safe_name(s: &str) -> String {
    iterum_format::safe::safe_name(s.trim())
}

/// Finds the place for one thing, in the order of SPEC 9.2.
pub fn resolve(m: &Machine, w: &Wanted, explicit: &BTreeMap<String, String>, t: &Template) -> Resolved {
    let mut r = Resolved { id: w.id.clone(), name: w.name.clone(), was: w.original.clone(), ..Default::default() };
    let done = |r: &mut Resolved, p: PathBuf, how: &str, sure: Sure| (r.now, r.how, r.sure) = (Some(p), how.into(), sure);
    // 1. A choice made for this plan.
    if let Some(p) = explicit.get(&w.id).or_else(|| explicit.get(&w.item)) {
        match fill(m, p) {
            Ok(p) => done(&mut r, p, "Set by you", Sure::High),
            Err(e) => r.how = e.message,
        }
        return r;
    }
    let named = if t.name.is_empty() { "From your saved places".to_string() } else { format!("From your template “{}”", t.name) };
    // 2. Saved mappings, then the nearest policy, then custom rules.
    let mapped = t.mappings.iter().filter(|(k, _)| **k == w.id || (!w.original.is_empty() && starts_with(Path::new(&w.original), Path::new(k)))).max_by_key(|(k, _)| (**k == w.id, k.len()));
    if let Some((k, v)) = mapped {
        match fill(m, v) {
            Ok(p) => {
                let rest = if *k == w.id { PathBuf::new() } else { below(Path::new(&w.original), Path::new(k)) };
                done(&mut r, p.join(rest).components().collect(), &named, Sure::High);
                return r;
            }
            Err(e) => r.how = format!("{named}, but {}", e.message),
        }
    }
    let policy = t.policies.iter().filter_map(|p| Some((matches(p, w)?, p))).max_by_key(|(l, _)| *l);
    let nearest = policy.map_or(0, |(l, _)| l);
    if nearest < 3
        && let Some(x) = t.rules.iter().find(|x| x.kind.is_none_or(|k| k == w.kind) && w.bytes > x.larger_than && (x.name.is_empty() || w.name.to_lowercase().contains(&x.name.to_lowercase())))
        && let Ok(p) = fill(m, &x.path)
    {
        done(&mut r, p.join(safe_name(&w.name)), "From your own rule", Sure::High);
        return r;
    }
    if let Some((level, p)) = policy {
        if level < 4 {
            r.inherited = Some(LEVELS[level as usize].into());
        }
        match p.mode {
            Mode::Ask => {
                r.how = "You want to be asked".into();
                r.options = suggest(m, w);
                return r;
            }
            Mode::Folder => match fill(m, &p.path) {
                Ok(at) => {
                    // A shared folder gets a subfolder for each thing; a folder for one thing is it.
                    let at = if level >= 3 { at } else { at.join(safe_name(&w.name)) };
                    done(&mut r, at, &named, Sure::High);
                    return r;
                }
                Err(e) => r.how = e.message,
            },
            Mode::Auto => {
                if let Some(c) = suggest(m, w).into_iter().next() {
                    done(&mut r, c.path, &format!("Chosen for you: {}", c.why), Sure::Medium);
                    return r;
                }
            }
            Mode::Original => {}
        }
    }
    // 3. A folder Windows itself knows.
    if let Some((n, rest)) = &w.known
        && let Some(f) = m.folder(n)
    {
        done(&mut r, f.join(rest).components().collect(), "Windows knows this folder", Sure::High);
        return r;
    }
    // 4. and 5. The old drive, if it is credibly the same one, and folders that look like the old one.
    let (letter, rest) = split_old(&w.original);
    let identity = w.volume.identity();
    if !identity.is_empty()
        && let Some(d) = m.volumes.iter().find(|d| d.volume.identity() == identity)
    {
        let how = if d.volume.letter == letter { "Same drive, recognised by its serial number" } else { "Same drive under another letter" };
        done(&mut r, d.mount.join(&rest), how, Sure::High);
        return r;
    }
    let alike: Vec<Choice> = m
        .volumes
        .iter()
        .filter(|d| d.volume.kind != "network" && !rest.as_os_str().is_empty())
        .map(|d| (d, d.mount.join(&rest)))
        .filter(|(_, p)| p.is_dir())
        .map(|(d, p)| {
            let n = w.names.iter().filter(|n| p.join(n).exists()).count();
            let why = if w.names.is_empty() || n == 0 { format!("{} already has a folder with this name", d.volume.letter) } else { format!("{} has this folder, with {n} of {} names you had", d.volume.letter, w.names.len()) };
            Choice { path: p, why }
        })
        .collect();
    let same_kind = |d: &&crate::machine::Drive| d.volume.is_windows == w.volume.is_windows;
    match alike.as_slice() {
        [one] if m.volumes.iter().filter(same_kind).count() <= 1 || w.names.iter().filter(|n| one.path.join(n).exists()).count() * 2 > w.names.len() => {
            done(&mut r, one.path.clone(), &one.why, Sure::Medium);
            return r;
        }
        [] => {}
        many => {
            r.how = if many.len() == 1 { many[0].why.clone() } else { format!("{} drives have such a folder", many.len()) };
            r.options = many.to_vec();
            for s in suggest(m, w) {
                if !r.options.iter().any(|o| same_path(&o.path, &s.path)) {
                    r.options.push(s);
                }
            }
            return r;
        }
    }
    // The Windows drive is always there, whatever its serial number is now.
    if w.volume.is_windows
        && let Some(d) = m.windows_drive()
    {
        // A folder in the old profile moves to the new one.
        let old_user = rest.components().nth(1).filter(|_| rest.components().next().is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("users")));
        let at = if old_user.is_some() { m.profile().join(rest.components().skip(2).collect::<PathBuf>()) } else { d.mount.join(&rest) };
        done(&mut r, at, if old_user.is_some() { "In your folder on this PC" } else { "On the Windows drive, as before" }, Sure::High);
        return r;
    }
    // 6. Suggestions. With only one sensible drive there is nothing to ask.
    r.options = suggest(m, w);
    match r.options.as_slice() {
        [one] => (r.now, r.how, r.sure) = (Some(one.path.clone()), format!("{letter} isn’t here. {}", one.why), Sure::Medium),
        _ => r.how = format!("{letter} isn’t on this PC. Choose where it goes"),
    }
    r
}

/// Drives with enough room, most sensible first.
fn suggest(m: &Machine, w: &Wanted) -> Vec<Choice> {
    let (_, rest) = split_old(&w.original);
    let rest = if rest.as_os_str().is_empty() { PathBuf::from(safe_name(&w.name)) } else { rest };
    let mut v: Vec<_> = m.volumes.iter().filter(|d| d.volume.kind == "fixed" && d.volume.bitlocker != "locked" && d.volume.free > w.bytes + w.bytes / 10 + (2 << 30)).collect();
    v.sort_by_key(|d| (d.volume.is_windows, std::cmp::Reverse(d.volume.free)));
    let old_home = rest.components().next().is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("users"));
    v.into_iter()
        .map(|d| {
            let path = if d.volume.is_windows || old_home { m.profile().join(rest.components().skip(if old_home { 2 } else { 0 }).collect::<PathBuf>()) } else { d.mount.join(&rest) };
            Choice { path, why: format!("{} has {} free", d.volume.letter, crate::items::human(d.volume.free)) }
        })
        .fold((vec![], HashSet::new()), |(mut out, mut seen), c| {
            if seen.insert(c.path.to_string_lossy().to_lowercase()) {
                out.push(c);
            }
            (out, seen)
        })
        .0
}

/// Old folders and where they are now, for paths inside settings, variables and links.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Moves(pub Vec<(String, PathBuf)>);
impl Moves {
    pub fn add(&mut self, old: &str, new: &Path) {
        if !old.is_empty() && !self.0.iter().any(|(o, _)| o.eq_ignore_ascii_case(old)) {
            self.0.push((old.trim_end_matches('\\').into(), new.into()));
        }
    }
    /// The deepest known folder wins.
    pub fn path(&self, old: &str) -> Option<PathBuf> {
        let p = Path::new(old);
        self.0.iter().filter(|(o, _)| starts_with(p, Path::new(o))).max_by_key(|(o, _)| o.len()).map(|(o, n)| n.join(below(p, Path::new(o))).components().collect())
    }
    /// A value that is one path, or paths separated by `;`. Anything else stays as it is.
    pub fn value(&self, s: &str) -> String {
        s.split(';').map(|e| self.path(e.trim()).map_or(e.to_string(), |p| {
            let t = p.to_string_lossy().into_owned();
            if e.trim_end().ends_with('\\') && !t.ends_with('\\') { t + "\\" } else { t }
        })).collect::<Vec<_>>().join(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc() -> (tempfile::TempDir, Machine) {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "Samira");
        (d, m)
    }
    fn wanted(original: &str) -> Wanted {
        Wanted { id: "loc:x".into(), name: "Projects".into(), item: "folder:projects".into(), family: "f".into(), kind: Kind::Folder, original: original.into(), volume: Volume { serial: "cccc".into(), total: 9, ..Default::default() }, bytes: 1 << 30, ..Default::default() }
    }

    #[test]
    fn the_order_of_answers_is_the_one_in_the_spec() {
        let (_d, mut m) = pc();
        let (c, dd) = (m.volumes[0].mount.clone(), m.volumes[1].mount.clone());
        let none = BTreeMap::new();
        let mut w = wanted(r"E:\Projects");
        // Nothing is known about E:, and one data drive and C: both have room.
        let r = resolve(&m, &w, &none, &Template::default());
        assert_eq!((r.now, r.sure, r.options.len()), (None, Sure::Ask, 2));
        assert_eq!(r.options[0].path, dd.join("Projects"));
        // The same drive under another letter.
        w.volume = m.volumes[1].volume.clone();
        let r = resolve(&m, &w, &none, &Template::default());
        assert_eq!((r.now.unwrap(), r.how.as_str()), (dd.join("Projects"), "Same drive under another letter"));
        // A folder Windows knows beats the drive.
        w.known = Some(("documents".into(), "Work".into()));
        assert_eq!(resolve(&m, &w, &none, &Template::default()).now.unwrap(), m.folder("documents").unwrap().join("Work"));
        // A template beats that, and a choice for this plan beats everything.
        let t = Template { name: "Dev".into(), mappings: [(r"E:\".into(), r"D:\Old E".into())].into(), ..Default::default() };
        let r = resolve(&m, &w, &none, &t);
        assert_eq!((r.now.unwrap(), r.how.as_str()), (dd.join("Old E").join("Projects"), "From your template “Dev”"));
        assert_eq!(resolve(&m, &w, &[("loc:x".into(), r"C:\P".into())].into(), &t).now.unwrap(), c.join("P"));
        // A choice that cannot work is not replaced by a guess.
        let r = resolve(&m, &w, &[("loc:x".into(), r"Q:\P".into())].into(), &t);
        assert!(r.now.is_none() && r.how.contains("no drive Q:"));
        // One data drive only: nothing to ask.
        m.volumes.remove(1);
        w.known = None;
        w.volume = wanted("").volume;
        let r = resolve(&m, &w, &none, &Template::default());
        assert_eq!((r.now.unwrap(), r.sure), (m.profile().join("Projects"), Sure::Medium));
    }

    #[test]
    fn two_similar_drives_are_always_a_question() {
        let (d, mut m) = pc();
        let mut e = m.volumes[1].clone();
        (e.volume.letter, e.volume.serial, e.mount) = ("E:".into(), "eeee".into(), d.path().join("E"));
        m.volumes.push(e);
        for l in ["D", "E"] {
            std::fs::create_dir_all(d.path().join(l).join("Games")).unwrap();
        }
        let r = resolve(&m, &wanted(r"D:\Games"), &BTreeMap::new(), &Template::default());
        assert!(r.now.is_none() && r.options.len() >= 2 && r.how.contains("2 drives"), "{r:?}");
    }

    #[test]
    fn the_nearest_policy_wins_and_says_where_it_came_from() {
        let (_d, m) = pc();
        let dd = m.volumes[1].mount.clone();
        let p = |t: &str, mode, path: &str| Policy { target: t.into(), mode, path: path.into() };
        let mut t = Template { policies: vec![p("all", Mode::Folder, r"C:\All"), p("kind:folder", Mode::Folder, r"D:\Dev")], ..Default::default() };
        let w = wanted(r"E:\Projects");
        let go = |t: &Template| resolve(&m, &w, &BTreeMap::new(), t);
        assert_eq!((go(&t).now.unwrap(), go(&t).inherited.unwrap()), (dd.join("Dev").join("Projects"), "its category".to_string()));
        t.policies.push(p("item:folder:projects", Mode::Folder, r"{largest data drive}\Mine"));
        assert_eq!(go(&t).now.unwrap(), dd.join("Mine"));
        t.policies.push(p("location:loc:x", Mode::Ask, ""));
        assert!(go(&t).now.is_none() && go(&t).inherited.is_none() && !go(&t).options.is_empty());
        t.policies.truncate(2);
        t.rules.push(Rule { kind: Some(Kind::Folder), larger_than: 1 << 20, path: r"D:\Big".into(), ..Default::default() });
        assert_eq!(go(&t).now.unwrap(), dd.join("Big").join("Projects"));
        assert!(fill(&m, r"D:\a\..\..\x").is_err() && fill(&m, "{nonsense}").is_err());
    }

    #[test]
    fn old_paths_are_moved_as_whole_folders() {
        let mut v = Moves::default();
        v.add(r"C:\Users\sam", Path::new(r"C:\Users\Samira"));
        v.add(r"C:\Users\sam\Documents", Path::new(r"D:\Docs"));
        assert_eq!(v.value(r"C:\Users\SAM\documents\a;C:\Users\samuel;C:\Users\sam\bin\;50%"), r"D:\Docs\a;C:\Users\samuel;C:\Users\Samira\bin\;50%");
        assert_eq!(v.path(r"C:\Windows"), None);
    }
}
