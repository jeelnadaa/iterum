//! Developer tools: every installation, its packages, and which projects need it.
//! Most facts are read from the files tools keep, so a scan works offline, in rescue mode and
//! without starting anything. Programs are only asked for their version, and only on a live PC.

use crate::backup::matches;
use crate::items::*;
use crate::machine::{Hive, Machine, same_path, starts_with};
use crate::{env, projects, recipes, win};
use iterum_format::Code;
use rayon::prelude::*;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub family: String,
    pub commands: Vec<String>,
    pub ask: Vec<String>,
    pub winget: String,
    pub line: usize,
    pub folders: Vec<String>,
    pub vars: Vec<String>,
    pub support: Support,
    pub recipe: String,
    pub needs_hardware: String,
    pub database: bool,
}
pub static CATALOGUE: LazyLock<Vec<Tool>> = LazyLock::new(|| serde_yaml_ng::from_str(include_str!("../catalogue/tools.yaml")).expect("the built-in catalogue is checked by a test"));

pub fn tool(id: &str) -> Option<&'static Tool> {
    CATALOGUE.iter().find(|t| t.id == id)
}

impl Tool {
    /// The package that brings back a version, as exactly as WinGet can name it.
    pub fn package(&self, version: &str) -> String {
        let p: Vec<&str> = version.split(['.', '+', '-', '_']).collect();
        let n = |k: usize| p.iter().take(k).copied().collect::<Vec<_>>().join(".");
        // Java 8 called itself 1.8.
        let major = if self.id == "java" && version.starts_with("1.") { p.get(1).copied().unwrap_or("8").to_string() } else { n(1) };
        self.winget.replace("{1}", &major).replace("{2}", &n(2)).replace("{3}", &n(3))
    }
}
/// The part of a version that has to stay the same.
pub fn line_of(t: &Tool, version: &str) -> String {
    version.split(['.', '+', '-']).take(t.line.max(1)).collect::<Vec<_>>().join(".")
}

/// One installation, before it becomes an item.
#[derive(Default)]
struct One {
    at: PathBuf,
    version: String,
    arch: String,
    /// Which program of it to start.
    exe: PathBuf,
    detail: String,
    packages: Vec<Value>,
    facts: Value,
    /// Name to show instead of the tool's own.
    name: String,
    source: Option<Source>,
    parts: Vec<Part>,
    why: Vec<String>,
}

pub struct Ask<'a> {
    pub m: &'a Machine,
    pub path: Vec<PathBuf>,
    pub env: Vec<(String, String)>,
}

fn list(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}
fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn read_json(p: impl AsRef<Path>) -> Value {
    fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn first_version(s: &str) -> String {
    // With dots first: in “v24.4.0” a single pattern would stop at the 24.
    static DOTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(\.\d+)+([._-]?(rc|beta|alpha|preview|dev)[.\d]*)?").expect("valid"));
    static ONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bv?(\d{2,})\b").expect("valid"));
    DOTS.find(s).map(|m| m.as_str().to_string()).or_else(|| ONE.captures(s).map(|c| c[1].to_string())).unwrap_or_default()
}

impl Ask<'_> {
    fn var(&self, n: &str) -> Option<PathBuf> {
        self.env.iter().find(|v| v.0.eq_ignore_ascii_case(n)).map(|v| PathBuf::from(&v.1)).filter(|p| p.is_absolute())
    }
    /// Turns the catalogue's folder patterns into folders that exist.
    fn folders(&self, t: &Tool) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = t.vars.iter().filter(|v| v.ends_with("HOME") || v.ends_with("ROOT") || v.ends_with("PATH")).filter_map(|v| self.var(v)).filter(|p| p.is_dir()).collect();
        for f in &t.folders {
            let roots: Vec<(PathBuf, &str)> = if let Some(r) = f.strip_prefix("~/") {
                vec![(self.m.profile(), r)]
            } else if let Some((k, r)) = [("Program Files (x86)/", "program_files_x86"), ("Program Files/", "program_files"), ("ProgramData/", "program_data")].iter().find_map(|(p, k)| f.strip_prefix(p).map(|r| (k, r))) {
                self.m.folder(k).map(|p| (p.to_path_buf(), r)).into_iter().collect()
            } else {
                self.m.volumes.iter().filter(|v| v.volume.kind != "network").map(|v| (v.mount.clone(), f.as_str())).collect()
            };
            for (root, rest) in roots {
                let mut at = vec![root];
                for part in rest.split('/') {
                    at = if part.contains('*') { at.iter().flat_map(|d| list(d)).filter(|p| p.is_dir() && matches(part, &name(p))).collect() } else { at.into_iter().map(|d| d.join(part)).filter(|d| d.is_dir()).collect() };
                }
                out.extend(at);
            }
        }
        unique(out)
    }
    fn on_path(&self, command: &str) -> Vec<PathBuf> {
        win::find_in(command.as_ref(), &self.path, ".COM;.EXE;.BAT;.CMD").into_iter().filter(|p| !env::is_placeholder(self.m, p)).collect()
    }
    fn ask_version(&self, exe: &Path, args: &[String]) -> String {
        if !self.m.live || args.is_empty() {
            return String::new();
        }
        win::run(exe, args, Duration::from_secs(15)).ok().filter(|r| !r.timed_out).map(|r| first_version(&r.both())).unwrap_or_default()
    }
}

fn unique(v: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for p in v {
        let p: PathBuf = p.components().collect();
        if !out.iter().any(|o| same_path(o, &p)) {
            out.push(p);
        }
    }
    out
}

/// All tools on the PC. `projects` decide which versions are needed; `apps` are matched so that
/// nothing appears twice.
pub fn find(m: &Machine, projects: &[Item], apps: &mut Vec<Item>) -> Vec<Item> {
    let e = env::read(m, &[]);
    let a = Ask { m, path: env::folders(m), env: e.variables.iter().map(|v| (v.name.clone(), v.value.clone())).collect() };
    let mut out: Vec<Item> = CATALOGUE.par_iter().flat_map_iter(|t| all_of(&a, t)).collect();
    out.extend(visual_studio(&a));
    out.extend(jetbrains(&a));
    choose(&a, &mut out, projects);
    absorb(&mut out, apps);
    out.extend(unrecognised(&a, &out, apps));
    out
}

