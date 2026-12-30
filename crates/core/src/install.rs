//! Getting software back: package managers, saved installers, and finding out what really happened.
//! Exit codes are hints. The result is what Windows lists afterwards.

use crate::apps::{self, Entry};
use crate::hands::{Hands, text};
use crate::items::{Item, Kind, Policy, slug};
use crate::machine::Machine;
use crate::{recipes, tools, win};
use iterum_format::{Code, Error, Result, crypto};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// A package by name. The arguments are built here and nowhere else.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Package {
    /// `winget`, `store`, `choco` or `scoop`.
    pub by: String,
    pub id: String,
    pub version: Option<String>,
    pub folder: Option<PathBuf>,
    /// For everybody on this PC, which needs an administrator.
    pub machine: bool,
    /// Also when another version is there, to go back to an earlier one.
    pub again: bool,
}

impl Package {
    pub fn check(&self) -> Result<()> {
        static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._+-]{0,160}$").expect("valid"));
        let bad = |m: &str| Err(Error::new(Code::PolicyBlocked, m));
        if !matches!(self.by.as_str(), "winget" | "store" | "choco" | "scoop") {
            return bad("that package source is not known");
        }
        // Scoop writes `bucket/app`.
        if !self.id.split('/').all(|p| ID.is_match(p)) || (self.by != "scoop" && self.id.contains('/')) || self.id.matches('/').count() > 1 {
            return bad("that is not a package name");
        }
        if self.version.as_ref().is_some_and(|v| !ID.is_match(v)) {
            return bad("that is not a version");
        }
        if self.folder.as_ref().is_some_and(|f| !f.is_absolute() || f.to_string_lossy().contains(['"', '\0']) || f.components().any(|c| matches!(c, std::path::Component::ParentDir))) {
            return bad("that is not a folder an app can go to");
        }
        Ok(())
    }
    pub fn program(&self) -> &'static str {
        match self.by.as_str() {
            "choco" => "choco",
            "scoop" => "scoop",
            _ => "winget",
        }
    }
    /// The same program from a folder that only administrators can change.
    pub fn trusted_program(&self, m: &Machine) -> Result<PathBuf> {
        let p = match self.by.as_str() {
            "winget" | "store" => win::package_folder("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe").map(|d| d.join("winget.exe")),
            "choco" => m.folder("program_data").map(|d| d.join(r"chocolatey\bin\choco.exe")),
            _ => return Err(Error::new(Code::PolicyBlocked, "Scoop does not run as administrator")),
        };
        p.filter(|p| p.is_file()).ok_or_else(|| Error::new(Code::DependencyFailed, format!("{} is not on this PC", if self.by == "choco" { "Chocolatey" } else { "WinGet" })))
    }
    fn source(&self) -> &str {
        if self.by == "store" { "msstore" } else { "winget" }
    }
    pub fn install_args(&self) -> Vec<String> {
        let mut a = match self.by.as_str() {
            "choco" => text(&["install", &self.id, "-y", "--no-progress", "--limit-output"]),
            "scoop" => return text(&["install", &self.version.as_ref().map_or(self.id.clone(), |v| format!("{}@{v}", self.id))]),
            _ => text(&["install", "--id", &self.id, "--exact", "--source", self.source(), "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]),
        };
        if let Some(v) = &self.version {
            a.extend(text(&["--version", v]));
        }
        if self.again && self.by == "winget" {
            a.push("--force".into());
        }
        if let (Some(f), "winget") = (&self.folder, self.by.as_str()) {
            a.extend(["--location".into(), f.display().to_string()]);
        }
        a
    }
    pub fn remove_args(&self) -> Vec<String> {
        match self.by.as_str() {
            "choco" => text(&["uninstall", &self.id, "-y", "--limit-output"]),
            "scoop" => text(&["uninstall", self.id.rsplit('/').next().unwrap_or(&self.id)]),
            _ => text(&["uninstall", "--id", &self.id, "--exact", "--silent", "--accept-source-agreements", "--disable-interactivity"]),
        }
    }
}

/// What a package manager's answer means.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub code: Option<Code>,
    pub text: String,
    pub restart: bool,
    /// It was on this PC before.
    pub already: bool,
    pub raw: i32,
}
/// The numbers are Microsoft's own list of WinGet return codes.
pub fn winget_answer(raw: i32) -> Answer {
    let a = |code: Option<Code>, t: &str| Answer { code, text: t.into(), raw, ..Default::default() };
    match raw as u32 {
        0 => a(None, ""),
        0x8A15002B | 0x8A150061 | 0x8A15010D | 0x8A15010E | 0x8A15004F => Answer { already: true, ..a(None, "It was already installed.") },
        0x8A150109 | 0x8A15010B => Answer { restart: true, ..a(None, "Restart to finish.") },
        0x8A15010A => Answer { restart: true, ..a(Some(Code::RebootRequired), "Windows has to restart before this can be installed.") },
        0x8A150008 | 0x8A15006D | 0x8A150044 | 0x8A150045 | 0x8A150037 | 0x8A150107 | 0x8A15006B | 0x8A15002E | 0x8A150040 => a(Some(Code::NetworkUnavailable), "The download did not work."),
        0x8A150011 => a(Some(Code::SourceUntrusted), "The downloaded installer is not the one the source describes, so it was not started."),
        0x8A15002D | 0x8A150060 | 0x8A15005E => a(Some(Code::SecurityBlocked), "Windows’ security check stopped the installer."),
        0x8A150010 | 0x8A150113 => a(Some(Code::IncompatibleWindows), "There is no installer for this kind of PC."),
        0x8A150014 | 0x8A150017 | 0x8A15004D | 0x8A150035 => a(Some(Code::VersionUnavailable), "The source no longer has this version."),
        0x8A150019 => a(Some(Code::AdminRequired), "It needs an administrator."),
        0x8A15001B | 0x8A15001C | 0x8A15003A | 0x8A15010F => a(Some(Code::PolicyBlocked), "A rule on this PC does not allow it."),
        0x8A150101 | 0x8A150103 | 0x8A150111 | 0x8A150066 => a(Some(Code::FileInUse), "The app is open. Close it and try again."),
        0x8A150102 => a(Some(Code::FileInUse), "Another installation is running. Try again when it is done."),
        0x8A150104 | 0x8A150110 => a(Some(Code::DependencyFailed), "Something it needs could not be installed."),
        0x8A150105 => a(Some(Code::InsufficientSpace), "There is not enough room."),
        0x8A15010C | 0x8A150005 => a(Some(Code::ExcludedByUser), "The installation was cancelled."),
        0x8A15005F => a(Some(Code::DestinationAmbiguous), "This app wants to know its folder."),
        n => a(Some(Code::Unknown), &format!("The installer ended with code 0x{n:08X}.")),
    }
}
/// Windows Installer's codes, which many other installers use too.
pub fn setup_answer(raw: i32) -> Answer {
    let a = |code: Option<Code>, t: &str| Answer { code, text: t.into(), raw, ..Default::default() };
    match raw {
        0 => a(None, ""),
        3010 | 1641 => Answer { restart: true, ..a(None, "Restart to finish.") },
        1602 | 1223 => a(Some(Code::ExcludedByUser), "The installation was cancelled."),
        1618 => a(Some(Code::FileInUse), "Another installation is running. Try again when it is done."),
        1625 | 1643 | 1644 => a(Some(Code::PolicyBlocked), "A rule on this PC does not allow it."),
        1633 | 1654 => a(Some(Code::IncompatibleWindows), "This installer is for another kind of PC."),
        1638 => Answer { already: true, ..a(None, "Another version is already installed.") },
        112 => a(Some(Code::InsufficientSpace), "There is not enough room."),
        740 | 1925 => a(Some(Code::AdminRequired), "It needs an administrator."),
        n => a(Some(Code::Unknown), &format!("The installer ended with code {n}.")),
    }
}

