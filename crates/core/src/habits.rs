//! Watch mode: finds out where an unknown app keeps its settings. The person opens it once and
//! changes something. Whatever changed on this PC in that time is listed with how sure Iterum is,
//! and what the person confirms becomes a recipe. Nothing is recorded but names, times and sizes.

use crate::backup::Control;
use crate::items::slug;
use crate::machine::{Hive, Machine, same_path};
use crate::recipes::{self, Capture, Identify, Recipe};
use crate::traces::Grade;
use crate::{scan, win};
use iterum_format::{Code, Error, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use winreg::RegKey;

const ROOTS: [&str; 7] = ["roaming_app_data", "local_app_data", "local_low", "documents", "saved_games", "program_data", "profile"];
/// Things apps make again by themselves.
const THROWAWAY: [&str; 13] = ["cache", "caches", "code cache", "gpucache", "dawncache", "dawngraphitecache", "dawnwebgpucache", "shadercache", "crashpad", "crashes", "logs", "log", "temp"];
/// Windows, drivers and Store apps. These have ways of their own.
const NOT_AN_APP: [&str; 9] = ["temp", "microsoft", "packages", "d3dscache", "crashdumps", "connecteddevicesplatform", "comms", "iterum", "nvidia"];
/// What changed shortly before is what changes all the time.
const BEFORE: Duration = Duration::from_secs(15 * 60);

/// What is kept between the two halves, also when Iterum is closed in between.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Start {
    pub name: String,
    /// Milliseconds since 1970.
    pub since: i64,
    /// Folders and keys that had changed shortly before.
    pub noise: BTreeSet<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// `folder` or `registry`.
    pub kind: String,
    /// A known folder such as `roaming_app_data`. Empty for the registry.
    pub root: String,
    /// Below that folder, or the key below `HKEY_CURRENT_USER`, with `/`.
    pub path: String,
    /// Single files, when they lie openly in the known folder.
    pub include: Vec<String>,
    /// Caches and logs in it.
    pub exclude: Vec<String>,
    pub shown: String,
    pub files: u64,
    pub bytes: u64,
    /// Some of what changed, so the person can tell what it is.
    pub sample: Vec<String>,
    pub grade: Grade,
    pub why: String,
}

fn ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
/// Windows counts 100-nanosecond steps since 1601.
fn from_windows(t: u64) -> i64 {
    (t / 10_000) as i64 - 11_644_473_600_000
}

/// Files written since `from`, as paths below `at`.
fn written(at: &Path, rel: &str, from: i64, ctl: &Control, skip: &dyn Fn(&str, &Path) -> bool, out: &mut Vec<String>) -> Result<()> {
    ctl.check()?;
    for e in std::fs::read_dir(win::verbatim(at)).into_iter().flatten().flatten() {
        let (n, Ok(md)) = (e.file_name().to_string_lossy().into_owned(), e.metadata()) else { continue };
        let r = if rel.is_empty() { n.clone() } else { format!("{rel}/{n}") };
        // Links and files that are only online are not opened up.
        if md.file_attributes() & 0x400 != 0 || skip(&r, &at.join(&n)) {
            continue;
        }
        if md.is_dir() {
            if !THROWAWAY.contains(&n.to_lowercase().as_str()) {
                written(&at.join(&n), &r, from, ctl, skip, out)?;
            }
        } else if from_windows(md.last_write_time().max(md.creation_time())) >= from {
            out.push(r);
        }
    }
    Ok(())
}
fn files_since(m: &Machine, own: &Path, from: i64, ctl: &Control) -> Result<Vec<(&'static str, PathBuf, Vec<String>)>> {
    let roots: Vec<(&str, PathBuf)> = ROOTS.iter().filter_map(|r| Some((*r, m.folder(r)?.to_path_buf()))).collect();
    let inner: Vec<PathBuf> = roots.iter().map(|r| r.1.clone()).collect();
    roots
        .into_par_iter()
        .map(|(name, at)| {
            let mut out = vec![];
            let skip = |rel: &str, p: &Path| {
                let top = !rel.contains('/');
                let n = rel.to_lowercase();
                (top && matches!(name, "roaming_app_data" | "local_app_data" | "local_low" | "program_data") && NOT_AN_APP.contains(&n.as_str()))
                    // Of the profile itself only what tools put there: `.name`, and loose files.
                    || (top && name == "profile" && (p.is_dir() && !n.starts_with('.') || n.starts_with("ntuser")))
                    || same_path(p, own)
                    || inner.iter().any(|i| same_path(i, p))
            };
            written(&at, "", from, ctl, &skip, &mut out)?;
            Ok((name, at, out))
        })
        .collect()
}