fn all_of(a: &Ask, t: &Tool) -> Vec<Item> {
    let ones = match t.id.as_str() {
        "python" => python(a),
        "java" => java(a),
        "node" => node(a),
        "rust" => rust(a),
        "dotnet" => dotnet(a),
        "go" => go(a, t),
        "uv" => uv(a, t),
        "pipx" => pipx(a, t),
        "conda" => conda(a, t),
        "android" => android(a, t),
        "ollama" => ollama(a, t),
        _ => generic(a, t),
    };
    ones.into_iter().map(|o| to_item(a, t, o)).collect()
}
/// The installations of one tool, for checking a result.
pub fn find_one(m: &Machine, t: &Tool) -> Vec<Item> {
    let e = env::read(m, &[]);
    let a = Ask { m, path: env::folders(m), env: e.variables.iter().map(|v| (v.name.clone(), v.value.clone())).collect() };
    let mut out = all_of(&a, t);
    choose(&a, &mut out, &[]);
    out
}

fn to_item(a: &Ask, t: &Tool, o: One) -> Item {
    let mut facts = o.facts;
    if !facts.is_object() {
        facts = json!({});
    }
    facts["tool"] = json!(t.id);
    facts["exe"] = json!(o.exe);
    if !o.packages.is_empty() {
        facts["packages"] = json!(o.packages);
    }
    let vars: BTreeMap<&String, String> = t.vars.iter().filter_map(|v| a.env.iter().find(|e| e.0.eq_ignore_ascii_case(v)).map(|e| (v, e.1.clone()))).collect();
    if !vars.is_empty() {
        facts["vars"] = json!(vars);
    }
    let nice = if o.name.is_empty() { t.name.clone() } else { o.name };
    let arch = if o.arch.is_empty() { win::exe_info(&o.exe).arch } else { o.arch };
    let mut i = Item {
        id: format!("tool:{}:{}", t.id, tag(&format!("{}{}", o.at.display(), o.version))),
        kind: Kind::Tool,
        tab: Tab::Dev,
        name: nice.clone(),
        version: o.version.clone(),
        drive: a.m.drive_of(&o.at).map(|d| d.volume.letter.clone()).unwrap_or_default(),
        scope: if a.m.folder("profile").is_some_and(|p| starts_with(&o.at, p)) { "user" } else { "machine" }.into(),
        location: o.at,
        arch,
        family: format!("tool-{}", t.id),
        group: if o.packages.is_empty() { Group::Again } else { Group::Hard },
        selected: true,
        support: t.support,
        policy: Policy::SameLine,
        adapter: format!("core.tool.{}", t.id),
        returns: match t.support {
            Support::Listed => Return::Own,
            _ => Return::Auto,
        },
        source: o.source.unwrap_or_else(|| if t.winget.is_empty() { Source::default() } else { Source { kind: "winget".into(), id: t.package(&o.version), sure: 85, ..Default::default() } }),
        parts: o.parts,
        why: o.why,
        facts,
        ..Default::default()
    };
    if t.support == Support::Listed {
        i.limits.push(Limit { code: None, text: format!("{} is on the list so you don’t forget it. You install it again yourself.", t.name) });
    }
    if t.database {
        i.limits.push(Limit { code: None, text: "Its databases are not copied while it runs. Export them with the database’s own tool, and add the export to the backup.".into() });
        i.returns = Return::Help;
    }
    if !t.needs_hardware.is_empty() {
        i.facts["hardware"] = json!(t.needs_hardware);
    }
    if let Some(r) = recipes::BUILT_IN.iter().find(|r| r.id == t.recipe) {
        let (support, returns, adapter) = (i.support, i.returns, i.adapter.clone());
        recipes::apply(a.m, r, &mut i);
        (i.support, i.adapter) = (support, adapter);
        i.policy = Policy::SameLine;
        if i.returns == Return::Help && returns == Return::Auto && !r.signs_in {
            i.returns = returns;
        }
    }
    let n = i.facts["packages"].as_array().map_or(0, Vec::len);
    let mut d = vec![i.version.clone(), i.arch.clone()];
    if !o.detail.is_empty() {
        d.push(o.detail);
    }
    if n > 0 {
        d.push(count(n as u64, "package", "packages"));
    }
    i.detail = d.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    i
}

/// Marks the default, counts the projects that need each version, and suggests which to keep.
fn choose(a: &Ask, items: &mut [Item], projects: &[Item]) {
    let ids: Vec<String> = CATALOGUE.iter().map(|t| t.id.clone()).collect();
    for id in ids {
        let mut of: Vec<usize> = (0..items.len()).filter(|&i| items[i].fact("tool") == id).collect();
        if of.is_empty() {
            continue;
        }
        let command = tool(&id).and_then(|t| t.commands.first()).cloned().unwrap_or_default();
        let first = a.on_path(&command).into_iter().next();
        if let Some(&d) = first.as_ref().and_then(|f| of.iter().find(|&&i| starts_with(f, &items[i].location))) {
            items[d].is_default = true;
        }
        for p in projects {
            for need in &p.needs {
                let (t, v) = need.split_once(' ').unwrap_or((need, ""));
                if t != id {
                    continue;
                }
                // The best match is used, not every version that would do.
                of.sort_by_key(|&i| (!items[i].is_default, items[i].version.clone()));
                let fit = of.iter().find(|&&i| v.is_empty() || projects::satisfies(&items[i].version, v)).copied();
                if let Some(i) = fit
                    && !items[i].used_by.contains(&p.id)
                {
                    items[i].used_by.push(p.id.clone());
                }
            }
        }
        let many = of.len() > 1;
        for &i in &of {
            let it = &mut items[i];
            let n = it.used_by.len();
            if it.is_default && many {
                it.why.insert(0, "Default.".into());
            }
            if n > 0 {
                it.why.insert(usize::from(it.is_default && many), if n == 1 { format!("Used by {}.", projects.iter().find(|p| p.id == it.used_by[0]).map_or("1 project", |p| &p.name)) } else { format!("Used by {n} projects.") });
            }
            if many && n == 0 && !it.is_default {
                it.selected = false;
                it.why.push("Not used by any project found.".into());
            } else if it.why.is_empty() {
                it.why.push(if it.is_default { "Ready to use in any terminal.".into() } else { "Installed on this PC.".into() });
            }
        }
    }
}

