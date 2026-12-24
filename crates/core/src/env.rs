//! Environment variables and PATH. Values are merged one by one and never replaced wholesale,
//! and every change can be taken back without touching what others changed since.

use crate::items::Item;
use crate::machine::{Hive, Machine, same_path, starts_with};
use crate::win;
use iterum_format::{Code, Error, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use winreg::enums::{KEY_READ, KEY_WRITE, RegType};
use winreg::{RegKey, RegValue};

pub const USER: &str = "user";
pub const MACHINE: &str = "machine";
const PATH: &str = "Path";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Variable {
    pub name: String,
    pub value: String,
    /// `user` or `machine`.
    pub scope: String,
    /// Holds `%NAME%` places that Windows fills in.
    pub expands: bool,
    pub owner: String,
    pub secret: bool,
    /// `ok`, `missing`, `secret`.
    pub state: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PathEntry {
    pub path: String,
    pub scope: String,
    pub owner: String,
    /// `ok`, `missing`, `duplicate`, `shadowed`, `relative`.
    pub state: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Environment {
    pub variables: Vec<Variable>,
    /// In the order Windows searches: this PC first, then this person.
    pub path: Vec<PathEntry>,
    pub notes: Vec<String>,
}

fn place(scope: &str) -> (Hive, &'static str) {
    if scope == MACHINE { (Hive::System, r"Control\Session Manager\Environment") } else { (Hive::User, "Environment") }
}
fn raw(m: &Machine, scope: &str) -> Vec<Variable> {
    let (h, p) = place(scope);
    let mut v: Vec<Variable> = m
        .key(h, p)
        .iter()
        .flat_map(|k| k.enum_values().flatten())
        .filter(|(n, _)| !n.is_empty())
        .map(|(name, v)| Variable { name, value: v.to_string().trim_matches('"').replace("\\\\", "\\"), scope: scope.into(), expands: v.vtype == RegType::REG_EXPAND_SZ, ..Default::default() })
        .collect();
    // `to_string` above is for numbers; text is read properly so that nothing is escaped twice.
    if let Some(k) = m.key(h, p) {
        for x in &mut v {
            if let Ok(s) = k.get_value::<String, _>(&x.name) {
                x.value = s;
            }
        }
    }
    v
}

/// Fills in `%NAME%` from the person's and the PC's variables.
pub fn expand(m: &Machine, all: &[Variable], s: &str) -> String {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new("%([^%=]+)%").expect("valid"));
    let mut o = s.to_string();
    for _ in 0..4 {
        let next = R.replace_all(&o, |c: &regex::Captures| all.iter().find(|v| v.name.eq_ignore_ascii_case(&c[1]) && !v.value.contains(&c[0])).map_or(c[0].to_string(), |v| v.value.clone())).into_owned();
        if next == o {
            break;
        }
        o = next;
    }
    crate::apps::expand(m, &o)
}

pub fn split(p: &str) -> Vec<String> {
    let (mut out, mut one, mut quoted) = (vec![], String::new(), false);
    for c in p.chars() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => out.push(std::mem::take(&mut one)),
            c => one.push(c),
        }
    }
    out.push(one);
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}
fn join(v: &[String]) -> String {
    v.iter().map(|s| if s.contains(';') { format!("\"{s}\"") } else { s.clone() }).collect::<Vec<_>>().join(";")
}
fn same_entry(m: &Machine, all: &[Variable], a: &str, b: &str) -> bool {
    let n = |s: &str| expand(m, all, s).trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
    n(a) == n(b)
}

/// Every folder on PATH, with its places filled in.
pub fn folders(m: &Machine) -> Vec<PathBuf> {
    let all: Vec<Variable> = [raw(m, MACHINE), raw(m, USER)].concat();
    [MACHINE, USER].iter().flat_map(|s| all.iter().filter(|v| v.scope == *s && v.name.eq_ignore_ascii_case(PATH)).flat_map(|v| split(&v.value))).map(|e| PathBuf::from(expand(m, &all, &e))).collect()
}

