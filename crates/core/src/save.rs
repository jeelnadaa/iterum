//! Turns the choices of a person into one backup, and describes in it everything a restore needs.

use crate::backup::{self, Control, Exclude, Job, JobRoot, Problem, Progress};
use crate::env::Environment;
use crate::hands::{Hands, text};
use crate::hardware::{self, Hardware};
use crate::items::*;
use crate::machine::{Drive, Machine, below, starts_with};
use crate::places::Moves;
use crate::recipes::Recipe;
use crate::{install, regs, scan, tools};
use iterum_format::{Code, Error, Repo, Result, Snapshot, now};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub const SCHEMA: u32 = 1;

/// The record `manifest` of a snapshot. Unknown fields of newer versions are ignored, never guessed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub schema: u32,
    pub time: i64,
    pub computer: String,
    pub user: String,
    /// The account's number, so permissions can be moved to the new one.
    pub sid: String,
    pub windows: String,
    pub build: u32,
    pub arch: String,
    /// Folders Windows knew, by name.
    pub folders: BTreeMap<String, PathBuf>,
    pub volumes: Vec<Drive>,
    pub hardware: Hardware,
    pub environment: Environment,
    pub items: Vec<Item>,
    /// Item → the places in this snapshot that belong to it: location, and the way below it.
    pub at: HashMap<String, Vec<(String, String)>>,
    pub registry: BTreeMap<String, regs::Tree>,
    /// Item → its installer in this snapshot.
    pub installers: BTreeMap<String, (String, install::Saved)>,
    /// Recipes the person wrote. On another PC they need approval again.
    pub recipes: Vec<Recipe>,
}
impl Manifest {
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    /// A path as the old PC wrote it. In a rescue its drive was looked at from somewhere else.
    pub fn shown(&self, p: &Path) -> String {
        match self.volumes.iter().filter(|d| starts_with(p, &d.mount)).max_by_key(|d| d.mount.as_os_str().len()) {
            Some(d) => format!(r"{}\{}", d.volume.letter, below(p, &d.mount).display()),
            None => p.display().to_string(),
        }
    }
    /// Remembers where something went, under both ways its old path may be written.
    pub fn moved(&self, all: &mut Moves, old: &Path, new: &Path) {
        all.add(&old.to_string_lossy(), new);
        all.add(&self.shown(old), new);
    }
}

/// Drivers and variables as things that can be chosen like all others.
pub fn more_items(m: &Machine, h: &Hardware, e: &Environment) -> Vec<Item> {
    let mut out = vec![];
    let first: Vec<String> = hardware::first_drivers(&h.drivers).into_iter().map(|d| d.published).collect();
    for d in &h.drivers {
        let Some(at) = hardware::store_folder(m, &d.original) else { continue };
        let needed = first.contains(&d.published);
        out.push(Item {
            id: format!("driver:{}:{}", slug(d.original.trim_end_matches(".inf")), tag(&d.version)),
            kind: Kind::Driver,
            tab: Tab::Files,
            name: d.devices.first().cloned().unwrap_or_else(|| d.original.clone()),
            detail: format!("{}, {} {}", d.provider, d.class, d.version),
            publisher: d.provider.clone(),
            version: d.version.clone(),
            location: at.clone(),
            group: if needed { Group::Hard } else { Group::Again },
            selected: !d.devices.is_empty(),
            returns: Return::Auto,
            support: Support::Full,
            adapter: "core.driver".into(),
            family: format!("driver-{}", slug(&d.class)),
            why: vec![if needed { "A new Windows may need it to get online.".into() } else if d.devices.is_empty() { "No connected device uses it.".into() } else { "Used by a device in this PC.".into() }],
            parts: vec![Part { role: "driver".into(), location: format!("loc:driver-{}-{}", slug(&d.original), tag(&d.version)), path: at, ..Default::default() }],
            facts: json!({ "driver": d }),
            ..Default::default()
        });
    }
    let own = e.variables.iter().filter(|v| !v.secret).count();
    let paths = e.path.iter().filter(|p| p.owner != "Windows" && p.state != "duplicate").count();
    if own + paths > 0 {
        out.push(Item {
            id: "windows:variables".into(),
            kind: Kind::Variables,
            tab: Tab::Dev,
            name: "Environment variables and PATH".into(),
            detail: format!("{}, {}", count(own as u64, "variable", "variables"), count(paths as u64, "PATH entry", "PATH entries")),
            group: Group::Hard,
            selected: true,
            returns: Return::Auto,
            support: Support::Full,
            adapter: "core.variables".into(),
            why: vec!["Merged into what a new PC has, never replaced.".into()],
            ..Default::default()
        });
    }
    out
}