/// A tool that also has an entry in “Installed apps” takes over its uninstall record.
fn absorb(tools: &mut [Item], apps: &mut Vec<Item>) {
    apps.retain(|app| {
        let e = &app.facts["uninstall"];
        for t in tools.iter_mut() {
            let id = t.fact("tool").to_string();
            let same_place = !app.location.as_os_str().is_empty() && (same_path(&app.location, &t.location) || (app.location.components().count() > 2 && starts_with(&t.location, &app.location)));
            let package = !t.source.id.is_empty() && t.source.kind == "winget" && t.source.id.eq_ignore_ascii_case(&app.source.id);
            let n = app.name.to_lowercase();
            // The python.org installer leaves one entry without a folder, and hides one per component.
            let by_name = match id.as_str() {
                "python" => n.starts_with(&format!("python {}", t.version)),
                "node" => n == "node.js" && app.version == t.version,
                "go" => n.starts_with("go programming language") && n.contains(&t.version),
                "java" => false,
                _ => n == t.name.to_lowercase() && (t.version.is_empty() || app.version.starts_with(&t.version) || t.version.starts_with(&app.version)),
            };
            if (same_place && !e.is_null()) || package || by_name {
                if !e.is_null() {
                    t.facts["uninstall"] = e.clone();
                }
                if t.source.kind.is_empty() || (app.source.kind == "winget" && t.source.kind == "winget" && app.source.sure >= t.source.sure) {
                    t.source = app.source.clone();
                }
                if t.publisher.is_empty() {
                    t.publisher = app.publisher.clone();
                }
                t.last_used = t.last_used.or(app.last_used);
                for p in &app.parts {
                    if !t.parts.iter().any(|x| x.location == p.location) {
                        t.parts.push(p.clone());
                    }
                }
                return false;
            }
        }
        true
    });
}

/// Folders on PATH that nothing explains.
fn unrecognised(a: &Ask, tools: &[Item], apps: &[Item]) -> Vec<Item> {
    let m = a.m;
    let windows = |p: &Path| m.folder("windows").is_some_and(|w| starts_with(p, w)) || starts_with(p, &m.local().join(r"Microsoft\WindowsApps"));
    let managed = [m.local().join(r"Microsoft\WinGet"), m.profile().join("scoop"), m.profile().join(".cargo"), m.roaming().join("npm"), m.profile().join(r".dotnet\tools"), m.folder("program_data").unwrap_or(Path::new("")).join("chocolatey"), m.folder("program_files").unwrap_or(Path::new("")).join(r"Common Files\Oracle\Java")];
    let mut out = vec![];
    for d in unique(a.path.clone()) {
        if !d.is_dir() || windows(&d) || managed.iter().any(|x| !x.as_os_str().is_empty() && starts_with(&d, x)) || tools.iter().chain(apps).any(|i| !i.location.as_os_str().is_empty() && (starts_with(&d, &i.location) || starts_with(&i.location, &d))) {
            continue;
        }
        let exes: Vec<PathBuf> = list(&d).into_iter().filter(|p| p.extension().is_some_and(|e| ["exe", "cmd", "bat", "ps1"].iter().any(|x| e.eq_ignore_ascii_case(x)))).collect();
        if exes.is_empty() {
            continue;
        }
        let one = exes.len() == 1;
        let (bytes, newest) = exes.iter().filter_map(|p| fs::metadata(p).ok()).fold((0, 0), |s, f| (s.0 + f.len(), s.1.max(f.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64))));
        let label = if one { name(&exes[0]) } else { name(&d) };
        let mut i = Item {
            id: format!("unknown:{}:{}", slug(&label), tag(&d.to_string_lossy())),
            kind: Kind::Tool,
            tab: Tab::Unsure,
            name: format!("Unrecognised tool: {label}"),
            detail: format!("{}, on PATH", if one { exes[0].display() } else { d.display() }),
            location: d.clone(),
            drive: m.drive_of(&d).map(|x| x.volume.letter.clone()).unwrap_or_default(),
            bytes,
            files: exes.len() as u64,
            last_used: (newest > 0).then_some(newest),
            group: Group::Unsure,
            returns: Return::None,
            support: Support::Listed,
            adapter: "core.portable".into(),
            facts: json!({ "programs": exes.iter().map(|p| name(p)).take(20).collect::<Vec<_>>(), "exe": exes[0], "portable": true }),
            parts: vec![Part { role: "program".into(), location: format!("loc:program-{}", tag(&d.to_string_lossy())), path: d, ..Default::default() }],
            why: vec!["Not in the catalogue, but a terminal can start it.".into()],
            ..Default::default()
        };
        i.limit(Code::ToolUnrecognised, "Iterum doesn’t know this tool. Name it, copy its folder or skip it.");
        out.push(i);
    }
    out
}

// ---- adapters --------------------------------------------------------------------------

fn generic(a: &Ask, t: &Tool) -> Vec<One> {
    let mut out: Vec<One> = vec![];
    for c in &t.commands {
        for exe in a.on_path(c) {
            let d = exe.parent().unwrap_or(&exe).to_path_buf();
            // Shims all live in one folder; what they start is somewhere else.
            let shim = ["shims", r"chocolatey\bin", r"winget\links"].iter().any(|s| d.to_string_lossy().to_lowercase().ends_with(s));
            let home = if !shim && matches!(name(&d).to_lowercase().as_str(), "bin" | "cmd" | "scripts") { d.parent().unwrap_or(&d).into() } else if shim { exe.clone() } else { d };
            let home = if t.id == "cuda" || t.id == "git" || !starts_with(&home, &a.m.profile().join(".local")) { home } else { exe.clone() };
            if !out.iter().any(|o| starts_with(&home, &o.at) || starts_with(&o.at, &home)) {
                out.push(One { at: home, exe, ..Default::default() });
            }
        }
    }
    for d in a.folders(t) {
        if !out.iter().any(|o| starts_with(&o.at, &d) || starts_with(&d, &o.at)) {
            let exe = t.commands.iter().flat_map(|c| win::find_in(c.as_ref(), &[d.join("bin"), d.join("cmd"), d.clone()], ".EXE;.CMD;.BAT")).next().unwrap_or_default();
            out.push(One { at: d, exe, ..Default::default() });
        }
    }
    for o in &mut out {
        let from_name = first_version(&name(&o.at));
        o.version = if o.exe.as_os_str().is_empty() { String::new() } else { a.ask_version(&o.exe, &t.ask) };
        if o.version.is_empty() {
            o.version = if from_name.is_empty() && !o.exe.as_os_str().is_empty() { win::exe_info(&o.exe).version } else { from_name };
        }
    }
    if t.id == "windows-sdk" {
        // Each SDK version stands beside the others in one folder.
        out = out.into_iter().flat_map(|o| list(&o.at.join("Include")).into_iter().filter(|p| name(p).starts_with("10.")).map(move |p| One { at: o.at.clone(), version: name(&p).trim_end_matches(".0").into(), arch: "x64".into(), ..Default::default() }).collect::<Vec<_>>()).collect();
    }
    out
}

