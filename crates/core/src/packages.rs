//! Packages inside developer tools: pip, npm, cargo and the rest. Commands are built here from
//! names that are checked first. Nothing from a backup is ever used as a command.

use crate::hands::{Hands, text};
use crate::items::Item;
use crate::win::Ran;
use iterum_format::{Code, Error, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack {
    pub name: String,
    pub version: String,
    /// For something that is not in the tool's public catalogue.
    pub url: String,
    /// `toolchain`, `target`, `component`, `default`, `python`, or empty for a package.
    pub what: String,
    /// The toolchain or environment it belongs to.
    pub of: String,
}
impl Pack {
    pub fn label(&self) -> String {
        match (self.version.is_empty(), self.of.is_empty()) {
            (false, _) => format!("{} {}", self.name, self.version),
            (_, false) => format!("{} for {}", self.name, self.of),
            _ => self.name.clone(),
        }
    }
}

fn is_name(s: &str) -> bool {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@?[A-Za-z0-9_][A-Za-z0-9._+~:/@-]{0,213}$").expect("valid"));
    R.is_match(s) && !s.contains("..") && !s.contains("//")
}
/// A plain name from a public catalogue, without an address or a folder.
pub fn public_name(s: &str) -> bool {
    is_name(s) && !s.contains([':', '~'])
}
fn is_version(s: &str) -> bool {
    s.is_empty() || (s.len() < 80 && s.starts_with(|c: char| c.is_ascii_alphanumeric()) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_' | '!')))
}
/// Only encrypted addresses of public hosts, and never one with a password in it.
fn is_url(s: &str) -> bool {
    let plain = s.strip_prefix("git+").unwrap_or(s);
    url::Url::parse(plain).is_ok_and(|u| u.scheme() == "https" && u.has_host() && u.password().is_none() && u.username().is_empty()) && !s.contains([' ', '"', '\'', '`', '|', '&', ';'])
}
pub fn check(p: &Pack) -> Result<()> {
    let of = p.of.is_empty() || is_name(&p.of);
    if is_name(&p.name) && is_version(&p.version) && of && (p.url.is_empty() || is_url(&p.url)) { Ok(()) } else { Err(Error::new(Code::SourceUntrusted, format!("“{}” is not a package Iterum can fetch by name", p.name))) }
}

/// What an item says should come back. Things that arrive with others are left to them.
pub fn wanted(i: &Item) -> Vec<Pack> {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut out = vec![];
    if i.fact("tool") == "rust" {
        let chains = i.facts["toolchains"].as_array().cloned().unwrap_or_default();
        for c in chains.iter().filter(|c| c["linked"] != true) {
            let n = s(&c["name"]);
            // `stable-x86_64-pc-windows-msvc` is asked for by its short name, so it fits the new PC.
            let host = ["-x86_64-pc-windows", "-aarch64-pc-windows", "-i686-pc-windows"].iter().find_map(|h| n.find(h));
            let short = host.map_or(n.clone(), |at| n[..at].to_string());
            let own = host.map_or("", |at| &n[at + 1..]);
            out.push(Pack { name: short.clone(), what: "toolchain".into(), ..Default::default() });
            out.extend(c["targets"].as_array().into_iter().flatten().map(&s).filter(|t| t != own).map(|t| Pack { name: t, what: "target".into(), of: short.clone(), ..Default::default() }));
            let plain = ["cargo", "rustc", "rust-std", "rust-mingw"];
            out.extend(c["components"].as_array().into_iter().flatten().map(&s).map(|c| c.split_once("-x86_64").or(c.split_once("-aarch64")).map_or(c.clone(), |x| x.0.into())).filter(|c| !plain.iter().any(|p| c.starts_with(p)) && !c.is_empty()).map(|c| Pack { name: c, what: "component".into(), of: short.clone(), ..Default::default() }));
        }
        let d = i.fact("default_toolchain");
        if !d.is_empty() {
            let at = ["-x86_64-pc-windows", "-aarch64-pc-windows"].iter().find_map(|h| d.find(h)).unwrap_or(d.len());
            out.push(Pack { name: d[..at].into(), what: "default".into(), ..Default::default() });
        }
    }
    out.extend(i.facts["pythons"].as_array().into_iter().flatten().map(&s).filter(|p| !p.is_empty()).map(|p| Pack { name: python_name(&p), what: "python".into(), ..Default::default() }));
    for p in i.facts["packages"].as_array().into_iter().flatten().filter(|p| p["asked"] != false && p["link"] != true) {
        let url = s(&p["url"]);
        // A path on the old PC cannot be fetched.
        if url.starts_with("file:") || url.starts_with("path+") {
            continue;
        }
        out.push(Pack { name: s(&p["name"]), version: s(&p["version"]), url, ..Default::default() });
    }
    out.extend(i.facts["extensions"].as_array().into_iter().flatten().map(&s).map(|e| {
        let (n, v) = e.split_once('@').unwrap_or((&e, ""));
        Pack { name: n.into(), version: v.into(), what: "extension".into(), ..Default::default() }
    }));
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| !p.name.is_empty() && seen.insert(p.clone()));
    out
}
/// `cpython-3.12.8-windows-x86_64-none` → `3.12.8`
fn python_name(p: &str) -> String {
    p.split('-').find(|x| x.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(p).to_string()
}

/// Whether Iterum can bring back this tool's packages.
pub fn can(tool: &str) -> bool {
    matches!(tool, "python" | "venv" | "node" | "pipx" | "uv" | "dotnet" | "go" | "ollama" | "rust" | "core.vscode" | "core.vscode-insiders" | "core.vscodium" | "core.cursor")
}

/// One command, and the packages it is about.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub about: Vec<usize>,
}

/// The program that does the work for a tool, beside the tool's own program where it has one.
fn program(tool: &str, exe: &Path) -> PathBuf {
    let beside = |n: &str| exe.parent().map(|d| d.join(n)).filter(|p| p.is_file()).unwrap_or_else(|| n.into());
    match tool {
        "python" | "venv" => exe.into(),
        "node" => beside("npm.cmd"),
        "core.vscode" => "code".into(),
        "core.vscode-insiders" => "code-insiders".into(),
        "core.vscodium" => "codium".into(),
        "core.cursor" => "cursor".into(),
        _ if !exe.as_os_str().is_empty() => exe.into(),
        t => t.into(),
    }
}

pub fn install(tool: &str, exe: &Path, list: &[Pack]) -> Result<Vec<Command>> {
    list.iter().try_for_each(check)?;
    let p = program(tool, exe);
    let cargo = exe.parent().map(|d| d.join("cargo.exe")).filter(|c| c.is_file()).unwrap_or_else(|| "cargo".into());
    let spec = |x: &Pack, eq: &str| if !x.url.is_empty() { x.url.clone() } else if x.version.is_empty() { x.name.clone() } else { format!("{}{eq}{}", x.name, x.version) };
    let one = |f: &dyn Fn(&Pack) -> Option<(PathBuf, Vec<String>)>| list.iter().enumerate().filter_map(|(n, x)| f(x).map(|(program, args)| Command { program, args, about: vec![n] })).collect::<Vec<_>>();
    let all = |first: &[&str], eq: &str| vec![Command { program: p.clone(), args: [text(first), list.iter().map(|x| spec(x, eq)).collect()].concat(), about: (0..list.len()).collect() }];
    if list.is_empty() {
        return Ok(vec![]);
    }
    Ok(match tool {
        "python" | "venv" => all(&["-m", "pip", "install", "--disable-pip-version-check", "--no-input"], "=="),
        "node" => all(&["install", "--global", "--no-fund", "--no-audit"], "@"),
        "pipx" => one(&|x| Some((p.clone(), [text(&["install"]), vec![spec(x, "==")]].concat()))),
        "uv" => one(&|x| Some((p.clone(), if x.what == "python" { text(&["python", "install", &x.name]) } else { [text(&["tool", "install"]), vec![spec(x, "==")]].concat() }))),
        "dotnet" => one(&|x| Some((p.clone(), [text(&["tool", "install", "--global", &x.name]), if x.version.is_empty() { vec![] } else { text(&["--version", &x.version]) }].concat()))),
        "go" => one(&|x| Some((p.clone(), text(&["install", &format!("{}@{}", x.name, if x.version.is_empty() { "latest" } else { &x.version })])))),
        "ollama" => one(&|x| Some((p.clone(), text(&["pull", &x.name])))),
        "rust" => one(&|x| {
            Some(match x.what.as_str() {
                "toolchain" => (p.clone(), text(&["toolchain", "install", &x.name, "--profile", "minimal", "--no-self-update"])),
                "target" => (p.clone(), text(&["target", "add", &x.name, "--toolchain", &x.of])),
                "component" => (p.clone(), text(&["component", "add", &x.name, "--toolchain", &x.of])),
                "default" => (p.clone(), text(&["default", &x.name])),
                _ if x.url.is_empty() => (cargo.clone(), text(&["install", &x.name, "--version", &x.version, "--locked"])),
                _ => (cargo.clone(), text(&["install", "--git", x.url.trim_start_matches("git+").split(['#', '?']).next().unwrap_or(""), &x.name])),
            })
        }),
        "core.vscode" | "core.vscode-insiders" | "core.vscodium" | "core.cursor" => one(&|x| Some((p.clone(), text(&["--install-extension", &x.name, "--force"])))),
        t => return Err(Error::new(Code::FormatUnsupported, format!("Iterum cannot install packages with {t}"))),
    })
}
/// The opposite, for things Iterum added.
pub fn remove(tool: &str, exe: &Path, x: &Pack) -> Result<Option<(PathBuf, Vec<String>)>> {
    check(x)?;
    let p = program(tool, exe);
    let cargo = exe.parent().map(|d| d.join("cargo.exe")).filter(|c| c.is_file()).unwrap_or_else(|| "cargo".into());
    Ok(Some(match (tool, x.what.as_str()) {
        ("python" | "venv", _) => (p, text(&["-m", "pip", "uninstall", "--yes", "--disable-pip-version-check", &x.name])),
        ("node", _) => (p, text(&["uninstall", "--global", &x.name])),
        ("pipx", _) => (p, text(&["uninstall", &x.name])),
        ("uv", "python") => (p, text(&["python", "uninstall", &x.name])),
        ("uv", _) => (p, text(&["tool", "uninstall", &x.name])),
        ("dotnet", _) => (p, text(&["tool", "uninstall", "--global", &x.name])),
        ("ollama", _) => (p, text(&["rm", &x.name])),
        ("rust", "toolchain") => (p, text(&["toolchain", "uninstall", &x.name])),
        ("rust", "target") => (p, text(&["target", "remove", &x.name, "--toolchain", &x.of])),
        ("rust", "component") => (p, text(&["component", "remove", &x.name, "--toolchain", &x.of])),
        ("rust", "default") => return Ok(None),
        ("rust", _) => (cargo, text(&["uninstall", &x.name])),
        (t, "extension") if t.starts_with("core.") => (p, text(&["--uninstall-extension", &x.name])),
        // Go only leaves a program behind; it is listed as a leftover.
        _ => return Ok(None),
    }))
}

/// Same package, whatever the spelling: Python treats `a-b`, `a_b` and `A.B` alike.
pub fn same(tool: &str, a: &Pack, b: &Pack) -> bool {
    let f = |s: &str| if matches!(tool, "python" | "venv" | "uv" | "pipx") { s.to_lowercase().replace(['_', '.'], "-") } else { s.to_lowercase() };
    f(&a.name) == f(&b.name) && a.what == b.what && a.of == b.of
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Added {
    pub done: Vec<Pack>,
    pub failed: Vec<(Pack, String)>,
}
/// Installs a list. When a command for many fails, each is tried alone, so one bad package does not
/// take the others with it.
pub fn run(h: &dyn Hands, tool: &str, exe: &Path, list: &[Pack], dir: Option<&Path>, stop: &dyn Fn() -> Result<()>, tell: &dyn Fn(usize, &str)) -> Result<Added> {
    let mut out = Added::default();
    let limit = Duration::from_secs(3600);
    let why = |r: &Result<Ran>| match r {
        Ok(r) if r.timed_out => "it took longer than an hour".to_string(),
        Ok(r) => r.err.lines().chain(r.out.lines()).map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with('[')).unwrap_or("no reason given").chars().take(300).collect(),
        Err(e) => e.message.clone(),
    };
    for c in install(tool, exe, list)? {
        stop()?;
        tell(out.done.len() + out.failed.len(), &list[c.about[0]].name);
        let r = h.run(&c.program.to_string_lossy(), &c.args, dir, limit);
        if r.as_ref().is_ok_and(Ran::ok) {
            out.done.extend(c.about.iter().map(|&n| list[n].clone()));
        } else if c.about.len() == 1 {
            out.failed.push((list[c.about[0]].clone(), why(&r)));
        } else {
            for n in c.about {
                stop()?;
                tell(out.done.len() + out.failed.len(), &list[n].name);
                let one = install(tool, exe, &list[n..=n])?.remove(0);
                let r = h.run(&one.program.to_string_lossy(), &one.args, dir, limit);
                if r.as_ref().is_ok_and(Ran::ok) { out.done.push(list[n].clone()) } else { out.failed.push((list[n].clone(), why(&r))) }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_from_a_backup_cannot_become_options() {
        let p = |n: &str, v: &str, u: &str| Pack { name: n.into(), version: v.into(), url: u.into(), ..Default::default() };
        for ok in [p("requests", "2.32.3", ""), p("@angular/cli", "19.0.1", ""), p("golang.org/x/tools/gopls", "v0.18.1", ""), p("tool", "", "git+https://github.com/a/b"), p("llama3.2:3b", "", "")] {
            check(&ok).unwrap();
        }
        for bad in [p("--index-url=http://evil", "", ""), p("a b", "", ""), p("a", "1; rm", ""), p("a", "--x", ""), p("a", "", "http://x.example"), p("a", "", "https://me:secret@x.example/a"), p("../x", "", ""), p("a", "", "file:///c:/x"), p("", "", "")] {
            assert!(check(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_rust_setup_becomes_commands_in_a_working_order() {
        let i = Item { facts: json!({ "tool": "rust", "default_toolchain": "stable-x86_64-pc-windows-msvc", "toolchains": [
            { "name": "stable-x86_64-pc-windows-msvc", "targets": ["x86_64-pc-windows-msvc", "wasm32-unknown-unknown"], "components": ["cargo-x86_64-pc-windows-msvc", "clippy-preview-x86_64-pc-windows-msvc", "rust-src"], "linked": false },
            { "name": "mine", "targets": [], "components": [], "linked": true },
        ], "packages": [{ "name": "ripgrep", "version": "14.1.1", "asked": true, "url": null }, { "name": "local", "version": "0.1.0", "url": "path+file:///D:/x" }] }), ..Default::default() };
        let w = wanted(&i);
        let l: Vec<String> = install("rust", Path::new(r"C:\none\rustup.exe"), &w).unwrap().iter().map(|c| c.args.join(" ")).collect();
        assert_eq!(l, ["toolchain install stable --profile minimal --no-self-update", "target add wasm32-unknown-unknown --toolchain stable", "component add clippy-preview --toolchain stable", "component add rust-src --toolchain stable", "default stable", "install ripgrep --version 14.1.1 --locked"]);
    }

    #[test]
    fn one_bad_package_does_not_stop_the_others() {
        struct Pip;
        impl Hands for Pip {
            fn run(&self, _: &str, a: &[String], _: Option<&Path>, _: Duration) -> Result<Ran> {
                let bad = a.iter().any(|x| x.starts_with("gone"));
                Ok(Ran { code: i32::from(bad), err: if bad { "ERROR: No matching distribution found for gone==1\n".into() } else { String::new() }, ..Default::default() })
            }
            fn install(&self, _: &Path, _: &[String], _: Duration, _: &dyn Fn() -> bool) -> Result<Ran> {
                unreachable!()
            }
            fn admin(&self, _: &crate::admin::Op) -> Result<Value> {
                unreachable!()
            }
            fn find(&self, _: &str) -> Option<PathBuf> {
                None
            }
            fn machine(&self) -> crate::machine::Machine {
                Default::default()
            }
            fn open(&self, _: &str) -> Result<()> {
                Ok(())
            }
        }
        let l: Vec<Pack> = ["a", "gone", "b"].iter().map(|n| Pack { name: n.to_string(), version: "1".into(), ..Default::default() }).collect();
        let r = run(&Pip, "python", Path::new("python.exe"), &l, None, &|| Ok(()), &|_, _| {}).unwrap();
        assert_eq!((r.done.len(), r.failed.len()), (2, 1));
        assert!(r.failed[0].1.contains("No matching"));
    }
}