/// What the person decided for one backup.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub name: String,
    pub exclude: Exclude,
    pub download_cloud: bool,
    pub reread: bool,
    /// Items whose installer comes along.
    pub installers: HashSet<String>,
}

pub struct Input<'a> {
    pub m: &'a Machine,
    pub hands: &'a dyn Hands,
    pub scan: &'a Scan,
    pub hardware: &'a Hardware,
    pub environment: &'a Environment,
    pub recipes: &'a [Recipe],
    pub choices: &'a Choices,
    /// Records other parts of Iterum add: `vault`, `notes`, `settings`.
    pub records: BTreeMap<String, Vec<u8>>,
    /// Iterum's own folder, for exports on their way into the backup.
    pub data: &'a Path,
    pub shadows: HashMap<PathBuf, PathBuf>,
}

pub struct Outcome {
    pub snapshot: Snapshot,
    pub problems: Vec<Problem>,
    /// Item → what went wrong with it.
    pub items: scan::Saved,
}

/// Exports that only exist while the backup runs. They can be large, so they go again at once.
struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Before anything is read: what will be copied, and how much it is.
pub fn preview(m: &Machine, scan: &Scan, c: &Choices) -> (Vec<JobRoot>, u64, u64) {
    let items = usable(&scan.items);
    let (roots, _) = scan::roots(m, &items, &c.exclude);
    let parts: Vec<&Part> = items.iter().filter(|i| i.selected).flat_map(|i| &i.parts).filter(|p| roots.iter().any(|r| r.location == p.location)).collect();
    (roots, parts.iter().map(|p| p.files).sum(), parts.iter().map(|p| p.bytes).sum())
}

/// A repository that is complete online is only written down, unless the person wants the files too.
fn usable(items: &[Item]) -> Vec<Item> {
    let mut v: Vec<Item> = items.iter().filter(|i| i.group != Group::Junk).cloned().collect();
    for i in v.iter_mut().filter(|i| i.kind == Kind::Project && i.fact("mode") == "reference") {
        i.parts.clear();
    }
    v
}

pub fn run(repo: &Arc<Repo>, x: Input, ctl: &Control, tell: &(dyn Fn(&Progress) + Sync)) -> Result<Outcome> {
    let stage = Staging(x.data.join("staging").join(format!("{:x}", now())));
    let mut early: Vec<Problem> = vec![];
    let mut items = usable(&x.scan.items);
    let say = |t: &str| tell(&Progress { now: t.into(), root: "Preparing".into(), ..Default::default() });
    for i in items.iter_mut().filter(|i| i.selected) {
        ctl.check()?;
        let r = match i.kind {
            Kind::Wsl => {
                say(&i.name);
                export_wsl(x.hands, i, &stage.0)
            }
            Kind::Docker => {
                say(&i.name);
                export_volume(x.hands, i, &stage.0)
            }
            _ => continue,
        };
        if let Err(e) = r {
            early.push(Problem { location: format!("item:{}", i.id), path: i.name.clone(), code: e.code, message: e.message, size: i.bytes });
        }
    }
    let mut installers = BTreeMap::new();
    let mut extra: Vec<JobRoot> = vec![];
    for i in items.iter().filter(|i| i.selected && x.choices.installers.contains(&i.id)) {
        ctl.check()?;
        say(&format!("Installer of {}", i.name));
        match fetch(x.hands, i, &stage.0) {
            Ok((p, s)) => {
                let location = format!("loc:installer-{}", tag(&i.id));
                extra.push(JobRoot { location: location.clone(), name: format!("Installer of {}", i.name), path: p, ..Default::default() });
                installers.insert(i.id.clone(), (location, s));
            }
            Err(e) => early.push(Problem { location: format!("item:{}", i.id), path: format!("Installer of {}", i.name), code: e.code, message: e.message, size: 0 }),
        }
    }
    let (mut roots, at) = scan::roots(x.m, &items, &x.choices.exclude);
    roots.extend(extra);
    // Secrets never go into the ordinary part, not even as a value beside their name.
    let mut environment = x.environment.clone();
    for v in environment.variables.iter_mut().filter(|v| v.secret) {
        v.value.clear();
    }
    let registry = items.iter().filter(|i| i.selected).flat_map(|i| i.facts["registry"].as_array().cloned().unwrap_or_default()).filter_map(|k| Some((k.as_str()?.to_string(), regs::read(x.m, k.as_str()?)?))).collect();
    let manifest = Manifest {
        schema: SCHEMA,
        time: now(),
        computer: x.m.computer.clone(),
        user: x.m.user.clone(),
        sid: x.m.sid.clone(),
        windows: x.m.windows.clone(),
        build: x.m.build,
        arch: x.m.arch.clone(),
        folders: x.m.folders.clone(),
        volumes: x.m.volumes.clone(),
        hardware: x.hardware.clone(),
        environment,
        items,
        at: at.clone(),
        registry,
        installers,
        recipes: x.recipes.to_vec(),
    };
    let mut records = x.records;
    records.insert("manifest".into(), serde_json::to_vec(&manifest)?);
    let (_, files, bytes) = preview(x.m, x.scan, x.choices);
    let job = Job { name: x.choices.name.clone(), roots, records, download_cloud: x.choices.download_cloud, reread: x.choices.reread, total_files: files, total_bytes: bytes, shadows: x.shadows, early };
    let (snapshot, problems) = backup::run(repo, x.m, &job, ctl, tell)?;
    let items = by_item(&manifest, &problems);
    Ok(Outcome { snapshot, problems, items })
}