/// Packages of one Python, from their own records. Those from an address keep that address.
fn pip_packages(site: &Path) -> Vec<Value> {
    list(site)
        .into_iter()
        .filter_map(|d| {
            let n = name(&d);
            let (p, v) = n.strip_suffix(".dist-info")?.rsplit_once('-')?;
            if matches!(p.to_lowercase().as_str(), "pip" | "setuptools" | "wheel") {
                return None;
            }
            // Only what the person asked for by name; the rest follows by itself.
            let asked = d.join("REQUESTED").exists();
            let u = read_json(d.join("direct_url.json"));
            let url = u["url"].as_str().map(|url| {
                let clean = projects::clean_url(url);
                match u["vcs_info"]["commit_id"].as_str() {
                    Some(c) => format!("git+{clean}@{c}"),
                    None => clean,
                }
            });
            Some(json!({ "name": p, "version": v, "asked": asked, "url": url }))
        })
        .collect()
}

fn python(a: &Ask) -> Vec<One> {
    let mut found: Vec<(PathBuf, String)> = vec![];
    for (h, p) in [(Hive::User, r"Software\Python\PythonCore"), (Hive::Software, r"Python\PythonCore"), (Hive::Software32, r"Python\PythonCore")] {
        let Some(k) = a.m.key(h, p) else { continue };
        for v in k.enum_keys().flatten() {
            let Ok(d) = k.open_subkey(format!(r"{v}\InstallPath")).and_then(|i| i.get_value::<String, _>("")) else { continue };
            let full = k.open_subkey(&v).and_then(|i| i.get_value::<String, _>("Version")).unwrap_or(v);
            found.push((PathBuf::from(d.trim_end_matches('\\')), full));
        }
    }
    found.extend(a.on_path("python").into_iter().filter_map(|p| Some((p.parent()?.to_path_buf(), String::new()))));
    let mut out: Vec<One> = vec![];
    for (d, v) in found {
        let exe = d.join("python.exe");
        let l = d.to_string_lossy().to_lowercase();
        // Environments and Pythons kept by a version manager belong to those.
        if fs::symlink_metadata(&exe).is_err() || d.join("pyvenv.cfg").exists() || d.parent().is_some_and(|p| p.join("pyvenv.cfg").exists()) || l.contains(r"\uv\python\") || d.join("conda-meta").exists() || out.iter().any(|o| same_path(&o.at, &d)) {
            continue;
        }
        let info = win::exe_info(&exe).version;
        // The file says 3.12.8150.1013; the third part holds the patch number and more.
        let from_file = first_version(&info).splitn(4, '.').take(3).collect::<Vec<_>>().join(".");
        let version = [first_version(&v), a.ask_version(&exe, &["--version".into()])].into_iter().find(|x| x.matches('.').count() >= 2).unwrap_or(if v.is_empty() { from_file } else { v });
        let store = l.contains("windowsapps");
        out.push(One { packages: pip_packages(&d.join(r"Lib\site-packages")), detail: if store { "Microsoft Store" } else { "python.org" }.into(), at: d, exe, version, ..Default::default() });
    }
    out
}

