//! One pass over a drive. File contents are never read here, only names, sizes and dates.

use crate::backup::{Control, rebuildable};
use crate::machine::{Machine, same_path, starts_with};
use crate::{projects, win};
use iterum_format::Result;
use rayon::prelude::*;
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    pub bytes: u64,
    pub files: u64,
    pub newest: i64,
    pub cloud_files: u64,
    pub cloud_bytes: u64,
    pub closed: u64,
    /// Part of `bytes` that tools can make again.
    pub junk: u64,
    pub junk_files: u64,
    /// Files that people make: photos, video and music, then documents.
    pub media: u64,
    pub papers: u64,
}
impl std::ops::AddAssign for Sum {
    fn add_assign(&mut self, o: Self) {
        self.bytes += o.bytes;
        self.files += o.files;
        self.newest = self.newest.max(o.newest);
        self.cloud_files += o.cloud_files;
        self.cloud_bytes += o.cloud_bytes;
        self.closed += o.closed;
        self.junk += o.junk;
        self.junk_files += o.junk_files;
        self.media += o.media;
        self.papers += o.papers;
    }
}

/// A single file that means more than its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Notable {
    pub path: PathBuf,
    pub kind: &'static str,
    pub bytes: u64,
    pub modified: i64,
}

#[derive(Default)]
pub struct Found {
    /// Folders by lower-case path, down to a fixed depth, and every project.
    pub sums: Mutex<HashMap<String, Sum>>,
    pub projects: Mutex<Vec<PathBuf>>,
    pub programs: Mutex<Vec<(PathBuf, u64, i64)>>,
    pub notable: Mutex<Vec<Notable>>,
    /// Rebuildable folders, such as `node_modules`.
    pub junk: Mutex<Vec<(PathBuf, u64)>>,
    pub closed: Mutex<Vec<PathBuf>>,
    /// Python environments. They are built again from their list of packages.
    pub environments: Mutex<Vec<PathBuf>>,
    pub seen: AtomicU64,
}
impl Found {
    pub fn sum(&self, p: &Path) -> Option<Sum> {
        self.sums.lock().unwrap().get(&key(p)).copied()
    }
}
pub fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

const DEPTH: usize = 7;

pub struct Walk<'a> {
    pub m: &'a Machine,
    pub ctl: &'a Control,
    pub skip: Vec<PathBuf>,
    pub found: &'a Found,
    pub tell: &'a (dyn Fn(&Path, u64) + Sync),
}

impl Walk<'_> {
    pub fn run(&self, root: &Path) -> Result<Sum> {
        self.folder(root, 0, false, false, false)
    }

    /// Folders Windows owns. They come back with Windows, so looking inside only costs time.
    pub fn is_windows(&self, p: &Path) -> bool {
        if self.m.folder("windows").is_some_and(|w| same_path(w, p)) {
            return true;
        }
        let top = p.parent().is_some_and(|d| self.m.volumes.iter().any(|v| same_path(&v.mount, d)));
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        top && matches!(n.as_str(), "$recycle.bin" | "system volume information" | "recovery" | "$windows.~bt" | "$windows.~ws" | "$winreagent" | "$sysreset" | "config.msi" | "documents and settings" | "onedrivetemp" | "windows.old")
    }

    fn folder(&self, d: &Path, depth: usize, in_project: bool, in_junk: bool, in_library: bool) -> Result<Sum> {
        self.ctl.check()?;
        if self.skip.iter().any(|s| same_path(s, d)) || self.is_windows(d) {
            return Ok(Sum::default());
        }
        let Ok(entries) = std::fs::read_dir(win::verbatim(d)) else {
            self.found.closed.lock().unwrap().push(d.into());
            return Ok(Sum { closed: 1, ..Default::default() });
        };
        let (mut sum, mut folders, mut names) = (Sum::default(), vec![], vec![]);
        let mut files = vec![];
        for e in entries.flatten() {
            let n = e.file_name();
            let l = n.to_string_lossy().to_lowercase();
            names.push(l.clone());
            // On Windows this comes with the listing and does not open the file.
            let Ok(md) = e.metadata() else { continue };
            let a = md.file_attributes();
            if a & win::REPARSE != 0 && e.file_type().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            if md.is_dir() {
                folders.push((d.join(&n), l));
            } else {
                let t = win::unix(md.last_write_time());
                let (media, papers) = personal(&l);
                sum += Sum { bytes: md.len(), files: 1, newest: t, media, papers, ..Default::default() };
                if a & win::ENCRYPTED != 0 {
                    self.found.notable.lock().unwrap().push(Notable { path: d.join(&n), kind: "efs", bytes: md.len(), modified: t });
                }
                if win::is_cloud_only(a) {
                    sum += Sum { cloud_files: 1, cloud_bytes: md.len(), ..Default::default() };
                }
                files.push((d.join(&n), l, md.len(), t));
            }
        }
        let n = self.found.seen.fetch_add(sum.files, Relaxed) + sum.files;
        if depth <= 4 {
            (self.tell)(d, n);
        }
        let venv = names.iter().any(|n| n == "pyvenv.cfg");
        // Tools mark their caches with this file so that backups can leave them out.
        let env = !in_junk && (venv || names.iter().any(|n| n == "cachedir.tag"));
        // `.venv` counts as rebuildable before it is opened, but what is in it has to be known for that.
        if venv && !in_library {
            self.found.environments.lock().unwrap().push(d.into());
        }
        let quiet = in_junk || in_library || env || (depth > 0 && is_library(d, &names));
        let project = !in_project && !quiet && depth > 0 && self.may_be_project(d) && (names.iter().any(|n| n == ".git") || projects::marks_project(&names));
        if project {
            self.found.projects.lock().unwrap().push(d.into());
        }
        if !quiet {
            for (p, l, len, t) in files {
                if let Some(kind) = notable(&l, len) {
                    self.found.notable.lock().unwrap().push(Notable { path: p.clone(), kind, bytes: len, modified: t });
                }
                if !in_project && !project && (l.ends_with(".exe") || l.ends_with(".msi") || l.ends_with(".msix")) {
                    self.found.programs.lock().unwrap().push((p, len, t));
                }
            }
        }
        let inside: Vec<Result<Sum>> = folders
            .into_par_iter()
            .map(|(p, l)| {
                let junk = !in_junk && !env && rebuildable(&l, &names);
                let mut s = self.folder(&p, depth + 1, in_project || project, in_junk || junk || env, quiet)?;
                if junk {
                    (s.junk, s.junk_files) = (s.bytes, s.files);
                    self.found.junk.lock().unwrap().push((p, s.bytes));
                }
                Ok(s)
            })
            .collect();
        for s in inside {
            sum += s?;
        }
        if env {
            (sum.junk, sum.junk_files) = (sum.bytes, sum.files);
        }
        if depth <= DEPTH || project || env {
            self.found.sums.lock().unwrap().insert(key(d), sum);
        }
        Ok(sum)
    }

    /// Program folders contain package files too, but nobody edits projects there.
    fn may_be_project(&self, d: &Path) -> bool {
        const NOT: [&str; 6] = ["program_files", "program_files_x86", "program_data", "roaming_app_data", "local_app_data", "local_low"];
        if NOT.iter().any(|n| self.m.folder(n).is_some_and(|f| starts_with(d, f))) {
            return false;
        }
        // Tool folders in the profile, such as `.cargo\registry`, `.vscode\extensions` or `scoop\apps`.
        let home = self.m.profile();
        let first = if starts_with(d, &home) { crate::machine::below(d, &home).components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()) } else { None };
        !first.is_some_and(|f| f.starts_with('.') || matches!(f.as_str(), "scoop" | "go" | "node_modules" | "anaconda3" | "miniconda3"))
    }
}

