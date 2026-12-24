//! Projects and repositories: what exists only here, and which tools they ask for.

use crate::items::*;
use crate::{win, machine::Machine};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use regex::Regex;
use std::sync::LazyLock;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Repository {
    /// False when Git could not be asked. Then nothing is assumed to be safe elsewhere.
    pub known: bool,
    pub remotes: Vec<(String, String)>,
    pub branch: String,
    pub commit: String,
    pub changed: u32,
    pub untracked: u32,
    pub unpushed: u32,
    pub stashes: u32,
    pub submodules: Vec<String>,
    pub lfs: bool,
    /// Files Git ignores but people need, such as `.env`.
    pub ignored: Vec<String>,
}

impl Repository {
    /// Cloning would bring everything back.
    pub fn is_elsewhere(&self) -> bool {
        self.known && !self.remotes.is_empty() && self.remotes.iter().all(|r| safe_remote(&r.1)) && !self.commit.is_empty() && self.changed + self.untracked + self.unpushed + self.stashes == 0 && self.ignored.is_empty()
    }
}

/// Settings inside a repository can name programs to run. A scan must never start them.
const SAFE: [&str; 10] = ["-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL", "-c", "core.sshCommand=false", "-c", "core.pager=cat", "-c", "protocol.allow=never"];

pub fn git(dir: &Path, args: &[&str], limit: u64) -> Option<String> {
    let r = win::run_in("git", &[&SAFE[..], args].concat(), Some(dir), Duration::from_secs(limit)).ok()?;
    r.ok().then_some(r.out)
}

/// Addresses can carry a password. It never goes any further than here.
pub fn clean_url(u: &str) -> String {
    match url::Url::parse(u) {
        Ok(mut p) if p.has_host() => {
            let _ = p.set_password(None);
            if p.scheme().starts_with("http") {
                let _ = p.set_username("");
            }
            p.set_query(None);
            p.into()
        }
        _ => u.into(),
    }
}

pub fn inspect(dir: &Path) -> Repository {
    let mut r = Repository { submodules: std::fs::read_to_string(dir.join(".gitmodules")).unwrap_or_default().lines().filter_map(|l| l.trim().strip_prefix("path = ").map(Into::into)).collect(), ..Default::default() };
    r.ignored = secrets_in(dir);
    r.lfs = std::fs::read_to_string(dir.join(".gitattributes")).is_ok_and(|s| s.contains("filter=lfs"));
    // Works without Git too, only with less certainty.
    r.remotes = std::fs::read_to_string(dir.join(".git/config")).map(|c| remotes(&c)).unwrap_or_default();
    r.branch = std::fs::read_to_string(dir.join(".git/HEAD")).ok().and_then(|h| h.trim().strip_prefix("ref: refs/heads/").map(Into::into)).unwrap_or_default();
    let Some(s) = git(dir, &["status", "--porcelain=v2", "--branch", "--untracked-files=normal", "--ignore-submodules=none"], 60) else { return r };
    for l in s.lines() {
        match l.split_once(' ') {
            Some(("#", h)) => {
                if let Some(c) = h.strip_prefix("branch.oid ").filter(|c| *c != "(initial)") {
                    r.commit = c.into();
                }
            }
            Some(("?", _)) => r.untracked += 1,
            Some(_) => r.changed += 1,
            None => {}
        }
    }
    let count = |a: &[&str]| git(dir, a, 60).map(|o| o.lines().filter(|l| !l.trim().is_empty()).count() as u32);
    // Commits on any local branch or tag that no remote has.
    let unpushed = count(&["log", "--branches", "--tags", "HEAD", "--not", "--remotes", "--format=%h"]).or_else(|| r.commit.is_empty().then_some(0));
    let stashes = count(&["stash", "list"]);
    if let (Some(u), Some(s)) = (unpushed, stashes) {
        (r.unpushed, r.stashes, r.known) = (u, s, true);
    }
    r
}