/// Names and values that programs keep keys in. Shown hidden and never saved as an ordinary setting.
pub fn looks_secret(name: &str, value: &str) -> bool {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^|_)(token|secret|passwd|password|pwd|api_?key|apikey|access_?key|private_?key|credentials?|auth|pat)($|_)").expect("valid"));
    static VALUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(gh[pousr]_\w{20,}|github_pat_\w{20,}|glpat-\S{15,}|sk-[\w-]{16,}|xox[abprs]-\S{10,}|AKIA[0-9A-Z]{16}|AIza[\w-]{30,}|npm_\w{30,}|eyJ[\w-]{10,}\.[\w-]{10,}\.\S*|-----BEGIN .*)$|://[^/\s:@]+:[^/\s@]+@").expect("valid"));
    let path_like = Path::new(value).is_absolute() || value.contains(";") || value.starts_with('%') || matches!(value.to_lowercase().as_str(), "" | "0" | "1" | "true" | "false");
    VALUE.is_match(value) || (NAME.is_match(name) && !path_like)
}

/// Windows fills these in itself on every PC, so they are never restored.
fn is_windows(name: &str) -> bool {
    ["ComSpec", "DriverData", "NUMBER_OF_PROCESSORS", "OS", "PATHEXT", "POWERSHELL_DISTRIBUTION_CHANNEL", "PROCESSOR_ARCHITECTURE", "PROCESSOR_IDENTIFIER", "PROCESSOR_LEVEL", "PROCESSOR_REVISION", "PSModulePath", "TEMP", "TMP", "USERNAME", "windir", "OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().any(|w| w.eq_ignore_ascii_case(name))
}

pub fn read(m: &Machine, items: &[Item]) -> Environment {
    let all: Vec<Variable> = [raw(m, MACHINE), raw(m, USER)].concat();
    let owner = |p: &Path| -> String {
        let hit = items.iter().filter(|i| !i.location.as_os_str().is_empty() && (starts_with(p, &i.location) || (i.location.components().count() > 2 && starts_with(&i.location, p)))).max_by_key(|i| i.location.components().count());
        match hit {
            Some(i) => i.name.clone(),
            None if m.folder("windows").is_some_and(|w| starts_with(p, w)) => "Windows".into(),
            None if starts_with(p, &m.local().join(r"Microsoft\WindowsApps")) => "Windows".into(),
            None => String::new(),
        }
    };
    let mut e = Environment::default();
    for v in all.iter().filter(|v| !v.name.eq_ignore_ascii_case(PATH) && !is_windows(&v.name)) {
        let mut v = v.clone();
        let full = PathBuf::from(expand(m, &all, &v.value));
        let is_path = full.is_absolute() && !v.value.contains(';');
        v.secret = looks_secret(&v.name, &v.value);
        v.owner = if is_path { owner(&full) } else { String::new() };
        (v.state, v.note) = if v.secret {
            ("secret".into(), "Looks like a secret. Any program can read it here.".into())
        } else if is_path && !full.exists() {
            ("missing".into(), "This folder no longer exists.".into())
        } else {
            ("ok".into(), String::new())
        };
        e.variables.push(v);
    }
    e.variables.sort_by_key(|v| v.name.to_lowercase());
    let mut seen: Vec<(PathBuf, String)> = vec![];
    let mut commands: Vec<(String, String)> = vec![];
    for scope in [MACHINE, USER] {
        for p in all.iter().filter(|v| v.scope == scope && v.name.eq_ignore_ascii_case(PATH)).flat_map(|v| split(&v.value)) {
            let full = PathBuf::from(expand(m, &all, &p));
            let mut x = PathEntry { owner: owner(&full), scope: scope.into(), state: "ok".into(), path: p.clone(), ..Default::default() };
            if !full.is_absolute() {
                (x.state, x.note) = ("relative".into(), "Not a full path, so what it means changes with the current folder.".into());
            } else if seen.iter().any(|s| same_path(&s.0, &full)) {
                (x.state, x.note) = ("duplicate".into(), "Already listed above.".into());
            } else if !full.is_dir() {
                (x.state, x.note) = ("missing".into(), "The folder is missing.".into());
            } else {
                for exe in programs_in(&full) {
                    match commands.iter().find(|c| c.0 == exe) {
                        Some((_, first)) if INTERESTING.contains(&exe.as_str()) && x.note.is_empty() && *first != x.owner && first != "Windows" => {
                            x.state = "shadowed".into();
                            x.note = format!("Also has {exe}.exe. {} runs first.", if first.is_empty() { "An earlier entry" } else { first });
                        }
                        Some(_) => {}
                        None => commands.push((exe, x.owner.clone())),
                    }
                }
            }
            seen.push((full, p));
            e.path.push(x);
        }
    }
    let len: usize = e.path.iter().map(|p| p.path.len() + 1).sum();
    if len > 2047 {
        e.notes.push(format!("PATH is {len} characters long. Some older programs cut it off after 2,047."));
    }
    e
}
const INTERESTING: [&str; 14] = ["python", "node", "java", "javac", "git", "gcc", "clang", "cmake", "ruby", "perl", "php", "go", "bash", "make"];

/// Program names in a folder, without their endings, lower case.
pub fn programs_in(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            let (stem, ext) = n.rsplit_once('.')?;
            matches!(ext, "exe" | "cmd" | "bat" | "com").then(|| stem.to_string())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Everything that would run for a name, best first, as `where` would list it.
pub fn resolve(m: &Machine, name: &str) -> Vec<PathBuf> {
    win::find_in(OsStr::new(name), &folders(m), ".COM;.EXE;.BAT;.CMD").into_iter().filter(|p| !is_placeholder(m, p)).collect()
}
/// Windows puts empty `python.exe` shortcuts to the Store on every PC.
pub fn is_placeholder(m: &Machine, p: &Path) -> bool {
    let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    starts_with(p, &m.local().join(r"Microsoft\WindowsApps")) && n.starts_with("python") && std::fs::symlink_metadata(p).is_ok_and(|f| f.len() == 0) && !store_python(m)
}
/// With a real Store Python installed, the same names do start it.
fn store_python(m: &Machine) -> bool {
    std::fs::read_dir(m.local().join("Packages")).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().starts_with("PythonSoftwareFoundation.Python."))
}

// ---- changes ---------------------------------------------------------------------------

/// One change, small enough to be shown, approved and taken back by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Change {
    Set { scope: String, name: String, value: String },
    Unset { scope: String, name: String },
    /// Adds a folder to PATH unless it is there. `before` puts it ahead of another entry.
    AddPath { scope: String, path: String, before: Option<String> },
    RemovePath { scope: String, path: String },
}
/// What it was before, for taking it back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Before {
    pub existed: bool,
    pub value: String,
    pub expands: bool,
    /// Where a removed PATH entry stood.
    pub index: usize,
    /// Nothing had to be done.
    pub same: bool,
}