/// Folders that belong to a tool. What lies in them is that tool's own: test keys, example
/// projects and helper programs that nobody has to save one by one.
fn is_library(d: &Path, names: &[String]) -> bool {
    let has = |n: &str| names.iter().any(|x| x == n);
    let n = d.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    matches!(n.as_str(), "site-packages" | "dist-packages" | "node_modules" | ".pnpm-store" | "__pycache__" | ".git" | ".cache" | ".cargo" | ".rustup" | ".gradle" | ".m2" | ".nuget" | "temp" | "steamapps" | "windowsapps" | "vcpkg_installed" | "certdata")
        || (has("python.exe") && has("lib"))
        || has("conda-meta")
        || has("msys2_shell.cmd")
        || has("cygwin.bat")
        || (has("platform-tools") && (has("build-tools") || has("platforms") || has("licenses")))
        || (has("bin") && has("lib") && (has("share") || has("libexec")))
        || (has("engine") && has("samples") && has("templates"))
}

fn personal(l: &str) -> (u64, u64) {
    let ext = l.rsplit_once('.').map_or("", |x| x.1);
    match ext {
        "jpg" | "jpeg" | "heic" | "png" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "mp4" | "mov" | "mkv" | "avi" | "mp3" | "flac" | "wav" | "m4a" | "psd" | "aep" | "prproj" | "blend" | "kra" => (1, 0),
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "pdf" | "txt" | "md" | "csv" | "rtf" | "tex" | "epub" | "one" | "vsdx" | "dwg" | "step" | "stl" | "f3d" => (0, 1),
        _ => (0, 0),
    }
}

fn notable(l: &str, len: u64) -> Option<&'static str> {
    let ext = l.rsplit_once('.').map_or("", |x| x.1);
    Some(match ext {
        "kdbx" | "kdb" => "passwords",
        "pst" => "mail",
        "vhdx" | "vhd" | "vmdk" | "vdi" | "qcow2" if len > 1 << 20 => "disk",
        "ppk" | "pem" | "pfx" | "p12" | "keystore" | "jks" => "key",
        "ovpn" => "vpn",
        "lic" if len < 1 << 20 => "licence",
        "lrcat" => "catalogue",
        "gguf" | "safetensors" if len > 100 << 20 => "model",
        _ if l == "manifest.plist" || l == "manifest.mbdb" => "phone",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_walk_counts_everything_once_and_stays_out_of_links() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let docs = m.folder("documents").unwrap();
        fs::create_dir_all(docs.join("app/node_modules/x")).unwrap();
        fs::write(docs.join("app/package.json"), "{}").unwrap();
        fs::write(docs.join("app/node_modules/x/tool.exe"), [0; 1000]).unwrap();
        fs::write(docs.join("v.kdbx"), "x").unwrap();
        fs::write(docs.join("run.exe"), "MZ").unwrap();
        junction::create(m.profile(), docs.join("loop")).unwrap();
        fs::write(m.folder("windows").unwrap().join("big"), [0; 5000]).unwrap();
        let f = Found::default();
        let w = Walk { m: &m, ctl: &Control::default(), skip: vec![], found: &f, tell: &|_, _| {} };
        let s = w.run(&d.path().join("C")).unwrap();
        assert_eq!((s.files, s.bytes, s.junk), (4, 1005, 1000));
        assert_eq!(*f.projects.lock().unwrap(), [docs.join("app")]);
        assert_eq!(f.programs.lock().unwrap().len(), 1, "programs inside packages are not somebody's app");
        assert_eq!(f.notable.lock().unwrap()[0].kind, "passwords");
        assert_eq!(f.sum(docs).unwrap().files, 4);
    }
}
