//! Finds everything and says what would be lost. Runs on this PC, on an old Windows folder
//! (rescue) and on made-up PCs through the same code.

use crate::apps::{self, Input};
use crate::backup::Control;
use crate::items::*;
use crate::machine::{Machine, below, same_path, starts_with};
use crate::recipes::{self, Recipe};
use crate::walk::{Found, Sum, Walk};
use crate::{extras, keys, prefs, projects, tools, win};
use iterum_format::{Code, Result, now};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Drive identity → what the person said about it.
    pub drives: Vec<DriveChoice>,
    /// Folders to leave alone, and never to name.
    pub private: Vec<PathBuf>,
    pub use_history: bool,
    /// Ask WinGet and the Store. Off for rescue and for tests.
    pub packages: bool,
    pub own_recipes: Vec<Recipe>,
    /// Item id → kept or left out, from earlier decisions.
    pub choices: HashMap<String, bool>,
}

/// What the window shows while a scan runs.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Tick {
    pub stage: String,
    pub files: u64,
    pub now: String,
    pub items: usize,
}

pub fn choice<'a>(o: &'a Options, v: &win::Volume) -> Option<&'a DriveChoice> {
    let id = v.identity();
    o.drives.iter().find(|d| if d.identity.is_empty() || id.is_empty() { d.letter == v.letter } else { d.identity == id })
}