fn java(a: &Ask) -> Vec<One> {
    let mut homes: Vec<PathBuf> = [a.var("JAVA_HOME"), a.var("JDK_HOME")].into_iter().flatten().collect();
    homes.extend(a.on_path("java").iter().filter_map(|p| fs::canonicalize(p).ok()?.parent()?.parent().map(|d| PathBuf::from(d.to_string_lossy().trim_start_matches(r"\\?\")))));
    for base in ["program_files", "program_files_x86"].iter().filter_map(|f| a.m.folder(f)) {
        for v in ["Java", "Eclipse Adoptium", "AdoptOpenJDK", "Microsoft", "Zulu", "Amazon Corretto", "BellSoft", "OpenJDK"] {
            homes.extend(list(&base.join(v)));
        }
    }
    homes.extend(list(&a.m.profile().join(".jdks")));
    for d in a.m.volumes.iter().map(|v| &v.mount) {
        homes.extend(list(&d.join("Java")));
    }
    unique(homes)
        .into_iter()
        // Oracle leaves a link called “latest” beside the real folders.
        .filter(|h| !fs::symlink_metadata(h).is_ok_and(|m| m.file_type().is_symlink()))
        .filter_map(|h| {
            let r = read(h.join("release"));
            let get = |k: &str| r.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(|v| v.trim().trim_matches('"').to_string()).unwrap_or_default();
            let v = get("JAVA_VERSION");
            (!v.is_empty()).then(|| {
                let maker = get("IMPLEMENTOR");
                let jdk = h.join(r"bin\javac.exe").exists();
                let mut o = One { version: v.replace('_', "."), arch: get("OS_ARCH").replace("x86_64", "x64").replace("amd64", "x64").replace("i586", "x86").replace("aarch64", "arm64"), exe: h.join(r"bin\java.exe"), detail: maker.clone(), name: if jdk { String::new() } else { "Java runtime".into() }, at: h, ..Default::default() };
                let major = tool("java").map(|t| t.package(&o.version)).unwrap_or_default();
                let n = major.split('.').rev().nth(1).unwrap_or("21").to_string();
                let id = match maker.as_str() {
                    m if m.contains("Microsoft") => format!("Microsoft.OpenJDK.{n}"),
                    m if m.contains("Azul") => format!("Azul.Zulu.{n}.JDK"),
                    m if m.contains("Amazon") => format!("Amazon.Corretto.{n}.JDK"),
                    m if m.contains("Oracle") => format!("Oracle.JDK.{n}"),
                    _ => major,
                };
                o.source = Some(Source { kind: "winget".into(), id, sure: 75, ..Default::default() });
                o
            })
        })
        .collect()
}

fn node(a: &Ask) -> Vec<One> {
    let mut at: Vec<(PathBuf, &str)> = a.on_path("node").iter().filter_map(|p| Some((p.parent()?.to_path_buf(), ""))).collect();
    at.extend(a.m.folder("program_files").map(|p| (p.join("nodejs"), "")));
    let nvm = a.var("NVM_HOME").unwrap_or(a.m.roaming().join("nvm"));
    at.extend(list(&nvm).into_iter().filter(|p| name(p).starts_with('v')).map(|p| (p, "nvm")));
    let fnm = a.var("FNM_DIR").unwrap_or(a.m.roaming().join("fnm"));
    at.extend(list(&fnm.join("node-versions")).into_iter().map(|p| (p.join("installation"), "fnm")));
    let volta = a.var("VOLTA_HOME").unwrap_or(a.m.local().join("Volta"));
    at.extend(list(&volta.join(r"tools\image\node")).into_iter().map(|p| (p, "Volta")));
    let mut out: Vec<One> = vec![];
    for (d, by) in at {
        let exe = d.join("node.exe");
        let link = fs::symlink_metadata(&d).is_ok_and(|m| m.is_symlink());
        // Links made by a version manager for one terminal, or its “current” link.
        if !exe.is_file() || (by.is_empty() && link) || d.to_string_lossy().contains("fnm_multishells") || out.iter().any(|o| same_path(&o.at, &d)) {
            continue;
        }
        let in_name = [name(&d), d.parent().map(name).unwrap_or_default()].into_iter().map(|n| first_version(&n)).find(|v| v.contains('.')).unwrap_or_default();
        let version = if in_name.is_empty() || by.is_empty() { win::exe_info(&exe).version } else { in_name };
        let version = version.split('.').take(3).collect::<Vec<_>>().join(".");
        let globals = if by.is_empty() { a.m.roaming().join(r"npm\node_modules") } else { d.join("node_modules") };
        out.push(One { packages: npm_packages(&globals), exe, version, detail: if by.is_empty() { "nodejs.org".into() } else { format!("through {by}") }, facts: json!({ "manager": by.to_lowercase() }), source: (!by.is_empty()).then(|| Source { kind: by.to_lowercase(), sure: 90, ..Default::default() }), at: d, ..Default::default() });
    }
    out
}
fn npm_packages(d: &Path) -> Vec<Value> {
    list(d)
        .into_iter()
        .flat_map(|p| if name(&p).starts_with('@') { list(&p) } else { vec![p] })
        .filter(|p| !matches!(name(p).as_str(), "npm" | "corepack" | ".bin"))
        .filter_map(|p| {
            let j = read_json(p.join("package.json"));
            // `npm link` leaves a link to a local project.
            let link = fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()).then(|| fs::canonicalize(&p).map(|x| x.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or_default());
            Some(json!({ "name": j["name"].as_str()?, "version": j["version"].as_str().unwrap_or(""), "asked": true, "link": link }))
        })
        .collect()
}

fn rust(a: &Ask) -> Vec<One> {
    let home = a.var("RUSTUP_HOME").unwrap_or(a.m.profile().join(".rustup"));
    let cargo = a.var("CARGO_HOME").unwrap_or(a.m.profile().join(".cargo"));
    let settings = read(home.join("settings.toml"));
    let default = settings.lines().find_map(|l| l.strip_prefix("default_toolchain = ")).unwrap_or("").trim_matches('"').to_string();
    let chains: Vec<Value> = list(&home.join("toolchains"))
        .into_iter()
        .filter(|p| p.is_dir())
        .map(|p| {
            let lib = p.join(r"lib\rustlib");
            let components: Vec<String> = read(lib.join("components")).lines().map(str::to_string).collect();
            let targets: Vec<String> = components.iter().filter_map(|c| c.strip_prefix("rust-std-").map(str::to_string)).collect();
            let link = fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink());
            json!({ "name": name(&p), "components": components, "targets": targets, "linked": link })
        })
        .collect();
    if chains.is_empty() {
        return vec![];
    }
    let packages: Vec<Value> = read_json(cargo.join(".crates2.json"))["installs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| {
            // `name 1.2.3 (registry+https://…)`, `(git+https://…#commit)` or `(path+file:///…)`
            let mut p = k.splitn(3, ' ');
            let (n, ver, src) = (p.next()?, p.next()?, p.next().unwrap_or("").trim_matches(['(', ')']));
            Some(json!({ "name": n, "version": ver, "asked": true, "url": (!src.starts_with("registry+")).then(|| src.to_string()), "features": v["features"], "all_features": v["all_features"], "no_default_features": v["no_default_features"] }))
        })
        .collect();
    let exe = cargo.join(r"bin\rustup.exe");
    let version = list(&home.join("toolchains")).iter().find(|p| name(p).starts_with(default.split('-').next().unwrap_or("stable"))).map(|p| a.ask_version(&p.join(r"bin\rustc.exe"), &["--version".into()])).unwrap_or_default();
    let mut o = One {
        version,
        detail: format!("{}, through rustup", default.split('-').next().unwrap_or("stable")),
        facts: json!({ "toolchains": chains, "default_toolchain": default, "cargo_home": cargo, "rustup_home": home }),
        packages,
        exe,
        at: cargo.clone(),
        source: Some(Source { kind: "rustup".into(), id: "Rustlang.Rustup".into(), url: "https://rustup.rs".into(), sure: 95, ..Default::default() }),
        ..Default::default()
    };
    let known = a.m.known_for(&cargo).map(|(n, r)| (n.to_string(), r));
    o.parts.push(Part { role: "config".into(), location: "loc:cargo-config".into(), path: cargo, known, include: vec!["config.toml".into(), "config".into()], ..Default::default() });
    vec![o]
}

fn dotnet(a: &Ask) -> Vec<One> {
    let mut homes: Vec<PathBuf> = a.m.folder("program_files").map(|p| p.join("dotnet")).into_iter().collect();
    homes.extend(a.var("DOTNET_ROOT"));
    homes.push(a.m.local().join(r"Microsoft\dotnet"));
    let tools: Vec<Value> = list(&a.m.profile().join(r".dotnet\tools\.store")).into_iter().filter(|p| !name(p).starts_with('.')).filter_map(|p| Some(json!({ "name": name(&p), "version": name(list(&p).first()?), "asked": true }))).collect();
    let mut out = vec![];
    for h in unique(homes) {
        let sdks: Vec<PathBuf> = list(&h.join("sdk")).into_iter().filter(|p| name(p).starts_with(|c: char| c.is_ascii_digit())).collect();
        let last = sdks.len();
        for (n, p) in sdks.into_iter().enumerate() {
            let v = name(&p);
            let mut o = One { exe: h.join("dotnet.exe"), at: p, ..Default::default() };
            // Global tools are shared, so they are listed with the newest one.
            if n + 1 == last {
                o.packages = tools.clone();
            }
            if v.contains("preview") || v.contains("rc") {
                o.source = Some(Source { kind: "winget".into(), id: "Microsoft.DotNet.SDK.Preview".into(), sure: 60, ..Default::default() });
            }
            o.version = v;
            out.push(o);
        }
    }
    out
}

fn go(a: &Ask, t: &Tool) -> Vec<One> {
    let mut at: Vec<PathBuf> = a.on_path("go").iter().filter_map(|p| p.parent()?.parent().map(Into::into)).collect();
    at.extend(a.var("GOROOT"));
    at.extend(a.m.folder("program_files").map(|p| p.join("Go")));
    let bin = a.var("GOBIN").or_else(|| a.var("GOPATH").map(|p| p.join("bin"))).unwrap_or(a.m.profile().join(r"go\bin"));
    unique(at)
        .into_iter()
        .filter_map(|h| {
            let v = read(h.join("VERSION")).lines().next()?.trim_start_matches("go").to_string();
            let exe = h.join(r"bin\go.exe");
            let packages = if a.m.live && bin.is_dir() {
                // Every Go program carries the address it was built from.
                let r = win::run(&exe, &["version".as_ref(), "-m".as_ref(), bin.as_os_str()], Duration::from_secs(60)).map(|r| r.out).unwrap_or_default();
                let mut out = vec![];
                let mut path = String::new();
                for l in r.lines() {
                    let f: Vec<&str> = l.split_whitespace().collect();
                    match f.as_slice() {
                        ["path", p] => path = p.to_string(),
                        ["mod", _, ver, ..] if !path.is_empty() => out.push(json!({ "name": std::mem::take(&mut path), "version": ver, "asked": true })),
                        _ => {}
                    }
                }
                out
            } else {
                vec![]
            };
            Some(One { exe, version: v, packages, at: h, source: Some(Source { kind: "winget".into(), id: t.winget.clone(), sure: 85, ..Default::default() }), ..Default::default() })
        })
        .collect()
}

fn uv(a: &Ask, t: &Tool) -> Vec<One> {
    let base = a.m.roaming().join("uv");
    let tools: Vec<Value> = list(&base.join("tools"))
        .into_iter()
        .filter(|p| p.join("uv-receipt.toml").exists())
        .map(|p| {
            let n = name(&p);
            let v = pip_packages(&p.join(r"Lib\site-packages")).into_iter().find(|x| x["name"].as_str().is_some_and(|s| slug(&s.replace(['_', '.'], "-")) == slug(&n.replace(['_', '.'], "-"))));
            json!({ "name": n, "version": v.as_ref().and_then(|v| v["version"].as_str()).unwrap_or(""), "asked": true, "url": v.as_ref().and_then(|v| v["url"].as_str()) })
        })
        .collect();
    let pythons: Vec<String> = list(&base.join("python")).into_iter().filter(|p| p.join("python.exe").exists() && !fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())).map(|p| name(&p)).collect();
    let mut v = generic(a, t);
    v.truncate(1);
    if let Some(o) = v.first_mut() {
        o.packages = tools;
        o.detail = if pythons.is_empty() { String::new() } else { format!("{} Pythons", pythons.len()) };
        o.facts = json!({ "pythons": pythons });
    }
    v
}

fn pipx(a: &Ask, t: &Tool) -> Vec<One> {
    let homes = [a.var("PIPX_HOME"), Some(a.m.profile().join("pipx")), Some(a.m.local().join(r"pipx\pipx")), Some(a.m.profile().join(r".local\pipx"))];
    let Some(home) = homes.into_iter().flatten().find(|h| h.join("venvs").is_dir()) else { return generic(a, t) };
    let packages: Vec<Value> = list(&home.join("venvs"))
        .into_iter()
        .filter_map(|p| {
            let j = read_json(p.join("pipx_metadata.json"));
            let main = &j["main_package"];
            let spec = main["package_or_url"].as_str().unwrap_or("").to_string();
            Some(json!({ "name": main["package"].as_str()?, "version": main["package_version"], "asked": true, "url": spec.contains("://").then_some(spec) }))
        })
        .collect();
    let g = generic(a, t).into_iter().next().unwrap_or_default();
    vec![One { at: home, exe: g.exe, version: g.version, packages, ..Default::default() }]
}

fn conda(a: &Ask, t: &Tool) -> Vec<One> {
    let mut bases = a.folders(t);
    bases.extend(a.on_path("conda").iter().filter_map(|p| p.parent()?.parent().map(Into::into)));
    unique(bases)
        .into_iter()
        .filter(|b| b.join("conda-meta").is_dir())
        .map(|b| {
            let mut envs: Vec<PathBuf> = list(&b.join("envs"));
            envs.extend(read(a.m.profile().join(r".conda\environments.txt")).lines().map(PathBuf::from));
            let envs: Vec<Value> = unique(envs)
                .into_iter()
                .filter(|e| e.join("conda-meta").is_dir() && !same_path(e, &b))
                .map(|e| {
                    let packages: Vec<String> = list(&e.join("conda-meta")).iter().filter_map(|p| name(p).strip_suffix(".json").map(str::to_string)).collect();
                    // What the person typed, without everything that came along.
                    let mut asked: Vec<String> = vec![];
                    for l in read(e.join(r"conda-meta\history")).lines() {
                        if let Some(s) = l.strip_prefix("# update specs: ").or_else(|| l.strip_prefix("# install specs: ")) {
                            asked.extend(s.trim_matches(['[', ']']).split(',').map(|x| x.trim().trim_matches(['\'', '"']).to_string()).filter(|x| !x.is_empty()));
                        }
                    }
                    asked.dedup();
                    json!({ "name": name(&e), "path": e, "packages": packages, "asked": asked, "pip": pip_packages(&e.join(r"Lib\site-packages")).into_iter().filter(|p| !p["url"].is_null()).collect::<Vec<_>>() })
                })
                .collect();
            let v = list(&b.join("conda-meta")).iter().find_map(|p| name(p).strip_prefix("conda-").filter(|r| r.starts_with(|c: char| c.is_ascii_digit())).map(first_version)).unwrap_or_default();
            let big = b.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("anaconda"));
            One { version: v, exe: b.join(r"Scripts\conda.exe"), detail: match envs.len() { 0 => String::new(), 1 => "1 environment".into(), n => format!("{n} environments") }, facts: json!({ "environments": envs }), source: Some(Source { kind: "winget".into(), id: if big { "Anaconda.Anaconda3" } else { "Anaconda.Miniconda3" }.into(), sure: 80, ..Default::default() }), at: b, ..Default::default() }
        })
        .collect()
}

fn android(a: &Ask, t: &Tool) -> Vec<One> {
    a.folders(t)
        .into_iter()
        .filter(|d| d.join("platform-tools").is_dir() || d.join("platforms").is_dir())
        .map(|d| {
            let mut p: Vec<String> = vec![];
            for g in ["platforms", "build-tools", "ndk", "cmake", "sources"] {
                p.extend(list(&d.join(g)).iter().map(|x| format!("{g};{}", name(x))));
            }
            for g in ["platform-tools", "emulator"] {
                if d.join(g).is_dir() {
                    p.push(g.into());
                }
            }
            for img in list(&d.join("system-images")) {
                for kind in list(&img) {
                    p.extend(list(&kind).iter().map(|abi| format!("system-images;{};{};{}", name(&img), name(&kind), name(abi))));
                }
            }
            let v = read(d.join(r"platform-tools\source.properties")).lines().find_map(|l| l.strip_prefix("Pkg.Revision=").map(|v| v.trim().to_string())).unwrap_or_default();
            One { version: v, exe: d.join(r"platform-tools\adb.exe"), packages: p.into_iter().map(|n| json!({ "name": n, "asked": true })).collect(), at: d, ..Default::default() }
        })
        .collect()
}

fn ollama(a: &Ask, t: &Tool) -> Vec<One> {
    let models = a.var("OLLAMA_MODELS").unwrap_or(a.m.profile().join(r".ollama\models"));
    let mut names = vec![];
    for host in list(&models.join("manifests")) {
        for owner in list(&host) {
            for model in list(&owner) {
                for v in list(&model) {
                    let o = if name(&owner) == "library" { String::new() } else { format!("{}/", name(&owner)) };
                    names.push(json!({ "name": format!("{o}{}:{}", name(&model), name(&v)), "asked": true }));
                }
            }
        }
    }
    let mut v = generic(a, t);
    v.truncate(1);
    if let Some(o) = v.first_mut() {
        o.packages = names;
        o.facts = json!({ "models": models });
    }
    v
}

/// Visual Studio and the Build Tools, with the workloads that were chosen.
fn visual_studio(a: &Ask) -> Vec<Item> {
    let Some(d) = a.m.folder("program_data").map(|p| p.join(r"Microsoft\VisualStudio\Packages\_Instances")) else { return vec![] };
    list(&d)
        .into_iter()
        .filter_map(|p| {
            let s = read_json(p.join("state.json"));
            let at = PathBuf::from(s["installationPath"].as_str()?);
            let version = s["installationVersion"].as_str().unwrap_or("").to_string();
            let product = s["product"]["id"].as_str().unwrap_or("").rsplit('.').next().unwrap_or("").to_string();
            let picked: Vec<String> = s["selectedPackages"].as_array().into_iter().flatten().filter_map(|x| x["id"].as_str().map(str::to_string)).filter(|x| x.starts_with("Microsoft.VisualStudio.Workload.") || x.starts_with("Microsoft.VisualStudio.Component.")).collect();
            let year = at.components().rev().nth(1).map(|c| c.as_os_str().to_string_lossy().into_owned()).filter(|y| y.len() == 4 && y.parse::<u32>().is_ok()).unwrap_or_default();
            let nice = format!("Visual Studio {} {year}", if product == "BuildTools" { "Build Tools" } else { &product });
            let id = if year.is_empty() || year.parse::<u32>().is_ok_and(|y| y > 2022) { format!("Microsoft.VisualStudio.{product}") } else { format!("Microsoft.VisualStudio.{year}.{product}") };
            let workloads = picked.iter().filter(|p| p.contains(".Workload.")).count();
            Some(Item {
                id: format!("tool:visual-studio:{}", tag(&at.to_string_lossy())),
                kind: Kind::Tool,
                tab: Tab::Dev,
                name: nice.trim().into(),
                publisher: "Microsoft".into(),
                detail: format!("{version}, {}", count(workloads as u64, "workload", "workloads")),
                version,
                arch: "x64".into(),
                scope: "machine".into(),
                drive: a.m.drive_of(&at).map(|d| d.volume.letter.clone()).unwrap_or_default(),
                location: at,
                group: Group::Hard,
                selected: true,
                support: Support::Full,
                returns: if product == "BuildTools" { Return::Auto } else { Return::Help },
                limits: if product == "BuildTools" { vec![] } else { vec![Limit { code: Some(Code::AuthRequired), text: "You will need to sign in to Visual Studio again.".into() }] },
                adapter: "core.tool.visual-studio".into(),
                family: "tool-visual-studio".into(),
                source: Source { kind: "winget".into(), id, sure: 85, ..Default::default() },
                why: vec!["Your workloads are saved with it.".into()],
                facts: json!({ "tool": "visual-studio", "components": picked, "product": product }),
                ..Default::default()
            })
        })
        .collect()
}

/// Settings of the JetBrains IDEs. Each version keeps its own folder; the newest of each counts.
fn jetbrains(a: &Ask) -> Vec<Item> {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Za-z]+?)(\d{4}\.\d)$").expect("valid"));
    const IDS: [(&str, &str, &str); 11] = [("IntelliJIdea", "IntelliJ IDEA", "JetBrains.IntelliJIDEA"), ("IdeaIC", "IntelliJ IDEA Community", "JetBrains.IntelliJIDEA.Community"), ("PyCharm", "PyCharm", "JetBrains.PyCharm"), ("PyCharmCE", "PyCharm Community", "JetBrains.PyCharm.Community"), ("WebStorm", "WebStorm", "JetBrains.WebStorm"), ("Rider", "Rider", "JetBrains.Rider"), ("CLion", "CLion", "JetBrains.CLion"), ("GoLand", "GoLand", "JetBrains.GoLand"), ("PhpStorm", "PhpStorm", "JetBrains.PhpStorm"), ("RustRover", "RustRover", "JetBrains.RustRover"), ("DataGrip", "DataGrip", "JetBrains.DataGrip")];
    let mut newest: BTreeMap<String, (String, PathBuf)> = BTreeMap::new();
    for p in list(&a.m.roaming().join("JetBrains")) {
        if let Some(c) = R.captures(&name(&p)) {
            let e = newest.entry(c[1].to_string()).or_default();
            if c[2] > *e.0 {
                *e = (c[2].to_string(), p.clone());
            }
        }
    }
    newest
        .into_iter()
        .filter_map(|(k, (v, p))| {
            let (_, nice, id) = IDS.iter().find(|i| i.0.eq_ignore_ascii_case(&k))?;
            let plugins: Vec<String> = list(&p.join("plugins")).iter().map(|x| name(x)).collect();
            Some(Item {
                id: format!("tool:jetbrains-{}", slug(nice)),
                kind: Kind::Tool,
                tab: Tab::Dev,
                name: nice.to_string(),
                publisher: "JetBrains".into(),
                detail: format!("{v}, {}", count(plugins.len() as u64, "plug-in", "plug-ins")),
                version: v,
                arch: "x64".into(),
                scope: "user".into(),
                group: Group::Hard,
                selected: true,
                support: Support::Full,
                returns: Return::Help,
                adapter: "core.tool.jetbrains".into(),
                family: format!("tool-{}", slug(nice)),
                source: Source { kind: "winget".into(), id: id.to_string(), sure: 85, ..Default::default() },
                why: vec!["Keymaps, code styles and plug-in list are saved.".into()],
                limits: vec![Limit { code: Some(Code::LicenseRequired), text: "You will need to sign in for the licence.".into() }],
                parts: vec![Part { role: "config".into(), location: format!("loc:jetbrains-{}", slug(&k)), known: a.m.known_for(&p).map(|(n, r)| (n.into(), r)), path: p, include: ["options/**", "codestyles/**", "keymaps/**", "templates/**", "fileTemplates/**", "colors/**", "inspection/**", "tools/**", "disabled_plugins.txt", "*.vmoptions"].map(Into::into).into(), exclude: vec!["options/other.xml".into(), "options/recentProjects.xml".into(), "options/window.*".into()], ..Default::default() }],
                facts: json!({ "tool": "jetbrains", "plugins": plugins }),
                ..Default::default()
            })
        })
        .collect()
}

