//! One drive with everything a freshly installed Windows needs. It only adds a folder of its own.
//! It never formats the drive, and never replaces or deletes a file that is already there.

use crate::backup::Control;
use crate::files::hash_file;
use crate::hardware::{self, Driver};
use crate::items::{Group, Kind, count, human};
use crate::machine::Machine;
use crate::save::Manifest;
use crate::win;
use iterum_format::archive::{self, Archive};
use iterum_format::repo::{Depth, Writer};
use iterum_format::{Code, Error, Repo, Result, Snapshot};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Load {
    /// The whole backup.
    #[default]
    Full,
    /// What cannot be fetched again, as far as it fits.
    Essentials,
    /// Only the programs, drivers and the sheet.
    Without,
}
pub struct Want<'a> {
    /// The drive or a folder on it.
    pub to: &'a Path,
    pub load: Load,
    pub setup: Option<&'a Path>,
    pub recover: Option<&'a Path>,
    pub drivers: &'a [Driver],
    pub sheet: &'a str,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    pub folder: PathBuf,
    pub bytes: u64,
    /// What is on it, one line each.
    pub parts: Vec<String>,
    /// What is not, and why.
    pub notes: Vec<String>,
    /// Items the smaller backup had no room for.
    pub left_out: Vec<String>,
}

/// A backup with only the most important things in it. Its contents are shared with the full one,
/// so it costs almost nothing where it is made.
pub fn essentials(repo: &Arc<Repo>, s: &Snapshot, room: u64) -> Result<(Snapshot, Vec<String>)> {
    let mut man: Manifest = repo.record(s, "manifest")?;
    let first: Vec<String> = hardware::first_drivers(&man.hardware.drivers).into_iter().map(|d| d.published).collect();
    // Lower is more important.
    let rank = |i: &crate::items::Item| match i.kind {
        Kind::Driver if first.iter().any(|f| i.facts["driver"]["published"] == **f) => 0,
        Kind::Driver => 9,
        _ if !i.facts["registry"].is_null() || i.group == Group::Hard => 1,
        Kind::Project | Kind::MyApp => 2,
        Kind::Folder => 4,
        _ => 3,
    };
    let mut list: Vec<(u8, u64, String, String)> = man.items.iter().filter(|i| i.selected && man.at.contains_key(&i.id)).map(|i| (rank(i), i.parts.iter().map(|p| p.bytes).sum::<u64>(), i.id.clone(), i.name.clone())).collect();
    list.sort();
    let (mut left, mut out) = (room, HashSet::new());
    let mut roots: HashSet<String> = HashSet::new();
    for (_, _, id, _) in &list {
        let need: Vec<&String> = man.at[id].iter().map(|a| &a.0).filter(|l| !roots.contains(*l)).collect::<HashSet<_>>().into_iter().collect();
        // A part of a large folder brings the whole folder.
        let bytes: u64 = s.roots.iter().filter(|r| need.contains(&&r.location)).map(|r| r.bytes).sum();
        if bytes <= left {
            left -= bytes;
            roots.extend(need.into_iter().cloned());
        } else {
            out.insert(id.clone());
        }
    }
    for i in man.items.iter_mut().filter(|i| out.contains(&i.id)) {
        i.selected = false;
        i.limits.push(crate::items::Limit { code: Some(Code::InsufficientSpace), text: "There was no room for it in this small backup.".into() });
    }
    man.at.retain(|id, _| !out.contains(id));
    man.installers.retain(|_, (l, _)| roots.contains(l));
    let names = list.iter().filter(|x| out.contains(&x.2)).map(|x| x.3.clone()).collect();
    let guard = repo.write_lock("Reset USB")?;
    let w = Writer::new(repo);
    let mut n = s.clone();
    n.name = "Essentials".into();
    n.roots.retain(|r| roots.contains(&r.location));
    n.records.insert("manifest".into(), w.record(&man)?);
    let files = n.roots.iter().map(|r| r.files).sum();
    let bytes = n.roots.iter().map(|r| r.bytes).sum();
    (n.stats.files, n.stats.bytes) = (files, bytes);
    Ok((repo.commit(&guard, &w, n)?, names))
}