pub fn run(m: &Machine, o: &Options, ctl: &Control, tell: &(dyn Fn(Tick) + Sync)) -> Result<Scan> {
    let start = Instant::now();
    let say = |stage: &str, files: u64, now: &str, items: usize| tell(Tick { stage: stage.into(), files, now: now.into(), items });
    let f = Found::default();
    let mut areas = vec![];
    let mut notes = extras::notices(m);

    say("Reading the list of installed apps", 0, "", 0);
    // WinGet is slow to answer, so it is asked while the drives are read.
    let (packages, walked, slow) = std::thread::scope(|s| {
        let slow = s.spawn(|| (prefs::features(m), extras::tasks(m), prefs::wifi(m)));
        let w = s.spawn(|| if o.packages && m.live { apps::winget_list() } else { vec![] });
        let mut walked: Vec<(PathBuf, Sum)> = vec![];
        let mut r = Ok(());
        for v in &m.volumes {
            let c = choice(o, &v.volume);
            if c.is_some_and(|c| c.care == Care::Ignore) || matches!(v.volume.kind.as_str(), "network" | "optical") {
                continue;
            }
            if v.volume.bitlocker == "locked" {
                areas.push(Area { path: v.mount.clone(), drive: v.volume.letter.clone(), closed: 1, known_as: "locked".into(), ..Default::default() });
                notes.push(Limit { code: Some(Code::VolumeLocked), text: format!("{} is locked. Unlock it in Windows, then scan again.", v.volume.letter) });
                continue;
            }
            let w = Walk { m, ctl, skip: o.private.clone(), found: &f, tell: &|p, n| say("Reading your drives", n, &p.display().to_string(), 0) };
            match w.run(&v.mount) {
                Ok(s) => walked.push((v.mount.clone(), s)),
                Err(e) => {
                    r = Err(e);
                    break;
                }
            }
        }
        let p = w.join().unwrap_or_default();
        r.map(|_| (p, walked, slow.join().unwrap_or_default()))
    })?;
    if o.packages && m.live && packages.is_empty() {
        notes.push(Limit { code: Some(Code::ExportUnavailable), text: "WinGet didn’t answer, so Iterum knows fewer download sources than usual.".into() });
    }

    say("Matching apps to their sources", 0, "", 0);
    let signals = apps::signals(m, o.use_history);
    let no_history = o.use_history && !signals.history;
    let x = Input { packages, signals, own: &o.own_recipes };
    let mut items = apps::installed(m, &x);
    say("Matching Store apps", 0, "", items.len());
    for s in apps::store(m, &x) {
        if !items.iter().any(|i| i.name.eq_ignore_ascii_case(&s.name) && i.source.id == s.source.id) {
            items.push(s);
        }
    }
    items.extend(apps::scoop(m, x.own));
    let rest = apps::mark_choco(&mut items, &apps::chocolatey(m));
    items.extend(apps::only_choco(m, x.own, rest));
    let from = apps::managers(m, &items);
    items.extend(from);

    say("Looking at projects", 0, "", items.len());
    let mut dirs = f.projects.lock().unwrap().clone();
    dirs.sort();
    let mut found: Vec<Item> = {
        use rayon::prelude::*;
        dirs.par_iter()
            .filter(|_| !ctl.is_stopped())
            .map(|d| {
                let s = f.sum(d).unwrap_or_default();
                projects::item(m, d, s.bytes - s.junk.min(s.bytes), s.files - s.junk_files.min(s.files), s.newest)
            })
            .collect()
    };
    ctl.check()?;
    let envs = f.environments.lock().unwrap().clone();
    let loose = tools::environments(m, &envs, &mut found);

    say("Looking for developer tools", 0, "", items.len());
    let dev = tools::find(m, &found, &mut items);

    say("Looking for browsers, saves and notes", 0, "", items.len());
    let running = if m.live { win::running() } else { vec![] };
    let web = extras::browsers(m, &f);
    // A browser is one item for each profile, so the plain app entry only adds how to remove it.
    items.retain(|a| {
        let hit: Vec<&Item> = web.iter().filter(|b| b.source.id.eq_ignore_ascii_case(&a.source.id) || a.name.to_lowercase().starts_with(&b.family.replace("browser-", "").replace("chrome", "google chrome").replace("edge", "microsoft edge").replace("firefox", "mozilla firefox"))).collect();
        hit.is_empty()
    });
    items.extend(web);
    items.extend(dev);
    items.extend(loose);

    let known: Vec<PathBuf> = items.iter().map(|i| i.location.clone()).filter(|p| p.components().count() > 1).collect();
    say("Looking for apps without an installer", 0, "", items.len());
    let mine = apps::standalone(m, &f, &known, &dirs, &x);
    items.extend(mine);
    say("Looking for things people forget", 0, "", items.len());
    items.extend(found);
    items.extend(extras::saves(m, &f));
    items.extend(extras::notes(m, &f));
    items.extend(extras::notable(m, &f));
    let (own, note) = keys::find(m, &f, &dirs);
    items.extend(own);
    notes.extend(note);
    items.extend(extras::wsl(m));
    let (volumes, note) = extras::docker(m, &running);
    items.extend(volumes);
    notes.extend(note);
    items.extend(extras::fonts(m, &f));
    items.extend(slow.1);
    items.extend(prefs::items(m, &slow.0));
    items.extend(slow.2);
    for i in items.iter_mut() {
        let e = tools::extensions(m, &i.adapter);
        if !e.is_empty() {
            let n = count(e.len() as u64, "extension", "extensions");
            i.detail = format!("{}, {n}", i.detail);
            i.why.push(format!("{n}."));
            i.facts["extensions"] = json!(e);
        }
    }

    say("Looking at your folders", 0, "", items.len());
    items.extend(folders(m, &f, &items));
    items.extend(junk(m, &f));
    let efs: Vec<_> = f.notable.lock().unwrap().iter().filter(|n| n.kind == "efs").cloned().collect();
    let mut encrypted: BTreeMap<String, u64> = BTreeMap::new();
    for n in &efs {
        if let Some(d) = m.drive_of(&n.path) {
            *encrypted.entry(d.volume.letter.clone()).or_default() += 1;
        }
    }
    if !efs.is_empty() {
        notes.push(Limit { code: Some(Code::DeviceEncrypted), text: format!("{} files are encrypted by Windows for this account only. A backup can read them now. After a reset, the files themselves can’t be opened without their key.", efs.len()) });
    }

    // Only one item for each id. Ids come from places, so a twin is the same thing found twice.
    let mut seen = HashSet::new();
    items.retain(|i| seen.insert(i.id.clone()));
    finish(m, o, &f, &mut items);
    areas.extend(areas_of(m, &f, &walked, &items));
    if !f.closed.lock().unwrap().is_empty() {
        let n = f.closed.lock().unwrap().iter().filter(|p| !in_programs(m, p)).count();
        if n > 0 {
            notes.push(Limit { code: Some(Code::AccessDenied), text: format!("{n} {} could not be opened. A scan as administrator can read them.", if n == 1 { "folder" } else { "folders" }) });
        }
    }
    if no_history {
        notes.push(Limit { code: Some(Code::NeverSeen), text: "Windows keeps no record of recent use here, so suggestions are less certain.".into() });
    }
    Ok(Scan { time: now(), seconds: start.elapsed().as_secs_f64(), items, areas, volumes: m.volumes.iter().map(|v| v.volume.clone()).collect(), notes, encrypted, no_history })
}

fn in_programs(m: &Machine, p: &Path) -> bool {
    ["windows", "program_files", "program_files_x86", "program_data"].iter().any(|n| m.folder(n).is_some_and(|f| starts_with(p, f)))
}

