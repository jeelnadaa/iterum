//! The PC being looked at. Usually this one, but it can also be an old Windows folder on
//! another drive (rescue mode) or a made-up PC in a temporary folder (tests). Discovery and
//! restore only ever ask this type where things are, so all three go through the same code.

use crate::win::{self, Volume};
use iterum_format::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hive {
    /// The person's own settings.
    User,
    /// `HKLM\SOFTWARE`
    Software,
    /// `HKLM\SOFTWARE\WOW6432Node`, where 32-bit programs write.
    Software32,
    /// `HKLM\SYSTEM\CurrentControlSet`
    System,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Machine {
    pub computer: String,
    pub user: String,
    /// The account's own identity, for permission lists.
    pub sid: String,
    pub windows: String,
    pub build: u32,
    pub arch: String,
    pub memory: u64,
    pub folders: BTreeMap<String, PathBuf>,
    pub volumes: Vec<Drive>,
    /// Set for a made-up PC: a key below `HKCU` that stands in for the whole registry.
    pub registry: Option<String>,
    /// Set in rescue mode: a private file with the old registry.
    pub hives: Option<PathBuf>,
    /// Programs may be asked for their version, and package tools for their lists.
    pub live: bool,
}

/// A drive and where it can be reached.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drive {
    #[serde(flatten)]
    pub volume: Volume,
    pub mount: PathBuf,
}

static OPEN: std::sync::Mutex<Vec<(PathBuf, RegKey)>> = std::sync::Mutex::new(vec![]);
/// Closes the old registry of a rescue and deletes the private file.
pub fn close_hives(file: &Path) {
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).retain(|o| o.0 != file);
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for e in file.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&name)) {
        let _ = std::fs::remove_file(e.path());
    }
}

impl Machine {
    pub fn here() -> Self {
        let mut m = Self {
            computer: std::env::var("COMPUTERNAME").unwrap_or_default(),
            user: std::env::var("USERNAME").unwrap_or_default(),
            arch: std::env::consts::ARCH.replace("x86_64", "x64").replace("aarch64", "arm64"),
            memory: win::total_memory(),
            sid: win::my_sid().unwrap_or_default(),
            folders: win::KNOWN.iter().filter_map(|(n, _, id)| Some((n.to_string(), win::known_folder(id)?))).collect(),
            volumes: win::volumes().into_iter().map(|v| Drive { mount: v.root(), volume: v }).collect(),
            live: true,
            ..Default::default()
        };
        if let Some(k) = m.key(Hive::Software, r"Microsoft\Windows NT\CurrentVersion") {
            let s = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
            m.build = s("CurrentBuildNumber").parse().unwrap_or(0);
            // Windows 11 still calls itself Windows 10 in this place.
            let name = if m.build >= 22000 { s("ProductName").replace("Windows 10", "Windows 11") } else { s("ProductName") };
            m.windows = format!("{name} {}", s("DisplayVersion")).trim().into();
        }
        m
    }

    /// `ITERUM_MACHINE` names a file that describes a made-up PC.
    pub fn from_env() -> Result<Self> {
        match std::env::var_os("ITERUM_MACHINE") {
            Some(p) => Ok(serde_json::from_slice(&std::fs::read(&p).map_err(|e| Error::from(e).at("ITERUM_MACHINE"))?)?),
            None => Ok(Self::here()),
        }
    }

