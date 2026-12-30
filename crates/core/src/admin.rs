//! What the elevated helper can do. It is a short list of typed operations. There is no operation
//! that runs a given command, and every path and name is checked again on this side.

use crate::install::{self, InstallerKind, Package};
use crate::machine::{Machine, starts_with};
use crate::{apps, env, guard, hardware, prefs, quarantine, win};
use iterum_format::{Code, Error, Result, crypto};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Variable { change: env::Change },
    VariableBack { change: env::Change, before: env::Before },
    /// Adds one driver package to Windows. Windows checks its signature and decides whether to use it.
    DriverAdd { inf: PathBuf },
    DriverRemove { published: String },
    Feature { name: String, on: bool },
    /// A package for all users, from the public WinGet or Chocolatey source.
    Package { package: Package },
    PackageRemove { package: Package },
    /// An installer whose exact content was approved. It is copied to a protected folder and hashed there.
    Setup { path: PathBuf, hash: String, kind: InstallerKind, folder: Option<PathBuf> },
    /// Uninstalls by the entry's name. The helper reads the command itself.
    Uninstall { hive: String, key: String },
    /// Moves something from a protected folder into Iterum's own store, or back.
    Take { path: PathBuf, to: PathBuf },
    PutBack { stored: PathBuf, original: PathBuf },
    /// A still picture of a drive, for files that are in use.
    Shadow { drive: String },
    ShadowEnd { id: String },
    RestorePoint,
    Hello,
}