/// Sizes of parts, drive choices, earlier decisions and the order of the list.
fn finish(m: &Machine, o: &Options, f: &Found, items: &mut Vec<Item>) {
    use rayon::prelude::*;
    items.par_iter_mut().for_each(|i| {
        // Caches and programs around the chosen files would make the backup look larger than it is.
        let named = i.kind == Kind::Browser || i.adapter == "core.other-settings";
        for p in i.parts.iter_mut().filter(|p| p.bytes == 0 || named || !p.include.is_empty()) {
            let s = if p.include.is_empty() && !named { f.sum(&p.path).unwrap_or_else(|| extras::measure(&p.path)) } else { some(&p.path, &p.include, &p.exclude) };
            (p.bytes, p.files) = (s.bytes, s.files);
        }
        if named {
            (i.bytes, i.files) = (i.parts.iter().map(|p| p.bytes).sum(), i.parts.iter().map(|p| p.files).sum());
        }
    });
    for i in items.iter_mut() {
        if let Some(d) = m.drive_of(&i.location) {
            let c = choice(o, &d.volume);
            // Files on a drive that stays are remembered, not copied.
            if c.is_some_and(|c| c.care == Care::Remember) && matches!(i.kind, Kind::Folder | Kind::Project | Kind::File | Kind::Saves) {
                i.facts["remember"] = json!(true);
                i.why.insert(0, format!("{} is staying, so only its place is saved.", d.volume.letter));
            }
        }
        if let Some(c) = o.choices.get(&i.id) {
            i.selected = *c;
        }
        if i.why.is_empty() {
            i.why.push("Installed on this PC.".into());
        }
    }
    let rank = |i: &Item| match i.group {
        Group::Only => 0,
        Group::Hard => 1,
        Group::Unsure => 2,
        Group::Again => 3,
        Group::Junk => 4,
    };
    items.sort_by(|a, b| rank(a).cmp(&rank(b)).then(b.last_used.unwrap_or(0).cmp(&a.last_used.unwrap_or(0))).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// Size of only the wanted files below a folder.
pub fn some(root: &Path, include: &[String], exclude: &[String]) -> Sum {
    fn go(d: &Path, rel: &str, inc: &[String], exc: &[String], s: &mut Sum) {
        for e in std::fs::read_dir(win::verbatim(d)).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() { n } else { format!("{rel}/{n}") };
            let Ok(t) = e.file_type() else { continue };
            let wanted = inc.is_empty() || crate::backup::wanted(inc, &r, t.is_dir());
            if t.is_symlink() || !wanted || (!exc.is_empty() && crate::backup::wanted(exc, &r, false)) {
                continue;
            }
            if t.is_dir() {
                go(&e.path(), &r, inc, exc, s);
            } else if let Ok(m) = e.metadata() {
                *s += Sum { bytes: m.len(), files: 1, ..Default::default() };
            }
        }
    }
    let mut s = Sum::default();
    if root.is_file() {
        return extras::measure(root);
    }
    go(root, "", include, exclude, &mut s);
    s
}

const PERSONAL: [(&str, &str); 7] = [("desktop", "Desktop"), ("documents", "Documents"), ("pictures", "Pictures"), ("music", "Music"), ("videos", "Videos"), ("downloads", "Downloads"), ("saved_games", "Saved Games")];

fn folder_item(m: &Machine, at: &Path, name: &str, s: Sum) -> Item {
    let known = m.known_for(at).filter(|(_, r)| r.as_os_str().is_empty()).map(|(n, _)| n.to_string());
    let loc = known.as_ref().filter(|n| PERSONAL.iter().any(|p| p.0 == **n)).map_or_else(|| format!("loc:{}-{}", slug(name), tag(&at.to_string_lossy())), |n| format!("loc:{n}"));
    Item {
        id: format!("folder:{}", loc.trim_start_matches("loc:")),
        kind: Kind::Folder,
        tab: Tab::Files,
        name: name.into(),
        detail: at.display().to_string(),
        location: at.into(),
        drive: m.drive_of(at).map(|d| d.volume.letter.clone()).unwrap_or_default(),
        bytes: s.bytes - s.junk.min(s.bytes),
        files: s.files - s.junk_files.min(s.files),
        last_used: (s.newest > 0).then_some(s.newest),
        group: Group::Only,
        selected: true,
        returns: Return::Auto,
        support: Support::Full,
        adapter: "core.folder".into(),
        parts: vec![Part { role: "files".into(), location: loc, known: m.known_for(at).map(|(n, r)| (n.into(), r)), path: at.into(), bytes: s.bytes - s.junk.min(s.bytes), files: s.files - s.junk_files.min(s.files), ..Default::default() }],
        ..Default::default()
    }
}
/// Something the person pointed at. It is always taken along.
pub fn by_hand(m: &Machine, at: &Path) -> Result<Item> {
    let name = at.file_name().ok_or_else(|| iterum_format::Error::new(Code::PolicyBlocked, "choose a folder on the drive, not the whole drive"))?.to_string_lossy().into_owned();
    if in_programs(m, at) && !at.starts_with(m.folder("program_data").unwrap_or(Path::new("\0"))) {
        return Err(iterum_format::Error::new(Code::PolicyBlocked, "Windows and installed programs can’t be copied like files. Iterum installs them again instead"));
    }
    if !at.exists() {
        return Err(iterum_format::Error::new(Code::NeverSeen, "that is no longer there"));
    }
    let mut i = folder_item(m, at, &name, extras::measure(at));
    if at.is_file() {
        i.kind = Kind::File;
    }
    i.why.push("You added it yourself.".into());
    i.facts = json!({ "by_hand": true });
    Ok(i)
}
/// The person's folders, then every folder that nothing else explains.
fn folders(m: &Machine, f: &Found, items: &[Item]) -> Vec<Item> {
    let mut out = vec![];
    let sum = |p: &Path| f.sum(p).unwrap_or_default();
    for (k, title) in PERSONAL {
        let Some(p) = m.folder(k) else { continue };
        let s = sum(p);
        if s.files == 0 || k == "saved_games" {
            continue; // Saved games are listed one by one.
        }
        let mut i = folder_item(m, p, title, s);
        i.why.push(match (s.media, s.papers) {
            (a, b) if a > b && a > 0 => count(a, "photo, video or song.", "photos, videos and songs."),
            (_, b) if b > 0 => count(b, "document.", "documents."),
            _ => count(s.files, "file.", "files."),
        });
        if k == "downloads" {
            // Mostly fetched from somewhere, but sometimes the only copy. That is for the person to say.
            (i.group, i.selected, i.tab) = (Group::Unsure, false, Tab::Unsure);
            i.why.push("Most downloads can be fetched again. Some can’t.".into());
        }
        if s.cloud_files > 0 {
            i.limit(Code::ExcludedByUser, format!("{} only online. They are not downloaded unless you say so.", count(s.cloud_files, "file is", "files are")));
            i.facts = json!({ "cloud_files": s.cloud_files, "cloud_bytes": s.cloud_bytes });
        }
        out.push(i);
    }
    let taken = |p: &Path| items.iter().any(|i| !i.location.as_os_str().is_empty() && (starts_with(p, &i.location) || i.parts.iter().any(|q| q.include.is_empty() && same_path(&q.path, p))));
    let is_known = |p: &Path| m.folders.iter().any(|(_, k)| starts_with(k, p) || same_path(k, p));
    let mut look = |d: PathBuf, home: bool| {
        let n = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let l = n.to_lowercase();
        if is_known(&d) || taken(&d) || (home && (l.starts_with('.') || l == "appdata" || l == "scoop" || l == "go" || l == "contacts" || l == "favorites" || l == "links" || l == "searches")) {
            return;
        }
        if matches!(l.as_str(), "perflogs" | "msocache" | "intel" | "amd" | "nvidia" | "drivers" | "inetpub") || l.starts_with('$') {
            return;
        }
        let s = sum(&d);
        if s.files == 0 {
            return;
        }
        // What is inside and listed on its own does not need the folder around it.
        let inner: Vec<&Item> = items.iter().filter(|i| i.kind != Kind::Folder && starts_with(&i.location, &d)).collect();
        let tops: Vec<&PathBuf> = inner.iter().map(|i| &i.location).filter(|l| !inner.iter().any(|o| starts_with(l, &o.location) && !same_path(l, &o.location))).collect();
        let (mut s, mut cut) = (s, HashSet::new());
        for t in tops {
            if cut.insert(crate::walk::key(t)) {
                let x = f.sum(t).unwrap_or_else(|| extras::measure(t));
                s.files = s.files.saturating_sub(x.files);
                s.bytes = s.bytes.saturating_sub(x.bytes);
                s.junk = s.junk.saturating_sub(x.junk);
                s.junk_files = s.junk_files.saturating_sub(x.junk_files);
                s.media = s.media.saturating_sub(x.media);
                s.papers = s.papers.saturating_sub(x.papers);
            }
        }
        if s.files == 0 {
            return;
        }
        let holds = !inner.is_empty();
        let mut i = folder_item(m, &d, &if holds { format!("Other files in {n}") } else { n.clone() }, s);
        i.parts[0].exclude = inner.iter().map(|i| format!("{}/**", below(&i.location, &d).to_string_lossy().replace('\\', "/"))).collect();
        i.parts[0].exclude.sort();
        i.parts[0].exclude.dedup();
        let real = s.media + s.papers;
        if real * 4 >= s.files || d.join(".git").exists() {
            i.why.push(if s.media >= s.papers { count(s.media, "photo, video or song.", "photos, videos and songs.") } else { count(s.papers, "document.", "documents.") });
        } else if holds {
            i.why.push(format!("{} beside the things that are listed on their own.", count(s.files, "file", "files")));
        } else {
            (i.group, i.selected, i.tab) = (Group::Unsure, false, Tab::Unsure);
            i.why.push(if home { "A folder in your profile that nothing explains.".into() } else { format!("A folder at the root of {} that nothing explains.", i.drive) });
        }
        out.push(i);
    };
    for v in &m.volumes {
        for e in std::fs::read_dir(&v.mount).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            look(e.path(), false);
        }
    }
    for e in std::fs::read_dir(m.profile()).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        look(e.path(), true);
    }
    // Loose files at the top of the profile and of drives.
    for at in m.volumes.iter().map(|v| v.mount.clone()).chain([m.profile()]) {
        let files: Vec<(String, u64)> = std::fs::read_dir(&at)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let md = e.metadata().ok()?;
                let n = e.file_name().to_string_lossy().into_owned();
                let l = n.to_lowercase();
                use std::os::windows::fs::MetadataExt;
                let system = md.file_attributes() & (win::SYSTEM | win::HIDDEN) != 0 || l.starts_with("ntuser") || l.ends_with(".sys") || l.starts_with('.') || l == "bootmgr" || l == "desktop.ini";
                (md.is_file() && !system && !taken(&e.path())).then_some((n, md.len()))
            })
            .collect();
        if !files.is_empty() {
            let s = Sum { bytes: files.iter().map(|f| f.1).sum(), files: files.len() as u64, ..Default::default() };
            let mut i = folder_item(m, &at, &format!("Loose files in {}", at.display()), s);
            i.id = format!("loose:{}", tag(&at.to_string_lossy()));
            i.parts[0].location = format!("loc:loose-{}", tag(&at.to_string_lossy()));
            i.parts[0].include = files.iter().map(|f| f.0.replace('*', "?")).take(500).collect();
            i.why.push(format!("{} and not in any folder.", files.iter().take(3).map(|f| f.0.as_str()).collect::<Vec<_>>().join(", ")));
            out.push(i);
        }
    }
    out.extend(other_settings(m, f, items));
    out
}