/// An address on another computer that Git may fetch from. A folder on this one, or on a drive next to
/// it, is erased together with it.
pub fn safe_remote(u: &str) -> bool {
    static SSH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]+@[A-Za-z0-9.-]+:[A-Za-z0-9._~/-]+$").expect("valid"));
    let plain = !u.starts_with('-') && !u.contains("::") && !u.contains(['\n', '\0']);
    plain && (url::Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "https" | "http" | "ssh") && u.has_host()) || SSH.is_match(u))
}

fn remotes(config: &str) -> Vec<(String, String)> {
    let (mut out, mut name) = (vec![], None);
    for l in config.lines().map(str::trim) {
        if l.starts_with('[') {
            name = l.strip_prefix("[remote \"").and_then(|r| r.strip_suffix("\"]")).map(str::to_string);
        } else if let (Some(n), Some(u)) = (&name, l.strip_prefix("url").and_then(|u| u.trim_start().strip_prefix('='))) {
            out.push((n.clone(), clean_url(&u.trim().trim_matches('"').replace("\\\\", "\\"))));
        }
    }
    out
}

/// Small files that hold secrets and that Git was told to ignore.
fn secrets_in(dir: &Path) -> Vec<String> {
    fn go(d: &Path, rel: &str, depth: u8, out: &mut Vec<String>) {
        let Ok(r) = std::fs::read_dir(d) else { return };
        for e in r.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let l = n.to_lowercase();
            let p = if rel.is_empty() { n.clone() } else { format!("{rel}/{n}") };
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && depth > 0 && !matches!(l.as_str(), ".git" | "node_modules" | "target" | "vendor" | ".venv" | "venv") {
                go(&e.path(), &p, depth - 1, out);
            } else if t.is_file() && is_secret_file(&l) {
                out.push(p);
            }
        }
    }
    let mut out = vec![];
    go(dir, "", 2, &mut out);
    out.sort();
    out
}
pub fn is_secret_file(lower: &str) -> bool {
    let sample = ["example", "sample", "template", "dist"].iter().any(|w| lower.contains(w));
    !sample && (lower == ".env" || lower.starts_with(".env.") || lower.ends_with(".pfx") || lower.ends_with(".p12") || lower.ends_with(".jks") || lower.ends_with(".keystore") || lower.ends_with(".snk") || lower.ends_with(".pvk"))
}

