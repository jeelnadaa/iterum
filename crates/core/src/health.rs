//! Compares what is here with what should be here: programs start, PATH picks the right one,
//! compilers build something tiny, variables and settings make sense, files are still whole.

use crate::db::{Db, sql};
use crate::env::{self, Change};
use crate::exec;
use crate::hands::{Hands, text};
use crate::install;
use crate::items::*;
use crate::machine::{Machine, same_path, starts_with};
use crate::plan::Action;
use crate::save::Manifest;
use crate::{files, hardware, tools};
use iterum_format::{Error, Result, crypto, now};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What can be done about a problem. Every repair can be taken back like any other step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "fix", rename_all = "snake_case")]
pub enum Fix {
    /// Do a step of a restore once more.
    Again { run: String, step: String },
    /// Set a file aside that cannot be read, and write the saved one again.
    File { run: String, step: String, path: PathBuf },
    Variable { change: Change },
    /// Only the person can, in this way.
    Steps { steps: Vec<String>, #[serde(default)] open: String },
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    pub id: String,
    /// `tools`, `apps`, `variables`, `settings`, `files`, `drivers`.
    pub group: String,
    pub name: String,
    pub want: String,
    pub got: String,
    /// `ok`, `warn`, `bad` or `unknown`.
    pub state: String,
    pub fix: Option<Fix>,
    pub ignored: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub time: i64,
    pub checks: Vec<Check>,
}
impl Report {
    pub fn good(&self) -> bool {
        self.checks.iter().all(|c| c.ignored || matches!(c.state.as_str(), "ok" | "unknown"))
    }
    /// Without names of people, PCs and folders.
    pub fn to_share(&self, m: &Machine) -> String {
        let mut out = String::from("Iterum health report\n\n");
        for c in &self.checks {
            out += &format!("[{}] {}\n    expected: {}\n    found:    {}\n", c.state, c.name, c.want, c.got);
        }
        crate::share::redact(m, &out)
    }
}

pub struct Doctor<'a> {
    pub m: &'a Machine,
    pub hands: &'a dyn Hands,
    pub db: &'a Db,
    /// For tiny programs.
    pub temp: &'a Path,
    /// The restore whose result is checked, with its backup's description.
    pub run: Option<(&'a str, &'a Manifest)>,
    pub stop: &'a (dyn Fn() -> bool + Sync),
    pub tell: &'a (dyn Fn(&str) + Sync),
}

fn check(group: &str, id: impl Into<String>, name: impl Into<String>, want: impl Into<String>, got: impl Into<String>, state: &str) -> Check {
    Check { id: id.into(), group: group.into(), name: name.into(), want: want.into(), got: got.into(), state: state.into(), ..Default::default() }
}
fn first_line(s: &str) -> String {
    s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(200).collect()
}

/// The smallest program that proves a toolchain: file, content, and the commands to run it.
fn tiny(tool: &str) -> Option<(&'static str, &'static str, Vec<Vec<&'static str>>)> {
    const OK: &str = "iterum-ok";
    Some(match tool {
        "rust" => ("main.rs", "fn main() { println!(\"iterum-ok\"); }", vec![vec!["rustc", "main.rs", "-o", "out.exe"], vec!["./out.exe"]]),
        "go" => ("main.go", "package main\n\nimport \"fmt\"\n\nfunc main() { fmt.Println(\"iterum-ok\") }\n", vec![vec!["go", "run", "main.go"]]),
        "java" => ("Main.java", "public class Main { public static void main(String[] a) { System.out.println(\"iterum-ok\"); } }", vec![vec!["javac", "Main.java"], vec!["java", "-cp", ".", "Main"]]),
        "python" => ("main.py", "import json, ssl, sys; print('iterum-ok')", vec![vec!["python", "main.py"]]),
        "node" => ("main.js", "console.log('iterum-ok')", vec![vec!["node", "main.js"]]),
        "gcc" | "mingw" | "msys2" => ("main.c", "#include <stdio.h>\nint main(void) { puts(\"iterum-ok\"); return 0; }\n", vec![vec!["gcc", "main.c", "-o", "out.exe"], vec!["./out.exe"]]),
        "llvm" => ("main.c", "#include <stdio.h>\nint main(void) { puts(\"iterum-ok\"); return 0; }\n", vec![vec!["clang", "main.c", "-o", "out.exe"], vec!["./out.exe"]]),
        "ruby" => ("main.rb", "puts 'iterum-ok'", vec![vec!["ruby", "main.rb"]]),
        "php" => ("main.php", "<?php echo 'iterum-ok';", vec![vec!["php", "main.php"]]),
        _ => return None,
    })
    .filter(|t| t.1.contains(OK))
}