/// Settings of programs without a recipe. They are copied as a whole and labelled as untested.
fn other_settings(m: &Machine, f: &Found, items: &[Item]) -> Option<Item> {
    let root = m.folder("roaming_app_data")?.to_path_buf();
    // Protected by Windows, already covered by their own items, or made again by themselves.
    let skip = ["microsoft", "mozilla", "npm", "npm-cache", "nvm", "fnm", "uv", "python", "gnupg", "discord", "slack", "spotify", "zoom", "telegram desktop", "signal", "code cache", "nvidia", "opera software", "iterum", "local", "locallow", "crashdumps", "adobe", "nuget", "pip"];
    let (mut names, mut s) = (vec![], Sum::default());
    for e in std::fs::read_dir(&root).ok()?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        let (p, n) = (e.path(), e.file_name().to_string_lossy().into_owned());
        if skip.contains(&n.to_lowercase().as_str()) || items.iter().flat_map(|i| &i.parts).any(|q| starts_with(&q.path, &p) || same_path(&q.path, &p)) {
            continue;
        }
        let x = f.sum(&p).unwrap_or_default();
        // Something this large is a cache or a library, not settings.
        if x.files > 0 && x.bytes < 200 << 20 {
            s += x;
            names.push(n);
        }
    }
    if names.is_empty() {
        return None;
    }
    let mut i = folder_item(m, &root, "Settings of other programs", s);
    i.id = "folder:other-settings".into();
    i.name = format!("Settings of {}", count(names.len() as u64, "other program", "other programs"));
    i.group = Group::Hard;
    i.returns = Return::Untested;
    i.support = Support::Basic;
    i.adapter = "core.other-settings".into();
    i.parts[0].location = "loc:other-settings".into();
    i.parts[0].include = names.iter().map(|n| format!("{n}/**")).collect();
    i.parts[0].exclude = ["**/Cache/**", "**/Code Cache/**", "**/GPUCache/**", "**/Cache_Data/**", "**/logs/**", "**/Crashpad/**", "**/DawnCache/**", "**/Service Worker/CacheStorage/**", "**/Cookies", "**/Login Data", "**/Local State"].map(Into::into).into();
    i.why.push(format!("{} and more.", names.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
    i.limits.push(Limit { code: None, text: "Iterum has no recipe for these, so they are copied without knowing whether they work on another PC.".into() });
    Some(i)
}

/// `node_modules` and the like, one line for each kind.
fn junk(m: &Machine, f: &Found) -> Vec<Item> {
    let mut kinds: BTreeMap<String, (u64, u64, PathBuf)> = BTreeMap::new();
    for (p, b) in f.junk.lock().unwrap().iter() {
        let e = kinds.entry(p.file_name().unwrap_or_default().to_string_lossy().to_lowercase()).or_insert((0, 0, p.clone()));
        (e.0, e.1) = (e.0 + 1, e.1 + b);
    }
    kinds
        .into_iter()
        .filter(|(_, (_, b, _))| *b > 1 << 20)
        .map(|(n, (c, b, p))| Item {
            id: format!("junk:{}", slug(&n)),
            kind: Kind::Leftover,
            name: format!("{n}, {}", count(c, "folder", "folders")),
            detail: p.parent().map(|p| p.display().to_string()).unwrap_or_default(),
            drive: m.drive_of(&p).map(|d| d.volume.letter.clone()).unwrap_or_default(),
            bytes: b,
            group: Group::Junk,
            returns: Return::Auto,
            support: Support::Full,
            adapter: "core.rebuild".into(),
            why: vec!["Its tool makes it again from the project.".into()],
            ..Default::default()
        })
        .collect()
}

fn areas_of(m: &Machine, f: &Found, walked: &[(PathBuf, Sum)], items: &[Item]) -> Vec<Area> {
    let mut out = vec![];
    let ids = |p: &Path| items.iter().filter(|i| !i.location.as_os_str().is_empty() && (starts_with(&i.location, p) || starts_with(p, &i.location))).map(|i| i.id.clone()).collect::<Vec<_>>();
    let area = |p: &Path, s: Sum, known: &str| Area { path: p.into(), drive: m.drive_of(p).map(|d| d.volume.letter.clone()).unwrap_or_default(), bytes: s.bytes, files: s.files, newest: s.newest, cloud_files: s.cloud_files, cloud_bytes: s.cloud_bytes, closed: s.closed, junk_bytes: s.junk, known_as: known.into(), items: ids(p) };
    for (mount, total) in walked {
        let mut rest = *total;
        for e in std::fs::read_dir(mount).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let p = e.path();
            if m.folder("profile").is_some_and(|h| starts_with(h, &p)) {
                // The profile is looked at folder by folder, and other accounts beside it.
                let home = m.profile();
                for c in std::fs::read_dir(&home).into_iter().flatten().flatten().filter(|c| c.file_type().is_ok_and(|t| t.is_dir())) {
                    let s = f.sum(&c.path()).unwrap_or_default();
                    rest.bytes = rest.bytes.saturating_sub(s.bytes);
                    let app = c.file_name().eq_ignore_ascii_case("AppData") || c.file_name().to_string_lossy().starts_with('.');
                    if s.files > 0 {
                        out.push(area(&c.path(), s, if app { "app_data" } else { "" }));
                    }
                }
                for u in std::fs::read_dir(&p).into_iter().flatten().flatten().filter(|u| !same_path(&u.path(), &home) && u.file_type().is_ok_and(|t| t.is_dir())) {
                    let n = u.file_name().to_string_lossy().to_lowercase();
                    let s = f.sum(&u.path()).unwrap_or_default();
                    rest.bytes = rest.bytes.saturating_sub(s.bytes);
                    if s.files + s.closed > 0 {
                        out.push(area(&u.path(), s, if matches!(n.as_str(), "public") { "" } else if n.starts_with("default") { "windows" } else { "other_user" }));
                    }
                }
                continue;
            }
            let s = f.sum(&p).unwrap_or_default();
            rest.bytes = rest.bytes.saturating_sub(s.bytes);
            let known = if same_path(&p, m.folder("windows").unwrap_or(Path::new(""))) {
                "windows"
            } else if in_programs(m, &p) {
                "programs"
            } else {
                ""
            };
            if s.files + s.closed > 0 {
                out.push(area(&p, s, known));
            }
        }
        if let Some(v) = m.volumes.iter().find(|v| v.mount == *mount).filter(|v| v.volume.is_windows && m.live) {
            // What was not read on purpose: Windows itself, its page file and its repair folders.
            let used = v.volume.total.saturating_sub(v.volume.free);
            out.push(Area { path: m.folder("windows").map(Into::into).unwrap_or_default(), drive: v.volume.letter.clone(), bytes: used.saturating_sub(total.bytes), known_as: "windows".into(), ..Default::default() });
        }
    }
    out
}