/// Which versions a source has, newest first.
pub fn versions(h: &dyn Hands, id: &str) -> Result<Vec<String>> {
    Package { by: "winget".into(), id: id.into(), ..Default::default() }.check()?;
    let r = h.run("winget", &text(&["show", "--id", id, "--exact", "--source", "winget", "--versions", "--accept-source-agreements", "--disable-interactivity"]), None, Duration::from_secs(120))?;
    if !r.ok() {
        let a = winget_answer(r.code);
        return Err(Error::new(a.code.unwrap_or(Code::Unknown), a.text));
    }
    Ok(read_versions(&r.out))
}
pub fn read_versions(out: &str) -> Vec<String> {
    let l: Vec<&str> = out.lines().map(|l| l.rsplit('\r').next().unwrap_or(l).trim()).collect();
    let from = l.iter().position(|l| l.len() > 2 && l.chars().all(|c| c == '-')).map_or(l.len(), |i| i + 1);
    l[from..].iter().filter(|l| !l.is_empty() && !l.contains(' ')).map(|l| l.to_string()).collect()
}

/// The version to ask for: `None` is the newest. The flag says that it is not the one from before.
pub fn pick(i: &Item, policy: Policy, have: Option<&[String]>) -> Result<(Option<String>, bool)> {
    let want = i.version.trim();
    if policy == Policy::Latest || want.is_empty() {
        return Ok((None, false));
    }
    let Some(have) = have else { return Ok((if policy == Policy::Exact { Some(want.into()) } else { None }, false)) };
    let zeros = |r: &str| r.starts_with('.') && r.trim_matches(['.', '0']).is_empty();
    let same = |v: &&String| *v == want || v.trim_start_matches('v') == want || v.strip_prefix(want).is_some_and(zeros) || want.strip_prefix(v.as_str()).is_some_and(zeros);
    if let Some(v) = have.iter().find(same) {
        return Ok((Some(v.clone()), false));
    }
    if policy == Policy::Exact {
        return Err(Error::new(Code::VersionUnavailable, format!("version {want} is no longer offered")));
    }
    let Some(t) = tools::tool(i.fact("tool")) else { return Ok((None, true)) };
    let line = tools::line_of(t, want);
    match have.iter().find(|v| tools::line_of(t, v) == line) {
        Some(v) => Ok((Some(v.clone()), true)),
        // Packages such as Python.Python.3.12 hold one line only, so their newest is it.
        None if t.winget.contains('{') => Ok((None, true)),
        None => Err(Error::new(Code::VersionUnavailable, format!("no {line} version is offered any more"))),
    }
}

