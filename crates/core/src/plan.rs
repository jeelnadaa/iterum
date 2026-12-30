//! Works out what a restore would do, without doing any of it. The same inputs give the same plan,
//! and an approval counts only for the exact plan that was shown.

use crate::env::{self, Change};
use crate::files::{Choice as Conflict, Choices, Preview};
use crate::hardware::{self, Comparison, Hardware, Match};
use crate::install::{self, Package, Present};
use crate::items::*;
use crate::machine::{Machine, same_path, starts_with};
use crate::packages::{self, Pack};
use crate::places::{self, Moves, Resolved, Sure, Template, Wanted};
use crate::{prefs, tools};
use crate::projects::Repository;
use crate::save::Manifest;
use crate::web::Release;
use crate::win::Volume;
use iterum_format::repo::Root;
use iterum_format::{Code, Result, Snapshot, crypto};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Automatic,
    #[default]
    Smart,
    Manual,
}

/// What the person decided so far. Everything not in here is worked out.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub mode: Mode,
    /// Which items, or all that were chosen for the backup.
    pub items: Option<BTreeSet<String>>,
    /// Location or item → folder on this PC.
    pub destinations: BTreeMap<String, String>,
    pub template: Template,
    /// For files that are already there and differ.
    pub conflict: Option<Conflict>,
    /// Step → answers for single files.
    pub files: BTreeMap<String, Choices>,
    pub versions: BTreeMap<String, Policy>,
    /// Another package than the one from the backup.
    pub sources: BTreeMap<String, Package>,
    /// Items to install from the installer in the backup.
    pub saved_installers: BTreeSet<String>,
    /// Installers without a known signature that were allowed one by one, by hash.
    pub trusted: BTreeSet<String>,
    /// Item → install although the hardware differs (`true`), or leave out.
    pub anyway: BTreeMap<String, bool>,
    /// Item → first or later, against the suggestion.
    pub essential: BTreeMap<String, bool>,
    /// Variables and PATH entries the person unchecked, as `scope:NAME` or `scope:PATH:folder`.
    pub without_variables: BTreeSet<String>,
    pub restore_point: bool,
}

/// How a step can be taken back: A exact, B uninstaller, C with help, D reviewed, E not at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Undo {
    A,
    B,
    C,
    D,
    #[default]
    E,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    Install { package: Package, #[serde(default)] policy: Policy },
    /// An installer from the backup: its location, file and hash.
    Setup { location: String, saved: install::Saved, folder: Option<PathBuf> },
    /// A file of a GitHub release. The copy in the backup steps in when GitHub does not have it.
    Release { release: Release, saved: Option<(String, install::Saved)>, folder: Option<PathBuf> },
    /// `to` is where the thing itself goes, file or folder.
    Files { location: String, path: String, to: PathBuf, #[serde(default)] choices: Choices },
    /// Old paths inside a settings file that belongs to a known app.
    Paths { file: PathBuf },
    Registry { key: String },
    Packages { tool: String, list: Vec<Pack>, #[serde(default)] at: Option<PathBuf> },
    /// A Python environment, built again from its list.
    Environment { at: PathBuf, python: String, list: Vec<Pack> },
    Variables { changes: Vec<Change> },
    Settings { values: Vec<prefs::Saved> },
    Clone { repository: Repository, to: PathBuf },
    Driver { location: String, name: String, version: String, ids: Vec<String> },
    Feature { name: String },
    Fonts { folder: PathBuf },
    Wsl { location: String, name: String, to: PathBuf, version: Option<u64> },
    Volume { location: String, name: String },
    /// Something only the person can do. It becomes a task.
    Person { kind: String, #[serde(default)] facts: serde_json::Value },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub item: String,
    pub name: String,
    pub category: Kind,
    pub action: Action,
    /// Steps that must have worked before this one can.
    #[serde(default)]
    pub needs: Vec<String>,
    /// Steps that should come first, whether they worked or not.
    #[serde(default)]
    pub after: Vec<String>,
    pub undo: Undo,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub essential: bool,
    /// 1 automatic, 2 with help, 3 by the person.
    pub help: u8,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub detail: String,
    /// Things to know before approving.
    #[serde(default)]
    pub notes: Vec<Limit>,
}

/// Something only the person can decide. The plan cannot be approved while one is open.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Question {
    /// `place`, `conflict`, `hardware`, `installer`.
    pub kind: String,
    /// What to answer for: a location, a step or an item.
    pub about: String,
    pub name: String,
    pub text: String,
    pub options: Vec<places::Choice>,
    /// The files a conflict is about, as many as somebody would look through.
    pub files: Vec<crate::files::Clash>,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    pub drive: String,
    pub need: u64,
    /// Including what is only there for a while.
    pub peak: u64,
    pub free: u64,
    pub enough: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub id: String,
    pub snapshot: String,
    /// The backup place it is read from.
    pub place: String,
    pub request: Request,
    pub steps: Vec<Step>,
    pub questions: Vec<Question>,
    pub places: Vec<Resolved>,
    pub moves: Moves,
    pub comparison: Comparison,
    pub drivers: Vec<hardware::DriverChoice>,
    pub space: Vec<Space>,
    /// Items without a step, and why.
    pub skipped: Vec<(String, String, String)>,
    pub restore_point: bool,
    pub hash: String,
}
impl Plan {
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }
    /// A fingerprint of everything that would happen.
    pub fn fingerprint(&self) -> String {
        let v = json!([self.snapshot, self.place, self.steps, self.moves, self.restore_point]);
        crypto::hex(blake3::hash(v.to_string().as_bytes()).as_bytes())
    }
    pub fn can_be_approved(&self) -> bool {
        self.questions.is_empty() && !self.steps.is_empty() && self.space.iter().all(|s| s.enough)
    }
}

/// Everything the planner looks at. It asks nothing else and changes nothing.
pub struct Input<'a> {
    pub m: &'a Machine,
    pub hardware: &'a Hardware,
    pub snapshot: &'a Snapshot,
    pub manifest: &'a Manifest,
    pub place: &'a str,
    /// Items that are on this PC already.
    pub present: &'a HashMap<String, Present>,
    /// Package → versions it is offered in.
    pub versions: &'a HashMap<String, Vec<String>>,
    /// Programs of tools that are here, by tool id.
    pub has: &'a HashSet<String>,
    pub preview: &'a dyn Fn(&str, &str, &Path, &Choices) -> Result<Preview>,
}

struct Maker<'a> {
    x: &'a Input<'a>,
    r: &'a Request,
    p: Plan,
    /// Item → the step that installs it.
    installs: HashMap<String, String>,
}