impl Doctor<'_> {
    pub fn all(&self) -> Result<Report> {
        let mut out = vec![];
        let ignored: HashSet<String> = self.db.get("health-ignored")?.unwrap_or_default();
        for (what, f) in [("Developer tools", Self::tools as fn(&Self) -> Result<Vec<Check>>), ("Apps", Self::apps), ("Variables and PATH", Self::variables), ("Settings files", Self::settings), ("Files", Self::files), ("Devices", Self::drivers)] {
            if (self.stop)() {
                return Err(crate::backup::stopped());
            }
            (self.tell)(what);
            out.extend(f(self)?);
        }
        for c in &mut out {
            c.ignored = ignored.contains(&c.id);
        }
        out.sort_by_key(|c| (c.ignored, !matches!(c.state.as_str(), "bad"), !matches!(c.state.as_str(), "warn")));
        let r = Report { time: now(), checks: out };
        self.db.set("health", &r)?;
        Ok(r)
    }

    /// The step that installed a tool. Its number is another one on every PC, so it is found by version.
    fn again(&self, i: &Item) -> Option<Fix> {
        let (run, m) = self.run?;
        let t = tools::tool(i.fact("tool"))?;
        let old: Vec<&str> = m.items.iter().filter(|o| o.fact("tool") == t.id && tools::line_of(t, &o.version) == tools::line_of(t, &i.version)).map(|o| o.id.as_str()).collect();
        let r = exec::rows(self.db, run).ok()?.into_iter().find(|r| old.contains(&r.step.item.as_str()) && r.step.id.starts_with("install:"))?;
        Some(Fix::Again { run: run.into(), step: r.step.id })
    }

    /// Every version that is here, whether it starts, and which one a terminal gets.
    fn tools(&self) -> Result<Vec<Check>> {
        let mut out = vec![];
        let mut apps = vec![];
        let all = tools::find(self.m, &[], &mut apps);
        let mut seen = HashSet::new();
        for i in all.iter().filter(|i| i.kind == Kind::Tool) {
            let Some(t) = tools::tool(i.fact("tool")) else { continue };
            if t.ask.is_empty() || t.commands.is_empty() || (self.stop)() {
                continue;
            }
            let exe = PathBuf::from(i.fact("exe"));
            let id = format!("tool:{}", i.id);
            let want = if i.version.is_empty() { "It starts".to_string() } else { format!("Version {}", i.version) };
            if !exe.is_file() {
                out.push(Check { fix: self.again(i), ..check("tools", id, &i.name, want, format!("{} is missing", exe.display()), "bad") });
                continue;
            }
            let r = self.hands.run(&exe.display().to_string(), &t.ask, None, Duration::from_secs(60));
            let (state, got) = match r {
                Ok(r) if r.ok() => ("ok", first_line(&r.both())),
                Ok(r) => ("bad", format!("It ended with code {}. {}", r.code, first_line(&r.both()))),
                Err(e) => ("bad", e.message),
            };
            out.push(Check { fix: if state == "bad" { self.again(i) } else { None }, ..check("tools", id, format!("{} {}", i.name, i.version).trim(), want, if got.is_empty() { "It starts.".into() } else { got }, state) });
            if seen.insert(t.id.clone()) {
                out.extend(self.on_path(t, &all));
                out.extend(self.builds(t));
            }
        }
        for (cmd, name) in [("npm", "npm"), ("pnpm", "pnpm"), ("cargo", "Cargo"), ("winget", "WinGet"), ("gradle", "Gradle"), ("mvn", "Maven")] {
            let Some(exe) = self.first(cmd) else { continue };
            let r = self.hands.run(&exe.display().to_string(), &text(&["--version"]), None, Duration::from_secs(60));
            let (state, got) = r.map_or_else(|e| ("bad", e.message), |r| (if r.ok() { "ok" } else { "bad" }, first_line(&r.both())));
            out.push(check("tools", format!("manager:{cmd}"), name, "It answers", got, state));
        }
        Ok(out)
    }
    fn first(&self, cmd: &str) -> Option<PathBuf> {
        env::resolve(self.m, cmd).into_iter().find(|p| !env::is_placeholder(self.m, p))
    }
    fn on_path(&self, t: &tools::Tool, all: &[Item]) -> Option<Check> {
        let here: Vec<&Item> = all.iter().filter(|i| i.fact("tool") == t.id).collect();
        let cmd = &t.commands[0];
        let id = format!("path:{}", t.id);
        let Some(got) = self.first(cmd) else {
            return Some(check("tools", id, format!("{cmd} in a terminal"), "A terminal finds it", "It is not on PATH", "warn"));
        };
        let owner = here.iter().find(|i| starts_with(&got, &i.location) || same_path(&got, Path::new(i.fact("exe"))));
        // What the backup shows as the default is what a terminal should get.
        let want = self.run.and_then(|(_, m)| m.items.iter().find(|i| i.fact("tool") == t.id && i.is_default));
        let (state, text) = match (&want, owner) {
            (Some(w), Some(o)) if tools::line_of(t, &w.version) != tools::line_of(t, &o.version) => ("warn", format!("{} from {}", o.version, got.display())),
            (_, o) => ("ok", format!("{} from {}", o.map_or("", |o| &o.version), got.display()).trim().to_string()),
        };
        Some(check("tools", id, format!("{cmd} in a terminal"), want.map_or("A terminal finds it".into(), |w| format!("PATH picks {}", w.version)), text, state))
    }
    fn builds(&self, t: &tools::Tool) -> Option<Check> {
        let (file, body, commands) = tiny(&t.id)?;
        let dir = tempfile::Builder::new().prefix("iterum-check-").tempdir_in(self.temp).ok()?;
        std::fs::write(dir.path().join(file), body).ok()?;
        let start = Instant::now();
        let mut last = Ok(String::new());
        for c in &commands {
            let exe = if let Some(own) = c[0].strip_prefix("./") { dir.path().join(own) } else { self.first(c[0])? };
            last = self.hands.run(&exe.display().to_string(), &text(&c[1..]), Some(dir.path()), Duration::from_secs(120)).and_then(|r| if r.ok() { Ok(r.out) } else { Err(Error::new(iterum_format::Code::VerifyFailed, first_line(&r.both()))) });
            if last.is_err() {
                break;
            }
        }
        let (state, got) = match last {
            Ok(o) if o.contains("iterum-ok") => ("ok", format!("Worked in {:.1} s", start.elapsed().as_secs_f32())),
            Ok(_) => ("bad", "It ran, but gave no answer".into()),
            Err(e) => ("bad", e.message),
        };
        Some(check("tools", format!("build:{}", t.id), format!("{}: a tiny program", t.name), "Builds and runs", got, state))
    }

    /// Everything the restore installed is still there, in the right version.
    fn apps(&self) -> Result<Vec<Check>> {
        let Some((run, man)) = self.run else { return Ok(vec![]) };
        let mut out = vec![];
        for r in exec::rows(self.db, run)?.into_iter().filter(|r| r.state.worked() && r.step.category != Kind::Tool) {
            let (Action::Install { policy, .. }, Some(i)) = (&r.step.action, man.item(&r.step.item)) else { continue };
            let want = match policy {
                Policy::Exact => format!("Version {}", i.version),
                _ => "Installed".into(),
            };
            let (state, got) = match install::present(self.m, self.hands, i, *policy) {
                None => ("bad", "It is not there any more".to_string()),
                Some(p) if !install::good_enough(i, *policy, &p) => ("warn", format!("Version {}", p.version)),
                Some(p) if !p.exe.as_os_str().is_empty() && !p.exe.is_file() => ("bad", format!("{} is missing", p.exe.display())),
                Some(p) => ("ok", if p.version.is_empty() { "Installed".into() } else { format!("Version {}", p.version) }),
            };
            out.push(Check { fix: (state != "ok").then(|| Fix::Again { run: run.into(), step: r.step.id.clone() }), ..check("apps", format!("app:{}", i.id), &i.name, want, got, state) });
        }
        Ok(out)
    }

    fn variables(&self) -> Result<Vec<Check>> {
        let e = env::read(self.m, &[]);
        let mut out = vec![];
        for v in e.variables.iter().filter(|v| v.state == "missing") {
            out.push(Check { fix: Some(Fix::Variable { change: Change::Unset { scope: v.scope.clone(), name: v.name.clone() } }), ..check("variables", format!("var:{}:{}", v.scope, v.name), &v.name, "An existing folder", format!("{} is missing", v.value), "bad") });
        }
        for p in e.path.iter().filter(|p| matches!(p.state.as_str(), "missing" | "duplicate")) {
            let got = if p.state == "missing" { "The folder is missing" } else { "It is on PATH twice" };
            out.push(Check { fix: Some(Fix::Variable { change: Change::RemovePath { scope: p.scope.clone(), path: p.path.clone() } }), ..check("variables", format!("path:{}:{}", p.scope, p.path), format!("PATH: {}", p.path), "An existing folder, once", got, "warn") });
        }
        if out.is_empty() {
            out.push(check("variables", "variables", "Variables and PATH", "Every folder exists", format!("{} and {} are fine", count(e.variables.len() as u64, "variable", "variables"), count(e.path.len() as u64, "PATH entry", "PATH entries")), "ok"));
        }
        Ok(out)
    }

    /// Settings files that were restored can be read in their own language.
    fn settings(&self) -> Result<Vec<Check>> {
        let Some((run, _)) = self.run else { return Ok(vec![]) };
        let (mut n, mut out) = (0u64, vec![]);
        for r in exec::rows(self.db, run)?.into_iter().filter(|r| r.state.worked() && matches!(r.step.category, Kind::App | Kind::Tool | Kind::Browser)) {
            if !matches!(r.step.action, Action::Files { .. }) {
                continue;
            }
            for (path, _, _) in restored(self.db, run, Some(&r.step.id))? {
                if std::fs::metadata(&path).map_or(true, |m| m.len() > 4 << 20) {
                    continue;
                }
                let Ok(s) = std::fs::read_to_string(&path) else { continue };
                let bad = match path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
                    Some("json" | "jsonc") => serde_json::from_str::<serde_json::Value>(&plain_json(&s)).err().map(|e| e.to_string()),
                    Some("yaml" | "yml") => serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&s).err().map(|e| e.to_string()),
                    Some("xml" | "csproj" | "props") => roxmltree::Document::parse(s.trim_start_matches('\u{feff}')).err().map(|e| e.to_string()),
                    _ => continue,
                };
                n += 1;
                if let Some(e) = bad.filter(|_| !s.trim().is_empty()) {
                    out.push(Check { fix: Some(Fix::File { run: run.into(), step: r.step.id.clone(), path: path.clone() }), ..check("settings", format!("settings:{}", path.display()), format!("{}: {}", r.step.name, path.file_name().unwrap_or_default().to_string_lossy()), "Can be read", e, "warn") });
                }
            }
        }
        if n > 0 && out.is_empty() {
            out.push(check("settings", "settings", "Settings files", "Every file can be read", format!("{} can be read", count(n, "file", "files")), "ok"));
        }
        Ok(out)
    }

    /// Restored files still have the content that was checked when they were written.
    fn files(&self) -> Result<Vec<Check>> {
        let Some((run, _)) = self.run else { return Ok(vec![]) };
        let mut out = vec![];
        for r in exec::rows(self.db, run)?.into_iter().filter(|r| r.state.worked() && matches!(r.step.action, Action::Files { .. }) && !matches!(r.step.category, Kind::App | Kind::Tool | Kind::Browser)) {
            let all = restored(self.db, run, Some(&r.step.id))?;
            let (mut same, mut changed, mut gone) = (0u64, 0u64, 0u64);
            for (p, hash, size) in &all {
                match std::fs::metadata(p) {
                    Err(_) => gone += 1,
                    Ok(m) if m.len() != *size => changed += 1,
                    Ok(_) if files::hash_file(p).is_ok_and(|h| crypto::hex(&h.0) == *hash) => same += 1,
                    Ok(_) => changed += 1,
                }
                if (self.stop)() {
                    return Err(crate::backup::stopped());
                }
            }
            if all.is_empty() {
                continue;
            }
            let mut got = format!("{} match", count(same, "file", "files"));
            if changed > 0 {
                got += &format!(", {} changed since", count(changed, "file was", "files were"));
            }
            if gone > 0 {
                got += &format!(", {} gone", count(gone, "file is", "files are"));
            }
            // Work done after a restore is no problem. Missing files may be.
            out.push(Check { fix: (gone > 0).then(|| Fix::Again { run: run.into(), step: r.step.id.clone() }), ..check("files", format!("files:{}", r.step.id), format!("Files in {}", r.step.name), format!("{} as restored", count(all.len() as u64, "file", "files")), got, if gone > 0 { "warn" } else { "ok" }) });
        }
        Ok(out)
    }

    fn drivers(&self) -> Result<Vec<Check>> {
        if !self.m.live {
            return Ok(vec![]);
        }
        let h = hardware::here(self.m);
        if !h.known {
            return Ok(vec![check("drivers", "devices", "Devices", "No device reports a problem", "Windows did not list its devices", "unknown")]);
        }
        let bad: Vec<_> = h.devices.iter().filter(|d| d.status == "Problem").collect();
        let steps = Fix::Steps { steps: text(&["Open Device Manager and look for the yellow sign.", "Open the device and read what Windows says about it.", "Choose Update driver, or get the driver from the maker of this PC."]), open: "devmgmt.msc".into() };
        if bad.is_empty() {
            return Ok(vec![check("drivers", "devices", "Devices", "No device reports a problem", format!("{} without a problem", count(h.devices.len() as u64, "device", "devices")), "ok")]);
        }
        Ok(bad.iter().map(|d| Check { fix: Some(steps.clone()), ..check("drivers", format!("device:{}", d.instance), if d.name.is_empty() { &d.instance } else { &d.name }, "Works", "Windows reports a problem", "bad") }).collect())
    }
}