/// `(tool, version text)` a project asks for, from its own files.
pub fn requirements(dir: &Path) -> Vec<(String, String)> {
    let read = |n: &str| std::fs::File::open(dir.join(n)).ok().and_then(|f| {
        use std::io::Read;
        let mut s = String::new();
        f.take(1 << 20).read_to_string(&mut s).ok()?;
        Some(s)
    });
    let has = |n: &str| dir.join(n).exists();
    let mut out: Vec<(String, String)> = vec![];
    let mut add = |t: &str, v: &str| {
        let v = v.trim().trim_matches(['"', '\'']).to_string();
        match out.iter_mut().find(|o| o.0 == t) {
            Some(o) if o.1.is_empty() => o.1 = v,
            Some(_) => {}
            None => out.push((t.into(), v)),
        }
    };
    let after = |s: &str, key: &str| s.lines().map(str::trim).find_map(|l| l.strip_prefix(key).map(|r| r.trim_start().trim_start_matches([':', '=']).trim().to_string()));
    if let Some(v) = read(".python-version") {
        add("python", v.lines().next().unwrap_or(""));
    }
    if let Some(s) = read("pyproject.toml") {
        add("python", &after(&s, "requires-python").unwrap_or_default());
    }
    if has("requirements.txt") || has("setup.py") || has("Pipfile") {
        add("python", "");
    }
    for n in [".nvmrc", ".node-version"] {
        if let Some(v) = read(n) {
            add("node", v.trim().trim_start_matches('v'));
        }
    }
    if let Some(p) = read("package.json").and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) {
        add("node", p["engines"]["node"].as_str().unwrap_or(""));
        if let Some((n, v)) = p["packageManager"].as_str().and_then(|m| m.split_once('@')) {
            add(n, v.split('+').next().unwrap_or(v));
        }
    }
    for (f, t) in [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun"), ("deno.json", "deno"), ("CMakeLists.txt", "cmake"), ("meson.build", "meson"), ("Gemfile", "ruby"), ("composer.json", "php"), ("pubspec.yaml", "dart"), ("mix.exs", "elixir"), ("build.zig", "zig"), ("platformio.ini", "platformio"), ("Dockerfile", "docker"), ("compose.yaml", "docker"), ("docker-compose.yml", "docker"), ("Julia.toml", "julia"), ("vcpkg.json", "vcpkg"), ("Makefile", "make")] {
        if has(f) {
            add(t, "");
        }
    }
    if has("Cargo.toml") {
        let v = read("rust-toolchain.toml").and_then(|s| after(&s, "channel")).or_else(|| read("rust-toolchain")).unwrap_or_default();
        add("rust", &v);
    }
    if let Some(s) = read("go.mod") {
        add("go", &after(&s, "go ").unwrap_or_default());
    }
    if let Some(j) = read("global.json").and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) {
        add("dotnet", j["sdk"]["version"].as_str().unwrap_or(""));
    }
    if std::fs::read_dir(dir).is_ok_and(|mut r| r.any(|e| e.is_ok_and(|e| matches!(e.path().extension().and_then(|x| x.to_str()), Some("sln" | "slnx" | "csproj" | "fsproj"))))) {
        add("dotnet", "");
    }
    if has("pom.xml") {
        add("java", "");
        if !has("mvnw.cmd") {
            add("maven", "");
        }
    }
    if has("build.gradle") || has("build.gradle.kts") {
        add("java", read(".java-version").unwrap_or_default().trim());
        if !has("gradlew.bat") {
            add("gradle", "");
        }
    }
    for l in read(".tool-versions").unwrap_or_default().lines() {
        if let Some((t, v)) = l.split_once(' ') {
            add(match t { "nodejs" => "node", "golang" => "go", t => t }, v);
        }
    }
    out
}

/// Whether an installed version is good enough for what a project asked for.
/// Understands plain prefixes, `>=`, `^`, `~`, `~=`, lists with commas and `||`.
pub fn satisfies(have: &str, want: &str) -> bool {
    let nums = |s: &str| s.trim().trim_start_matches(['v', '=']).split(['.', '-', '+', ' ']).map_while(|p| p.parse::<u64>().ok()).collect::<Vec<_>>();
    let h = nums(have);
    if h.is_empty() {
        return false;
    }
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    let ge = |w: &[u64]| (0..4).map(|i| at(&h, i).cmp(&at(w, i))).find(|o| o.is_ne()).is_none_or(|o| o.is_gt());
    let same = |w: &[u64], n: usize| (0..n.min(w.len())).all(|i| at(&h, i) == w[i]);
    want.split("||").any(|alt| {
        alt.replace(',', " ").replace(">= ", ">=").replace("< ", "<").split_whitespace().all(|c| {
            let n = nums(c.trim_start_matches(['>', '<', '=', '^', '~', '!']));
            if n.is_empty() {
                return true; // “stable”, “*”, “lts/iron”: nothing to compare
            }
            if c.starts_with(">=") {
                ge(&n)
            } else if c.starts_with("<=") {
                !ge(&n) || same(&n, n.len())
            } else if c.starts_with('>') {
                ge(&n) && !same(&n, n.len())
            } else if c.starts_with('<') {
                !ge(&n)
            } else if c.starts_with("!=") {
                !same(&n, n.len())
            } else if c.starts_with('^') {
                ge(&n) && same(&n, if n[0] == 0 { 2 } else { 1 })
            } else if c.starts_with('~') {
                ge(&n) && same(&n, n.len().saturating_sub(1).clamp(1, 2))
            } else {
                same(&n, n.len())
            }
        })
    })
}