/// Folders that belong to one app: from the top down, as long as a folder holds only folders.
fn groups(files: &[String]) -> BTreeMap<String, Vec<String>> {
    fn go(at: &str, files: Vec<&String>, depth: usize, out: &mut BTreeMap<String, Vec<String>>) {
        let below = |f: &String| f[if at.is_empty() { 0 } else { at.len() + 1 }..].to_string();
        let open: Vec<&String> = files.iter().filter(|f| !below(f).contains('/')).copied().collect();
        if (!open.is_empty() && !at.is_empty()) || depth == 3 {
            out.insert(at.into(), files.into_iter().cloned().collect());
            return;
        }
        if !open.is_empty() {
            out.insert(String::new(), open.into_iter().cloned().collect());
        }
        let mut by: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for f in files {
            if let Some((d, _)) = below(f).split_once('/') {
                by.entry(if at.is_empty() { d.into() } else { format!("{at}/{d}") }).or_default().push(f);
            }
        }
        for (d, f) in by {
            go(&d, f, depth + 1, out);
        }
    }
    let mut out = BTreeMap::new();
    go("", files.iter().collect(), 0, &mut out);
    out
}

/// Keys below `Software` that were written since `from`, one for each app.
fn keys_since(m: &Machine, from: i64) -> Vec<(String, Vec<String>)> {
    // Windows stamps keys with a clock that only moves every 16 ms, so it can be that far behind.
    let from = from - 16;
    fn changed(k: &RegKey, at: &str, from: i64, depth: usize, out: &mut Vec<String>) {
        if k.query_info().is_ok_and(|i| from_windows((i.last_write_time.dwHighDateTime as u64) << 32 | i.last_write_time.dwLowDateTime as u64) >= from) {
            out.push(at.into());
        }
        if depth < 6 {
            for n in k.enum_keys().flatten() {
                if let Ok(s) = k.open_subkey(&n) {
                    changed(&s, &format!("{at}/{n}"), from, depth + 1, out);
                }
            }
        }
    }
    let Some(top) = m.key(Hive::User, "Software") else { return vec![] };
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for n in top.enum_keys().flatten().filter(|n| !["classes", "microsoft", "policies", "wow6432node", "iterum", "iterumtest", "registeredapplications"].contains(&n.to_lowercase().as_str())) {
        let Ok(k) = top.open_subkey(&n) else { continue };
        // A maker's key with nothing in it but keys of several apps.
        if k.enum_values().flatten().next().is_none() {
            for a in k.enum_keys().flatten() {
                let (at, mut l) = (format!("Software/{n}/{a}"), vec![]);
                if let Ok(s) = k.open_subkey(&a) {
                    changed(&s, &at, from, 0, &mut l);
                }
                if !l.is_empty() {
                    out.push((at, l));
                }
            }
        } else {
            let (at, mut l) = (format!("Software/{n}"), vec![]);
            changed(&k, &at, from, 0, &mut l);
            if !l.is_empty() {
                out.push((at, l));
            }
        }
    }
    out
}

fn noted(root: &str, path: &str) -> String {
    format!("{root}:{path}").to_lowercase()
}

/// Before the app is opened. `own` is Iterum's own folder.
pub fn begin(m: &Machine, own: &Path, name: &str, ctl: &Control) -> Result<Start> {
    if name.trim().is_empty() {
        return Err(Error::new(Code::FormatUnsupported, "say which app it is first"));
    }
    let from = ms(SystemTime::now() - BEFORE);
    let mut noise: BTreeSet<String> = files_since(m, own, from, ctl)?.iter().flat_map(|(r, _, f)| groups(f).into_keys().map(|g| noted(r, &g)).collect::<Vec<_>>()).collect();
    noise.extend(keys_since(m, from).into_iter().map(|k| noted("", &k.0)));
    Ok(Start { name: name.trim().into(), since: ms(SystemTime::now()), noise })
}