/// Files that a run wrote: path, hash and size.
fn restored(db: &Db, run: &str, step: Option<&str>) -> Result<Vec<(PathBuf, String, u64)>> {
    let c = db.lock();
    let mut q = sql(c.prepare("select target, hash, size from files where run = ?1 and (?2 is null or step = ?2) and state = 'done' and hash is not null order by seq"))?;
    let r = sql(q.query_map(rusqlite::params![run, step], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, String>(1)?, r.get::<_, i64>(2)? as u64))))?;
    sql(r.collect())
}

/// JSON as many editors write it: with comments and a comma after the last entry.
pub fn plain_json(s: &str) -> String {
    let s = s.trim_start_matches('\u{feff}');
    let (mut out, mut it, mut quoted) = (String::with_capacity(s.len()), s.chars().peekable(), false);
    while let Some(c) = it.next() {
        match c {
            '\\' if quoted => {
                out.push(c);
                out.extend(it.next());
            }
            '"' => {
                quoted = !quoted;
                out.push(c);
            }
            '/' if !quoted && it.peek() == Some(&'/') => {
                for c in it.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if !quoted && it.peek() == Some(&'*') => {
                let mut last = ' ';
                it.next();
                for c in it.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '}' | ']' if !quoted => {
                let t = out.trim_end().len();
                if out[..t].ends_with(',') {
                    out.truncate(t - 1);
                }
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

pub fn ignore(db: &Db, id: &str, on: bool) -> Result<()> {
    let mut all: HashSet<String> = db.get("health-ignored")?.unwrap_or_default();
    if on { all.insert(id.into()) } else { all.remove(id) };
    db.set("health-ignored", &all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_with_comments_is_read_like_its_program_does() {
        let s = "\u{feff}{\n // a, b\n \"a\": \"x // no comment \\\" ,}\", /* y */ \"b\": [1, 2,],\n}";
        let v: serde_json::Value = serde_json::from_str(&plain_json(s)).unwrap();
        assert_eq!((v["a"].as_str(), v["b"][1].as_i64()), (Some("x // no comment \" ,}"), Some(2)));
        assert!(serde_json::from_str::<serde_json::Value>(&plain_json("{ \"a\": }")).is_err());
    }
}