/// Python environments that no project holds, with what is needed to build them again.
pub fn environment(p: &Path) -> Value {
    let cfg = read(p.join("pyvenv.cfg"));
    let get = |k: &str| cfg.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k)).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    let version = [get("version"), get("version_info")].into_iter().find(|v| !v.is_empty()).unwrap_or_default();
    json!({ "path": p, "python": version, "uv": !get("uv").is_empty(), "packages": pip_packages(&p.join(r"Lib\site-packages")) })
}
pub fn environments(m: &Machine, all: &[PathBuf], projects: &mut [Item]) -> Vec<Item> {
    let mut out = vec![];
    for p in all {
        let e = environment(p);
        if let Some(i) = projects.iter_mut().filter(|i| starts_with(p, &i.location)).max_by_key(|i| i.location.components().count()) {
            match i.facts["environments"].as_array_mut() {
                Some(a) => a.push(e),
                None => i.facts["environments"] = json!([e]),
            }
            continue;
        }
        let n = e["packages"].as_array().map_or(0, Vec::len);
        // Made by uv or pipx for one tool; those are listed there.
        if n == 0 || starts_with(p, &m.roaming()) || starts_with(p, &m.local()) || p.components().any(|c| matches!(c.as_os_str().to_string_lossy().as_ref(), "pipx" | "conda-meta")) {
            continue;
        }
        let own = name(p);
        let title = if matches!(own.as_str(), ".venv" | "venv" | "env") { p.parent().map(name).unwrap_or(own) } else { own };
        out.push(Item {
            id: format!("venv:{}", tag(&p.to_string_lossy())),
            kind: Kind::Tool,
            tab: Tab::Dev,
            name: format!("Python environment “{title}”"),
            version: e["python"].as_str().unwrap_or("").into(),
            detail: format!("Python {}, {}", e["python"].as_str().unwrap_or("?"), count(n as u64, "package", "packages")),
            location: p.clone(),
            drive: m.drive_of(p).map(|d| d.volume.letter.clone()).unwrap_or_default(),
            group: Group::Hard,
            selected: true,
            returns: Return::Auto,
            support: Support::Full,
            adapter: "core.venv".into(),
            family: "python-environment".into(),
            needs: vec![format!("python {}", line_of(&CATALOGUE[0], e["python"].as_str().unwrap_or("3")))],
            why: vec!["Its list of packages is saved, and it is built again from that.".into()],
            facts: e,
            ..Default::default()
        });
    }
    out
}