/// After it was closed again.
pub fn end(m: &Machine, own: &Path, s: &Start, ctl: &Control) -> Result<Vec<Change>> {
    let word = slug(&recipes::strip_version(&s.name));
    let first = word.split('-').next().filter(|w| w.len() > 2).unwrap_or(&word).to_string();
    let squeezed = word.replace('-', "");
    let judge = |root: &str, path: &str, names: &[String]| {
        let named = path.split('/').chain(names.iter().map(String::as_str)).any(|p| {
            let p = slug(p).replace('-', "");
            !first.is_empty() && (p.starts_with(&first) || p == squeezed)
        });
        match (named, s.noise.contains(&noted(root, path))) {
            (true, _) => (Grade::Likely, "It has the app’s name."),
            (false, true) => (Grade::Uncertain, "It changed before you opened the app too, so it is probably something else."),
            (false, false) => (Grade::Uncertain, "It changed at the same time. Something else may have done that."),
        }
    };
    let mut out = vec![];
    for (root, at, files) in files_since(m, own, s.since, ctl)? {
        for (path, l) in groups(&files) {
            let dir = at.join(path.replace('/', "\\"));
            let names: Vec<String> = if path.is_empty() { l.clone() } else { vec![] };
            // Loose files share a folder with everybody, so each is its own line.
            for one in if path.is_empty() { names.iter().map(|n| vec![n.clone()]).collect() } else { vec![vec![]] } {
                let (grade, why) = judge(root, &path, &one);
                let exclude = if path.is_empty() { vec![] } else { throwaway(&dir) };
                let sum = scan::some(&dir, &one, &exclude);
                out.push(Change {
                    kind: "folder".into(),
                    root: root.into(),
                    shown: one.first().map_or_else(|| dir.clone(), |n| dir.join(n)).display().to_string(),
                    sample: if path.is_empty() { vec![] } else { l.iter().take(6).map(|f| f[path.len() + 1..].to_string()).collect() },
                    path: path.clone(),
                    include: one,
                    exclude,
                    files: sum.files,
                    bytes: sum.bytes,
                    grade,
                    why: why.into(),
                });
            }
        }
    }
    for (path, l) in keys_since(m, s.since) {
        let (grade, why) = judge("", &path, &[]);
        out.push(Change { kind: "registry".into(), root: String::new(), shown: format!("HKEY_CURRENT_USER\\{}", path.replace('/', "\\")), include: vec![], exclude: vec![], files: 0, bytes: 0, sample: l.iter().filter(|k| **k != path).take(6).map(|k| k[path.len() + 1..].to_string()).collect(), path, grade, why: why.into() });
    }
    out.sort_by(|a, b| (a.grade, &a.shown).cmp(&(b.grade, &b.shown)));
    Ok(out)
}
fn throwaway(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
        let n = e.file_name().to_string_lossy().into_owned();
        if THROWAWAY.contains(&n.to_lowercase().as_str()) {
            out.push(n);
            continue;
        }
        out.extend(std::fs::read_dir(e.path()).into_iter().flatten().flatten().filter(|x| x.path().is_dir() && THROWAWAY.contains(&x.file_name().to_string_lossy().to_lowercase().as_str())).map(|x| format!("{n}/{}", x.file_name().to_string_lossy())));
    }
    out.sort();
    out
}

