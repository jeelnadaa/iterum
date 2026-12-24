//! A setup file: which apps and tools a PC has, without anything personal. Also the filter that
//! takes names, places and secrets out of reports.

use crate::env::looks_secret;
use crate::items::*;
use crate::machine::Machine;
use crate::places::Template;
use crate::prefs;
use crate::save::Manifest;
use iterum_format::{Code, Error, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SharedApp {
    pub name: String,
    pub source: String,
    pub id: String,
    /// Empty means the newest.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tool: String,
    /// Packages, crates or extensions.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Setup {
    pub iterum_setup: u32,
    pub name: String,
    pub apps: Vec<SharedApp>,
    pub tools: Vec<SharedApp>,
    pub settings: Vec<prefs::Saved>,
    pub templates: Vec<Template>,
    /// Public repositories only.
    pub repositories: Vec<String>,
}

/// A line that looks personal or secret. The person decides about each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finding {
    pub line: usize,
    pub text: String,
    pub why: String,
}

/// Words that point to this person or PC.
fn personal(m: &Machine, more: &[String]) -> Vec<String> {
    let mut v = vec![m.user.clone(), m.computer.clone(), m.profile().file_name().unwrap_or_default().to_string_lossy().into_owned()];
    v.extend(more.iter().cloned());
    v.retain(|w| w.chars().count() > 2 && !matches!(w.to_lowercase().as_str(), "user" | "admin" | "administrator" | "public" | "default" | "windows" | "home"));
    v.sort_by_key(|w| std::cmp::Reverse(w.len()));
    v.dedup();
    v
}
static MAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)*\.[A-Za-z]{2,}\b").expect("valid"));
static USERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)([a-z]:)?[\\/]+users[\\/]+[^\\/"'\s:]+"#).expect("valid"));
static NET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\\\\[\w.-]+\\[^\s"']*"#).expect("valid"));
static KEYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9+/_=-]{32,}").expect("valid"));

/// Takes names, folders and secrets out of a text that somebody else will read.
pub fn redact(m: &Machine, s: &str) -> String {
    let s = MAIL.replace_all(s, "<mail>");
    let s = NET.replace_all(&s, "<network folder>");
    let mut s = USERS.replace_all(&s, "<profile>").into_owned();
    for w in personal(m, &[]) {
        s = Regex::new(&format!("(?i){}", regex::escape(&w))).expect("escaped").replace_all(&s, "<name>").into_owned();
    }
    s.split_inclusive(char::is_whitespace).map(|w| if looks_secret("", w.trim()) { "<secret> ".into() } else { w.to_string() }).collect()
}

/// Is a repository open to everybody? Only a plain web address without a name in it can be.
pub fn public_repository(u: &str) -> Option<String> {
    let u = crate::projects::clean_url(u);
    (u.starts_with("https://") && ["github.com/", "gitlab.com/", "codeberg.org/"].iter().any(|h| u[8..].starts_with(h))).then_some(u)
}

/// Everything that could be shared from a scan or a backup. `public` are repositories known to be open.
pub fn draft(man: &Manifest, templates: &[Template], public: &HashSet<String>) -> Setup {
    let known = |i: &&Item| i.selected && matches!(i.source.kind.as_str(), "winget" | "store" | "choco" | "scoop") && !i.source.id.is_empty();
    let app = |i: &Item, keep_version: bool| SharedApp {
        name: i.name.split(',').next().unwrap_or("").into(),
        source: i.source.kind.clone(),
        id: i.source.id.clone(),
        version: if keep_version { i.version.clone() } else { String::new() },
        tool: i.fact("tool").into(),
        with: i.facts["packages"].as_array().into_iter().flatten().chain(i.facts["extensions"].as_array().into_iter().flatten()).filter_map(|p| p.as_str().or(p["name"].as_str()).or(p["id"].as_str())).filter(|p| crate::packages::public_name(p)).map(Into::into).collect(),
    };
    let mut s = Setup { iterum_setup: SCHEMA, name: "My setup".into(), ..Default::default() };
    for i in man.items.iter().filter(known) {
        match i.kind {
            Kind::App => s.apps.push(app(i, false)),
            Kind::Browser => s.apps.push(SharedApp { with: vec![], ..app(i, false) }),
            Kind::Tool => s.tools.push(app(i, true)),
            _ => {}
        }
    }
    for v in [&mut s.apps, &mut s.tools] {
        v.sort_by_key(|a| (a.name.to_lowercase(), a.version.clone()));
        v.dedup_by(|a, b| a.id == b.id && a.version == b.version);
    }
    s.settings = man.items.iter().filter(|i| i.selected).flat_map(|i| i.facts["values"].as_array().cloned().unwrap_or_default()).filter_map(|v| serde_json::from_value::<prefs::Saved>(v).ok()).filter(|v| v.number.is_some()).collect();
    // A template with a drive role works anywhere. One with a path of this PC does not.
    s.templates = templates.iter().map(|t| Template { mappings: BTreeMap::new(), policies: t.policies.iter().filter(|p| p.path.starts_with('{')).cloned().collect(), rules: t.rules.iter().filter(|r| r.path.starts_with('{')).cloned().collect(), ..t.clone() }).filter(|t| !t.policies.is_empty() || !t.rules.is_empty()).collect();
    s.repositories = man.items.iter().filter(|i| i.kind == Kind::Project && i.selected).filter_map(|i| public_repository(i.facts["repository"]["remotes"][0][1].as_str()?)).filter(|u| public.contains(u)).collect();
    s.repositories.sort();
    s
}

pub fn to_text(s: &Setup) -> Result<String> {
    serde_yaml_ng::to_string(s).map_err(|e| Error::new(Code::FormatUnsupported, e.to_string()))
}
/// Lines that need a decision before the file leaves this PC. Finding none is no guarantee.
pub fn findings(m: &Machine, man: &Manifest, text: &str) -> Vec<Finding> {
    let who = personal(m, &[man.user.clone(), man.computer.clone()]);
    let mut out = vec![];
    for (n, l) in text.lines().enumerate() {
        let low = l.to_lowercase();
        let why = if MAIL.is_match(l) {
            "It looks like a mail address."
        } else if USERS.is_match(l) || NET.is_match(l) {
            "It names a folder of yours."
        } else if who.iter().any(|w| low.contains(&w.to_lowercase())) {
            "It holds your name or the name of your PC."
        } else if l.split_whitespace().any(|w| looks_secret("", w.trim_matches(['"', '\'']))) || KEYS.find_iter(l).any(|k| k.as_str().bytes().any(|b| b.is_ascii_digit()) && k.as_str().bytes().any(|b| b.is_ascii_uppercase())) {
            "It looks like a key or token."
        } else {
            continue;
        };
        out.push(Finding { line: n + 1, text: l.into(), why: why.into() });
    }
    out
}
/// Writes the text the person looked at. Every finding needs its own yes.
pub fn finish(m: &Machine, man: &Manifest, text: &str, allowed: &HashSet<String>) -> Result<String> {
    let s = parse(text)?;
    let left: Vec<Finding> = findings(m, man, text).into_iter().filter(|f| !allowed.contains(&f.text)).collect();
    if let Some(f) = left.first() {
        return Err(Error::new(Code::PolicyBlocked, format!("line {} still needs a decision: {}", f.line, f.why)));
    }
    to_text(&s)
}

/// For Windows' own tool: `winget configure`.
pub fn winget_configuration(s: &Setup) -> String {
    let mut o = String::from("# yaml-language-server: $schema=https://aka.ms/configuration-dsc-schema/0.2\n# Made with Iterum. Run: winget configure <this file>\nproperties:\n  configurationVersion: 0.2.0\n  resources:\n");
    let q = |v: &str| serde_json::to_string(v).unwrap_or_default();
    for a in s.apps.iter().chain(&s.tools).filter(|a| matches!(a.source.as_str(), "winget" | "store")) {
        o += &format!("    - resource: Microsoft.WinGet.DSC/WinGetPackage\n      directives:\n        description: {}\n      settings:\n        id: {}\n        source: {}\n", q(&a.name), q(&a.id), if a.source == "store" { "msstore" } else { "winget" });
    }
    o
}

/// Reads somebody's setup file. It can only name packages, never commands.
pub fn parse(text: &str) -> Result<Setup> {
    if text.len() > 4 << 20 {
        return Err(Error::new(Code::FormatUnsupported, "this file is too large for a setup file"));
    }
    let s: Setup = serde_yaml_ng::from_str(text).map_err(|e| Error::new(Code::FormatUnsupported, format!("this is not a setup file Iterum can read: {e}")))?;
    if s.iterum_setup == 0 || s.iterum_setup > SCHEMA {
        return Err(Error::new(Code::FormatUnsupported, if s.iterum_setup == 0 { "this is not an Iterum setup file" } else { "this setup file was made by a newer Iterum" }));
    }
    for a in s.apps.iter().chain(&s.tools) {
        crate::install::Package { by: a.source.clone(), id: a.id.clone(), version: (!a.version.is_empty()).then(|| a.version.clone()), ..Default::default() }.check()?;
        if let Some(p) = a.with.iter().find(|p| !crate::packages::public_name(p)) {
            return Err(Error::new(Code::PolicyBlocked, format!("“{p}” is not a package name")));
        }
        if !a.tool.is_empty() && crate::tools::tool(&a.tool).is_none() {
            return Err(Error::new(Code::ToolUnrecognised, format!("“{}” is not a tool Iterum knows", a.tool)));
        }
    }
    for r in &s.repositories {
        if public_repository(r).as_ref() != Some(r) {
            return Err(Error::new(Code::PolicyBlocked, format!("“{r}” is not a public repository address")));
        }
    }
    let known: HashSet<&str> = prefs::LIST.iter().map(|x| x.id.as_str()).collect();
    if let Some(v) = s.settings.iter().find(|v| !known.contains(v.id.as_str())) {
        return Err(Error::new(Code::PolicyBlocked, format!("“{}” is not a Windows setting Iterum knows", v.id)));
    }
    Ok(s)
}

/// Turns a setup file into the description of a backup without files, so the same planner, checks
/// and undo handle it.
pub fn to_manifest(s: &Setup) -> Manifest {
    let mut items: Vec<Item> = s
        .apps
        .iter()
        .chain(&s.tools)
        .map(|a| Item {
            id: format!("{}:{}:{}", if a.tool.is_empty() { "app" } else { "tool" }, slug(&a.name), tag(&format!("{}{}", a.id, a.version))),
            kind: if a.tool.is_empty() { Kind::App } else { Kind::Tool },
            tab: if a.tool.is_empty() { Tab::Apps } else { Tab::Dev },
            name: a.name.clone(),
            version: a.version.clone(),
            family: slug(&a.name),
            detail: a.id.clone(),
            group: Group::Again,
            selected: true,
            returns: Return::Auto,
            policy: if a.version.is_empty() { Policy::Latest } else { Policy::SameLine },
            source: Source { kind: a.source.clone(), id: a.id.clone(), sure: 80, ..Default::default() },
            facts: json!({ "tool": a.tool, "packages": a.with.iter().map(|p| json!({ "name": p })).collect::<Vec<Value>>() }),
            ..Default::default()
        })
        .collect();
    if !s.settings.is_empty() {
        items.push(Item { id: "windows:shared".into(), kind: Kind::Windows, name: "Windows settings".into(), detail: count(s.settings.len() as u64, "setting", "settings"), selected: true, returns: Return::Auto, support: Support::Full, adapter: "core.windows.settings".into(), facts: json!({ "values": s.settings }), ..Default::default() });
    }
    for r in &s.repositories {
        let name = r.rsplit('/').next().unwrap_or(r).trim_end_matches(".git").to_string();
        items.push(Item { id: format!("project:{}:{}", slug(&name), tag(r)), kind: Kind::Project, tab: Tab::Files, location: format!(r"C:\Projects\{name}").into(), drive: "C:".into(), name, selected: true, returns: Return::Auto, group: Group::Again, facts: json!({ "mode": "reference", "repository": crate::projects::Repository { known: true, remotes: vec![("origin".into(), r.clone())], ..Default::default() } }), ..Default::default() });
    }
    Manifest { schema: crate::save::SCHEMA, time: iterum_format::now(), computer: s.name.clone(), items, ..Default::default() }
}