// ---- installers as files ---------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallerKind {
    Msi,
    Inno,
    Nullsoft,
    Burn,
    Msix,
    /// Not recognised. It is opened normally, never with guessed switches.
    #[default]
    Other,
}

/// Looks inside the file. The name decides nothing.
pub fn identify(p: &Path) -> Result<InstallerKind> {
    use std::io::Read;
    let mut f = win::open_shared(p)?;
    let mut b = vec![];
    f.by_ref().take(24 << 20).read_to_end(&mut b)?;
    let has = |w: &[u8]| memchr::memmem::find(&b, w).is_some();
    Ok(if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        InstallerKind::Msi
    } else if b.starts_with(b"PK") && has(b"AppxManifest.xml") {
        InstallerKind::Msix
    } else if !b.starts_with(b"MZ") {
        InstallerKind::Other
    } else if has(b".wixburn") {
        InstallerKind::Burn
    } else if has(b"Inno Setup Setup Data") || has(b"JR.Inno.Setup") {
        InstallerKind::Inno
    } else if has(b"Nullsoft.NSIS.exehead") || has(b"NullsoftInst") {
        InstallerKind::Nullsoft
    } else {
        InstallerKind::Other
    })
}
pub fn silent_args(k: InstallerKind, path: &Path, folder: Option<&Path>) -> Option<(PathBuf, Vec<String>)> {
    let f = folder.map(|f| f.display().to_string());
    Some(match k {
        InstallerKind::Msi => (win::system_folder().join("msiexec.exe"), text(&["/i", &path.display().to_string(), "/qn", "/norestart"])),
        InstallerKind::Inno => (path.into(), [text(&["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"]), f.map(|f| format!("/DIR={f}")).into_iter().collect()].concat()),
        // This one takes the folder without quotes, so one with spaces cannot be passed on.
        InstallerKind::Nullsoft => (path.into(), [text(&["/S"]), f.filter(|f| !f.contains(' ')).map(|f| format!("/D={f}")).into_iter().collect()].concat()),
        InstallerKind::Burn => (path.into(), text(&["/quiet", "/norestart"])),
        InstallerKind::Msix | InstallerKind::Other => return None,
    })
}
pub fn run_setup(path: &Path, k: InstallerKind, folder: Option<&Path>, enough: &dyn Fn() -> bool) -> Result<win::Ran> {
    let (exe, args) = silent_args(k, path, folder).ok_or_else(|| Error::new(Code::FormatUnsupported, "this installer has no known quiet mode"))?;
    win::run_tree(&exe, &args, Duration::from_secs(3600), enough)
}