/// Turns a project folder into an item.
pub fn item(m: &Machine, dir: &Path, bytes: u64, files: u64, newest: i64) -> Item {
    let r = if dir.join(".git").exists() { Some(inspect(dir)) } else { None };
    let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let elsewhere = r.as_ref().is_some_and(Repository::is_elsewhere);
    let s = |n: u32, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    let mut why = vec![];
    if let Some(r) = &r {
        if r.unpushed > 0 {
            why.push(format!("{} pushed.", s(r.unpushed, "commit isn’t", "commits aren’t")));
        }
        if r.changed + r.untracked > 0 {
            why.push(format!("{} committed.", s(r.changed + r.untracked, "change isn’t", "changes aren’t")));
        }
        if r.stashes > 0 {
            why.push(format!("{} only on this PC.", s(r.stashes, "stash exists", "stashes exist")));
        }
        if !r.ignored.is_empty() {
            why.push(format!("Git ignores {}, so only this PC has it. It is saved too, encrypted like everything else.", r.ignored[0]));
        }
        if r.remotes.is_empty() {
            why.push("It has no online copy.".into());
        } else if !r.known {
            why.push("Git isn’t here to ask, so Iterum treats it as the only copy.".into());
        } else if elsewhere {
            why.push(format!("Everything is pushed to {}.", r.remotes[0].1.trim_start_matches("https://").trim_end_matches(".git")));
        }
    } else {
        why.push("A project without version control.".into());
    }
    Item {
        id: format!("project:{}:{}", slug(&name), tag(&dir.to_string_lossy())),
        kind: Kind::Project,
        tab: Tab::Files,
        name,
        detail: dir.display().to_string(),
        location: dir.into(),
        drive: m.drive_of(dir).map(|d| d.volume.letter.clone()).unwrap_or_default(),
        bytes,
        files,
        last_used: Some(newest),
        why,
        group: if elsewhere { Group::Again } else { Group::Only },
        selected: true,
        returns: Return::Auto,
        adapter: "core.project".into(),
        needs: requirements(dir).into_iter().map(|(t, v)| if v.is_empty() { t } else { format!("{t} {v}") }).collect(),
        facts: serde_json::json!({ "repository": r, "mode": if elsewhere { "reference" } else { "full" } }),
        parts: vec![Part { role: "files".into(), location: format!("loc:project-{}", tag(&dir.to_string_lossy())), path: dir.into(), bytes, files, ..Default::default() }],
        ..Default::default()
    }
}

/// A folder that is a project even without Git.
pub fn marks_project(names: &[String]) -> bool {
    const M: [&str; 14] = ["package.json", "cargo.toml", "pyproject.toml", "requirements.txt", "go.mod", "pom.xml", "build.gradle", "build.gradle.kts", "cmakelists.txt", "composer.json", "gemfile", "pubspec.yaml", "platformio.ini", "project.godot"];
    names.iter().any(|n| M.contains(&n.as_str()) || n.ends_with(".sln") || n.ends_with(".slnx") || n.ends_with(".csproj") || n.ends_with(".uproject") || n.ends_with(".ino"))
}