fn person(kind: &str, facts: serde_json::Value) -> Action {
    Action::Person { kind: kind.into(), facts }
}

pub fn make(x: &Input, r: &Request) -> Result<Plan> {
    let mut k = Maker { x, r, p: Plan { id: crypto::hex(&crypto::random::<8>()), snapshot: x.snapshot.hex(), place: x.place.into(), request: r.clone(), restore_point: r.restore_point, ..Default::default() }, installs: HashMap::new() };
    let all = &x.manifest.items;
    let chosen: Vec<&Item> = all.iter().filter(|i| r.items.as_ref().map_or(i.selected, |s| s.contains(&i.id))).collect();
    for i in &chosen {
        if i.facts["remember"] == true {
            k.skip(i, "It stayed on its own drive. Only its place was saved.");
        }
    }
    let chosen: Vec<&Item> = chosen.into_iter().filter(|i| i.facts["remember"] != true).collect();

    // Hardware first: it can take things off the list.
    let here = x.hardware;
    let marked: Vec<Item> = chosen.iter().map(|i| Item { selected: true, ..(*i).clone() }).collect();
    k.p.comparison = hardware::compare(&x.manifest.hardware, here, &marked);
    let doubtful: HashMap<String, String> = k.p.comparison.parts.iter().filter(|p| !matches!(p.result, Match::Same | Match::New)).flat_map(|p| p.items.iter().map(|n| (n.clone(), format!("{}: {} → {}. {}", p.part, p.was, if p.now.is_empty() { "not here" } else { &p.now }, p.effect)))).collect();
    let mut list: Vec<&Item> = vec![];
    for i in chosen {
        match (doubtful.get(&i.name), r.anyway.get(&i.id)) {
            (Some(why), Some(false)) => k.skip(i, &format!("Left out by you. {why}")),
            (Some(why), None) if r.mode != Mode::Automatic => {
                k.p.questions.push(Question { kind: "hardware".into(), about: i.id.clone(), name: i.name.clone(), text: why.clone(), ..Default::default() });
                list.push(i);
            }
            (Some(why), None) => k.skip(i, why),
            _ => list.push(i),
        }
    }

    k.resolve(&list);
    k.installs(&list);
    k.contents(&list);
    k.drivers(&list);
    k.windows(&list);
    k.variables(&list);
    k.people(&list);
    k.keys();
    k.essentials(&list);
    k.order();
    k.conflicts()?;
    k.space();
    k.p.hash = k.p.fingerprint();
    Ok(k.p)
}

