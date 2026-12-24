//! Rescue: reading a Windows that does not run any more, from an old drive or a `Windows.old`
//! folder. Its registry files are read in memory and copied into a private file with every old
//! path turned into the place where it can be reached now. Nothing is written to the old drive.

use crate::hive::{self, Key};
use crate::items::{Limit, count, tag};
use crate::machine::{Drive, Hive as Part, Machine, starts_with};
use crate::win::{self, Volume};
use crate::hardware::{Driver, Hardware};
use iterum_format::{Code, Error, Result, crypto};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::RegType;

/// Windows deletes `Windows.old` by itself.
const KEPT_DAYS: i64 = 10;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: String,
    pub profile: PathBuf,
    pub sid: String,
    /// Windows lets this account look into the folder.
    pub readable: bool,
    pub last_used: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Old {
    pub id: String,
    /// The folder that holds the old `Windows`.
    pub root: PathBuf,
    pub is_windows_old: bool,
    pub computer: String,
    pub windows: String,
    pub people: Vec<Person>,
    /// Only an administrator can read its records.
    pub needs_admin: bool,
    /// When Windows will probably delete it.
    pub gone_after: Option<i64>,
    /// The drive reports that it may fail soon.
    pub sick: bool,
    pub drive: String,
    pub label: String,
}

fn config(root: &Path) -> PathBuf {
    root.join(r"Windows\System32\config")
}
/// Every Windows on the connected drives that is not the one that runs.
pub fn find(m: &Machine, sick: &[String]) -> Vec<Old> {
    let mut out = vec![];
    for d in &m.volumes {
        if matches!(d.volume.kind.as_str(), "network" | "optical") || d.volume.bitlocker == "locked" {
            continue;
        }
        let mut roots: Vec<PathBuf> = std::fs::read_dir(&d.mount).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("windows.old"))).collect();
        if !d.volume.is_windows {
            roots.push(d.mount.clone());
        }
        out.extend(roots.iter().filter_map(|r| at(m, r, sick)));
    }
    out
}
/// Looks at one folder, also one the person picked.
pub fn at(m: &Machine, root: &Path, sick: &[String]) -> Option<Old> {
    if !root.join("Windows").is_dir() || !root.join("Users").is_dir() || m.folder("windows").is_some_and(|w| starts_with(w, root)) && !root.to_string_lossy().to_lowercase().contains("windows.old") {
        return None;
    }
    let mut o = Old { id: format!("old:{}", tag(&root.to_string_lossy().to_lowercase())), root: root.into(), is_windows_old: root.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("windows.old")), ..Default::default() };
    if let Some(d) = m.drive_of(root) {
        (o.drive, o.label) = (d.volume.letter.clone(), d.volume.label.clone());
        o.sick = !d.volume.model.is_empty() && sick.contains(&d.volume.model);
    }
    if o.is_windows_old {
        let made = std::fs::metadata(root).and_then(|m| m.created()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        o.gone_after = made.map(|t| t.as_secs() as i64 + KEPT_DAYS * 86_400);
    }
    let mut sids = BTreeMap::new();
    match hive::Hive::open(&config(root).join("SOFTWARE")) {
        Ok(h) => {
            let r = h.root()?;
            o.windows = windows_name(&r).0;
            for k in r.key(r"Microsoft\Windows NT\CurrentVersion\ProfileList").iter().flat_map(Key::keys) {
                if let Some(p) = k.text("ProfileImagePath") {
                    sids.insert(p.rsplit('\\').next().unwrap_or("").to_lowercase(), k.name());
                }
            }
        }
        Err(e) => o.needs_admin = e.code == Code::AccessDenied,
    }
    if let Ok(h) = hive::Hive::open(&config(root).join("SYSTEM")) {
        o.computer = h.root().and_then(|r| r.key(&format!(r"{}\Control\ComputerName\ComputerName", current(&r)))?.text("ComputerName")).unwrap_or_default();
    }
    for e in std::fs::read_dir(root.join("Users")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if !p.is_dir() || matches!(name.to_lowercase().as_str(), "public" | "default" | "default user" | "all users" | "defaultapppool" | "defaultuser0") || std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_symlink()) {
            continue;
        }
        let used = std::fs::metadata(p.join("NTUSER.DAT")).or_else(|_| std::fs::metadata(&p)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        o.people.push(Person { readable: std::fs::read_dir(&p).is_ok() && std::fs::File::open(p.join("NTUSER.DAT")).map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |_| true), sid: sids.get(&name.to_lowercase()).cloned().unwrap_or_default(), last_used: used.map_or(0, |t| t.as_secs() as i64), name, profile: p });
    }
    o.people.sort_by_key(|p| std::cmp::Reverse(p.last_used));
    o.needs_admin |= o.people.iter().any(|p| !p.readable);
    Some(o)
}
fn windows_name(software: &Key) -> (String, u32) {
    let Some(k) = software.key(r"Microsoft\Windows NT\CurrentVersion") else { return Default::default() };
    let s = |n: &str| k.text(n).unwrap_or_default();
    let build = s("CurrentBuildNumber").parse().unwrap_or(0);
    let name = if build >= 22000 { s("ProductName").replace("Windows 10", "Windows 11") } else { s("ProductName") };
    (format!("{name} {}", s("DisplayVersion")).trim().into(), build)
}
/// The set of system settings that was in use. The link to it only exists while Windows runs.
fn current(system: &Key) -> String {
    format!("ControlSet{:03}", system.key("Select").and_then(|k| k.number("Current")).unwrap_or(1))
}