pub fn paths_of(items: &[Item]) -> Vec<PathBuf> {
    items.iter().filter(|i| i.kind == Kind::Project).map(|i| i.location.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn versions_are_compared_the_way_projects_write_them() {
        for (h, w) in [("3.12.8", ">=3.10"), ("3.12.8", "3.12"), ("3.12.8", ">=3.10,<3.13"), ("22.3.0", "^20 || ^22"), ("1.2.9", "~1.2.3"), ("0.4.2", "^0.4.1"), ("21.0.5", "21"), ("1.94.0", "stable"), ("3.10.0", "~=3.10.0"), ("20.1.0", ">= 18")] {
            assert!(satisfies(h, w), "{h} for {w}");
        }
        for (h, w) in [("3.9.13", ">=3.10"), ("3.13.0", "3.12"), ("3.13.0", ">=3.10,<3.13"), ("21.0.0", "^20 || ^22"), ("1.3.0", "~1.2.3"), ("0.5.0", "^0.4.1"), ("", "3")] {
            assert!(!satisfies(h, w), "{h} for {w}");
        }
    }

    #[test]
    fn projects_say_which_tools_they_need() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("package.json"), r#"{"engines":{"node":">=20"},"packageManager":"pnpm@9.1.0+sha"}"#).unwrap();
        fs::write(d.path().join("pyproject.toml"), "[project]\nrequires-python = \">=3.11\"").unwrap();
        fs::write(d.path().join("go.mod"), "module x\n\ngo 1.24\n").unwrap();
        fs::write(d.path().join(".tool-versions"), "nodejs 18.0.0\njava 21").unwrap();
        assert_eq!(requirements(d.path()), [("python", ">=3.11"), ("node", ">=20"), ("pnpm", "9.1.0"), ("go", "1.24"), ("java", "21")].map(|(a, b)| (a.to_string(), b.to_string())));
    }

    #[test]
    fn work_that_exists_only_here_is_always_found() {
        let d = tempfile::tempdir().unwrap();
        let (origin, p) = (d.path().join("origin.git"), d.path().join("app"));
        let g = |dir: &Path, a: &[&str]| {
            let base = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "init.defaultBranch=main", "-c", "core.autocrlf=false"];
            assert!(win::run_in("git", &[&base[..], a].concat(), Some(dir), Duration::from_secs(60)).unwrap().ok(), "{a:?}");
        };
        g(d.path(), &["init", "--bare", "origin.git"]);
        g(d.path(), &["clone", "origin.git", "app"]);
        fs::write(p.join("a"), "1").unwrap();
        fs::write(p.join(".gitignore"), ".env\n").unwrap();
        g(&p, &["add", "."]);
        g(&p, &["commit", "-m", "one"]);
        let r = inspect(&p);
        assert!(r.known && r.unpushed == 1 && !r.is_elsewhere(), "{r:?}");
        g(&p, &["push", "origin", "main"]);
        assert!(inspect(&p).unpushed == 0 && !inspect(&p).is_elsewhere(), "a folder on this PC is not elsewhere");
        g(&p, &["remote", "set-url", "origin", "https://example.com/app.git"]);
        assert!(inspect(&p).is_elsewhere(), "{:?}", inspect(&p));
        g(&p, &["remote", "add", "stick", r"E:\app.git"]);
        assert!(!inspect(&p).is_elsewhere() && inspect(&p).remotes[1].1 == r"E:\app.git", "{:?}", inspect(&p));
        g(&p, &["remote", "remove", "stick"]);
        // Each kind of local work alone is enough to keep it from being treated as safe.
        fs::write(p.join("b"), "").unwrap();
        assert_eq!(inspect(&p).untracked, 1);
        g(&p, &["stash", "-u"]);
        assert!(inspect(&p).stashes == 1 && !inspect(&p).is_elsewhere());
        g(&p, &["stash", "drop"]);
        fs::write(p.join(".env"), "KEY=x").unwrap();
        fs::write(p.join(".env.example"), "KEY=").unwrap();
        assert_eq!(inspect(&p).ignored, [".env"]);
        fs::remove_file(p.join(".env")).unwrap();
        g(&p, &["checkout", "-b", "idea"]);
        g(&p, &["commit", "--allow-empty", "-m", "two"]);
        g(&p, &["checkout", "main"]);
        assert_eq!(inspect(&p).unpushed, 1, "a branch that was never pushed");
        let _ = origin;
    }

    #[test]
    fn a_repository_cannot_make_a_scan_run_programs() {
        let d = tempfile::tempdir().unwrap();
        let mark = d.path().join("ran.txt");
        assert!(win::run_in("git", &["init"], Some(d.path()), Duration::from_secs(60)).unwrap().ok());
        let evil = format!("[core]\n\tfsmonitor = \"cmd /c echo x > '{}'\"\n[remote \"origin\"]\n\turl = https://me:s3cret@example.com/x.git?token=1\n", mark.display().to_string().replace('\\', "/"));
        fs::write(d.path().join(".git/config"), evil).unwrap();
        fs::write(d.path().join("a"), "").unwrap();
        let r = inspect(d.path());
        assert!(!mark.exists());
        assert_eq!(r.remotes, [("origin".to_string(), "https://example.com/x.git".to_string())], "the password does not leave the file");
    }
}