/// Extensions of an editor of the VS Code family, `publisher.name@version`.
pub fn extensions(m: &Machine, recipe: &str) -> Vec<String> {
    let d = match recipe {
        "core.vscode" => ".vscode",
        "core.vscode-insiders" => ".vscode-insiders",
        "core.vscodium" => ".vscode-oss",
        "core.cursor" => ".cursor",
        _ => return vec![],
    };
    let j = read_json(m.profile().join(d).join(r"extensions\extensions.json"));
    let mut v: Vec<String> = j.as_array().into_iter().flatten().filter_map(|e| Some(format!("{}@{}", e["identifier"]["id"].as_str()?, e["version"].as_str().unwrap_or("")))).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_valid() {
        let mut ids: Vec<&str> = CATALOGUE.iter().map(|t| t.id.as_str()).collect();
        assert!(ids.len() >= 100);
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOGUE.len());
        for t in CATALOGUE.iter() {
            assert!(!t.commands.is_empty() || !t.folders.is_empty(), "{} cannot be found by anything", t.id);
            assert!(t.support == Support::Listed || !t.winget.is_empty() || t.id == "pipx", "{} claims support without a source", t.id);
            assert!(t.recipe.is_empty() || recipes::BUILT_IN.iter().any(|r| r.id == t.recipe), "{}", t.recipe);
        }
        for need in ["python", "node", "rust", "go", "java", "dotnet", "pnpm", "yarn", "bun", "deno", "cmake", "meson", "ruby", "php", "dart", "elixir", "zig", "platformio", "docker", "julia", "vcpkg", "make", "maven", "gradle"] {
            assert!(tool(need).is_some(), "projects can ask for {need}");
        }
    }

    #[test]
    fn versions_choose_the_right_package() {
        let p = |t: &str, v: &str| tool(t).unwrap().package(v);
        assert_eq!(p("python", "3.12.8"), "Python.Python.3.12");
        assert_eq!(p("java", "21.0.5"), "EclipseAdoptium.Temurin.21.JDK");
        assert_eq!(p("java", "1.8.0.402"), "EclipseAdoptium.Temurin.8.JDK");
        assert_eq!(p("node", "24.4.0"), "OpenJS.NodeJS.24");
        assert_eq!(p("windows-sdk", "10.0.26100"), "Microsoft.WindowsSDK.10.0.26100");
        assert_eq!((line_of(tool("python").unwrap(), "3.12.8"), line_of(tool("java").unwrap(), "21.0.5")), ("3.12".into(), "21".into()));
        assert_eq!(first_version("openjdk version \"21.0.5\" 2024-10-15"), "21.0.5");
        assert_eq!((first_version("v24.4.0"), first_version("gcc 15"), first_version("none")), ("24.4.0".into(), "15".into(), String::new()));
        assert_eq!(first_version("git version 2.51.0.windows.1"), "2.51.0");
    }
}