/// What the person confirmed, as a recipe. It goes through the same safety check as any other.
pub fn recipe(name: &str, picks: &[Change]) -> Result<Recipe> {
    if picks.is_empty() {
        return Err(Error::new(Code::FormatUnsupported, "tick at least one place first"));
    }
    let name = recipes::strip_version(name);
    let mut id = slug(&name);
    if id.is_empty() || recipes::BUILT_IN.iter().any(|r| r.id == id) {
        id = format!("own-{id}").trim_end_matches('-').into();
    }
    let folders: Vec<&Change> = picks.iter().filter(|p| p.kind == "folder").collect();
    let r = Recipe {
        schema: 1,
        id,
        identify: Identify { name: Some(format!("(?i)^{}(\\W|$)", regex::escape(&name))), winget: vec![] },
        name,
        version: "1".into(),
        capture: folders.iter().enumerate().map(|(n, p)| Capture { role: if n == 0 { "settings".into() } else { format!("settings-{}", n + 1) }, root: format!("known_folder:{}", p.root), path: p.path.clone(), include: p.include.clone(), exclude: p.exclude.clone(), secret: false }).collect(),
        registry: picks.iter().filter(|p| p.kind == "registry").map(|p| p.path.clone()).collect(),
        limits: vec!["You found these places with Watch mode. Check the app after a restore.".into()],
        ..Default::default()
    };
    r.check()?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_what_changed_is_named_and_graded() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let put = |p: PathBuf, t: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, t).unwrap();
        };
        let old = |p: &Path| fs::File::options().write(true).open(p).unwrap().set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000)));
        let (r, l, home, own) = (m.roaming(), m.local(), m.folder("profile").unwrap().to_path_buf(), d.path().join("own"));
        put(r.join("Quiet App/settings.json"), "{}");
        old(&r.join("Quiet App/settings.json")).unwrap();
        put(l.join("Busy Service/state.db"), "1");
        let c = Control::default();
        let s = begin(&m, &own, "Tidy Notes 2.4", &c).unwrap();
        assert!(s.noise.contains("local_app_data:busy service"), "{:?}", s.noise);
        std::thread::sleep(Duration::from_millis(30));

        put(l.join("Busy Service/state.db"), "2");
        put(r.join("Small Maker/TidyNotes/settings.ini"), "dark=1");
        put(r.join("Small Maker/TidyNotes/Cache/blob"), "xxxxxxxx");
        put(l.join("Something Else/x.log"), "1");
        put(home.join(".tidynotesrc"), "a");
        put(home.join("Music/song.mp3"), "not looked at");
        put(l.join("Microsoft/Windows/thing.dat"), "Windows itself");
        let got = end(&m, &own, &s, &c).unwrap();
        let find = |p: &str| got.iter().find(|c| c.path == p).unwrap_or_else(|| panic!("{p} in {got:#?}"));
        let app = find("Small Maker/TidyNotes");
        assert_eq!((app.grade, app.files, app.exclude.as_slice(), app.sample.as_slice()), (Grade::Likely, 1, &["Cache".to_string()][..], &["settings.ini".to_string()][..]));
        assert!(find("Busy Service").why.contains("before you opened") && find("Something Else").grade == Grade::Uncertain);
        assert_eq!((find("").include.as_slice(), find("").grade), (&[".tidynotesrc".to_string()][..], Grade::Likely));
        assert_eq!(got.len(), 4, "{got:#?}");

        let rec = recipe("Tidy Notes 2.4", &[app.clone(), find("").clone()]).unwrap();
        assert_eq!(rec.id, "tidy-notes");
        assert_eq!(recipes::find(std::slice::from_ref(&rec), "", "Tidy Notes 3.0 (x64)").map(|r| &r.id), Some(&rec.id));
        assert!(recipes::find(std::slice::from_ref(&rec), "", "Tidy Notesmith").is_none());
        let parts = recipes::parts(&m, &recipes::parse(&recipes::to_yaml(&rec).unwrap()).unwrap()[0]);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(recipe("x", &[]).is_err());
    }

    #[test]
    fn a_registry_key_that_was_written_is_found() {
        let d = tempfile::tempdir().unwrap();
        let mut m = Machine::made_up(d.path(), "sam");
        let base = format!(r"Software\IterumTest\habits-{}", std::process::id());
        m.registry = Some(base.clone());
        let hkcu = RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let soft = hkcu.create_subkey(format!(r"{base}\User\Software")).unwrap().0;
        soft.create_subkey(r"Old Maker\Old App").unwrap().0.set_value("a", &"1").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let from = ms(SystemTime::now());
        soft.create_subkey(r"Small Maker\Tidy Notes\Window").unwrap().0.set_value("Width", &"800").unwrap();
        let k = keys_since(&m, from);
        hkcu.delete_subkey_all(&base).unwrap();
        assert_eq!(k.iter().map(|k| k.0.as_str()).collect::<Vec<_>>(), ["Software/Small Maker/Tidy Notes"]);
    }
}