impl Change {
    pub fn scope(&self) -> &str {
        match self {
            Self::Set { scope, .. } | Self::Unset { scope, .. } | Self::AddPath { scope, .. } | Self::RemovePath { scope, .. } => scope,
        }
    }
    pub fn needs_admin(&self) -> bool {
        self.scope() == MACHINE
    }
    fn check(&self) -> Result<()> {
        let bad = |m: &str| Err(Error::new(Code::PolicyBlocked, m));
        if !matches!(self.scope(), USER | MACHINE) {
            return bad("no such place for variables");
        }
        match self {
            Self::Set { name, value, .. } if name.is_empty() || name.contains(['=', '\0', '%']) || value.contains('\0') || value.len() > 32_000 => bad("that is not a valid variable"),
            Self::Set { name, .. } | Self::Unset { name, .. } if name.eq_ignore_ascii_case(PATH) || is_windows(name) => bad("Windows manages this variable. PATH is changed one folder at a time"),
            Self::AddPath { path, .. } if path.contains(['\0', '\n', '"']) || path.trim().is_empty() || !(Path::new(path).is_absolute() || path.starts_with('%')) => bad("only full paths can be added to PATH"),
            _ => Ok(()),
        }
    }
}

fn open(m: &Machine, scope: &str) -> Result<RegKey> {
    let (h, p) = place(scope);
    m.key_with(h, p, KEY_READ | KEY_WRITE).map_err(|e| Error::from(e).at("environment variables"))
}
fn get(k: &RegKey, name: &str) -> Option<(String, bool)> {
    let v = k.get_raw_value(name).ok()?;
    Some((k.get_value::<String, _>(name).ok()?, v.vtype == RegType::REG_EXPAND_SZ))
}
fn put(k: &RegKey, name: &str, value: &str, expands: bool) -> Result<()> {
    let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let v = RegValue { bytes: bytes.into(), vtype: if expands { RegType::REG_EXPAND_SZ } else { RegType::REG_SZ } };
    k.set_raw_value(name, &v)?;
    Ok(())
}