    /// A made-up PC with an ordinary user, everything below `root`.
    pub fn made_up(root: &Path, user: &str) -> Self {
        let home = root.join("C").join("Users").join(user);
        let mut folders: BTreeMap<String, PathBuf> = [
            ("profile", ""),
            ("desktop", "Desktop"),
            ("documents", "Documents"),
            ("downloads", "Downloads"),
            ("pictures", "Pictures"),
            ("music", "Music"),
            ("videos", "Videos"),
            ("saved_games", "Saved Games"),
            ("roaming_app_data", r"AppData\Roaming"),
            ("local_app_data", r"AppData\Local"),
            ("local_low", r"AppData\LocalLow"),
            ("startup", r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup"),
            ("start_menu", r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs"),
        ]
        .into_iter()
        .map(|(n, p)| (n.to_string(), if p.is_empty() { home.clone() } else { home.join(p) }))
        .collect();
        for (n, p) in [("program_data", "ProgramData"), ("program_files", "Program Files"), ("program_files_x86", "Program Files (x86)"), ("windows", "Windows")] {
            folders.insert(n.into(), root.join("C").join(p));
        }
        for p in folders.values() {
            let _ = std::fs::create_dir_all(p);
        }
        let drive = |l: &str, serial: &str, win: bool| Drive {
            mount: root.join(l),
            volume: Volume { letter: format!("{l}:"), label: if win { "Windows".into() } else { "Data".into() }, serial: serial.into(), file_system: "NTFS".into(), total: 512 << 30, free: 200 << 30, disks: vec![u32::from(!win)], kind: "fixed".into(), is_windows: win, ..Default::default() },
        };
        let _ = std::fs::create_dir_all(root.join("D"));
        Self {
            computer: "MADE-UP".into(),
            user: user.into(),
            windows: "Windows 11 Pro 25H2".into(),
            build: 26200,
            arch: "x64".into(),
            memory: 16 << 30,
            folders,
            volumes: vec![drive("C", "aaaa0001", true), drive("D", "bbbb0002", false)],
            ..Default::default()
        }
    }

    pub fn folder(&self, name: &str) -> Option<&Path> {
        self.folders.get(name).map(PathBuf::as_path)
    }
    pub fn local(&self) -> PathBuf {
        self.folder("local_app_data").map(Into::into).unwrap_or_default()
    }
    pub fn roaming(&self) -> PathBuf {
        self.folder("roaming_app_data").map(Into::into).unwrap_or_default()
    }
    pub fn profile(&self) -> PathBuf {
        self.folder("profile").map(Into::into).unwrap_or_default()
    }

    /// Opens a registry key for reading.
    pub fn key(&self, hive: Hive, path: &str) -> Option<RegKey> {
        self.key_with(hive, path, KEY_READ).ok()
    }
    pub fn key_with(&self, hive: Hive, path: &str, rights: u32) -> std::io::Result<RegKey> {
        let part = match hive {
            Hive::User => "User",
            Hive::Software => "Software",
            Hive::Software32 => r"Software\WOW6432Node",
            Hive::System => "System",
        };
        if let Some(f) = &self.hives {
            // Loading the file takes a moment, so it stays open.
            let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
            if !open.iter().any(|o| o.0 == *f) {
                open.push((f.clone(), RegKey::load_app_key(f, false)?));
            }
            let k = &open.iter().find(|o| o.0 == *f).expect("added above").1;
            return k.open_subkey_with_flags(format!(r"{part}\{path}"), KEY_READ);
        }
        if let Some(fake) = &self.registry {
            let k = RegKey::predef(HKEY_CURRENT_USER);
            let p = format!(r"{fake}\{part}\{path}");
            return if rights & KEY_WRITE & !KEY_READ != 0 { k.create_subkey(p).map(|x| x.0) } else { k.open_subkey(p) };
        }
        if !self.live {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        let (root, p, extra) = match hive {
            Hive::User => (HKEY_CURRENT_USER, path.to_string(), 0),
            Hive::Software => (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\{path}"), KEY_WOW64_64KEY),
            Hive::Software32 => (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\{path}"), KEY_WOW64_32KEY),
            Hive::System => (HKEY_LOCAL_MACHINE, format!(r"SYSTEM\CurrentControlSet\{path}"), 0),
        };
        RegKey::predef(root).open_subkey_with_flags(p, rights | extra)
    }

    pub fn drive_of(&self, p: &Path) -> Option<&Drive> {
        self.volumes.iter().filter(|d| starts_with(p, &d.mount)).max_by_key(|d| d.mount.as_os_str().len())
    }
    pub fn windows_drive(&self) -> Option<&Drive> {
        self.volumes.iter().find(|d| d.volume.is_windows)
    }

    /// The known folder that holds a path, and what is left of the path below it.
    pub fn known_for(&self, p: &Path) -> Option<(&str, PathBuf)> {
        self.folders.iter().filter(|(_, f)| starts_with(p, f)).max_by_key(|(_, f)| f.components().count()).map(|(n, f)| (n.as_str(), below(p, f)))
    }
}

/// `Path::starts_with` that ignores case, as Windows does.
pub fn starts_with(p: &Path, base: &Path) -> bool {
    let mut p = p.components();
    !base.as_os_str().is_empty() && base.components().all(|b| p.next().is_some_and(|x| x.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()))
}
pub fn below(p: &Path, base: &Path) -> PathBuf {
    p.components().skip(base.components().count()).collect()
}
pub fn same_path(a: &Path, b: &Path) -> bool {
    starts_with(a, b) && starts_with(b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_matched_to_the_closest_folder() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let p = d.path().join(r"C\Users\SAM\documents\Work\a.txt");
        let (n, rest) = m.known_for(&p).unwrap();
        assert_eq!((n, rest.as_path()), ("documents", Path::new(r"Work\a.txt")));
        assert_eq!(m.drive_of(&p).unwrap().volume.letter, "C:");
        assert!(!starts_with(Path::new(r"C:\Users\samuel"), Path::new(r"C:\Users\sam")));
    }

    #[test]
    fn this_pc_describes_itself() {
        let m = Machine::here();
        assert!(m.windows.starts_with("Windows") && m.build > 10000, "{} {}", m.windows, m.build);
        assert!(m.folder("documents").is_some() && m.windows_drive().is_some());
        assert!(m.key(Hive::User, "Environment").is_some());
    }
}