impl Maker<'_> {
    fn skip(&mut self, i: &Item, why: &str) {
        self.p.skipped.push((i.id.clone(), i.name.clone(), why.into()));
    }
    fn root(&self, location: &str) -> Option<&Root> {
        self.x.snapshot.roots.iter().find(|r| r.location == location)
    }
    fn at(&self, i: &Item) -> Vec<(String, String)> {
        self.x.manifest.at.get(&i.id).cloned().unwrap_or_default()
    }
    fn original(&self, location: &str, rel: &str) -> Option<PathBuf> {
        let r = self.root(location)?;
        Some(if rel.is_empty() { r.original.clone().into() } else { Path::new(&r.original).join(rel.replace('/', "\\")) })
    }
    /// The drive of the old PC that a path was on.
    fn volume_of(&self, p: &Path) -> Option<Volume> {
        self.x.manifest.volumes.iter().filter(|d| starts_with(p, &d.mount)).max_by_key(|d| d.mount.as_os_str().len()).map(|d| d.volume.clone())
    }
    /// A path as the old PC wrote it. In rescue mode its drive was looked at from somewhere else.
    fn shown(&self, p: &Path) -> String {
        self.x.manifest.shown(p)
    }
    fn place(&self, location: &str, rel: &str) -> Option<PathBuf> {
        let key = if rel.is_empty() { location.to_string() } else { format!("{location}/{rel}") };
        self.p.places.iter().find(|p| p.id == key).and_then(|p| p.now.clone())
    }
    fn step(&mut self, id: String, i: &Item, action: Action, undo: Undo) -> &mut Step {
        let n = self.p.steps.len();
        // Several versions of one tool can be on the list.
        let name = if i.kind == Kind::Tool && !i.version.is_empty() { format!("{} {}", i.name, i.version) } else { i.name.clone() };
        self.p.steps.push(Step { id, item: i.id.clone(), name, category: i.kind, action, needs: vec![], after: vec![], undo, admin: false, essential: false, help: 1, bytes: 0, files: 0, detail: String::new(), notes: vec![] });
        &mut self.p.steps[n]
    }

    /// A place for every location of every chosen item.
    fn resolve(&mut self, list: &[&Item]) {
        let old = &self.x.manifest;
        // The account's own folders come first: most old paths lie below them.
        for (n, p) in &old.folders {
            if let Some(now) = self.x.m.folder(n) {
                old.moved(&mut self.p.moves, p, now);
            }
        }
        for i in list {
            // Installers in the backup are not put anywhere; they are only run.
            for (location, rel) in self.at(i) {
                let Some(original) = self.original(&location, &rel) else { continue };
                let key = if rel.is_empty() { location.clone() } else { format!("{location}/{rel}") };
                if self.p.places.iter().any(|p| p.id == key) || matches!(i.kind, Kind::Driver | Kind::Wsl | Kind::Docker) {
                    continue;
                }
                let part = i.parts.iter().find(|p| same_path(&p.path, &original));
                // A part of a bigger folder goes where that folder goes, unless it has its own answer.
                let root = self.root(&location).expect("looked up above");
                // A folder chosen for a program is where it is installed. Its settings stay where it looks for them.
                let program = matches!(i.kind, Kind::App | Kind::Tool | Kind::Browser);
                let own = self.r.destinations.contains_key(&key) || (!program && self.r.destinations.contains_key(&i.id));
                let inside = (!rel.is_empty() && !own).then(|| self.p.places.iter().find(|p| p.id == location).and_then(|p| p.now.clone())).flatten();
                let w = Wanted {
                    id: key.clone(),
                    name: if rel.is_empty() && i.kind == Kind::Folder { root.name.clone() } else { i.name.clone() },
                    item: if program { String::new() } else { i.id.clone() },
                    family: i.family.clone(),
                    kind: i.kind,
                    original: self.shown(&original),
                    known: part.and_then(|p| p.known.clone()).or_else(|| known_of(&old.folders, &original)),
                    volume: self.volume_of(&original).or_else(|| serde_json::from_value::<Volume>(root.volume.clone()).ok()).unwrap_or_default(),
                    bytes: part.map_or(root.bytes, |p| p.bytes),
                    names: vec![],
                };
                let r = match inside {
                    Some(base) => Resolved { id: key, name: w.name, was: w.original, now: Some(base.join(rel.replace('/', "\\"))), how: "Inside its folder".into(), sure: Sure::High, ..Default::default() },
                    None if program && w.known.is_some() => {
                        let only = places::Template { policies: vec![], rules: vec![], ..self.r.template.clone() };
                        places::resolve(self.x.m, &w, &self.r.destinations, &only)
                    }
                    None => places::resolve(self.x.m, &w, &self.r.destinations, &self.r.template),
                };
                if let Some(now) = &r.now {
                    old.moved(&mut self.p.moves, &original, now);
                } else if !r.options.is_empty() && self.r.mode == Mode::Automatic && !r.how.contains("drives have such") && r.options.len() == 1 {
                    // One sensible place is no question.
                    old.moved(&mut self.p.moves, &original, &r.options[0].path);
                }
                if r.now.is_none() {
                    self.p.questions.push(Question { kind: "place".into(), about: r.id.clone(), name: r.name.clone(), text: format!("Where should it go? It was at {}. {}", r.was, r.how), options: r.options.clone(), bytes: w.bytes, ..Default::default() });
                } else if self.r.mode == Mode::Manual && !own && i.kind != Kind::App && r.sure != Sure::High {
                    self.p.questions.push(Question { kind: "place".into(), about: r.id.clone(), name: r.name.clone(), text: format!("{}. Is this the right place?", r.how), options: vec![places::Choice { path: r.now.clone().unwrap_or_default(), why: r.how.clone() }], bytes: w.bytes, ..Default::default() });
                }
                self.p.places.push(r);
            }
        }
    }

    /// The folder an installer should use, when the person or the old PC had a reason for one.
    fn folder(&self, i: &Item) -> (Option<PathBuf>, Option<Limit>) {
        let set = self.r.destinations.get(&i.id).map(String::as_str);
        let policy = self.r.template.policies.iter().any(|p| p.mode == places::Mode::Folder && places::matches(p, &Wanted { item: i.id.clone(), family: i.family.clone(), kind: i.kind, ..Default::default() }).is_some());
        let old_drive = !i.drive.is_empty() && self.x.manifest.volumes.iter().any(|d| d.volume.letter == i.drive && !d.volume.is_windows && d.volume.kind != "removable");
        let can = i.fact("destination");
        if set.is_none() && !policy && !(old_drive && matches!(can, "any" | "parent_folder")) {
            return (None, None);
        }
        let w = Wanted { id: i.id.clone(), name: i.name.clone(), item: i.id.clone(), family: i.family.clone(), kind: i.kind, original: self.shown(&i.location), volume: self.x.manifest.volumes.iter().find(|d| d.volume.letter == i.drive).map(|d| d.volume.clone()).unwrap_or_default(), bytes: i.bytes, ..Default::default() };
        let r = places::resolve(self.x.m, &w, &self.r.destinations, &self.r.template);
        let note = match can {
            "any" | "parent_folder" => None,
            "fixed" => Some("This app chooses its own folder, so the one you set will not be used."),
            _ => Some("It isn’t known whether this app accepts another folder. Iterum asks for it and tells you what happened."),
        };
        (r.now.filter(|_| can != "fixed"), note.map(|t| Limit { code: Some(Code::DestinationUnsupported), text: t.into() }))
    }

    fn installs(&mut self, list: &[&Item]) {
        for i in list.iter().filter(|i| matches!(i.kind, Kind::App | Kind::MyApp | Kind::Tool | Kind::Browser)) {
            if i.adapter == "core.venv" {
                continue;
            }
            // Several profiles of one browser are one program.
            if i.kind == Kind::Browser
                && let Some((_, s)) = self.installs.iter().find(|(id, _)| list.iter().any(|o| o.id == **id && o.family == i.family))
            {
                let s = s.clone();
                self.installs.insert(i.id.clone(), s);
                continue;
            }
            let policy = self.r.versions.get(&i.id).copied().unwrap_or(i.policy);
            let id = format!("install:{}", i.id);
            if let Some(p) = self.x.present.get(&i.id).filter(|p| install::good_enough(i, policy, p)) {
                self.p.skipped.push((i.id.clone(), i.name.clone(), if p.version.is_empty() { "Already on this PC.".into() } else { format!("Already on this PC, version {}.", p.version) }));
                continue;
            }
            let (folder, note) = self.folder(i);
            let saved = self.x.manifest.installers.get(&i.id).cloned();
            let other = self.r.sources.get(&i.id).cloned();
            let machine = i.scope == "machine";
            let mut notes: Vec<Limit> = note.into_iter().collect();
            let by_package = other.or_else(|| {
                (matches!(i.source.kind.as_str(), "winget" | "store" | "choco" | "scoop") && !i.source.id.is_empty()).then(|| Package { by: i.source.kind.clone(), id: i.source.id.clone(), folder: folder.clone(), machine, ..Default::default() })
            }).or_else(|| (i.source.kind == "rustup").then(|| Package { by: "winget".into(), id: "Rustlang.Rustup".into(), ..Default::default() }));
            // Version managers keep their own copies. The same version comes from its maker instead.
            let by_package = by_package.or_else(|| {
                let t = tools::tool(i.fact("tool")).filter(|t| !t.winget.is_empty())?;
                if !i.source.kind.is_empty() && i.source.kind != "winget" {
                    notes.push(Limit { code: None, text: format!("It came through {}. Iterum installs the same version directly.", i.source.kind) });
                }
                Some(Package { by: "winget".into(), id: t.package(&i.version), folder: folder.clone(), machine, ..Default::default() })
            });
            if by_package.is_none() && i.source.kind == "github" && (i.kind == Kind::App || saved.is_some()) && !self.r.saved_installers.contains(&i.id) {
                let release = Release { repo: i.source.id.clone(), release: if policy == Policy::Latest { String::new() } else { i.source.release.clone() }, file: if i.source.file.is_empty() { saved.as_ref().map(|s| s.1.file.clone()).unwrap_or_default() } else { i.source.file.clone() } };
                let about = saved.as_ref().map_or(format!("github:{}", release.repo), |s| s.1.hash.clone());
                let signed = saved.as_ref().is_some_and(|s| s.1.signer.is_some());
                if release.check().is_ok() {
                    if !(signed || i.trusted || self.r.trusted.contains(&about)) {
                        self.p.questions.push(Question { kind: "installer".into(), about, name: i.name.clone(), text: format!("“{}” comes from github.com/{}. Windows may not be able to say who made it. Run it only if you trust this project.", i.name, release.repo), ..Default::default() });
                    }
                    let detail = format!("{} from github.com/{}", if release.release.is_empty() { "Newest version" } else { &release.release }, release.repo);
                    if saved.is_none() && release.file.is_empty() {
                        notes.push(Limit { code: None, text: "Iterum picks the installer that fits this PC.".into() });
                    }
                    let st = self.step(id.clone(), i, Action::Release { release, saved, folder }, Undo::B);
                    (st.admin, st.detail, st.bytes, st.notes) = (machine, detail, i.bytes, notes);
                    self.installs.insert(i.id.clone(), id);
                    continue;
                }
            }
            if let (Some((location, s)), true) = (&saved, self.r.saved_installers.contains(&i.id) || by_package.is_none()) {
                let quiet = !matches!(s.kind, install::InstallerKind::Other | install::InstallerKind::Msix);
                let trusted = s.signer.is_some() || i.trusted || self.r.trusted.contains(&s.hash);
                if !trusted {
                    self.p.questions.push(Question { kind: "installer".into(), about: s.hash.clone(), name: i.name.clone(), text: format!("Nobody signed “{}”, so Windows can’t say who made it. Run it only if you know where it came from.", s.file), ..Default::default() });
                }
                let (location, s) = (location.clone(), s.clone());
                let detail = format!("{} from this backup, {}", s.file, s.signer.as_ref().map_or("not signed".into(), |n| format!("signed by {n}")));
                let st = self.step(id.clone(), i, Action::Setup { location, folder, saved: s.clone() }, Undo::B);
                (st.admin, st.detail, st.bytes, st.notes, st.help) = (machine && quiet, detail, i.bytes, notes, if quiet { 1 } else { 2 });
                self.installs.insert(i.id.clone(), id);
                continue;
            }
            let Some(mut package) = by_package else { continue };
            if package.version.is_none() && package.by == "winget" {
                match install::pick(i, policy, self.x.versions.get(&package.id).map(Vec::as_slice)) {
                    Ok((v, other)) => {
                        if other {
                            notes.push(Limit { code: Some(Code::VersionUnavailable), text: format!("Version {} is no longer offered. You get {} instead.", i.version, v.as_deref().unwrap_or("the newest one that fits")) });
                        }
                        package.version = v;
                    }
                    Err(e) => {
                        let st = self.step(id.clone(), i, person("install", json!({ "name": i.name, "version": i.version, "url": i.source.url, "why": e.message })), Undo::C);
                        (st.help, st.detail) = (3, format!("Version {} can’t be downloaded any more", i.version));
                        st.notes = vec![Limit { code: Some(e.code), text: e.message }];
                        self.installs.insert(i.id.clone(), id);
                        continue;
                    }
                }
            }
            let title = match package.by.as_str() { "winget" => "WinGet", "store" => "Microsoft Store", "choco" => "Chocolatey", _ => "Scoop" };
            let detail = format!("{} from {title}{}", package.version.as_deref().map_or("Newest version".into(), |v| format!("Version {v}")), package.folder.as_ref().map(|f| format!(", to {}", f.display())).unwrap_or_default());
            let admin = package.machine && package.by != "scoop" && package.by != "store";
            // Chocolatey and Scoop themselves come first, when they are missing.
            let from = match package.by.as_str() { "choco" => crate::apps::CHOCOLATEY, "scoop" => crate::apps::SCOOP, _ => "" };
            let needs = if list.iter().any(|o| o.id == from) && !self.x.present.contains_key(from) { vec![format!("{}:{from}", if from == crate::apps::SCOOP { "person" } else { "install" })] } else { vec![] };
            let st = self.step(id.clone(), i, Action::Install { package, policy }, Undo::B);
            (st.admin, st.detail, st.bytes, st.notes, st.needs) = (admin, detail, i.bytes, notes, needs);
            self.installs.insert(i.id.clone(), id);
        }
    }

    fn after_install(&self, i: &Item) -> Vec<String> {
        self.installs.get(&i.id).cloned().into_iter().collect()
    }

    /// Files, settings, packages, environments and repositories.
    fn contents(&mut self, list: &[&Item]) {
        for i in list.iter().filter(|i| !matches!(i.kind, Kind::Driver | Kind::Wsl | Kind::Docker)) {
            let mine = self.at(i);
            for (n, (location, rel)) in mine.iter().enumerate() {
                let Some(original) = self.original(location, rel) else { continue };
                let Some(to) = self.place(location, rel) else { continue };
                // Inside a folder that is restored to the matching place anyway.
                let covered = !rel.is_empty()
                    && list.iter().any(|o| o.id != i.id && self.at(o).iter().any(|(l, r)| l == location && r.len() < rel.len() && (r.is_empty() || rel.starts_with(&format!("{r}/"))) && self.place(l, r).is_some_and(|p| same_path(&p.join(rel[r.len()..].trim_start_matches('/').replace('/', "\\")), &to))));
                if covered {
                    self.p.skipped.push((i.id.clone(), i.name.clone(), "Comes back with the folder around it.".into()));
                    continue;
                }
                let id = if mine.len() == 1 { format!("files:{}", i.id) } else { format!("files:{}:{n}", i.id) };
                let mut choices = self.r.files.get(&id).cloned().unwrap_or_default();
                if choices.all.is_none() {
                    choices.all = self.r.conflict;
                }
                // Neighbours that were not chosen, or that go somewhere else, stay out.
                let below: Vec<String> = self.x.manifest.items.iter().filter(|o| o.id != i.id).flat_map(|o| self.at(o).into_iter().map(move |a| (o, a))).filter(|(_, (l, r))| l == location && !r.is_empty() && (rel.is_empty() || r.starts_with(&format!("{rel}/")))).filter(|(o, (l, r))| {
                    let inner = r[rel.len()..].trim_start_matches('/').to_string();
                    let chosen = list.iter().any(|c| c.id == o.id);
                    !chosen || self.place(l, r).is_none_or(|p| !same_path(&p, &to.join(inner.replace('/', "\\"))))
                }).map(|(_, (_, r))| r[rel.len()..].trim_start_matches('/').to_string()).collect();
                choices.without.extend(below);
                choices.without.sort();
                choices.without.dedup();
                let root = self.root(location).expect("it has an original");
                let part = i.parts.iter().find(|p| same_path(&p.path, &original));
                let (bytes, files) = part.filter(|p| p.files > 0).map_or((root.bytes, root.files), |p| (p.bytes, p.files));
                let needs = self.after_install(i);
                let st = self.step(id.clone(), i, Action::Files { location: location.clone(), path: rel.clone(), to: to.clone(), choices }, Undo::A);
                (st.bytes, st.files, st.needs, st.detail) = (bytes, files, needs, format!("To {}", to.display()));
                if i.returns == Return::Untested {
                    st.notes.push(Limit { code: None, text: "Copied without a recipe, so nobody knows whether it works here.".into() });
                }
                let moved = self.p.moves.0.iter().any(|(o, n)| !same_path(Path::new(o), n));
                if moved {
                    for f in settings_with_paths(&i.adapter) {
                        let s = self.step(format!("paths:{}:{}", i.id, slug(f)), i, Action::Paths { file: to.join(f) }, Undo::A);
                        (s.needs, s.detail) = (vec![id.clone()], format!("Old folders in {f} become the new ones"));
                    }
                }
                if i.kind == Kind::Fonts {
                    let s = self.step(format!("fonts:{}", i.id), i, Action::Fonts { folder: to.clone() }, Undo::A);
                    (s.needs, s.detail) = (vec![id.clone()], "Makes the fonts available to your apps".into());
                }
            }
            for (n, k) in i.facts["registry"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).enumerate() {
                if self.x.manifest.registry.contains_key(k) {
                    let needs = self.after_install(i);
                    let st = self.step(format!("registry:{}:{n}", i.id), i, Action::Registry { key: k.into() }, Undo::A);
                    (st.needs, st.detail) = (needs, format!("Settings below {k}"));
                }
            }
            let packs = packages::wanted(i);
            let tool = if i.fact("tool").is_empty() { i.adapter.clone() } else { i.fact("tool").to_string() };
            if tool == "android" && !packs.is_empty() {
                let needs = self.after_install(i);
                let st = self.step(format!("packages:{}", i.id), i, person("android", json!({ "packages": packs.iter().map(|p| &p.name).collect::<Vec<_>>() })), Undo::E);
                (st.help, st.needs, st.detail) = (3, needs, format!("{}. Google wants you to accept its licence yourself", count(packs.len() as u64, "SDK package", "SDK packages")));
            } else if !packs.is_empty() && packages::can(&tool) {
                let (good, bad): (Vec<Pack>, Vec<Pack>) = packs.into_iter().partition(|p| packages::check(p).is_ok());
                let needs = self.after_install(i);
                let word = if tool.starts_with("core.") { ("extension", "extensions") } else { ("package", "packages") };
                // Crates are compiled on arrival, which needs the C++ build tools.
                let builds = if tool == "rust" && good.iter().any(|p| p.what.is_empty()) { list.iter().filter(|o| o.fact("tool") == "visual-studio").flat_map(|o| self.after_install(o)).collect() } else { vec![] };
                if !good.is_empty() {
                    let st = self.step(format!("packages:{}", i.id), i, Action::Packages { tool, list: good.clone(), at: None }, Undo::B);
                    (st.needs, st.after, st.files) = (needs, builds, good.len() as u64);
                    st.detail = format!("{}: {}", count(good.len() as u64, word.0, word.1), good.iter().take(3).map(Pack::label).collect::<Vec<_>>().join(", ") + if good.len() > 3 { " and more" } else { "" });
                    st.notes = bad.iter().map(|b| Limit { code: Some(Code::SourceUntrusted), text: format!("“{}” is left out, because it does not come from a public catalogue.", b.name) }).collect();
                }
            }
            if i.adapter == "core.venv" {
                self.environment(i, &i.location, &i.facts["environment"], list, vec![]);
            }
            if i.kind == Kind::Project {
                let r: Option<Repository> = serde_json::from_value(i.facts["repository"].clone()).ok();
                let files = self.p.steps.iter().find(|s| s.item == i.id && matches!(s.action, Action::Files { .. })).map(|s| s.id.clone());
                let mut base = files.clone();
                if let (Some(r), true, true) = (r, i.fact("mode") == "reference", mine.is_empty()) {
                    base = self.clone(i, r, list);
                }
                for e in i.facts["environments"].as_array().into_iter().flatten() {
                    let at = PathBuf::from(e["path"].as_str().unwrap_or(""));
                    self.environment(i, &at, e, list, base.clone().into_iter().collect());
                }
            }
        }
    }

    fn environment(&mut self, i: &Item, old: &Path, e: &serde_json::Value, list: &[&Item], needs: Vec<String>) {
        let fake = Item { facts: json!({ "packages": e["packages"] }), ..Default::default() };
        let packs: Vec<Pack> = packages::wanted(&fake).into_iter().filter(|p| packages::check(p).is_ok() && !matches!(p.name.as_str(), "pip" | "setuptools" | "wheel")).collect();
        let at = self.p.moves.path(&old.to_string_lossy()).unwrap_or_else(|| old.into());
        let python = e["python"].as_str().unwrap_or("").to_string();
        let line = python.split('.').take(2).collect::<Vec<_>>().join(".");
        let from = list.iter().filter(|o| o.fact("tool") == "python" && o.version.starts_with(&line)).flat_map(|o| self.after_install(o)).next();
        let id = format!("venv:{}:{}", i.id, tag(&old.to_string_lossy()));
        let n = packs.len() as u64;
        let mut st = self.step(id, i, Action::Environment { at: at.clone(), python: line.clone(), list: packs }, Undo::A).clone();
        (st.needs, st.detail) = ([needs, from.into_iter().collect()].concat(), format!("Python {line} environment at {}, with {}", at.display(), count(n, "package", "packages")));
        *self.p.steps.last_mut().expect("just added") = st;
    }

    fn clone(&mut self, i: &Item, r: Repository, list: &[&Item]) -> Option<String> {
        let original = i.location.display().to_string();
        let w = Wanted { id: i.id.clone(), name: i.name.clone(), item: i.id.clone(), kind: Kind::Project, original: self.shown(&i.location), known: known_of(&self.x.manifest.folders, &i.location), volume: self.x.manifest.volumes.iter().find(|d| d.volume.letter == i.drive).map(|d| d.volume.clone()).unwrap_or_default(), bytes: i.bytes, ..Default::default() };
        // Beside a sibling that already has a place, when there is one.
        let by_move = (!self.r.destinations.contains_key(&i.id)).then(|| self.p.moves.path(&original)).flatten();
        let res = match by_move {
            Some(now) => Resolved { id: i.id.clone(), name: i.name.clone(), was: self.shown(&i.location), now: Some(now), how: "Beside the other things from there".into(), sure: Sure::High, ..Default::default() },
            None => places::resolve(self.x.m, &w, &self.r.destinations, &self.r.template),
        };
        let now = res.now.clone();
        if now.is_none() {
            self.p.questions.push(Question { kind: "place".into(), about: i.id.clone(), name: i.name.clone(), text: format!("Where should it go? It was at {}. {}", res.was, res.how), options: res.options.clone(), bytes: i.bytes, ..Default::default() });
        } else if let Some(p) = &now {
            self.x.manifest.moved(&mut self.p.moves, Path::new(&original), p);
        }
        self.p.places.push(res);
        let to = now?;
        let git: Vec<String> = list.iter().filter(|o| o.fact("tool") == "git" || o.adapter == "core.git").flat_map(|o| self.after_install(o)).collect();
        let (url, branch) = (r.remotes.first().map(|x| x.1.clone()).unwrap_or_default(), r.branch.clone());
        let id = format!("clone:{}", i.id);
        let st = self.step(id.clone(), i, Action::Clone { repository: r, to: to.clone() }, Undo::A);
        (st.needs, st.bytes, st.detail) = (git, i.bytes, format!("From {}{}, to {}", url.trim_start_matches("https://"), if branch.is_empty() { String::new() } else { format!(", branch {branch}") }, to.display()));
        Some(id)
    }

    fn drivers(&mut self, list: &[&Item]) {
        let saved: Vec<(&&Item, hardware::Driver)> = list.iter().filter(|i| i.kind == Kind::Driver).filter_map(|i| Some((i, serde_json::from_value(i.facts["driver"].clone()).ok()?))).collect();
        let picks = hardware::choose(&saved.iter().map(|s| s.1.clone()).collect::<Vec<_>>(), self.x.hardware);
        for ((i, d), c) in saved.iter().zip(picks) {
            let wanted = self.r.anyway.get(&i.id).copied().unwrap_or(c.selected);
            let location = self.at(i).first().map(|a| a.0.clone());
            if let (true, Some(location)) = (wanted, location.filter(|l| self.root(l).is_some())) {
                let st = self.step(format!("driver:{}", i.id), i, Action::Driver { location, name: d.original.clone(), version: d.version.clone(), ids: d.ids.clone() }, Undo::B);
                (st.admin, st.detail, st.bytes) = (true, format!("{} {}. {}", d.provider, d.version, c.note), i.bytes);
            } else {
                self.p.skipped.push((i.id.clone(), i.name.clone(), c.note.clone()));
            }
            self.p.drivers.push(c);
        }
    }

    fn windows(&mut self, list: &[&Item]) {
        let mut features: Vec<String> = vec![];
        for i in list.iter().filter(|i| i.adapter == "core.windows.features") {
            for f in i.facts["features"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) {
                let Some(title) = prefs::FEATURES.iter().find(|x| x.0 == f).map(|x| x.1) else { continue };
                let id = format!("feature:{f}");
                let st = self.step(id.clone(), i, Action::Feature { name: f.into() }, Undo::B);
                (st.admin, st.name, st.detail) = (true, title.into(), "Turned on in Windows. It may ask for a restart".into());
                features.push(id);
            }
        }
        for i in list {
            match i.adapter.as_str() {
                "core.windows.settings" => {
                    let values: Vec<prefs::Saved> = serde_json::from_value(i.facts["values"].clone()).unwrap_or_default();
                    let n = values.len() as u64;
                    let st = self.step(format!("settings:{}", i.id), i, Action::Settings { values }, Undo::A);
                    st.detail = count(n, "setting", "settings");
                }
                _ if i.kind == Kind::Wsl => {
                    let Some(location) = self.at(i).first().map(|a| a.0.clone()).filter(|l| self.root(l).is_some()) else {
                        self.skip(i, "Its files are not in this backup.");
                        continue;
                    };
                    let name = i.fact("distribution").to_string();
                    let base = self.r.destinations.get(&i.id).and_then(|d| places::fill(self.x.m, d).ok()).unwrap_or_else(|| self.x.m.local().join("WSL").join(iterum_format::safe::safe_name(&name)));
                    let st = self.step(format!("wsl:{}", i.id), i, Action::Wsl { location, name, to: base.clone(), version: i.facts["version"].as_u64() }, Undo::B);
                    (st.bytes, st.needs, st.detail) = (i.bytes, features.iter().filter(|f| f.contains("Linux") || f.contains("VirtualMachinePlatform")).cloned().collect(), format!("Imported with Windows’ own tool, to {}", base.display()));
                }
                _ if i.kind == Kind::Docker => {
                    let Some(location) = self.at(i).first().map(|a| a.0.clone()).filter(|l| self.root(l).is_some()) else {
                        self.skip(i, "Its files are not in this backup.");
                        continue;
                    };
                    let docker: Vec<String> = list.iter().filter(|o| o.fact("tool") == "docker" || o.adapter == "core.docker").flat_map(|o| self.after_install(o)).collect();
                    let st = self.step(format!("volume:{}", i.id), i, Action::Volume { location, name: i.fact("volume").into() }, Undo::B);
                    (st.bytes, st.needs, st.detail) = (i.bytes, docker, "Docker has to be running for this".into());
                }
                _ => {}
            }
        }
    }

    fn variables(&mut self, list: &[&Item]) {
        let Some(i) = list.iter().find(|i| i.kind == Kind::Variables) else { return };
        let old = &self.x.manifest.environment;
        let mut moves = self.p.moves.clone();
        // Programs that are here already have their own place.
        for (o, p) in self.x.manifest.items.iter().filter_map(|o| Some((o, self.x.present.get(&o.id)?))) {
            if o.location.components().count() > 2 && p.location.components().count() > 2 {
                self.x.manifest.moved(&mut moves, &o.location, &p.location);
            }
        }
        let mut changes = env::merge(self.x.m, old, &|s| moves.value(s));
        // Folders that will be there: on this PC now, filled by this restore, or made by an installer.
        let coming: Vec<PathBuf> = moves.0.iter().map(|m| m.1.clone()).chain(list.iter().filter(|o| self.installs.contains_key(&o.id) && o.location.components().count() > 2).map(|o| o.location.clone())).collect();
        let mut dead = vec![];
        changes.retain(|c| {
            let key = match c {
                Change::Set { scope, name, .. } => format!("{scope}:{name}"),
                Change::AddPath { scope, path, .. } => {
                    let p = PathBuf::from(env::expand(self.x.m, &old.variables, path));
                    if !p.is_dir() && !coming.iter().any(|c| starts_with(&p, c)) {
                        dead.push(path.clone());
                        return false;
                    }
                    format!("{scope}:PATH:{path}")
                }
                _ => return true,
            };
            // These two break other Python versions, so they only come back when asked for.
            let python = matches!(c, Change::Set { name, .. } if name.eq_ignore_ascii_case("PYTHONHOME") || name.eq_ignore_ascii_case("PYTHONPATH")) && self.r.mode != Mode::Manual;
            !python && !self.r.without_variables.contains(&key)
        });
        let after: Vec<String> = self.p.steps.iter().filter(|s| matches!(s.action, Action::Install { .. } | Action::Setup { .. } | Action::Release { .. } | Action::Files { .. } | Action::Clone { .. })).map(|s| s.id.clone()).collect();
        let secrets = old.variables.iter().filter(|v| v.secret).count() as u64;
        for scope in [env::USER, env::MACHINE] {
            let c: Vec<Change> = changes.iter().filter(|c| c.scope() == scope).cloned().collect();
            if c.is_empty() {
                continue;
            }
            let n = c.len() as u64;
            let st = self.step(format!("variables:{scope}"), i, Action::Variables { changes: c }, Undo::A);
            (st.admin, st.after, st.detail) = (scope == env::MACHINE, after.clone(), format!("{} for {}", count(n, "change", "changes"), if scope == env::MACHINE { "everybody on this PC" } else { "you" }));
            if !dead.is_empty() && scope == env::USER {
                st.notes.push(Limit { code: None, text: format!("{} left out, because the folders are not on this PC: {}.", count(dead.len() as u64, "PATH entry is", "PATH entries are"), dead.join(", ")) });
            }
            if secrets > 0 && scope == env::USER {
                st.notes.push(Limit { code: None, text: format!("{} not brought back this way.", count(secrets, "variable looks like a secret and is", "variables look like secrets and are")) });
            }
        }
    }

    /// Keys are never chosen for a restore: they come out of the vault, all from one page.
    fn keys(&mut self) {
        let l: Vec<(&Item, crate::keys::Key)> = self.x.manifest.items.iter().filter_map(|i| Some((i, crate::keys::of(i)?))).filter(|(_, k)| k.weight != crate::keys::Weight::Easy && k.stuck.is_empty()).collect();
        // Somebody who picks a few things by hand picks keys as well, or not.
        let Some((first, _)) = l.first().filter(|_| self.r.items.as_ref().is_none_or(|s| l.iter().any(|(i, _)| s.contains(&i.id)))) else { return };
        let names: Vec<&str> = l.iter().map(|(i, _)| i.name.as_str()).collect();
        let first = Item { name: "Your keys".into(), ..(*first).clone() };
        let facts = json!({ "names": names, "vault": self.x.snapshot.records.contains_key("vault") });
        let st = self.step("person:keys".into(), &first, person("key", facts), Undo::E);
        (st.help, st.detail) = (3, format!("{} from your vault", count(l.len() as u64, "key", "keys")));
    }

    /// Work that ends in a task for the person.
    fn people(&mut self, list: &[&Item]) {
        for i in list {
            let needs = self.after_install(i);
            let has_install = self.installs.contains_key(&i.id) || self.x.present.contains_key(&i.id);
            let task = |kind: &str, detail: &str, facts: serde_json::Value| (kind.to_string(), detail.to_string(), facts);
            let t = match i.adapter.as_str() {
                "core.browser.chromium" => Some(task("browser_passwords", "Passwords and sign-ins need you", json!({ "browser": i.fact("browser"), "page": i.fact("password_page"), "extensions": i.facts["extensions"], "tabs": i.facts["open_tabs"] }))),
                "core.windows.shares" => Some(task("shares", "Windows may ask for the network password", i.facts.clone())),
                "core.windows.pins" => Some(task("pins", "Only you can pin apps", i.facts.clone())),
                "core.windows.defaults" => Some(task("defaults", "Windows wants you to choose these yourself", i.facts.clone())),
                "core.windows.wifi" => Some(task("wifi", "Type the passwords when you connect", json!({ "networks": i.facts["networks"].as_array().into_iter().flatten().map(|n| n["name"].clone()).collect::<Vec<_>>() }))),
                "core.task" => Some(task("scheduled_task", "It runs by itself, so you decide", i.facts.clone())),
                "core.key" => None, // All of them together, below.
                _ if matches!(i.kind, Kind::App | Kind::Tool | Kind::MyApp) && !has_install && self.at(i).is_empty() => Some(task("install", "Install it yourself", json!({ "name": i.name, "version": i.version, "publisher": i.publisher, "url": i.source.url }))),
                _ if matches!(i.kind, Kind::App | Kind::Tool) && i.limits.iter().any(|l| l.code == Some(Code::LicenseRequired)) => Some(task("licence", "Enter its licence again", json!({ "name": i.name }))),
                _ if matches!(i.kind, Kind::App | Kind::Tool) && i.limits.iter().any(|l| l.code == Some(Code::SessionNotPortable)) => Some(task("sign_in", "Sign in again", json!({ "name": i.name }))),
                _ => None,
            };
            if let Some((kind, detail, facts)) = t {
                let notes = i.limits.clone();
                let st = self.step(format!("person:{}", i.id), i, person(&kind, facts), Undo::E);
                (st.help, st.needs, st.detail, st.notes) = (if kind == "sign_in" { 2 } else { 3 }, needs, detail, notes);
            }
        }
    }

    /// What somebody needs to start working again.
    fn essentials(&mut self, list: &[&Item]) {
        let now = self.x.manifest.time;
        let days = |i: &Item, d: i64| i.last_used.is_some_and(|t| now - t < d * 86400);
        let mut first: HashSet<String> = HashSet::new();
        let browser = list.iter().filter(|i| i.kind == Kind::Browser).max_by_key(|i| i.last_used);
        first.extend(browser.map(|b| b.id.clone()));
        for i in list {
            let yes = match i.kind {
                Kind::Driver => matches!(i.family.as_str(), "driver-net" | "driver-bluetooth"),
                Kind::App | Kind::MyApp => days(i, 14) && i.bytes < 8 << 30,
                Kind::Project => days(i, 30) && i.bytes < 4 << 30,
                Kind::Folder => i.bytes < 4 << 30 && i.parts.iter().any(|p| matches!(p.known.as_ref().map(|k| k.0.as_str()), Some("desktop" | "documents"))),
                _ => false,
            };
            if yes {
                first.insert(i.id.clone());
            }
        }
        let projects: Vec<String> = list.iter().filter(|i| i.kind == Kind::Project && first.contains(&i.id)).map(|i| i.id.clone()).collect();
        first.extend(list.iter().filter(|i| i.kind == Kind::Tool && (i.used_by.iter().any(|u| projects.contains(u)) || (!projects.is_empty() && i.fact("tool") == "git"))).map(|i| i.id.clone()));
        for (id, yes) in &self.r.essential {
            if *yes { first.insert(id.clone()) } else { first.remove(id) };
        }
        for s in &mut self.p.steps {
            s.essential = first.contains(&s.item);
        }
        // Whatever an essential step needs is essential too.
        loop {
            let more: HashSet<String> = self.p.steps.iter().filter(|s| s.essential).flat_map(|s| s.needs.clone()).collect();
            let mut changed = false;
            for s in self.p.steps.iter_mut().filter(|s| !s.essential && more.contains(&s.id)) {
                (s.essential, changed) = (true, true);
            }
            if !changed {
                break;
            }
        }
    }

    /// Prerequisites first, essentials before the rest, and the same order every time.
    fn order(&mut self) {
        let rank = |s: &Step| match s.action {
            Action::Driver { .. } => 0,
            Action::Settings { .. } | Action::Feature { .. } => 1,
            Action::Install { .. } | Action::Setup { .. } | Action::Release { .. } => 2,
            Action::Files { .. } | Action::Registry { .. } | Action::Paths { .. } | Action::Fonts { .. } | Action::Clone { .. } => 3,
            Action::Packages { .. } | Action::Environment { .. } | Action::Wsl { .. } | Action::Volume { .. } => 4,
            Action::Variables { .. } => 5,
            Action::Person { .. } => 6,
        };
        let ids: HashSet<String> = self.p.steps.iter().map(|s| s.id.clone()).collect();
        for s in &mut self.p.steps {
            s.needs.retain(|n| ids.contains(n));
            s.after.retain(|n| ids.contains(n) && *n != s.id);
            s.needs.sort();
            s.needs.dedup();
        }
        let mut left = std::mem::take(&mut self.p.steps);
        left.sort_by_key(|s| (!s.essential, rank(s), s.bytes > 4 << 30, s.name.to_lowercase(), s.id.clone()));
        let mut done: HashSet<String> = HashSet::new();
        while !left.is_empty() {
            let ready = left.iter().position(|s| s.needs.iter().chain(&s.after).all(|n| done.contains(n)));
            // A circle cannot come from the rules above. If it ever does, order gives way, not the steps.
            let n = ready.or_else(|| left.iter().position(|s| s.needs.iter().all(|n| done.contains(n)))).unwrap_or(0);
            let s = left.remove(n);
            done.insert(s.id.clone());
            self.p.steps.push(s);
        }
    }

    /// Compares with the files that are here now.
    fn conflicts(&mut self) -> Result<()> {
        let mut out = vec![];
        for s in &mut self.p.steps {
            let Action::Files { location, path, to, choices } = &s.action else { continue };
            if !to.exists() {
                continue;
            }
            let p = (self.x.preview)(location, path, to, choices)?;
            let open: Vec<_> = p.clashes.iter().filter(|c| choices.of(&c.path).is_none()).collect();
            // A newer file here is never replaced by a general rule.
            let newer = p.clashes.iter().filter(|c| c.here_is_newer && !choices.each.contains_key(&c.path) && choices.of(&c.path) == Some(Conflict::Replace)).count() as u64;
            if !open.is_empty() {
                out.push(Question { kind: "conflict".into(), about: s.id.clone(), name: s.name.clone(), text: format!("{} already here, but different.", count(open.len() as u64, "file is", "files are")), count: open.len() as u64, bytes: open.iter().map(|c| c.saved_size).sum(), files: open.iter().take(500).map(|c| (*c).clone()).collect(), ..Default::default() });
            }
            if newer > 0 {
                s.notes.push(Limit { code: Some(Code::ModifiedSince), text: format!("{} newer here than in the backup. The newer one is kept in quarantine.", count(newer, "file is", "files are")) });
            }
            (s.files, s.bytes) = (p.create + p.clashes.len() as u64, p.bytes);
        }
        self.p.questions.extend(out);
        Ok(())
    }

    fn space(&mut self) {
        let mut need: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        let windows = self.x.m.windows_drive().map(|d| d.volume.letter.clone()).unwrap_or_default();
        let mut largest = 0;
        for s in &self.p.steps {
            let at = match &s.action {
                Action::Files { to, .. } | Action::Clone { to, .. } | Action::Wsl { to, .. } => Some(to.clone()),
                Action::Install { package, .. } => package.folder.clone(),
                Action::Setup { folder, .. } | Action::Release { folder, .. } => folder.clone(),
                _ => None,
            };
            let l = at.as_deref().and_then(|p| self.x.m.drive_of(p)).map_or(windows.clone(), |d| d.volume.letter.clone());
            let e = need.entry(l).or_default();
            e.0 += s.bytes;
            if matches!(s.action, Action::Install { .. } | Action::Setup { .. } | Action::Release { .. }) {
                largest = largest.max(s.bytes);
            }
        }
        // Installers unpack on the Windows drive before they copy.
        need.entry(windows).or_default().1 = largest;
        self.p.space = need
            .into_iter()
            .filter(|(_, n)| n.0 + n.1 > 0)
            .map(|(l, (n, t))| {
                let free = self.x.m.volumes.iter().find(|d| d.volume.letter == l).map_or(0, |d| d.volume.free);
                Space { drive: l, need: n, peak: n + t, free, enough: free > n + t + (512 << 20) }
            })
            .collect();
    }
}

/// The folder of the old account that holds a path.
fn known_of(folders: &BTreeMap<String, PathBuf>, p: &Path) -> Option<(String, PathBuf)> {
    // The profile itself is a folder too, but `D:\x` is not below any of them.
    folders.iter().filter(|(n, f)| starts_with(p, f) && !matches!(n.as_str(), "windows" | "program_files" | "program_files_x86")).max_by_key(|(_, f)| f.components().count()).map(|(n, f)| (n.clone(), crate::machine::below(p, f)))
}
/// Settings files whose format Iterum understands well enough to change folders in them.
fn settings_with_paths(adapter: &str) -> &'static [&'static str] {
    match adapter {
        "core.vscode" | "core.vscode-insiders" | "core.vscodium" | "core.cursor" | "core.terminal" => &["settings.json"],
        _ => &[],
    }
}