/// What a change would replace. It changes nothing, so it can be written down first.
pub fn before(m: &Machine, c: &Change) -> Result<Before> {
    c.check()?;
    let (h, p) = place(c.scope());
    let k = m.key(h, p);
    let old = |n: &str| k.as_ref().and_then(|k| get(k, n));
    Ok(match c {
        Change::Set { name, value, .. } => {
            let old = old(name);
            Before { existed: old.is_some(), same: old.as_ref().is_some_and(|o| o.0 == *value), value: old.as_ref().map(|o| o.0.clone()).unwrap_or_default(), expands: old.is_some_and(|o| o.1), index: 0 }
        }
        Change::Unset { name, .. } => match old(name) {
            Some((value, expands)) => Before { existed: true, value, expands, ..Default::default() },
            None => Before { same: true, ..Default::default() },
        },
        Change::AddPath { path, before, .. } => {
            let all: Vec<Variable> = [raw(m, MACHINE), raw(m, USER)].concat();
            let (old, expands) = old(PATH).unwrap_or((String::new(), true));
            let v = split(&old);
            let same = v.iter().any(|e| same_entry(m, &all, e, path));
            let index = before.as_ref().and_then(|b| v.iter().position(|e| same_entry(m, &all, e, b))).unwrap_or(v.len());
            Before { same, existed: same, expands, index, ..Default::default() }
        }
        Change::RemovePath { path, .. } => {
            let (old, expands) = old(PATH).unwrap_or_default();
            // Of two equal entries the later one goes. It never had a say.
            match split(&old).iter().rposition(|e| e.eq_ignore_ascii_case(path)) {
                Some(index) => Before { existed: true, index, expands, value: old.clone(), ..Default::default() },
                None => Before { same: true, ..Default::default() },
            }
        }
    })
}

/// Makes one change and returns what is needed to take it back.
pub fn apply(m: &Machine, c: &Change) -> Result<Before> {
    let b = before(m, c)?;
    if b.same {
        return Ok(b);
    }
    let k = open(m, c.scope())?;
    match c {
        Change::Set { name, value, .. } => put(&k, name, value, value.contains('%'))?,
        Change::Unset { name, .. } => k.delete_value(name)?,
        Change::AddPath { path, .. } => {
            let mut v = split(&get(&k, PATH).unwrap_or_default().0);
            v.insert(b.index.min(v.len()), path.clone());
            put(&k, PATH, &join(&v), b.expands || path.contains('%'))?;
        }
        Change::RemovePath { .. } => {
            let mut v = split(&get(&k, PATH).unwrap_or_default().0);
            v.remove(b.index);
            put(&k, PATH, &join(&v), b.expands)?;
        }
    }
    if m.registry.is_none() {
        win::announce_environment();
    }
    Ok(b)
}

/// Takes one change back. A value that somebody changed since is left alone.
pub fn revert(m: &Machine, c: &Change, b: &Before) -> Result<()> {
    if b.same {
        return Ok(());
    }
    let k = open(m, c.scope())?;
    let changed = |n: &str| Err(Error::new(Code::ModifiedSince, format!("{n} was changed after Iterum set it")));
    match c {
        Change::Set { name, value, .. } => match get(&k, name) {
            Some((now, _)) if now == *value => {
                if b.existed {
                    put(&k, name, &b.value, b.expands)?;
                } else {
                    k.delete_value(name)?;
                }
            }
            None if !b.existed => {}
            Some((now, _)) if b.existed && now == b.value => {}
            _ => return changed(name),
        },
        Change::Unset { name, .. } => match get(&k, name) {
            None => put(&k, name, &b.value, b.expands)?,
            Some((now, _)) if now == b.value => {}
            Some(_) => return changed(name),
        },
        Change::AddPath { path, .. } => {
            let (old, expands) = get(&k, PATH).unwrap_or_default();
            let mut v = split(&old);
            if let Some(i) = v.iter().rposition(|e| e == path) {
                v.remove(i);
                if v.is_empty() && !b.existed && old == *path {
                    k.delete_value(PATH)?;
                } else {
                    put(&k, PATH, &join(&v), expands)?;
                }
            }
        }
        Change::RemovePath { path, .. } => {
            let (old, expands) = get(&k, PATH).unwrap_or((String::new(), b.expands));
            let mut v = split(&old);
            let times = |v: &[String]| v.iter().filter(|e| e.eq_ignore_ascii_case(path)).count();
            if times(&v) == 0 || times(&v) < times(&split(&b.value)) {
                v.insert(b.index.min(v.len()), path.clone());
                put(&k, PATH, &join(&v), expands)?;
            }
        }
    }
    if m.registry.is_none() {
        win::announce_environment();
    }
    Ok(())
}