pub struct Opened {
    pub machine: Machine,
    pub hardware: Hardware,
    pub notes: Vec<Limit>,
}

/// Turns `C:\…` into where it can be reached now, also inside lists and quoted commands.
struct Letters(Vec<(String, String)>);
impl Letters {
    fn fix(&self, s: &str) -> String {
        if s.len() < 3 || !s.contains(":\\") && !s.contains(":/") {
            return s.into();
        }
        let b: Vec<char> = s.chars().collect();
        let (mut out, mut i) = (String::new(), 0);
        while i < b.len() {
            let starts = i == 0 || matches!(b[i - 1], '"' | '\'' | ';' | ' ' | '=' | ',' | '(' | '?') || i > 1 && b[i - 1] == '\\' && b[i - 2] == '?';
            let hit = (starts && b[i].is_ascii_alphabetic() && b.get(i + 1) == Some(&':') && matches!(b.get(i + 2), Some('\\' | '/'))).then(|| self.0.iter().find(|l| l.0.starts_with(b[i].to_ascii_uppercase()))).flatten();
            match hit {
                Some(l) => {
                    out.push_str(&l.1);
                    i += 2;
                }
                None => {
                    out.push(b[i]);
                    i += 1;
                }
            }
        }
        out
    }
}

/// Parts of the registry that are huge and say nothing about what a person had.
const SKIP: [&str; 12] = ["classes", "component based servicing", "sidebyside", "winsxs", "installer\\userdata", "applicability", "windowsruntime", "schedule", "usersettings\\pushnotifications", "contentdeliverymanager", "wow6432node\\classes", "wow6432node\\microsoft\\windows\\currentversion\\sidebyside"];

fn copy(from: &Key, path: &str, to: &RegKey, letters: &Letters, depth: u32) -> std::io::Result<()> {
    for mut v in from.values() {
        // Links would lead into the registry of the running Windows.
        let Some(t) = kind(v.kind) else { continue };
        if matches!(v.kind, 1 | 2 | 7) {
            let s = if v.kind == 7 { hive::wide(&v.data).split('\0').map(|x| letters.fix(x)).collect::<Vec<_>>().join("\0") + "\0" } else { letters.fix(&hive::wide(&v.data)) };
            v.data = s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        }
        to.set_raw_value(&v.name, &winreg::RegValue { bytes: v.data.into(), vtype: t })?;
    }
    if depth > 60 {
        return Ok(());
    }
    for k in from.keys() {
        let n = k.name();
        let p = if path.is_empty() { n.to_lowercase() } else { format!("{path}\\{}", n.to_lowercase()) };
        if n.is_empty() || SKIP.iter().any(|s| p == *s || p.ends_with(&format!("\\{s}"))) {
            continue;
        }
        copy(&k, &p, &to.create_subkey(&n)?.0, letters, depth + 1)?;
    }
    Ok(())
}
fn kind(n: u32) -> Option<RegType> {
    Some(match n {
        0 => RegType::REG_NONE,
        1 => RegType::REG_SZ,
        2 => RegType::REG_EXPAND_SZ,
        3 => RegType::REG_BINARY,
        4 => RegType::REG_DWORD,
        7 => RegType::REG_MULTI_SZ,
        11 => RegType::REG_QWORD,
        _ => return None,
    })
}

const FOLDERS: [(&str, &str); 12] = [
    ("Desktop", "desktop"),
    ("Personal", "documents"),
    ("{374DE290-123F-4565-9164-39C4925E467B}", "downloads"),
    ("My Pictures", "pictures"),
    ("My Music", "music"),
    ("My Video", "videos"),
    ("{4C5C32FF-BB9D-43B0-B5B4-2D72E54EAAA4}", "saved_games"),
    ("AppData", "roaming_app_data"),
    ("Local AppData", "local_app_data"),
    ("{A520A1A4-1780-4FF6-BD18-167343C5AF16}", "local_low"),
    ("Startup", "startup"),
    ("Programs", "start_menu"),
];