/// Sorts problems by the item they belong to. Every chosen item is in the answer.
pub fn by_item(x: &Manifest, problems: &[Problem]) -> scan::Saved {
    let mut out: scan::Saved = x.items.iter().filter(|i| i.selected).map(|i| (i.id.clone(), vec![])).collect();
    for p in problems {
        if let Some(v) = p.location.strip_prefix("item:").and_then(|id| out.get_mut(id)) {
            v.push(p.clone());
        }
        for (id, at) in &x.at {
            if at.iter().any(|(l, rel)| *l == p.location && (rel.is_empty() || p.path == *rel || p.path.strip_prefix(rel.as_str()).is_some_and(|r| r.starts_with('/')))) {
                out.entry(id.clone()).or_default().push(p.clone());
            }
        }
    }
    out
}

/// The files of keys that are in this backup inside an ordinary folder, with a hash of what was saved.
pub fn filed(repo: &Repo, s: &Snapshot, items: &[Item]) -> Result<crate::keys::Filed> {
    use crate::machine::{below, starts_with};
    let mut out = crate::keys::Filed::new();
    for k in items.iter().filter_map(crate::keys::of).filter(|k| k.thumb.is_empty()) {
        for p in k.files.iter().map(|f| crate::keys::full(&k.root, f)) {
            for r in &s.roots {
                let at = Path::new(&r.original);
                if !starts_with(&p, at) {
                    continue;
                }
                let rel = if r.single { p.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { below(&p, at).to_string_lossy().replace('\\', "/") };
                if let Some(h) = repo.find(&r.tree, &rel)?.filter(|n| n.is_saved()).and_then(|n| n.hash) {
                    out.insert(crate::walk::key(&p), iterum_format::crypto::hex(&h.0));
                    break;
                }
            }
        }
    }
    Ok(out)
}

// ---- exports ---------------------------------------------------------------------------

fn export_wsl(h: &dyn Hands, i: &mut Item, stage: &Path) -> Result<()> {
    let name = i.fact("distribution").to_string();
    if name.is_empty() || name.starts_with('-') {
        return Err(Error::new(Code::FormatUnsupported, "Windows gave this distribution no usable name"));
    }
    std::fs::create_dir_all(stage)?;
    let to = stage.join(format!("wsl-{}.tar", slug(&name)));
    let r = h.run("wsl.exe", &["--export".into(), name, to.display().to_string()], None, Duration::from_secs(6 * 3600))?;
    if !r.ok() || !to.is_file() {
        return Err(Error::new(Code::ExportUnavailable, format!("Windows could not export it. {}", crate::admin::tail(&r.both()).lines().next().unwrap_or(""))));
    }
    i.parts = vec![exported("wsl", i, &to)];
    Ok(())
}
fn exported(role: &str, i: &Item, at: &Path) -> Part {
    let bytes = std::fs::metadata(at).map(|m| m.len()).unwrap_or(0);
    Part { role: role.into(), location: format!("loc:{role}-{}", tag(&i.id)), path: at.into(), bytes, files: 1, ..Default::default() }
}
fn export_volume(h: &dyn Hands, i: &mut Item, stage: &Path) -> Result<()> {
    let to = stage.join(format!("volume-{}", slug(i.fact("volume"))));
    let v = i.fact("volume").to_string();
    let busy = Docker(h).run(&["ps", "--filter", &format!("volume={v}"), "--format", "{{.Names}}"], 60).map(|r| r.out.split_whitespace().collect::<Vec<_>>().join(", ")).unwrap_or_default();
    volume_out(h, &v, &to)?;
    if !busy.is_empty() {
        i.limits.push(Limit { code: Some(Code::FileInUse), text: format!("{busy} was running and may have been writing to it. For a database, stop the container first and back up again.") });
    }
    i.parts = vec![exported("volume", i, &to)];
    Ok(())
}
/// The volume packed by Linux itself: only that keeps owners and permissions, and a database starts with nothing less.
const PACKED: &str = ".iterum-volume.tar";

struct Docker<'a>(&'a dyn Hands);
impl Docker<'_> {
    fn run(&self, a: &[&str], secs: u64) -> Result<crate::win::Ran> {
        self.0.run("docker", &text(a), None, Duration::from_secs(secs))
    }
    /// A small image with `tar` in it, fetched when there is none.
    fn tools(&self) -> Result<Option<&'static str>> {
        for i in ["busybox", "alpine"] {
            if self.run(&["image", "inspect", "--format", "{{.Os}}", i], 60)?.out.trim() == "linux" {
                return Ok(Some(i));
            }
        }
        Ok(self.run(&["pull", "--quiet", "busybox"], 600)?.ok().then_some("busybox"))
    }
    /// Makes a container that holds the volume, lets `f` work with it and takes it away again.
    fn with(&self, volume: &str, mode: &str, image: &str, command: &[&str], f: impl FnOnce(&str) -> Result<()>) -> Result<()> {
        let mount = format!("{volume}:/iterum{mode}");
        let c = self.run(&[&["create", "-v", &mount, image], command].concat(), 120)?;
        let id = c.out.trim().lines().last().unwrap_or("").to_string();
        if !c.ok() || id.is_empty() {
            return Err(Error::new(Code::ExportUnavailable, "Docker could not open the volume"));
        }
        let r = f(&id);
        let _ = self.run(&["rm", "--force", &id], 60);
        r
    }
    fn step(&self, a: &[&str]) -> Result<()> {
        let r = self.run(a, 6 * 3600)?;
        if r.ok() { Ok(()) } else { Err(Error::new(Code::ExportUnavailable, format!("Docker could not copy the volume. {}", crate::admin::tail(&r.both()).lines().last().unwrap_or("")))) }
    }
}
fn volume_name(v: &str) -> Result<()> {
    let ok = !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) && !v.starts_with(['-', '.']);
    if ok { Ok(()) } else { Err(Error::new(Code::FormatUnsupported, "this volume has no usable name")) }
}
pub fn volume_out(h: &dyn Hands, volume: &str, to: &Path) -> Result<()> {
    volume_name(volume)?;
    std::fs::create_dir_all(to)?;
    let d = Docker(h);
    if let Some(image) = d.tools()? {
        return d.with(volume, ":ro", image, &["tar", "cf", "/volume.tar", "-C", "/iterum", "."], |id| {
            d.step(&["start", "--attach", id])?;
            d.step(&["cp", &format!("{id}:/volume.tar"), &to.join(PACKED).display().to_string()])
        });
    }
    // Without the internet any image will do, as it is never started. Owners and permissions are lost this way.
    let any = d.run(&["image", "ls", "-q"], 60)?.out.lines().next().unwrap_or("").trim().to_string();
    if any.is_empty() {
        return Err(Error::new(Code::ExportUnavailable, "Docker has no image to open the volume with, and could not fetch one"));
    }
    d.with(volume, ":ro", &any, &["true"], |id| d.step(&["cp", &format!("{id}:/iterum/."), &to.display().to_string()]))
}
pub fn volume_in(h: &dyn Hands, volume: &str, from: &Path) -> Result<()> {
    volume_name(volume)?;
    let d = Docker(h);
    let image = d.tools()?.ok_or_else(|| Error::new(Code::NetworkUnavailable, "Docker needs its small “busybox” image for this and could not fetch it"))?;
    let packed = from.join(PACKED);
    if packed.is_file() {
        return d.with(volume, "", image, &["tar", "xf", "/volume.tar", "-C", "/iterum"], |id| {
            d.step(&["cp", &packed.display().to_string(), &format!("{id}:/volume.tar")])?;
            d.step(&["start", "--attach", id])
        });
    }
    d.with(volume, "", image, &["true"], |id| d.step(&["cp", &format!("{}{}.", from.display(), std::path::MAIN_SEPARATOR), &format!("{id}:/iterum")]))
}
fn fetch(h: &dyn Hands, i: &Item, stage: &Path) -> Result<(PathBuf, install::Saved)> {
    // The person attached one.
    let own = PathBuf::from(i.fact("attached"));
    if own.is_file() {
        let s = install::describe(&own, &i.version)?;
        return Ok((own, s));
    }
    if i.source.kind != "winget" {
        return Err(Error::new(Code::OriginUnknown, "Iterum doesn’t know where to download its installer. You can attach it"));
    }
    let have = install::versions(h, &i.source.id).ok();
    let (v, _) = install::pick(i, if tools::tool(i.fact("tool")).is_some() { Policy::SameLine } else { i.policy }, have.as_deref())?;
    let p = install::download(h, &i.source.id, v.as_deref(), &stage.join(format!("installer-{}", tag(&i.id))))?;
    let s = install::describe(&p, v.as_deref().unwrap_or(&i.version))?;
    Ok((p, s))
}