// ---- coverage --------------------------------------------------------------------------

/// One line of “What you would lose if you wiped now”.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub drive: String,
    pub bytes: u64,
    pub state: Coverage,
    pub code: Option<Code>,
    pub reason: String,
    /// Accepted by the person. It leaves the blocker list but stays in the report.
    pub accepted: bool,
    /// It would be gone after a wipe.
    pub lost: bool,
    /// A private key. It is saved through the vault.
    pub key: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub rows: Vec<Row>,
    pub lost: Vec<Row>,
    pub counts: BTreeMap<String, u64>,
}

/// What a finished backup holds: item id → problems of its parts.
pub type Saved = HashMap<String, Vec<crate::backup::Problem>>;

/// Puts every item and every unexplained area into exactly one group.
pub fn coverage(scan: &Scan, saved: &Saved, kept: &HashMap<String, keys::State>, erased: &dyn Fn(&str) -> bool, accepted: &HashSet<String>) -> Report {
    let mut r = Report::default();
    let by_id: HashMap<&str, &Item> = scan.items.iter().map(|i| (i.id.as_str(), i)).collect();
    for i in &scan.items {
        let bad = saved.get(&i.id);
        let mut row = Row { id: i.id.clone(), name: i.name.clone(), detail: i.detail.clone(), drive: i.drive.clone(), bytes: i.bytes, accepted: accepted.contains(&i.id), ..Default::default() };
        let limit = i.limits.iter().find(|l| l.code.is_some());
        let files = matches!(i.kind, Kind::Folder | Kind::File | Kind::Project | Kind::Saves | Kind::Mail | Kind::Fonts | Kind::Settings) || i.facts["portable"] == true || matches!(i.kind, Kind::Wsl | Kind::Docker);
        row.key = i.kind == Kind::Keys;
        (row.state, row.reason, row.code) = if row.key {
            match kept.get(&i.id).copied().unwrap_or_default() {
                keys::State::Safe => (Coverage::BackedUp, "In your vault, and that is in the last backup.".into(), None),
                keys::State::File => (Coverage::BackedUp, "In the last backup, inside its folder.".into(), None),
                keys::State::Vault => (Coverage::NotReviewed, "In your vault, but no backup has it yet.".into(), None),
                keys::State::Changed => (Coverage::NotReviewed, "It changed since you put it into the vault.".into(), None),
                _ if i.group == Group::Again => (Coverage::SkippedByUser, i.why.first().cloned().unwrap_or_default(), Some(Code::ExcludedByUser)),
                keys::State::Stuck => (Coverage::CannotBeSaved, i.limits.first().map(|l| l.text.clone()).unwrap_or_default(), Some(Code::HardwareBound)),
                keys::State::Nowhere => (Coverage::NotReviewed, "It exists only on this PC. Put it into your vault.".into(), None),
            }
        } else if i.group == Group::Junk {
            (Coverage::WillBeReinstalled, "Rebuildable. Its tool makes it again.".into(), None)
        } else if i.facts["remember"] == true {
            (Coverage::SkippedByUser, "On a drive that is staying. Its place is saved.".into(), None)
        } else if !i.selected {
            match i.group {
                Group::Unsure => (Coverage::NotReviewed, "You haven’t decided about it yet.".into(), limit.and_then(|l| l.code)),
                Group::Again => (Coverage::SkippedByUser, "Left out. It can be downloaded again.".into(), Some(Code::ExcludedByUser)),
                _ => (Coverage::SkippedByUser, "Left out.".into(), Some(Code::ExcludedByUser)),
            }
        } else if let Some(b) = bad {
            match b.first() {
                Some(p) => (Coverage::CannotBeSaved, format!("{} could not be saved. {}", count(b.len() as u64, "file", "files"), p.message), Some(p.code)),
                None if files => (Coverage::BackedUp, "In the last backup.".into(), None),
                None => match i.returns {
                    Return::Auto => (Coverage::WillBeReinstalled, "Its details are in the last backup.".into(), None),
                    Return::Help => (Coverage::NeedsUser, limit.map(|l| l.text.clone()).unwrap_or_else(|| "It needs one step from you afterwards.".into()), limit.and_then(|l| l.code)),
                    Return::Untested => (Coverage::BackedUp, "Copied, but not known to work on another PC.".into(), None),
                    Return::Own | Return::None => (Coverage::NeedsUser, "You install it again yourself. Its name and version are saved.".into(), limit.and_then(|l| l.code)),
                },
            }
        } else {
            (Coverage::NotReviewed, "Not in a backup yet.".into(), None)
        };
        let here = i.drive.is_empty() || erased(&i.drive);
        row.lost = here
            && match row.state {
                Coverage::BackedUp | Coverage::WillBeReinstalled | Coverage::NeedsUser => false,
                Coverage::SkippedByUser => i.facts["remember"] != true && i.group != Group::Again && i.group != Group::Junk,
                _ => true,
            };
        r.rows.push(row);
    }
    // Data of apps without a recipe, in one line. Most of it is caches, but nobody can be sure.
    let app: Vec<&Area> = scan.areas.iter().filter(|a| a.known_as == "app_data").collect();
    if let Some(first) = app.first() {
        let total: u64 = app.iter().map(|a| a.bytes).sum();
        let known: u64 = scan.items.iter().filter(|i| i.selected).flat_map(|i| &i.parts).filter(|p| app.iter().any(|a| starts_with(&p.path, &a.path))).map(|p| p.bytes).sum();
        if total > known {
            let id = "area:app-data".to_string();
            r.rows.push(Row { name: "Data of apps Iterum doesn’t know".into(), detail: first.path.display().to_string(), drive: first.drive.clone(), bytes: total - known, state: Coverage::NotReviewed, code: None, reason: "Mostly caches and logins that only work here. Check any app you care about.".into(), accepted: accepted.contains(&id), lost: erased(&first.drive), key: false, id });
        }
    }
    for a in scan.areas.iter().filter(|a| matches!(a.known_as.as_str(), "" | "other_user" | "locked")) {
        let explained = a.items.iter().filter_map(|i| by_id.get(i.as_str())).any(|i| starts_with(&a.path, &i.location));
        if a.closed > 0 || !explained {
            let inside: u64 = a.items.iter().filter_map(|i| by_id.get(i.as_str())).filter(|i| starts_with(&i.location, &a.path)).map(|i| i.bytes).sum();
            let left = a.bytes.saturating_sub(inside + a.junk_bytes);
            if a.closed == 0 && left == 0 && a.known_as.is_empty() {
                continue;
            }
            let id = format!("area:{}", tag(&a.path.to_string_lossy()));
            let (state, reason, code) = match a.known_as.as_str() {
                "other_user" => (Coverage::NotChecked, "Another person’s files. They have to back them up themselves.".to_string(), Some(Code::OtherUserData)),
                "locked" => (Coverage::NotChecked, "The drive is locked.".into(), Some(Code::VolumeLocked)),
                _ if a.closed > 0 => (Coverage::NotChecked, format!("{} could not be opened.", count(a.closed, "folder inside", "folders inside")), Some(Code::AccessDenied)),
                _ => (Coverage::NotReviewed, "Files beside the things that are listed.".into(), None),
            };
            r.rows.push(Row { name: a.path.display().to_string(), detail: String::new(), drive: a.drive.clone(), bytes: left, state, code, reason, accepted: accepted.contains(&id), lost: erased(&a.drive), id, key: false });
        }
    }
    for x in &r.rows {
        let k = serde_json::to_value(x.state).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        *r.counts.entry(k).or_default() += 1;
    }
    r.lost = r.rows.iter().filter(|x| x.lost && !x.accepted).cloned().collect();
    r.lost.sort_by_key(|x| (x.state != Coverage::CannotBeSaved, std::cmp::Reverse(x.bytes)));
    r
}