fn no<T>(m: impl Into<String>) -> Result<T> {
    Err(Error::new(Code::PolicyBlocked, m))
}
fn powershell(script: &str) -> Result<win::Ran> {
    win::run(win::system_folder().join(r"WindowsPowerShell\v1.0\powershell.exe"), &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-Command", script], Duration::from_secs(300))
}
fn reboots(code: i32) -> bool {
    matches!(code, 3010 | 1641)
}

/// Does one operation. Only the helper, or Iterum when it already runs as administrator, calls this.
pub fn perform(m: &Machine, op: &Op) -> Result<Value> {
    let done = |code: i32, what: &str| if code == 0 || reboots(code) { Ok(json!({ "restart": reboots(code) })) } else { Err(Error::new(Code::Unknown, format!("{what} ended with code {code}"))) };
    let tool = |n: &str| win::system_folder().join(n);
    match op {
        Op::Hello => Ok(json!({ "admin": win::is_admin() })),
        Op::Variable { change } | Op::VariableBack { change, .. } if !change.needs_admin() => no("variables of one person are not changed as administrator"),
        Op::Variable { change } => Ok(serde_json::to_value(env::apply(m, change)?)?),
        Op::VariableBack { change, before } => env::revert(m, change, before).map(|()| Value::Null),
        Op::DriverAdd { inf } => {
            if inf.extension().is_none_or(|e| !e.eq_ignore_ascii_case("inf")) || !inf.is_file() {
                return no("that is not a driver package");
            }
            let before: Vec<String> = hardware::installed_drivers(m)?.into_iter().map(|d| d.published).collect();
            let args: [OsString; 3] = ["/add-driver".into(), inf.into(), "/install".into()];
            let r = win::run(tool("pnputil.exe"), &args, Duration::from_secs(600))?;
            let name = inf.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let all = hardware::installed_drivers(m)?;
            let new = all.iter().find(|d| !before.contains(&d.published) && d.original.to_lowercase() == name);
            // 259: nothing newer to do, the package was there already.
            if new.is_none() && !matches!(r.code, 0 | 259 | 3010 | 1641) {
                return Err(Error::new(if r.code as u32 == 0xE000_0247 || r.both().contains("signature") { Code::SecurityBlocked } else { Code::Unknown }, format!("Windows did not take the driver (code {})", r.code)));
            }
            Ok(json!({ "published": new.map(|d| &d.published), "restart": reboots(r.code) }))
        }
        Op::DriverRemove { published } => {
            hardware::check_name(published)?;
            done(win::run(tool("pnputil.exe"), &["/delete-driver", published, "/uninstall"], Duration::from_secs(600))?.code, "Windows’ driver tool")
        }
        Op::Feature { name, on } => {
            if !prefs::FEATURES.iter().any(|f| f.0 == name) {
                return no("that feature is not on Iterum’s list");
            }
            let name = format!("/featurename:{name}");
            let mut args = vec!["/online", if *on { "/enable-feature" } else { "/disable-feature" }, &name, "/norestart", "/quiet"];
            if *on {
                args.push("/all");
            }
            done(win::run(tool("dism.exe"), &args, Duration::from_secs(3600))?.code, "Windows")
        }
        Op::Package { package } | Op::PackageRemove { package } => {
            package.check()?;
            let exe = package.trusted_program(m)?;
            let args = if matches!(op, Op::Package { .. }) { package.install_args() } else { package.remove_args() };
            let r = win::run_plain(&exe, &args, None, Duration::from_secs(3600))?;
            Ok(json!({ "code": r.code, "out": tail(&r.both()), "timed_out": r.timed_out }))
        }
        Op::Setup { path, hash, kind, folder } => {
            if install::silent_args(*kind, path, None).is_none() {
                return no("this installer has no known quiet mode, so it is not started as administrator");
            }
            if install::identify(path)? != *kind {
                return no("the installer is of another kind than was approved");
            }
            let safe = protected_copy(m, path, hash)?;
            if install::identify(&safe.0)? != *kind {
                return no("the installer is of another kind than was approved");
            }
            let r = install::run_setup(&safe.0, *kind, folder.as_deref(), &|| false)?;
            Ok(json!({ "code": r.code, "timed_out": r.timed_out }))
        }
        Op::Uninstall { hive, key } => {
            let e = apps::entries(m).into_iter().find(|e| e.hive == *hive && e.key == *key && e.hive != "user").ok_or_else(|| Error::new(Code::UninstallerMissing, "that app is no longer listed"))?;
            let (exe, args) = install::quiet_uninstall(m, &e)?;
            let inside = ["program_files", "program_files_x86", "windows", "program_data"].iter().any(|f| m.folder(f).is_some_and(|d| starts_with(&exe, d)));
            if !inside {
                return no("its uninstaller is in a folder that any program can change. Start it from Installed apps instead");
            }
            let r = win::run_tree(&exe, &args, Duration::from_secs(1800), &|| !apps::entries(m).iter().any(|x| x.hive == e.hive && x.key == e.key))?;
            Ok(json!({ "code": r.code }))
        }
        Op::Take { path, to } => {
            guard::may_remove(m, path)?;
            guard::no_links_between(&drive(m, path)?, path)?;
            if !ours(to) {
                return no("that is not Iterum’s own store");
            }
            quarantine::move_path(path, to).map(|()| Value::Null)
        }
        Op::PutBack { stored, original } => {
            if !ours(stored) || original.exists() {
                return no("only things in Iterum’s own store can be put back, and only to a free place");
            }
            guard::no_links_between(&drive(m, original)?, original)?;
            quarantine::move_path(stored, original).map(|()| Value::Null)
        }
        Op::Shadow { drive } => {
            let l = drive.trim_end_matches([':', '\\']);
            if l.len() != 1 || !l.chars().all(|c| c.is_ascii_alphabetic()) {
                return no("that is not a drive");
            }
            let r = powershell(&format!(r"$r=(Get-WmiObject -List Win32_ShadowCopy).Create('{l}:\','ClientAccessible'); if($r.ReturnValue -ne 0){{exit $r.ReturnValue}}; $s=Get-WmiObject Win32_ShadowCopy|Where-Object ID -eq $r.ShadowID; $s.ID; $s.DeviceObject"))?;
            let mut l = r.out.lines().map(str::trim).filter(|l| !l.is_empty());
            match (r.ok(), l.next(), l.next()) {
                (true, Some(id), Some(at)) => Ok(json!({ "id": id, "at": format!("{at}\\") })),
                _ => Err(Error::new(Code::FileInUse, format!("Windows could not take a snapshot of the drive (code {})", r.code))),
            }
        }
        Op::ShadowEnd { id } => {
            if !id.chars().all(|c| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '-')) || id.len() > 40 {
                return no("that is not a snapshot");
            }
            powershell(&format!("Get-WmiObject Win32_ShadowCopy|Where-Object ID -eq '{id}'|ForEach-Object {{$_.Delete()}}")).map(|_| Value::Null)
        }
        Op::RestorePoint => {
            // Within 24 hours of the last one Windows makes none and only mumbles about it. So look at what is there.
            let r = powershell("$last = { @(Get-ComputerRestorePoint) | Sort-Object SequenceNumber | Select-Object -Last 1 }; $was = & $last; \
                Checkpoint-Computer -Description 'Before an Iterum restore' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop -WarningAction SilentlyContinue; $now = & $last; \
                if (!$now) { exit 1 }; if (!$was -or $now.SequenceNumber -ne $was.SequenceNumber) { 'made' } else { [Management.ManagementDateTimeConverter]::ToDateTime($now.CreationTime).ToString('yyyy-MM-dd HH:mm') }")?;
            match r.out.trim() {
                "made" if r.ok() => Ok(json!({ "made": true })),
                earlier if r.ok() && !earlier.is_empty() => Ok(json!({ "made": false, "earlier": earlier })),
                _ => Err(Error::new(Code::PolicyBlocked, "Windows did not make a restore point. System Protection may be off")),
            }
        }
    }
}