/// Describes the old PC, so that the normal scan, review, backup and restore work with it.
/// `work` is a private folder of Iterum. It holds the copied registry until the rescue is over.
pub fn open(here: &Machine, old: &Old, person: &Person, work: &Path) -> Result<Opened> {
    if !starts_with(&person.profile, &old.root) {
        return Err(Error::new(Code::PolicyBlocked, "that person is not on the old Windows"));
    }
    std::fs::create_dir_all(work)?;
    let mut notes = vec![];
    let mut note = |code: Option<Code>, text: String| notes.push(Limit { code, text });
    let mut get = |p: PathBuf, what: &str| match hive::Hive::open(&p) {
        Ok(h) => {
            if h.behind {
                note(None, format!("The old Windows was not shut down properly, so the newest changes to {what} may be missing."));
            }
            Some(h)
        }
        Err(e) => {
            note(Some(e.code), format!("{what} of the old Windows could not be read, so Iterum knows less about it."));
            None
        }
    };
    let (software, system, user) = (get(config(&old.root).join("SOFTWARE"), "The list of apps"), get(config(&old.root).join("SYSTEM"), "The settings"), get(person.profile.join("NTUSER.DAT"), "The person’s settings"));

    // Which old letter is which drive now.
    let plain = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_string();
    let mut volumes = vec![];
    let mut letters = vec![("C:".to_string(), plain(&old.root))];
    if let Some(d) = here.drive_of(&old.root) {
        volumes.push(Drive { mount: old.root.clone(), volume: Volume { letter: "C:".into(), is_windows: true, ..d.volume.clone() } });
    }
    let marks = |k: &Key| k.values().into_iter().filter_map(|v| Some((v.name.strip_prefix(r"\DosDevices\")?.to_uppercase(), v.data))).collect::<BTreeMap<_, _>>();
    let was = system.as_ref().and_then(|h| h.root()?.key("MountedDevices").map(|k| marks(&k))).unwrap_or_default();
    for (letter, id) in was.iter().filter(|w| w.0 != "C:" && w.1.len() >= 12) {
        if let Some(d) = here.volumes.iter().find(|d| !d.volume.is_windows && !starts_with(&old.root, &d.mount) && mounted_as(here, &d.volume.letter).as_ref() == Some(id)) {
            letters.push((letter.clone(), plain(&d.mount)));
            volumes.push(Drive { mount: d.mount.clone(), volume: Volume { letter: letter.clone(), ..d.volume.clone() } });
        }
    }
    let letters = Letters(letters);

    let file = work.join(format!("registry-{}.dat", crypto::hex(&crypto::random::<4>())));
    {
        let to = RegKey::load_app_key(&file, false)?;
        let part = |n: &str| to.create_subkey(n).map(|k| k.0);
        if let Some(r) = software.as_ref().and_then(|h| h.root()) {
            copy(&r, "", &part("Software")?, &letters, 0)?;
        }
        if let Some(r) = user.as_ref().and_then(|h| h.root()) {
            copy(&r, "", &part("User")?, &letters, 0)?;
        }
        if let Some(r) = system.as_ref().and_then(|h| h.root()) {
            for p in [r"Control\Session Manager\Environment", r"Control\ComputerName", r"Control\SystemInformation"] {
                if let Some(k) = r.key(&format!(r"{}\{p}", current(&r))) {
                    copy(&k, "", &part(&format!(r"System\{p}"))?, &letters, 0)?;
                }
            }
        }
    }

    let sub = |p: &str| if p.is_empty() { person.profile.clone() } else { person.profile.join(p) };
    let mut folders: BTreeMap<String, PathBuf> = [("profile", ""), ("desktop", "Desktop"), ("documents", "Documents"), ("downloads", "Downloads"), ("pictures", "Pictures"), ("music", "Music"), ("videos", "Videos"), ("saved_games", "Saved Games"), ("roaming_app_data", r"AppData\Roaming"), ("local_app_data", r"AppData\Local"), ("local_low", r"AppData\LocalLow"), ("startup", r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup"), ("start_menu", r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs")].into_iter().map(|(n, p)| (n.to_string(), sub(p))).collect();
    folders.extend([("program_data", "ProgramData"), ("program_files", "Program Files"), ("program_files_x86", "Program Files (x86)"), ("windows", "Windows")].map(|(n, p)| (n.to_string(), old.root.join(p))));
    let (windows, build) = software.as_ref().and_then(|h| Some(windows_name(&h.root()?))).unwrap_or_default();
    let mut m = Machine { computer: old.computer.clone(), user: person.name.clone(), sid: person.sid.clone(), windows, build, arch: if old.root.join(r"Windows\SysArm32").is_dir() { "arm64" } else { "x64" }.into(), folders, volumes, hives: Some(file), live: false, ..Default::default() };
    if let Some(k) = m.key(Part::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders") {
        for (value, name) in FOLDERS {
            let Ok(v) = k.get_value::<String, _>(value) else { continue };
            let p = PathBuf::from(crate::apps::expand(&m, &v));
            if p.is_dir() {
                m.folders.insert(name.into(), p);
            }
        }
    }
    let missing: Vec<&String> = was.keys().filter(|l| *l != "C:" && !m.volumes.iter().any(|v| v.volume.letter == **l)).collect();
    if !missing.is_empty() {
        note(None, format!("The old Windows also had {} that {} not connected: {}.", count(missing.len() as u64, "drive", "drives"), if missing.len() == 1 { "is" } else { "are" }, missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let drivers = system.as_ref().and_then(|h| h.root()).map(|r| drivers(&r, &m)).unwrap_or_default();
    let info = m.key(Part::System, r"Control\SystemInformation");
    let s = |n: &str| info.as_ref().and_then(|k| k.get_value::<String, _>(n).ok()).unwrap_or_default().trim().to_string();
    let hardware = Hardware { maker: s("SystemManufacturer"), model: s("SystemProductName"), arch: m.arch.clone(), drivers, known: false, ..Default::default() };
    Ok(Opened { machine: m, hardware, notes })
}

/// How the running Windows recognises the partition behind a letter.
fn mounted_as(here: &Machine, letter: &str) -> Option<Vec<u8>> {
    let k = if let Some(r) = &here.registry { RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(format!(r"{r}\MountedDevices")) } else { RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\MountedDevices") }.ok()?;
    Some(k.get_raw_value(format!(r"\DosDevices\{letter}")).ok()?.bytes.to_vec())
}

/// Added driver packages. Windows keeps a copy of each under a new name; its own name is the
/// folder in the driver store that holds the same file.
fn drivers(system: &Key, m: &Machine) -> Vec<Driver> {
    let Some(classes) = system.key(&format!(r"{}\Control\Class", current(system))) else { return vec![] };
    let mut out: BTreeMap<String, Driver> = BTreeMap::new();
    for c in classes.keys() {
        let class = c.text("Class").unwrap_or_default();
        for k in c.keys() {
            let Some(inf) = k.text("InfPath").map(|i| i.to_lowercase()).filter(|i| crate::hardware::check_name(i).is_ok()) else { continue };
            let s = |n: &str| k.text(n).unwrap_or_default();
            let d = out.entry(inf.clone()).or_insert_with(|| Driver { published: inf, provider: s("ProviderName"), class: class.clone(), date: s("DriverDate"), version: s("DriverVersion"), ..Default::default() });
            d.devices.push(s("DriverDesc"));
            d.ids.extend(Some(s("MatchingDeviceId")).filter(|i| !i.is_empty()));
        }
    }
    let Some(windows) = m.folder("windows") else { return vec![] };
    let store: Vec<PathBuf> = std::fs::read_dir(windows.join(r"System32\DriverStore\FileRepository")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    out.into_values()
        .filter_map(|mut d| {
            let mine = std::fs::read(windows.join("INF").join(&d.published)).ok()?;
            d.original = store.iter().find_map(|f| {
                let n = f.file_name()?.to_string_lossy().to_lowercase();
                let inf = &n[..n.find(".inf_")? + 4];
                let p = f.join(inf);
                (std::fs::metadata(&p).ok()?.len() == mine.len() as u64 && std::fs::read(&p).ok()? == mine).then(|| inf.to_string())
            })?;
            Some(d)
        })
        .collect()
}

/// Lets an administrator read folders of another account, without changing who may open them.
pub fn read_everything() -> Result<()> {
    if !win::is_admin() {
        return Err(Error::new(Code::AdminRequired, "Iterum has to be started as administrator to read this old Windows"));
    }
    win::enable_privilege("SeBackupPrivilege")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_letters_are_replaced_only_where_a_path_starts() {
        let l = Letters(vec![("C:".into(), r"E:\Windows.old".into()), ("D:".into(), "F:".into())]);
        for (a, b) in [
            (r"C:\A;c:\B;D:\x", r"E:\Windows.old\A;E:\Windows.old\B;F:\x"),
            (r#""C:\P F\a.exe" /D="D:\y""#, r#""E:\Windows.old\P F\a.exe" /D="F:\y""#),
            (r"\\?\C:\wsl", r"\\?\E:\Windows.old\wsl"),
            ("https://a.b/c", "https://a.b/c"),
            ("abc:\\x", "abc:\\x"),
            (r"Q:\z", r"Q:\z"),
        ] {
            assert_eq!(l.fix(a), b);
        }
    }
}