/// An installer kept in a backup.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub file: String,
    pub hash: String,
    pub kind: InstallerKind,
    pub signer: Option<String>,
    pub bytes: u64,
    pub version: String,
}
pub fn describe(p: &Path, version: &str) -> Result<Saved> {
    Ok(Saved { file: p.file_name().unwrap_or_default().to_string_lossy().into_owned(), hash: crypto::hex(&crate::files::hash_file(p)?.0), kind: identify(p)?, signer: win::signer(p).ok().flatten(), bytes: std::fs::metadata(p)?.len(), version: version.into() })
}
/// Fetches an installer with WinGet, which checks it against its source.
pub fn download(h: &dyn Hands, id: &str, version: Option<&str>, to: &Path) -> Result<PathBuf> {
    Package { by: "winget".into(), id: id.into(), version: version.map(Into::into), ..Default::default() }.check()?;
    std::fs::create_dir_all(to)?;
    let mut a = text(&["download", "--id", id, "--exact", "--source", "winget", "--download-directory", &to.display().to_string(), "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]);
    if let Some(v) = version {
        a.extend(text(&["--version", v]));
    }
    let r = h.run("winget", &a, None, Duration::from_secs(3600))?;
    let got = std::fs::read_dir(to)?.flatten().map(|e| e.path()).filter(|p| p.is_file() && !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("yaml"))).max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
    match got {
        Some(p) if r.ok() => Ok(p),
        _ => {
            let a = winget_answer(r.code);
            Err(Error::new(a.code.unwrap_or(Code::Unknown), if a.text.is_empty() { "nothing was downloaded".into() } else { a.text }))
        }
    }
}

// ---- what is here now ------------------------------------------------------------------

/// The entry in “Installed apps” that belongs to an item.
pub fn entry_of(m: &Machine, i: &Item) -> Option<Entry> {
    let key = i.facts["uninstall"]["key"].as_str().unwrap_or("");
    let name = |e: &Entry| slug(&recipes::strip_version(&e.name));
    let own = slug(&recipes::strip_version(&i.name));
    let by_recipe = recipes::BUILT_IN.iter().find(|r| r.id == i.adapter).and_then(|r| Regex::new(r.identify.name.as_ref()?).ok());
    let tool = tools::tool(i.fact("tool"));
    let mut all: Vec<Entry> = apps::entries(m)
        .into_iter()
        .filter(|e| !e.hidden || i.kind == Kind::Tool)
        .filter(|e| {
            if i.kind == Kind::Browser {
                // “Google Chrome, Work” is one profile of “Google Chrome”.
                let (n, b) = (e.name.to_lowercase(), i.name.split(',').next().unwrap_or("").to_lowercase());
                return !b.is_empty() && n.contains(&b) && !["maintenance", "webview", "updat"].iter().any(|x| n.contains(x));
            }
            let named = name(e) == i.family || (!own.is_empty() && name(e) == own) || by_recipe.as_ref().is_some_and(|x| x.is_match(&e.name));
            // Two versions of a tool share a name, so its version has to fit as well.
            let line = tool.is_none_or(|t| t.line == 0 || i.version.is_empty() || tools::line_of(t, &e.version) == tools::line_of(t, &i.version) || e.name.contains(&tools::line_of(t, &i.version)));
            (!key.is_empty() && e.key.eq_ignore_ascii_case(key)) || (named && line)
        })
        .collect();
    // The one closest to the old version, for programs that can be there twice.
    all.sort_by_key(|e| (e.hidden, e.version != i.version, !e.version.starts_with(i.version.split('.').next().unwrap_or(""))));
    all.into_iter().next()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Present {
    pub version: String,
    pub location: PathBuf,
    pub exe: PathBuf,
    pub arch: String,
    pub entry: Option<Entry>,
}
/// Looks for what an item describes. Tools are found by their own files, apps by their entry.
pub fn present(m: &Machine, h: &dyn Hands, i: &Item, policy: Policy) -> Option<Present> {
    let lib = |id: &str| m.folder("program_data").map(|d| d.join("chocolatey").join(id));
    if i.id == apps::CHOCOLATEY {
        return lib(r"bin\choco.exe").filter(|p| p.is_file()).map(|exe| Present { location: exe.parent().unwrap_or(&exe).into(), exe, ..Default::default() });
    }
    if i.id == apps::SCOOP {
        let at = m.profile().join(r"scoop\apps\scoop\current");
        return at.exists().then(|| Present { location: at, ..Default::default() });
    }
    if let Some(t) = tools::tool(i.fact("tool")) {
        let line = tools::line_of(t, &i.version);
        let mut all = tools::find_one(m, t);
        all.sort_by_key(|x| (x.version != i.version, tools::line_of(t, &x.version) != line, !x.is_default));
        let entry = entry_of(m, i);
        // Some programs do not say their version. Windows' own list does.
        for x in all.iter_mut().filter(|x| x.version.is_empty()) {
            x.version = entry.as_ref().map(|e| e.version.clone()).unwrap_or_default();
        }
        let x = all.into_iter().find(|x| i.version.is_empty() || t.line == 0 || policy == Policy::Latest || tools::line_of(t, &x.version) == line)?;
        return Some(Present { entry, exe: x.fact("exe").into(), version: x.version, location: x.location, arch: x.arch });
    }
    if let Some(e) = entry_of(m, i) {
        let icon = e.icon.trim_matches('"');
        let icon = icon.rsplit_once(',').filter(|x| x.1.trim().parse::<i32>().is_ok()).map_or(icon, |x| x.0).trim_matches('"');
        let exe = PathBuf::from(apps::expand(m, icon));
        return Some(Present { version: e.version.clone(), location: e.location.clone(), exe: if exe.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) { exe } else { PathBuf::new() }, arch: String::new(), entry: Some(e) });
    }
    if i.source.kind == "scoop" {
        let d = m.profile().join("scoop").join("apps").join(i.source.id.rsplit('/').next()?).join("current");
        return d.exists().then(|| Present { location: d, version: i.version.clone(), ..Default::default() });
    }
    if i.source.kind == "choco" {
        let p = apps::chocolatey(m).into_iter().find(|p| p.id.eq_ignore_ascii_case(&i.source.id))?;
        return Some(Present { location: lib("lib")?.join(&p.id), version: p.version, ..Default::default() });
    }
    // Portable packages and Store apps have no entry; WinGet knows them.
    if m.live && matches!(i.source.kind.as_str(), "winget" | "store") {
        let r = h.run("winget", &text(&["list", "--id", &i.source.id, "--exact", "--accept-source-agreements", "--disable-interactivity"]), None, Duration::from_secs(120)).ok()?;
        let p = apps::read_table(&r.out).into_iter().find(|p| p.id.eq_ignore_ascii_case(&i.source.id))?;
        return Some(Present { version: p.version, ..Default::default() });
    }
    None
}
pub fn good_enough(i: &Item, policy: Policy, p: &Present) -> bool {
    let line = |v: &str| tools::tool(i.fact("tool")).map_or_else(|| v.split('.').next().unwrap_or("").to_string(), |t| tools::line_of(t, v));
    match policy {
        Policy::Latest => true,
        Policy::Exact => p.version == i.version || i.version.is_empty(),
        Policy::SameLine => i.version.is_empty() || p.version.is_empty() || line(&p.version) == line(&i.version),
    }
}

/// How to uninstall without a window, when that is certain.
pub fn quiet_uninstall(m: &Machine, e: &Entry) -> Result<(PathBuf, Vec<String>)> {
    let guid = |k: &str| k.len() == 38 && k.starts_with('{') && k.ends_with('}') && k[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if e.msi && guid(&e.key) {
        return Ok((win::system_folder().join("msiexec.exe"), text(&["/x", &e.key, "/qn", "/norestart"])));
    }
    let shells = ["cmd", "powershell", "pwsh", "rundll32", "wscript", "cscript", "mshta", "regsvr32"];
    let is_shell = |p: &Path| shells.iter().any(|s| p.file_stem().is_some_and(|n| n.eq_ignore_ascii_case(s)));
    let missing = |p: &Path| Error::new(Code::UninstallerMissing, format!("its uninstaller should be at {}, but isn’t", p.display()));
    if let Some((exe, args)) = apps::split_command(&apps::expand(m, &e.quiet)).filter(|(x, _)| !is_shell(x)) {
        return if exe.is_file() { Ok((exe, win::split_args(&args))) } else { Err(missing(&exe)) };
    }
    if let Some((exe, args)) = apps::split_command(&apps::expand(m, &e.uninstall)).filter(|(x, _)| !is_shell(x)) {
        if !exe.is_file() {
            return Err(missing(&exe));
        }
        let more: &[&str] = match identify(&exe)? {
            InstallerKind::Inno => &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
            InstallerKind::Nullsoft => &["/S"],
            InstallerKind::Burn => &["/uninstall", "/quiet", "/norestart"],
            _ if exe.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("unins0")) => &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
            _ => return Err(Error::new(Code::FormatUnsupported, "its uninstaller has no known quiet mode")),
        };
        return Ok((exe, [win::split_args(&args), text(more)].concat()));
    }
    Err(Error::new(Code::UninstallerMissing, "it has no uninstaller that Iterum can start safely"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_cannot_smuggle_arguments() {
        let p = |by: &str, id: &str, v: Option<&str>| Package { by: by.into(), id: id.into(), version: v.map(Into::into), ..Default::default() }.check().is_ok();
        assert!(p("winget", "Python.Python.3.12", Some("3.12.8")) && p("winget", "Notepad++.Notepad++", None) && p("scoop", "extras/obs-studio", None));
        for (by, id, v) in [("winget", "A B", None), ("winget", "--help", None), ("winget", "A.B", Some("1 --override x")), ("winget", "a/b", None), ("pip", "x", None), ("winget", "", None), ("scoop", "https://evil.example/x.json", None)] {
            assert!(!p(by, id, v), "{by} {id}");
        }
        let a = Package { by: "winget".into(), id: "Git.Git".into(), version: Some("2.51.0".into()), folder: Some(r"D:\My Tools\Git".into()), machine: true, again: false }.install_args();
        assert!(a.windows(2).any(|w| w == ["--location", r"D:\My Tools\Git"]) && a.windows(2).any(|w| w == ["--version", "2.51.0"]));
    }

    #[test]
    fn versions_follow_the_policy() {
        let i = |tool: &str, v: &str| Item { version: v.into(), facts: serde_json::json!({ "tool": tool }), ..Default::default() };
        let have = read_versions("\r   - \r\\ \rFound Python 3.12 [Python.Python.3.12]\r\nVersion\r\n-------\r\n3.12.10\r\n3.12.8\r\n");
        assert_eq!(have, ["3.12.10", "3.12.8"]);
        assert_eq!(pick(&i("python", "3.12.8"), Policy::SameLine, Some(&have)).unwrap(), (Some("3.12.8".into()), false));
        assert_eq!(pick(&i("python", "3.12.1"), Policy::SameLine, Some(&have)).unwrap(), (Some("3.12.10".into()), true));
        assert_eq!(pick(&i("python", "3.12.4"), Policy::Exact, Some(&have)).unwrap_err().code, Code::VersionUnavailable);
        assert_eq!(pick(&i("python", "3.12.4"), Policy::Latest, Some(&have)).unwrap(), (None, false));
        assert_eq!(pick(&i("go", "1.22.1"), Policy::SameLine, Some(&["1.25.0".into()])).unwrap_err().code, Code::VersionUnavailable);
        assert_eq!(pick(&i("", "26.06"), Policy::SameLine, Some(&["26.06.0".into()])).unwrap(), (Some("26.06.0".into()), false));
    }

    #[test]
    fn answers_become_reasons() {
        assert_eq!(winget_answer(-1978335224).code, Some(Code::NetworkUnavailable));
        assert!(winget_answer(-1978335135).already && winget_answer(0x8A150109u32 as i32).restart);
        assert_eq!(winget_answer(0x8A150011u32 as i32).code, Some(Code::SourceUntrusted));
        assert_eq!(setup_answer(1618).code, Some(Code::FileInUse));
        assert!(winget_answer(7).text.contains("0x00000007"));
    }

    #[test]
    fn installers_are_recognised_by_content() {
        let d = tempfile::tempdir().unwrap();
        let f = |n: &str, b: &[u8]| {
            let p = d.path().join(n);
            std::fs::write(&p, b).unwrap();
            identify(&p).unwrap()
        };
        assert_eq!(f("a.exe", b"MZ....Inno Setup Setup Data (6.4.0)"), InstallerKind::Inno);
        assert_eq!(f("b.txt", b"MZ....Nullsoft.NSIS.exehead"), InstallerKind::Nullsoft);
        assert_eq!(f("c.exe", b"MZ....\0.wixburn\0"), InstallerKind::Burn);
        assert_eq!(f("setup.msi", b"MZ plain program"), InstallerKind::Other);
        assert_eq!(f("d.bin", &[0xD0, 0xCF, 0x11, 0xE0, 0xA1]), InstallerKind::Msi);
        assert!(silent_args(InstallerKind::Other, Path::new("x"), None).is_none());
    }

    #[test]
    fn quiet_uninstallers_are_never_a_shell() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let e = |q: &str, u: &str| Entry { quiet: q.into(), uninstall: u.into(), ..Default::default() };
        assert!(quiet_uninstall(&m, &e(r"cmd.exe /c rd /s /q C:\", r"powershell -c x")).is_err());
        let u = d.path().join("unins000.exe");
        std::fs::write(&u, "MZ Inno Setup Setup Data").unwrap();
        let (x, a) = quiet_uninstall(&m, &e("", &format!("\"{}\"", u.display()))).unwrap();
        assert!(x == u && a.contains(&"/VERYSILENT".to_string()));
        assert_eq!(quiet_uninstall(&m, &e(&format!("\"{}\" /S", d.path().join("gone.exe").display()), "")).unwrap_err().code, Code::UninstallerMissing);
        let msi = Entry { msi: true, key: "{12345678-1234-1234-1234-123456789ABC}".into(), ..Default::default() };
        assert_eq!(quiet_uninstall(&m, &msi).unwrap().1[0], "/x");
    }
}