fn size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| if m.is_dir() { std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| size(&e.path())).sum() } else { m.len() }).unwrap_or(0)
}
fn copy(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            copy(&e.path(), &to.join(e.file_name()))?;
        }
        return Ok(());
    }
    let mut o = std::fs::File::create_new(to)?;
    std::io::copy(&mut win::open_shared(from)?, &mut o)?;
    o.sync_all()?;
    drop(o);
    if hash_file(from)?.0 != hash_file(to)?.0 {
        return Err(Error::new(Code::VerifyFailed, "the copy on the drive is not the same. The drive may be failing").at(to.display()));
    }
    Ok(())
}

/// What it will need, before anything is written.
pub fn need(s: Option<&Snapshot>, repo: Option<&Repo>, m: &Machine, w: &Want) -> (u64, u64) {
    let backup = match w.load {
        Load::Full => s.map_or(0, |s| s.stats.bytes.min(repo.map_or(u64::MAX, |r| r.stored()))),
        _ => 0,
    };
    let drivers: u64 = w.drivers.iter().filter_map(|d| hardware::store_folder(m, &d.original)).map(|p| size(&p)).sum();
    let rest = w.setup.map_or(0, size) + w.recover.map_or(0, size) + drivers + w.sheet.len() as u64 + (1 << 20);
    (backup + rest, win::free_space(w.to).map_or(0, |f| f.0))
}