/// The changes that bring saved variables to this PC, without anything that is already right.
/// Secrets, Windows' own variables and folders that no longer exist are not among them.
pub fn merge(m: &Machine, saved: &Environment, moved: &dyn Fn(&str) -> String) -> Vec<Change> {
    let here = read(m, &[]);
    let all: Vec<Variable> = [raw(m, MACHINE), raw(m, USER)].concat();
    let mut out = vec![];
    for v in saved.variables.iter().filter(|v| !v.secret && !is_windows(&v.name) && v.state != "missing") {
        let value = moved(&v.value);
        if !here.variables.iter().any(|h| h.scope == v.scope && h.name.eq_ignore_ascii_case(&v.name) && h.value == value) {
            out.push(Change::Set { scope: v.scope.clone(), name: v.name.clone(), value });
        }
    }
    let mut seen = HashSet::new();
    for p in saved.path.iter().filter(|p| matches!(p.state.as_str(), "ok" | "shadowed") && p.owner != "Windows") {
        let path = moved(&p.path);
        if !here.path.iter().any(|h| same_entry(m, &all, &h.path, &path)) && seen.insert(path.to_lowercase()) {
            out.push(Change::AddPath { scope: p.scope.clone(), path, before: None });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::enums::HKEY_CURRENT_USER;

    /// A made-up registry below HKCU that is removed again at the end.
    struct Reg(Machine, #[allow(dead_code)] tempfile::TempDir);
    impl Reg {
        fn new(name: &str) -> Self {
            let d = tempfile::tempdir().unwrap();
            let mut m = Machine::made_up(d.path(), "sam");
            m.registry = Some(format!(r"Software\IterumTest\env-{name}-{}", std::process::id()));
            for s in [USER, MACHINE] {
                open(&m, s).unwrap();
            }
            Self(m, d)
        }
        fn path(&self) -> String {
            get(&open(&self.0, USER).unwrap(), PATH).map(|x| x.0).unwrap_or_default()
        }
    }
    impl Drop for Reg {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(self.0.registry.as_ref().unwrap());
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(r"Software\IterumTest"); // only works once it is empty
        }
    }

    #[test]
    fn path_changes_are_merged_and_taken_back_one_by_one() {
        let r = Reg::new("path");
        let m = &r.0;
        put(&open(m, USER).unwrap(), PATH, r#"C:\one;"C:\with;semi";%USERPROFILE%\bin"#, true).unwrap();
        let add = |p: &str, before: Option<&str>| Change::AddPath { scope: USER.into(), path: p.into(), before: before.map(Into::into) };
        let a = add(r"D:\Python312", Some(r"C:\ONE\"));
        let b = apply(m, &a).unwrap();
        assert_eq!(r.path(), r#"D:\Python312;C:\one;"C:\with;semi";%USERPROFILE%\bin"#);
        let home = m.profile().join("bin").display().to_string();
        assert!(apply(m, &add(&home, None)).unwrap().same, "the same folder, written another way");
        // Somebody else adds a folder in between. Undo keeps it.
        let other = add(r"C:\theirs", None);
        apply(m, &other).unwrap();
        revert(m, &a, &b).unwrap();
        assert_eq!(r.path(), r#"C:\one;"C:\with;semi";%USERPROFILE%\bin;C:\theirs"#);
        let gone = Change::RemovePath { scope: USER.into(), path: r"C:\with;semi".into() };
        let b = apply(m, &gone).unwrap();
        assert!(!r.path().contains("semi"));
        revert(m, &gone, &b).unwrap();
        assert_eq!(r.path(), r#"C:\one;"C:\with;semi";%USERPROFILE%\bin;C:\theirs"#);
        assert!(get(&open(m, USER).unwrap(), PATH).unwrap().1, "it still fills in %NAMES%");
        // Listed twice: the later one goes, and undo brings that one back.
        put(&open(m, USER).unwrap(), PATH, r"C:\one;C:\two;c:\ONE", true).unwrap();
        let twice = Change::RemovePath { scope: USER.into(), path: r"C:\one".into() };
        let b = apply(m, &twice).unwrap();
        assert_eq!(r.path(), r"C:\one;C:\two");
        revert(m, &twice, &b).unwrap();
        assert_eq!(r.path(), r"C:\one;C:\two;C:\one");
    }

    #[test]
    fn variables_changed_since_are_left_alone() {
        let r = Reg::new("vars");
        let m = &r.0;
        let set = |v: &str| Change::Set { scope: USER.into(), name: "JAVA_HOME".into(), value: v.into() };
        let b = apply(m, &set(r"D:\Java")).unwrap();
        assert!(!b.existed);
        apply(m, &set(r"D:\Other")).unwrap();
        assert_eq!(revert(m, &set(r"D:\Java"), &b).unwrap_err().code, Code::ModifiedSince);
        apply(m, &set(r"D:\Java")).unwrap();
        revert(m, &set(r"D:\Java"), &b).unwrap();
        assert!(get(&open(m, USER).unwrap(), "JAVA_HOME").is_none());
        for bad in [Change::Set { scope: USER.into(), name: "PATH".into(), value: "x".into() }, Change::AddPath { scope: USER.into(), path: "relative".into(), before: None }, Change::Set { scope: "x".into(), name: "a".into(), value: "b".into() }] {
            assert!(apply(m, &bad).is_err());
        }
    }

    #[test]
    fn the_report_names_what_is_wrong_and_the_merge_leaves_it_out() {
        let r = Reg::new("report");
        let m = &r.0;
        let py = m.volumes[1].mount.join("Py312");
        let old = m.volumes[1].mount.join("Py310");
        for d in [&py, &old] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("python.exe"), "MZ").unwrap();
        }
        let k = open(m, USER).unwrap();
        put(&k, PATH, &format!(r"{};{};C:\nope-iterum;{}", py.display(), old.display(), py.display()), false).unwrap();
        put(&k, "SHOP_API_TOKEN", "abc123def", false).unwrap();
        put(&k, "ANDROID_HOME", r"C:\nope-iterum\sdk", false).unwrap();
        put(&k, "EDITOR", "code --wait", false).unwrap();
        let items = [Item { name: "Python 3.12.8".into(), location: py.clone(), ..Default::default() }];
        let e = read(m, &items);
        assert_eq!(e.path.iter().map(|p| p.state.as_str()).collect::<Vec<_>>(), ["ok", "shadowed", "missing", "duplicate"]);
        assert_eq!(e.path[1].note, "Also has python.exe. Python 3.12.8 runs first.");
        assert_eq!(e.variables.iter().map(|v| (v.name.as_str(), v.state.as_str())).collect::<Vec<_>>(), [("ANDROID_HOME", "missing"), ("EDITOR", "ok"), ("SHOP_API_TOKEN", "secret")]);
        assert_eq!(resolve(m, "python"), [py.join("python.exe"), old.join("python.exe"), py.join("python.exe")]);

        let new = Reg::new("report2");
        let c = merge(&new.0, &e, &|s| s.replace("Py312", "Python312"));
        assert_eq!(c.len(), 3, "{c:?}");
        assert!(c.iter().all(|c| !format!("{c:?}").contains("abc123def") && !format!("{c:?}").contains("nope")));
        for x in &c {
            apply(&new.0, x).unwrap();
        }
        assert!(merge(&new.0, &e, &|s| s.replace("Py312", "Python312")).is_empty(), "a second time there is nothing left to do");
    }

    #[test]
    fn secrets_are_recognised() {
        for (n, v) in [("SHOP_API_TOKEN", "x1"), ("OPENAI_API_KEY", "abc"), ("X", "ghp_abcdefghijklmnopqrstuvwxyz"), ("DB", "postgres://me:pw@host/db")] {
            assert!(looks_secret(n, v), "{n}");
        }
        for (n, v) in [("KEYBOARD", "de"), ("SSH_AUTH_SOCK", r"\\.\pipe\x"), ("JAVA_HOME", r"C:\Java"), ("TOKEN_PATH", r"C:\t"), ("PATHS", "a;b")] {
            assert!(!looks_secret(n, v), "{n}");
        }
    }
}