/// What appeared since an earlier scan, for the short “new since last backup” list.
pub fn newer<'a>(before: &HashSet<String>, scan: &'a Scan) -> Vec<&'a Item> {
    scan.items.iter().filter(|i| i.group != Group::Junk && !before.contains(&i.id)).collect()
}

/// The folders a backup has to copy for the chosen items. A folder inside another chosen folder is
/// not copied twice; one that was left out is cut out of it.
pub fn roots(m: &Machine, items: &[Item], general: &crate::backup::Exclude) -> (Vec<crate::backup::JobRoot>, HashMap<String, Vec<(String, String)>>) {
    use crate::backup::JobRoot;
    let chosen: Vec<&Item> = items.iter().filter(|i| i.selected && i.facts["remember"] != true && i.group != Group::Junk).collect();
    let mut parts: Vec<(&Item, &Part)> = chosen.iter().flat_map(|i| i.parts.iter().map(move |p| (*i, p))).filter(|(i, p)| !(i.kind == Kind::MyApp && p.role == "cache")).collect();
    parts.sort_by_key(|(_, p)| (p.path.components().count(), !p.include.is_empty()));
    let mut out: Vec<JobRoot> = vec![];
    let cuts: Vec<PathBuf> = items.iter().filter(|i| !i.selected).flat_map(|i| i.parts.iter().filter(|p| p.include.is_empty()).map(|p| p.path.clone())).collect();
    // Item id → (location, path below it).
    let mut at: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (i, p) in &parts {
        let host = out.iter().find(|r| {
            // Something kept inside a folder that was left out needs a root of its own.
            let cut = cuts.iter().chain(&r.exclude.paths).any(|c| starts_with(c, &r.path) && !same_path(c, &r.path) && starts_with(&p.path, c));
            r.include.is_empty() && !cut && starts_with(&p.path, &r.path)
        });
        if let Some(h) = host {
            let rel = below(&p.path, &h.path).to_string_lossy().replace('\\', "/");
            at.entry(i.id.clone()).or_default().push((h.location.clone(), rel));
            continue;
        }
        at.entry(i.id.clone()).or_default().push((p.location.clone(), String::new()));
        if out.iter().any(|r| r.location == p.location) {
            continue;
        }
        let mut x = general.clone();
        x.rebuildable = x.rebuildable || i.kind == Kind::Project || i.kind == Kind::Folder;
        x.names.extend(p.exclude.iter().filter(|e| !e.contains('/')).cloned());
        for e in p.exclude.iter().filter(|e| e.contains('/')) {
            // `cache/**` below the part is a plain folder; patterns with ** before a name are names.
            let e = e.trim_end_matches("/**");
            match e.strip_prefix("**/") {
                Some(n) if !n.contains('/') => x.names.push(n.into()),
                _ if !e.contains('*') => x.paths.push(p.path.join(e.replace('/', "\\"))),
                _ => x.names.push(e.rsplit('/').next().unwrap_or(e).into()),
            }
        }
        out.push(JobRoot { location: p.location.clone(), name: i.name.clone(), path: p.path.clone(), known_folder: p.known.as_ref().filter(|k| k.1.as_os_str().is_empty()).map(|k| k.0.clone()), include: p.include.clone(), exclude: x });
    }
    // Things the person left out must not come along inside a folder they kept.
    for c in &cuts {
        for r in out.iter_mut().filter(|r| starts_with(c, &r.path) && !same_path(c, &r.path)) {
            r.exclude.paths.push(c.clone());
        }
    }
    let _ = m;
    (out, at)
}

pub fn recipe_of<'a>(own: &'a [Recipe], i: &Item) -> Option<&'a Recipe> {
    own.iter().chain(recipes::BUILT_IN.iter()).find(|r| r.id == i.adapter)
}