pub fn make(m: &Machine, from: Option<(&Arc<Repo>, &Snapshot)>, w: &Want, ctl: &Control, tell: &(dyn Fn(&str, u64, u64) + Sync)) -> Result<Made> {
    let drive = m.drive_of(w.to);
    if drive.is_some_and(|d| d.volume.is_windows) {
        return Err(Error::new(Code::DestinationUnsupported, "this is the Windows drive. A reset would erase everything on it"));
    }
    let (needed, free) = need(from.map(|f| f.1), from.map(|f| &**f.0), m, w);
    if needed > free {
        return Err(Error::new(Code::InsufficientSpace, format!("this drive has {} free, and {} are needed. A smaller backup may fit", human(free), human(needed))));
    }
    let base = (1..).map(|n| w.to.join(if n == 1 { "Iterum".into() } else { format!("Iterum {n}") })).find(|p| !p.exists()).expect("some number is free");
    std::fs::create_dir_all(&base)?;
    let r = fill(m, from, w, &base, free, drive.is_some_and(|d| d.volume.file_system.starts_with("FAT")), ctl, tell);
    if r.is_err() {
        // Only the folder that was made a moment ago.
        let _ = std::fs::remove_dir_all(&base);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn fill(m: &Machine, from: Option<(&Arc<Repo>, &Snapshot)>, w: &Want, base: &Path, free: u64, fat: bool, ctl: &Control, tell: &(dyn Fn(&str, u64, u64) + Sync)) -> Result<Made> {
    let mut out = Made { folder: base.into(), ..Default::default() };
    for (p, name, what) in [(w.setup, "Iterum setup.exe", "The Iterum installer, which works without the internet"), (w.recover, "iterum-recover.exe", "The recovery tool")] {
        ctl.check()?;
        match p {
            Some(p) => {
                tell(what, 0, 0);
                copy(p, &base.join(name))?;
                out.parts.push(format!("{what}."));
            }
            None => out.notes.push(format!("{what} is missing. Get it from {}.", crate::wipe::HOME)),
        }
    }
    let mut n = 0;
    for d in w.drivers {
        ctl.check()?;
        let Some(at) = hardware::store_folder(m, &d.original) else { continue };
        tell("Drivers", n, w.drivers.len() as u64);
        std::fs::create_dir_all(base.join("Drivers"))?;
        let to = base.join("Drivers").join(crate::items::slug(&format!("{} {} {}", d.class, d.original.trim_end_matches(".inf"), d.version)));
        if !to.exists() {
            copy(&at, &to)?;
            n += 1;
        }
    }
    if n > 0 {
        out.parts.push(format!("{} for network and storage.", count(n, "driver", "drivers")));
    } else {
        out.notes.push("There are no network drivers on it. Windows usually has one that works.".into());
    }
    if let (Some((repo, s)), true) = (from, w.load != Load::Without) {
        // The small backup only exists for the export.
        let small = if w.load == Load::Essentials { Some(essentials(repo, s, (free - free / 10).saturating_sub(size(base) + (64 << 20)))?) } else { None };
        let r = (|| {
            let snap = small.as_ref().map_or(s, |x| &x.0);
            std::fs::create_dir_all(base.join("Backup"))?;
            let file = base.join("Backup").join(format!("{}.iterum", crate::items::slug(&s.computer)));
            // One file on FAT32 can hold 4 GB at most.
            archive::export(repo, std::slice::from_ref(snap), &file, fat.then_some((4 << 30) - (1 << 20)), &|a, b| tell("The backup", a, b))?;
            ctl.check()?;
            let back = Repo::open_with_key(Arc::new(Archive::open(&file)?), repo.key().clone())?;
            let v = back.verify(Depth::Full, &AtomicBool::new(false), &|a, b| tell("Reading everything back", a, b))?;
            if !v.is_good() || back.snapshots()?.len() != 1 {
                return Err(Error::new(Code::VerifyFailed, "the backup on the drive could not be read back. The drive may be failing"));
            }
            Ok(())
        })();
        if let Some((x, _)) = &small {
            let _ = repo.trash(&x.hex());
        }
        r?;
        out.left_out = small.map(|x| x.1).unwrap_or_default();
        out.parts.push(if w.load == Load::Full { "Your whole backup.".into() } else { format!("A small backup with the most important things{}.", if out.left_out.is_empty() { String::new() } else { format!(". {} did not fit", count(out.left_out.len() as u64, "thing", "things")) }) });
    }
    tell("Last pages", 0, 0);
    if !w.sheet.is_empty() {
        write(&base.join("Recovery sheet.html"), w.sheet)?;
        out.parts.push("Your recovery sheet, without any password.".into());
    }
    write(&base.join("Start here.html"), &guide(&out, w))?;
    out.bytes = size(base);
    Ok(out)
}
fn write(p: &Path, s: &str) -> Result<()> {
    std::fs::write(p, s)?;
    if std::fs::read_to_string(p)? != s { Err(Error::new(Code::VerifyFailed, "a page on the drive could not be read back")) } else { Ok(()) }
}

/// Where Microsoft offers its own tool. Making a Windows stick with it erases that stick.
pub const WINDOWS: &str = "https://www.microsoft.com/software-download/windows11";
fn guide(o: &Made, w: &Want) -> String {
    let mut steps = vec!["Install Windows, or reset this PC. This drive does not install Windows.".to_string()];
    if o.parts.iter().any(|p| p.contains("driver")) {
        steps.push("No internet? Right-click the Start button, open Device Manager, right-click the network card, choose “Update driver” and point it to the <b>Drivers</b> folder here.".into());
    }
    if w.setup.is_some() {
        steps.push("Open <b>Iterum setup.exe</b>.".into());
    }
    steps.push(if w.load == Load::Without { "In Iterum choose <b>Restore</b> and connect the drive with your backup.".into() } else { "In Iterum choose <b>Restore</b>, then “Open a file”, and pick the file in the <b>Backup</b> folder.".to_string() });
    steps.push("Type your passphrase. It is not on this drive.".into());
    format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Start here</title><style>body{{font:12pt/1.6 'Segoe UI',sans-serif;max-width:42rem;margin:3rem auto;padding:0 1rem;color:#111;background:#fff}}h1{{font-size:28pt;margin:0}}li{{margin:.6rem 0}}</style><h1>Start here</h1><p>This drive brings your PC back with Iterum.</p><ol>{}</ol><h2>On this drive</h2><ul>{}</ul><p>Need a Windows stick? Microsoft makes one at <a href=\"{WINDOWS}\">{WINDOWS}</a>. That <b>erases</b> the stick, so use another one.</p></html>",
        steps.iter().map(|s| format!("<li>{s}</li>")).collect::<String>(),
        o.parts.iter().map(|s| format!("<li>{s}</li>")).collect::<String>()
    )
}