fn drive(m: &Machine, p: &Path) -> Result<PathBuf> {
    m.drive_of(p).map(|d| d.mount.clone()).ok_or_else(|| Error::new(Code::NeverSeen, "that drive is gone"))
}
pub fn tail(s: &str) -> String {
    let n = s.char_indices().rev().nth(1999).map_or(0, |x| x.0);
    s[n..].trim().into()
}
fn ours(p: &Path) -> bool {
    let c: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    p.is_absolute() && !c.iter().any(|x| x == "..") && (c.iter().any(|x| x == ".iterum-quarantine") || c.windows(2).any(|w| w[0] == "iterum" && w[1] == "quarantine"))
}

/// A copy that only administrators can change, compared with the approved hash after copying.
struct Protected(PathBuf);
impl Drop for Protected {
    fn drop(&mut self) {
        if let Some(d) = self.0.parent() {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
fn protected_copy(m: &Machine, p: &Path, hash: &str) -> Result<Protected> {
    let changed = || Error::new(Code::SourceUntrusted, "the installer is not the one that was approved");
    if crypto::hex(&crate::files::hash_file(p)?.0) != hash {
        return Err(changed());
    }
    let base = m.folder("program_data").ok_or_else(|| Error::new(Code::NeverSeen, "Windows has no ProgramData folder"))?;
    let name = p.file_name().ok_or_else(|| Error::new(Code::FormatUnsupported, "no installer given"))?;
    let dir = base.join(format!("Iterum-setup-{}", crypto::hex(&crypto::random::<8>())));
    std::fs::create_dir(&dir)?;
    let to = Protected(dir.join(name));
    win::set_security(&dir, "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")?;
    std::fs::copy(p, &to.0).map_err(|e| Error::from(e).at(p.display()))?;
    // Once more, because the first look was at a file that others can change.
    if crypto::hex(&crate::files::hash_file(&to.0)?.0) != hash {
        return Err(changed());
    }
    Ok(to)
}

// ---- the channel -----------------------------------------------------------------------

/// Set when the installer is built, so a changed helper is not started.
const HELPER_HASH: Option<&str> = option_env!("ITERUM_HELPER_HASH");

/// Whether that file is the helper this Iterum was built with.
pub fn helper_is_ours(p: &Path) -> bool {
    HELPER_HASH.is_some_and(|h| crate::files::hash_file(p).is_ok_and(|x| crypto::hex(&x.0) == h))
}

fn send(p: &mut std::fs::File, v: &impl Serialize) -> Result<()> {
    let b = serde_json::to_vec(v)?;
    p.write_all(&[&(b.len() as u32).to_le_bytes()[..], &b].concat())?;
    p.flush().map_err(Into::into)
}
fn receive<T: serde::de::DeserializeOwned>(p: &mut std::fs::File) -> Result<T> {
    let mut n = [0; 4];
    p.read_exact(&mut n)?;
    let n = u32::from_le_bytes(n) as usize;
    if n > 1 << 20 {
        return Err(Error::corrupt("that message is too long"));
    }
    let mut b = vec![0; n];
    p.read_exact(&mut b)?;
    Ok(serde_json::from_slice(&b)?)
}

/// Iterum's end. The helper stops when this is dropped.
pub struct Channel(std::fs::File);
impl Channel {
    pub fn open(helper: &Path) -> Result<Self> {
        if let Some(h) = HELPER_HASH
            && crypto::hex(&crate::files::hash_file(helper)?.0) != h
        {
            return Err(Error::new(Code::SecurityBlocked, "Iterum’s helper was changed since it was built, so it is not started. Install Iterum again"));
        }
        let name = format!(r"\\.\pipe\iterum-{}", crypto::hex(&crypto::random::<16>()));
        let pipe = win::pipe_server(&name)?;
        let _child = win::start_as_admin(helper, &format!("--channel {name}"))?;
        win::pipe_wait(&pipe, Duration::from_secs(60))?;
        if !win::same_program(win::pipe_peer(&pipe, true)?, helper) {
            return Err(Error::new(Code::SecurityBlocked, "another program answered instead of Iterum’s helper"));
        }
        let mut c = Self(pipe);
        c.ask(&Op::Hello)?;
        Ok(c)
    }
    pub fn ask(&mut self, op: &Op) -> Result<Value> {
        let lost = |e: Error| Error::new(Code::AdminRequired, format!("helper: the connection ended ({})", e.message));
        send(&mut self.0, op).map_err(lost)?;
        receive::<std::result::Result<Value, Error>>(&mut self.0).map_err(lost)?
    }
}

/// The helper's end: answers until Iterum closes the channel.
pub fn serve(name: &str) -> Result<()> {
    let known = name.strip_prefix(r"\\.\pipe\iterum-").is_some_and(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    if !known {
        return no("not started by Iterum");
    }
    let mut p = std::fs::OpenOptions::new().read(true).write(true).open(name)?;
    let me = std::env::current_exe()?;
    let dir = me.parent().unwrap_or(Path::new("")).to_path_buf();
    let caller = win::pipe_peer(&p, false)?;
    if !["iterum.exe", "iterum-cli.exe"].iter().any(|n| win::same_program(caller, &dir.join(n))) && !cfg!(debug_assertions) {
        return no("only Iterum itself may use this helper");
    }
    let m = Machine::here();
    // A read error means that Iterum is done.
    while let Ok(op) = receive::<Op>(&mut p) {
        send(&mut p, &perform(&m, &op))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_refuses_everything_off_its_list() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let f = d.path().join("D").join("x.exe");
        std::fs::write(&f, "x").unwrap();
        let set = |scope: &str, name: &str| Op::Variable { change: env::Change::Set { scope: scope.into(), name: name.into(), value: "b".into() } };
        let package = |by: &str, id: &str| Op::Package { package: Package { by: by.into(), id: id.into(), ..Default::default() } };
        let bad = [
            set("user", "A"),
            set("machine", "Path"),
            Op::DriverAdd { inf: f.clone() },
            Op::DriverRemove { published: "netwlv64.inf".into() },
            Op::DriverRemove { published: "oem1.inf /force".into() },
            Op::Feature { name: "SMB1Protocol".into(), on: true },
            package("winget", "A.B --override x"),
            package("scoop", "A.B"),
            Op::Setup { path: f.clone(), hash: "00".into(), kind: InstallerKind::Inno, folder: None },
            Op::Setup { path: f.clone(), hash: crypto::hex(&crate::files::hash_file(&f).unwrap().0), kind: InstallerKind::Other, folder: None },
            Op::Take { path: d.path().join("C").join("Windows"), to: d.path().join(r"D\.iterum-quarantine\a\b") },
            Op::Take { path: f.clone(), to: d.path().join(r"D\elsewhere") },
            Op::PutBack { stored: f.clone(), original: d.path().join(r"D\y") },
            Op::Shadow { drive: "C'; rm".into() },
            Op::ShadowEnd { id: "x'; rm".into() },
            Op::Uninstall { hive: "user".into(), key: "x".into() },
        ];
        for op in bad {
            assert!(perform(&m, &op).is_err(), "{op:?}");
        }
        assert!(f.exists() && std::fs::read_dir(d.path().join(r"C\ProgramData")).unwrap().next().is_none(), "nothing is left behind");
        let to = d.path().join(r"D\.iterum-quarantine\a\x.exe");
        perform(&m, &Op::Take { path: f.clone(), to: to.clone() }).unwrap();
        assert!(!f.exists());
        perform(&m, &Op::PutBack { stored: to, original: f.clone() }).unwrap();
        assert!(f.exists());
    }

    #[test]
    fn the_channel_carries_operations_both_ways() {
        // Both ends run in this test program, which a debug build allows.
        let name = format!(r"\\.\pipe\iterum-{}", crypto::hex(&crypto::random::<16>()));
        let pipe = win::pipe_server(&name).unwrap();
        assert!(win::pipe_server(&name).is_err(), "nobody else can take the name");
        let n = name.clone();
        let t = std::thread::spawn(move || serve(&n));
        win::pipe_wait(&pipe, Duration::from_secs(5)).unwrap();
        let me = std::env::current_exe().unwrap();
        assert!(win::same_program(win::pipe_peer(&pipe, true).unwrap(), &me) && !win::same_program(win::pipe_peer(&pipe, true).unwrap(), Path::new(r"C:\Windows\explorer.exe")));
        let mut c = Channel(pipe);
        assert_eq!(c.ask(&Op::Hello).unwrap()["admin"], win::is_admin());
        assert_eq!(c.ask(&Op::DriverRemove { published: "x".into() }).unwrap_err().code, Code::PolicyBlocked);
        drop(c);
        t.join().unwrap().unwrap();
        assert!(serve(r"\\.\pipe\other").is_err());
    }
}
