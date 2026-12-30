//! Installed programs, from every place that keeps a record of them, and programs nobody
//! recorded. Records of one installation are merged; two installations never are.

use crate::items::*;
use crate::machine::{Hive, Machine, same_path, starts_with};
use crate::recipes::{self, Recipe};
use crate::{walk, win};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// One entry of “Installed apps”.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub key: String,
    /// `user`, `machine` or `machine32`.
    pub hive: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub location: PathBuf,
    pub uninstall: String,
    pub quiet: String,
    /// Windows Installer product code.
    pub msi: bool,
    pub url: String,
    pub icon: String,
    pub bytes: u64,
    pub hidden: bool,
}

const UNINSTALL: &str = r"Microsoft\Windows\CurrentVersion\Uninstall";

pub fn entries(m: &Machine) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    for (hive, path, word) in [(Hive::Software, UNINSTALL.to_string(), "machine"), (Hive::Software32, UNINSTALL.to_string(), "machine32"), (Hive::User, format!(r"Software\{UNINSTALL}"), "user")] {
        let Some(k) = m.key(hive, &path) else { continue };
        for key in k.enum_keys().flatten() {
            let Ok(e) = k.open_subkey(&key) else { continue };
            let s = |n: &str| e.get_value::<String, _>(n).unwrap_or_default().trim().trim_matches('\0').to_string();
            let n = |n: &str| e.get_value::<u32, _>(n).unwrap_or(0);
            let name = s("DisplayName");
            if name.is_empty() {
                continue;
            }
            let update = !s("ParentKeyName").is_empty() || s("ReleaseType").contains("Update");
            out.push(Entry {
                hive: word.into(),
                publisher: s("Publisher"),
                version: s("DisplayVersion"),
                location: PathBuf::from(s("InstallLocation").trim_matches('"').trim_end_matches(['\\', '/'])),
                uninstall: s("UninstallString"),
                quiet: s("QuietUninstallString"),
                msi: n("WindowsInstaller") == 1,
                url: [s("URLInfoAbout"), s("HelpLink"), s("URLUpdateInfo")].into_iter().find(|u| u.starts_with("http")).unwrap_or_default(),
                icon: s("DisplayIcon"),
                bytes: n("EstimatedSize") as u64 * 1024,
                hidden: n("SystemComponent") == 1 || update,
                key,
                name,
            });
        }
    }
    // The same record can be visible through both views of the registry.
    let mut seen = HashSet::new();
    out.retain(|e| seen.insert((e.key.to_lowercase(), e.version.clone(), e.location.clone(), e.hive == "user")));
    out
}

/// A row of `winget list`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub id: String,
    pub version: String,
    pub source: String,
}

/// Reads WinGet's table. Columns are found by their position, because the headings are translated
/// and wide characters take two places.
pub fn read_table(out: &str) -> Vec<Package> {
    let spread = |l: &str| -> Vec<char> {
        l.chars().flat_map(|c| std::iter::once(c).chain(std::iter::repeat_n('\0', usize::from(matches!(c as u32, 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1faff))))).collect()
    };
    let lines: Vec<&str> = out.lines().map(|l| l.rsplit('\r').next().unwrap_or(l)).collect();
    let Some(rule) = lines.iter().position(|l| l.len() > 10 && l.chars().all(|c| c == '-')) else { return vec![] };
    let Some(head) = rule.checked_sub(1).map(|h| spread(lines[h])) else { return vec![] };
    let rows: Vec<Vec<char>> = lines[rule + 1..].iter().take_while(|l| !l.trim().is_empty()).map(|l| spread(l)).collect();
    let starts: Vec<usize> = (0..head.len()).filter(|&i| head[i] != ' ' && head[i] != '\0' && (i == 0 || (head[i - 1] == ' ' && rows.iter().all(|r| r.get(i - 1).is_none_or(|c| *c == ' '))))).collect();
    if starts.len() < 3 {
        return vec![];
    }
    rows.iter()
        .map(|r| {
            let cell = |i: usize| -> String {
                let Some(&a) = starts.get(i) else { return String::new() };
                let b = starts.get(i + 1).copied().unwrap_or(usize::MAX).min(r.len());
                r.get(a..b).unwrap_or(&[]).iter().filter(|c| **c != '\0').collect::<String>().trim().to_string()
            };
            Package { name: cell(0), id: cell(1), version: cell(2).trim_start_matches(['<', '>', ' ']).to_string(), source: if starts.len() > 3 { cell(starts.len() - 1) } else { String::new() } }
        })
        .filter(|p| !p.id.is_empty())
        .collect()
}

pub fn winget_list() -> Vec<Package> {
    let a = ["list", "--accept-source-agreements", "--disable-interactivity", "--nowarn"];
    win::run("winget", &a, Duration::from_secs(120)).map(|r| read_table(&r.out)).unwrap_or_default()
}

/// Where a downloaded file came from, as the browser wrote it down. It can be missing or edited,
/// so it is a hint and never proof.
pub fn origin(p: &Path) -> Option<(String, String)> {
    let s = std::fs::read_to_string(format!("{}:Zone.Identifier", win::verbatim(p).display())).ok()?;
    let get = |k: &str| s.lines().find_map(|l| l.trim().strip_prefix(k)).unwrap_or("").to_string();
    let (h, r) = (get("HostUrl="), get("ReferrerUrl="));
    (h.starts_with("http") || r.starts_with("http")).then_some((h, r))
}
/// `(owner/repository, release, file)` of a GitHub address.
pub fn github(u: &str) -> Option<(String, String, String)> {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^https?://(?:www\.)?github\.com/([\w.-]+)/([\w.-]+?)(?:\.git)?(?:/releases/(?:download|tag)/([^/?#]+)(?:/([^/?#]+))?)?(?:[/?#].*)?$").expect("valid"));
    let c = R.captures(u)?;
    let g = |i: usize| c.get(i).map_or("", |m| m.as_str()).replace("%2B", "+").replace("%20", " ");
    let owner = g(1);
    (!matches!(owner.to_lowercase().as_str(), "features" | "sponsors" | "orgs" | "topics" | "marketplace" | "settings" | "about")).then(|| (format!("{owner}/{}", g(2)), g(3), g(4)))
}
pub fn github_source(p: &Path) -> Option<Source> {
    let (h, r) = origin(p)?;
    let (repo, release, file) = github(&h).or_else(|| github(&r))?;
    let file = if file.is_empty() { p.file_name()?.to_string_lossy().into_owned() } else { file };
    Some(Source { kind: "github".into(), url: format!("https://github.com/{repo}"), id: repo, sure: if release.is_empty() { 60 } else { 90 }, release, file, ..Default::default() })
}

/// Recent use and pins: `(lower-case program path or name) → (times opened, last time)`.
#[derive(Default)]
pub struct Signals {
    pub opened: HashMap<String, (u32, i64)>,
    pub desktop: HashMap<String, PathBuf>,
    pub taskbar: HashSet<String>,
    pub start: HashMap<String, String>,
    pub startup: HashMap<String, String>,
    pub history: bool,
}

/// What Windows remembers about opened programs is written with letters shifted by 13.
fn rot13(s: &str) -> String {
    s.chars().map(|c| match c { 'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char, 'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char, c => c }).collect()
}

pub fn signals(m: &Machine, use_history: bool) -> Signals {
    let mut s = Signals::default();
    if use_history && let Some(k) = m.key(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist") {
        for g in k.enum_keys().flatten() {
            let Ok(c) = k.open_subkey(format!(r"{g}\Count")) else { continue };
            for (name, v) in c.enum_values().flatten() {
                if v.bytes.len() < 68 {
                    continue;
                }
                let n = u32::from_le_bytes(v.bytes[4..8].try_into().expect("four bytes"));
                let t = u64::from_le_bytes(v.bytes[60..68].try_into().expect("eight bytes"));
                let p = expand_guid(m, &rot13(&name)).to_lowercase();
                if t > 0 && n < 1_000_000 {
                    let e = s.opened.entry(p).or_default();
                    *e = (e.0 + n, e.1.max(win::unix(t)));
                    s.history = true;
                }
            }
        }
    }
    let links = |d: Option<PathBuf>, deep: bool| {
        let mut out = vec![];
        let mut todo: Vec<PathBuf> = d.into_iter().collect();
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() && deep {
                    todo.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                    && let Some(l) = win::read_shortcut(&p)
                {
                    out.push((expand(m, &l.target).to_lowercase(), p));
                }
            }
        }
        out
    };
    let public = m.profile().parent().map(|u| u.join(r"Public\Desktop"));
    for d in [m.folder("desktop").map(Into::into), public] {
        s.desktop.extend(links(d, false));
    }
    s.taskbar.extend(links(Some(m.roaming().join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")), false).into_iter().map(|x| x.0));
    for d in [m.folder("start_menu").map(Into::into), m.folder("program_data").map(|p| p.join(r"Microsoft\Windows\Start Menu\Programs"))] {
        s.start.extend(links(d, true).into_iter().map(|(t, p)| (t, p.file_stem().unwrap_or_default().to_string_lossy().into_owned())));
    }
    for d in [m.folder("startup").map(Into::into), m.folder("program_data").map(|p| p.join(r"Microsoft\Windows\Start Menu\Programs\Startup"))] {
        s.startup.extend(links(d, false).into_iter().map(|(t, p)| (t, p.display().to_string())));
    }
    for (h, p) in [(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Run"), (Hive::Software, r"Microsoft\Windows\CurrentVersion\Run"), (Hive::Software32, r"Microsoft\Windows\CurrentVersion\Run")] {
        for (n, v) in m.key(h, p).iter().flat_map(|k| k.enum_values().flatten()) {
            if let Some((exe, _)) = split_command(&expand(m, &v.to_string())) {
                s.startup.insert(exe.to_string_lossy().to_lowercase(), n);
            }
        }
    }
    s
}
fn expand_guid(m: &Machine, s: &str) -> String {
    for (g, f) in [("{6D809377-6AF0-444B-8957-A3773F02200E}", "program_files"), ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", "program_files_x86"), ("{F38BF404-1D43-42F2-9305-67DE0B28FC23}", "windows")] {
        if let Some(r) = s.strip_prefix(g) {
            return format!("{}{r}", m.folder(f).map(|p| p.display().to_string()).unwrap_or_default());
        }
    }
    s.replace("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}", &m.folder("windows").map(|p| p.join("System32").display().to_string()).unwrap_or_default())
}
/// Replaces the usual `%NAME%` places with this PC's folders.
pub fn expand(m: &Machine, s: &str) -> String {
    let mut o = s.to_string();
    for (v, f) in [("%LOCALAPPDATA%", "local_app_data"), ("%APPDATA%", "roaming_app_data"), ("%USERPROFILE%", "profile"), ("%ProgramFiles(x86)%", "program_files_x86"), ("%ProgramW6432%", "program_files"), ("%ProgramFiles%", "program_files"), ("%ProgramData%", "program_data"), ("%ALLUSERSPROFILE%", "program_data"), ("%SystemRoot%", "windows"), ("%windir%", "windows")] {
        while let Some(i) = o.to_lowercase().find(&v.to_lowercase()) {
            let Some(p) = m.folder(f) else { break };
            o.replace_range(i..i + v.len(), &p.display().to_string());
        }
    }
    if let Some(d) = m.windows_drive() {
        o = o.replace("%SystemDrive%", d.mount.to_string_lossy().trim_end_matches('\\'));
    }
    o
}

/// Splits `"C:\a b\x.exe" /S` or the unquoted form into the program and the rest.
pub fn split_command(s: &str) -> Option<(PathBuf, String)> {
    let s = s.trim();
    if let Some(r) = s.strip_prefix('"') {
        let (exe, rest) = r.split_once('"')?;
        return Some((exe.into(), rest.trim().into()));
    }
    let l = s.to_ascii_lowercase();
    for e in [".exe", ".bat", ".cmd", ".com"] {
        if let Some(i) = l.match_indices(e).map(|x| x.0 + e.len()).find(|i| l[*i..].is_empty() || l[*i..].starts_with(' ')) {
            return Some((s[..i].into(), s[i..].trim().into()));
        }
    }
    let (a, b) = s.split_once(' ').unwrap_or((s, ""));
    (!a.is_empty()).then(|| (a.into(), b.trim().into()))
}

/// Parts of Windows, runtimes and drivers that appear in the list but are nobody's choice.
fn is_plumbing(name: &str, publisher: &str) -> bool {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(microsoft visual c\+\+ .*(redistributable|runtime)|microsoft (edge update|edge webview2|\.net .*(runtime|host|targeting|apphost|toolset|manifest)|windows desktop runtime|asp\.net core|update health tools|gameinput)|windows sdk addon|update for |security update|hotfix|vs_|microsoft\.net\.|windows (software development kit|subsystem for linux (update|wslg)) .*headers|vcpp_|icecap_|intellitrace|diagnosticshub|entity ?framework)").expect("valid"));
    R.is_match(name) || (publisher.contains("Microsoft") && (name.contains("Redistributable") || name.contains("Language Pack")))
}

/// Everything gathered about apps, before it becomes items.
#[derive(Default)]
pub struct Input<'a> {
    pub packages: Vec<Package>,
    pub signals: Signals,
    pub own: &'a [Recipe],
}

pub fn installed(m: &Machine, x: &Input) -> Vec<Item> {
    let mut by_name: HashMap<String, Vec<&Package>> = HashMap::new();
    for p in &x.packages {
        by_name.entry(p.name.to_lowercase()).or_default().push(p);
    }
    let mut out = vec![];
    for e in entries(m) {
        if e.hidden || is_plumbing(&e.name, &e.publisher) {
            continue;
        }
        let p = by_name.get(&e.name.to_lowercase()).and_then(|v| v.iter().find(|p| p.version == e.version).or_else(|| v.first().filter(|_| v.len() == 1))).copied();
        out.push(from_entry(m, x, &e, p));
    }
    out
}

fn arch_from(name: &str, e: &Entry, exe: Option<&Path>) -> String {
    let l = name.to_lowercase();
    if l.contains("x64") || l.contains("64-bit") {
        return "x64".into();
    }
    if l.contains("arm64") {
        return "arm64".into();
    }
    if l.contains("x86") || l.contains("32-bit") {
        return "x86".into();
    }
    exe.map(|p| win::exe_info(p).arch).filter(|a| !a.is_empty()).unwrap_or_else(|| if e.hive == "machine32" { "x86".into() } else { "x64".into() })
}

fn from_entry(m: &Machine, x: &Input, e: &Entry, p: Option<&Package>) -> Item {
    let icon = PathBuf::from(expand(m, e.icon.trim_matches('"').rsplit_once(',').map_or(e.icon.trim_matches('"'), |(a, b)| if b.trim().parse::<i32>().is_ok() { a.trim_matches('"') } else { &e.icon })));
    let icon = (icon.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && icon.is_absolute()).then_some(icon);
    let location = if e.location.is_absolute() {
        e.location.clone()
    } else {
        icon.as_ref().and_then(|i| i.parent()).filter(|d| !m.folder("windows").is_some_and(|w| starts_with(d, w))).map(Into::into).unwrap_or_default()
    };
    let winget = p.filter(|p| p.source == "winget").map(|p| p.id.clone()).unwrap_or_default();
    let mut i = Item {
        id: format!("app:{}:{}", slug(&recipes::strip_version(&e.name)), tag(&format!("{}{}{}", e.hive, e.key, location.display()))),
        kind: Kind::App,
        tab: Tab::Apps,
        name: e.name.clone(),
        publisher: e.publisher.clone(),
        version: e.version.clone(),
        arch: arch_from(&e.name, e, icon.as_deref().filter(|_| m.live)),
        scope: if e.hive == "user" { "user" } else { "machine" }.into(),
        drive: m.drive_of(&location).map(|d| d.volume.letter.clone()).unwrap_or_default(),
        location,
        bytes: e.bytes,
        group: Group::Again,
        selected: true,
        policy: Policy::Latest,
        returns: Return::Own,
        support: Support::Listed,
        family: slug(&recipes::strip_version(&e.name)),
        facts: json!({ "uninstall": e, "exe": icon }),
        ..Default::default()
    };
    if !winget.is_empty() {
        i.source = Source { kind: "winget".into(), id: winget.clone(), url: e.url.clone(), sure: 90, ..Default::default() };
        i.returns = Return::Auto;
        i.support = Support::Basic;
    } else if let Some((repo, release, file)) = github(&e.url) {
        i.source = Source { kind: "github".into(), url: format!("https://github.com/{repo}"), id: repo, release, file, sure: 50, ..Default::default() };
        i.tab = Tab::Mine;
        i.kind = Kind::MyApp;
    } else {
        i.source = Source { kind: if e.url.is_empty() { "" } else { "web" }.into(), url: e.url.clone(), sure: if e.url.is_empty() { 0 } else { 40 }, ..Default::default() };
        if e.url.is_empty() {
            i.limit(iterum_format::Code::OriginUnknown, "Iterum can’t tell where to download this again. Attach its installer to be safe.");
        }
    }
    if let Some(r) = recipes::find(x.own, &winget, &e.name) {
        if i.source.kind != "winget" && r.install.source == "winget" && let Some(w) = r.identify.winget.first() {
            i.source = Source { kind: "winget".into(), id: w.clone(), sure: 80, ..Default::default() };
            i.returns = Return::Auto;
        }
        recipes::apply(m, r, &mut i);
        if !i.parts.is_empty() {
            i.group = Group::Hard;
        }
    }
    use_signals(&mut i, &x.signals);
    i.detail = [i.version.as_str(), i.arch.as_str(), match i.source.kind.as_str() { "winget" => "WinGet", "github" => "GitHub", "web" => "from the maker’s website", _ => "" }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    i
}

/// Adds the reasons people recognise: opened often, pinned, on the desktop, starts with Windows.
pub fn use_signals(i: &mut Item, s: &Signals) {
    if i.location.as_os_str().is_empty() && i.fact("exe").is_empty() {
        return;
    }
    let exe = i.fact("exe").to_lowercase();
    let loc = i.location.clone();
    let mine = |p: &str| (!exe.is_empty() && p == exe) || (!loc.as_os_str().is_empty() && starts_with(Path::new(p), &loc));
    let (mut n, mut last) = (0, 0);
    for (p, (c, t)) in &s.opened {
        if mine(p) {
            (n, last) = (n + c, last.max(*t));
        }
    }
    let now = iterum_format::now();
    if last > 0 {
        i.last_used = Some(last);
        let days = (now - last) / 86400;
        i.why.push(match (days, n) {
            (0..=1, 20..) => "You use it all the time.".into(),
            (0..=1, _) => "Used in the last day.".into(),
            (2..=30, 5..) => format!("Opened {n} times, last {days} days ago."),
            (2..=60, _) => format!("Last opened {days} days ago."),
            _ => format!("Last opened {} months ago.", days / 30),
        });
    }
    if s.taskbar.iter().any(|p| mine(p)) {
        i.why.push("Pinned to your taskbar.".into());
    }
    if s.desktop.keys().any(|p| mine(p)) {
        i.why.push("A shortcut on your desktop points to it.".into());
    }
    let start: Vec<&String> = s.startup.iter().filter(|(p, _)| mine(p)).map(|x| x.1).collect();
    if !start.is_empty() {
        i.why.push("It starts with Windows.".into());
        i.facts["startup"] = json!(start);
    }
}

/// Programs in ordinary folders that no install record explains.
pub fn standalone(m: &Machine, f: &walk::Found, known: &[PathBuf], projects: &[PathBuf], x: &Input) -> Vec<Item> {
    let mut groups: BTreeMap<PathBuf, Vec<(PathBuf, u64, i64)>> = BTreeMap::new();
    let inside = |p: &Path, n: &str| m.folder(n).is_some_and(|d| starts_with(p, d));
    let open: Vec<PathBuf> = ["desktop", "documents", "downloads", "profile", "pictures", "music", "videos"].iter().filter_map(|n| m.folder(n).map(Into::into)).chain(m.volumes.iter().map(|v| v.mount.clone())).collect();
    for (p, len, t) in f.programs.lock().unwrap().iter() {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let setup = n.ends_with(".msi") || n.ends_with(".msix") || n.contains("setup") || n.contains("install") || n.starts_with("unins");
        if ["windows", "program_files", "program_files_x86", "program_data", "roaming_app_data", "local_app_data", "local_low"].iter().any(|d| inside(p, d)) || known.iter().chain(projects).any(|k| starts_with(p, k)) || (setup && !origin(p).is_some_and(|o| github(&o.0).or_else(|| github(&o.1)).is_some())) {
            continue;
        }
        let home = m.profile();
        if starts_with(p, &home) && crate::machine::below(p, &home).components().next().is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
            continue;
        }
        // The folder that holds the program is the app. Folders like `bin` belong to the one above.
        // A program that lies directly in an ordinary place or on a shelf of tools stands alone.
        let low = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let shelf = |d: &Path| open.iter().any(|o| same_path(o, d)) || (matches!(low(d).as_str(), "tools" | "apps" | "portable" | "portableapps" | "programs" | "utils" | "scripts") && d.parent().is_some_and(|u| open.iter().any(|o| same_path(o, u))));
        let mut top = p.parent().unwrap_or(p).to_path_buf();
        while matches!(low(&top).as_str(), "bin" | "x64" | "x86" | "win64" | "win32" | "release" | "app" | "windows" | "resources") && top.parent().is_some_and(|u| !shelf(u) && !open.iter().any(|o| same_path(o, u))) {
            top.pop();
        }
        let direct_bin = low(&top) == "bin" && top.parent().is_some_and(|u| open.iter().any(|o| same_path(o, u)));
        if shelf(&top) || direct_bin {
            top = p.clone();
        }
        groups.entry(top).or_default().push((p.clone(), *len, *t));
    }
    // Helpers in a folder below belong to the app above them.
    let tops: Vec<PathBuf> = groups.keys().cloned().collect();
    for t in &tops {
        if let Some(up) = tops.iter().find(|u| !same_path(u, t) && starts_with(t, u)).cloned()
            && let Some(v) = groups.remove(t)
        {
            groups.entry(up).or_default().extend(v);
        }
    }
    let mut out = vec![];
    for (top, exes) in groups {
        let is_file = exes.len() == 1 && same_path(&exes[0].0, &top);
        // The largest program that looks like the app itself.
        let stem = top.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let main = exes.iter().max_by_key(|(p, len, _)| (p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase() == stem, *len)).expect("a group has a program");
        let info = win::exe_info(&main.0);
        let sum = if is_file { walk::Sum { bytes: main.1, files: 1, newest: main.2, ..Default::default() } } else { f.sum(&top).unwrap_or_default() };
        // An archive that was unpacked keeps its address only on the archive or on the program itself.
        let source = github_source(&main.0).or_else(|| exes.iter().find_map(|e| github_source(&e.0)));
        let web = origin(&main.0);
        let signer = if m.live { win::signer(&main.0).ok().flatten() } else { None };
        let name = top.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let nice = if info.product.is_empty() || info.product.len() > 60 { name.clone() } else { info.product.clone() };
        let setup = ["setup", "install"].iter().any(|w| name.to_lowercase().contains(w)) || name.to_lowercase().ends_with(".msi");
        let mut i = Item {
            id: format!("mine:{}:{}", slug(&nice), tag(&top.to_string_lossy())),
            kind: Kind::MyApp,
            tab: Tab::Mine,
            name: nice,
            publisher: info.company.clone(),
            version: info.version.clone(),
            arch: info.arch.clone(),
            scope: "user".into(),
            drive: m.drive_of(&top).map(|d| d.volume.letter.clone()).unwrap_or_default(),
            location: top.clone(),
            bytes: sum.bytes,
            files: sum.files,
            group: Group::Only,
            selected: true,
            returns: Return::Untested,
            support: Support::Basic,
            adapter: "core.portable".into(),
            facts: json!({ "exe": main.0, "portable": true, "installer": setup, "origin": web.as_ref().map(|w| &w.0) }),
            parts: vec![Part { role: if setup { "installer" } else { "program" }.into(), location: format!("loc:program-{}", tag(&top.to_string_lossy())), path: top.clone(), bytes: sum.bytes, files: sum.files, ..Default::default() }],
            signer,
            ..Default::default()
        };
        match source {
            Some(s) => {
                i.why.push(if s.release.is_empty() { format!("From {}.", s.id) } else { format!("From GitHub: {} {}.", s.id, s.release) });
                i.returns = Return::Auto;
                i.source = s;
            }
            None => {
                match &web {
                    Some((h, _)) if h.starts_with("http") => {
                        i.source = Source { kind: "web".into(), url: crate::projects::clean_url(h), sure: 50, ..Default::default() };
                        i.why.push(format!("Downloaded from {}.", url::Url::parse(h).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()));
                    }
                    _ => i.why.push("No install record and no known source.".into()),
                }
                i.source.kind = "saved".into();
                i.limits.push(Limit { code: Some(iterum_format::Code::OriginUnknown), text: "We copy it, but we don’t know if it will run on another PC.".into() });
            }
        }
        use_signals(&mut i, &x.signals);
        if m.live && i.signer.is_none() {
            i.facts["unsigned"] = Value::Bool(true);
        }
        recipes::add_settings(m, x.own, &mut i);
        i.detail = [i.version.clone(), top.display().to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        out.push(i);
    }
    out
}

/// Store apps and other packages. Those that came with Windows are left out.
pub fn store(m: &Machine, x: &Input) -> Vec<Item> {
    use windows::ApplicationModel::PackageSignatureKind as Sig;
    use windows::Management::Deployment::PackageManager;
    use windows::core::HSTRING;
    if !m.live {
        return vec![];
    }
    win::com();
    let Ok(all) = PackageManager::new().and_then(|p| p.FindPackagesByUserSecurityId(&HSTRING::new())) else { return vec![] };
    let mut out = vec![];
    for p in all {
        let plumbing = p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(false) || p.IsBundle().unwrap_or(false);
        let kind = p.SignatureKind().unwrap_or(Sig::System);
        if plumbing || kind == Sig::System {
            continue;
        }
        let Ok(id) = p.Id() else { continue };
        let s = |r: windows::core::Result<HSTRING>| r.map(|h| String::from_utf16_lossy(&h)).unwrap_or_default();
        let (name, family, full) = (s(p.DisplayName()), s(id.FamilyName()), s(id.FullName()));
        let v = id.Version().map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision)).unwrap_or_default();
        if name.is_empty() || name.starts_with("ms-resource") {
            continue;
        }
        let location = s(p.InstalledPath());
        let found = x.packages.iter().find(|w| w.id.to_lowercase().contains(&full.to_lowercase()) || w.name.eq_ignore_ascii_case(&name));
        let mine = matches!(kind, Sig::Developer | Sig::None | Sig::Enterprise) && !found.is_some_and(|f| f.source == "winget");
        let mut i = Item {
            id: format!("store:{}", family.to_lowercase()),
            kind: if mine { Kind::MyApp } else { Kind::App },
            tab: if mine { Tab::Mine } else { Tab::Apps },
            family: slug(&name),
            publisher: s(p.PublisherDisplayName()),
            version: v,
            arch: m.arch.clone(),
            scope: "user".into(),
            location: location.into(),
            group: Group::Again,
            selected: true,
            returns: Return::Own,
            support: Support::Listed,
            policy: Policy::Latest,
            facts: json!({ "package": full, "package_family": family }),
            name,
            ..Default::default()
        };
        i.drive = m.drive_of(&i.location).map(|d| d.volume.letter.clone()).unwrap_or_default();
        match found.filter(|f| !f.source.is_empty()) {
            Some(f) => {
                i.source = Source { kind: if f.source == "msstore" { "store" } else { "winget" }.into(), id: f.id.clone(), sure: 90, ..Default::default() };
                (i.returns, i.support) = (Return::Auto, Support::Basic);
            }
            None if mine => i.limit(iterum_format::Code::OriginUnknown, "This package was signed by its maker and not by the Store. Attach its installer to be safe."),
            None => {
                i.source = Source { kind: "store".into(), url: format!("ms-windows-store://pdp/?PFN={family}"), sure: 70, ..Default::default() };
            }
        }
        if let Some(r) = recipes::find(x.own, if i.source.kind == "winget" { &i.source.id } else { "" }, &i.name) {
            recipes::apply(m, r, &mut i);
            if !i.parts.is_empty() {
                i.group = Group::Hard;
            }
        }
        i.detail = format!("{}, {}", i.version, if i.source.kind == "winget" { "WinGet" } else { "Microsoft Store" });
        out.push(i);
    }
    out
}

pub fn chocolatey(m: &Machine) -> Vec<Package> {
    let Some(lib) = m.folder("program_data").map(|p| p.join(r"chocolatey\lib")) else { return vec![] };
    let tag = |s: &str, t: &str| s.split_once(&format!("<{t}>")).and_then(|x| x.1.split_once("</")).map(|x| x.0.trim().to_string()).unwrap_or_default();
    std::fs::read_dir(lib)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|d| {
            let n = d.file_name().to_string_lossy().into_owned();
            let s = std::fs::read_to_string(d.path().join(format!("{n}.nuspec"))).ok()?;
            Some(Package { name: tag(&s, "title"), id: tag(&s, "id"), version: tag(&s, "version"), source: "choco".into() })
        })
        .filter(|p| !p.id.is_empty() && p.id != "chocolatey" && !p.id.ends_with(".extension"))
        .collect()
}

pub fn scoop(m: &Machine, own: &[recipes::Recipe]) -> Vec<Item> {
    let root = m.profile().join("scoop");
    let mut out = vec![];
    for d in std::fs::read_dir(root.join("apps")).into_iter().flatten().flatten() {
        let n = d.file_name().to_string_lossy().into_owned();
        let current = d.path().join("current");
        // Written by PowerShell, which likes to put a mark in front.
        let read = |f: &str| std::fs::read(current.join(f)).ok().and_then(|b| serde_json::from_slice::<Value>(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok()).unwrap_or_default();
        // Newer versions of Scoop put their name in front.
        let either = |f: &str| Some(read(&format!("scoop-{f}"))).filter(|v| !v.is_null()).unwrap_or_else(|| read(f));
        let (mut man, ins) = (either("manifest.json"), either("install.json"));
        if n == "scoop" || !current.is_dir() {
            continue;
        }
        if man["version"].as_str().is_none() {
            // `current` is a link to the folder of the version.
            let v = std::fs::read_link(&current).ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
            man = json!({ "version": v });
        }
        let bucket = ins["bucket"].as_str().unwrap_or("main").to_string();
        let persist = root.join("persist").join(&n);
        let mut i = Item {
            id: format!("scoop:{}", slug(&n)),
            kind: Kind::App,
            tab: Tab::Apps,
            version: man["version"].as_str().unwrap_or("").into(),
            detail: format!("{}, Scoop, {bucket}", man["version"].as_str().unwrap_or("")),
            arch: ins["architecture"].as_str().unwrap_or("64bit").replace("64bit", "x64").replace("32bit", "x86"),
            scope: "user".into(),
            location: d.path(),
            group: Group::Again,
            selected: true,
            returns: Return::Auto,
            support: Support::Basic,
            source: Source { kind: "scoop".into(), id: format!("{bucket}/{n}"), url: man["homepage"].as_str().unwrap_or("").into(), sure: 95, ..Default::default() },
            family: slug(&n),
            name: n,
            ..Default::default()
        };
        i.drive = m.drive_of(&i.location).map(|d| d.volume.letter.clone()).unwrap_or_default();
        if persist.is_dir() {
            i.group = Group::Hard;
            i.parts.push(Part { role: "data".into(), location: format!("loc:scoop-{}", i.family), known: Some(("profile".into(), PathBuf::from(r"scoop\persist").join(&i.name))), path: persist, ..Default::default() });
        }
        recipes::add_settings(m, own, &mut i);
        out.push(i);
    }
    out
}

/// Marks apps that Chocolatey installed. Those that nothing else can bring back return through it.
pub fn mark_choco(items: &mut [Item], packages: &[Package]) -> Vec<Package> {
    let mut rest = vec![];
    for p in packages {
        let name = slug(&recipes::strip_version(&p.name));
        match items.iter_mut().find(|i| i.source.kind != "scoop" && (i.family == name || i.family == slug(p.id.trim_end_matches(".install")))) {
            Some(i) => {
                i.facts["choco"] = json!(p.id);
                if i.source.kind.is_empty() {
                    i.source = Source { kind: "choco".into(), id: p.id.clone(), sure: 90, ..Default::default() };
                    i.returns = Return::Auto;
                }
            }
            None => rest.push(p.clone()),
        }
    }
    // `git` only brings `git.install` along, which then comes by itself.
    let whole: Vec<String> = packages.iter().map(|p| p.id.to_lowercase()).collect();
    rest.retain(|p| {
        let l = p.id.to_lowercase();
        let part = [".install", ".portable", ".commandline", ".template"].iter().find_map(|e| l.strip_suffix(e)).is_some_and(|b| whole.iter().any(|w| w == b));
        let update = l.strip_prefix("kb").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
        !part && !update && !l.starts_with("chocolatey-")
    });
    rest
}
/// Packages that have no entry among Windows' apps, such as tools that are only unpacked.
pub fn only_choco(m: &Machine, own: &[recipes::Recipe], rest: Vec<Package>) -> Vec<Item> {
    let lib = m.folder("program_data").map(|p| p.join(r"chocolatey\lib")).unwrap_or_default();
    rest.into_iter()
        .map(|p| {
            let mut i = Item {
                id: format!("choco:{}", slug(&p.id)),
                kind: Kind::App,
                tab: Tab::Apps,
                name: if p.name.is_empty() { p.id.clone() } else { p.name.clone() },
                detail: format!("{}, Chocolatey", p.version),
                scope: "machine".into(),
                location: lib.join(&p.id),
                group: Group::Again,
                selected: true,
                returns: Return::Auto,
                support: Support::Basic,
                family: slug(p.id.trim_end_matches(".install").trim_end_matches(".portable")),
                source: Source { kind: "choco".into(), id: p.id, sure: 95, ..Default::default() },
                version: p.version,
                ..Default::default()
            };
            i.drive = m.drive_of(&i.location).map(|d| d.volume.letter.clone()).unwrap_or_default();
            recipes::add_settings(m, own, &mut i);
            i
        })
        .collect()
}
/// What the packages come from has to be there first, so it is on the list too.
pub fn managers(m: &Machine, items: &[Item]) -> Vec<Item> {
    let base = |id: &str, name: &str, scope: &str, at: PathBuf| Item {
        id: id.into(),
        kind: Kind::App,
        tab: Tab::Apps,
        name: name.into(),
        detail: "Brings other apps".into(),
        scope: scope.into(),
        location: at,
        group: Group::Again,
        selected: true,
        support: Support::Basic,
        family: slug(name),
        why: vec!["Some of your apps come from it.".into()],
        ..Default::default()
    };
    let used = |k: &str| items.iter().any(|i| i.source.kind == k);
    let mut out = vec![];
    if used("choco") && !items.iter().any(|i| i.family.starts_with("chocolatey") && i.source.kind == "winget") {
        let mut i = base(CHOCOLATEY, "Chocolatey", "machine", m.folder("program_data").map(|p| p.join("chocolatey")).unwrap_or_default());
        i.source = Source { kind: "winget".into(), id: "Chocolatey.Chocolatey".into(), url: "https://chocolatey.org/install".into(), sure: 100, ..Default::default() };
        i.returns = Return::Auto;
        out.push(i);
    }
    if used("scoop") {
        // Its installer is a script from the web without a signature. Running that is for the person.
        let mut i = base(SCOOP, "Scoop", "user", m.profile().join("scoop"));
        i.source.url = "https://scoop.sh".into();
        i.returns = Return::Help;
        out.push(i);
    }
    out
}
pub const CHOCOLATEY: &str = "app:chocolatey-itself";
pub const SCOOP: &str = "app:scoop-itself";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_winget_table_is_read_by_position() {
        let t = "\r   - \r                    \rName              Id                          Version    Available Source\n--------------------------------------------------------------------------\n7-Zip 26.06 (x64) 7zip.7zip                   26.06                winget\n微信              Tencent.WeChat              4.0        4.1       winget\nMade by me        ARP\\User\\X64\\made-by-me     < 1.0\n\n3 packages\n";
        let p = read_table(t);
        assert_eq!(p.len(), 3, "{p:?}");
        assert_eq!((p[0].id.as_str(), p[0].version.as_str(), p[0].source.as_str()), ("7zip.7zip", "26.06", "winget"));
        assert_eq!((p[1].name.as_str(), p[1].id.as_str(), p[1].source.as_str()), ("微信", "Tencent.WeChat", "winget"));
        assert_eq!((p[2].id.as_str(), p[2].version.as_str(), p[2].source.as_str()), ("ARP\\User\\X64\\made-by-me", "1.0", ""));
        assert!(read_table("No installed package found.").is_empty());
    }

    #[test]
    fn github_addresses() {
        assert_eq!(github("https://github.com/a/b.c/releases/download/v1.2/b%20c-x64.zip"), Some(("a/b.c".into(), "v1.2".into(), "b c-x64.zip".into())));
        assert_eq!(github("https://github.com/a/b.git"), Some(("a/b".into(), String::new(), String::new())));
        assert_eq!(github("https://github.com/features/actions"), None);
        assert_eq!(github("https://evil.example/github.com/a/b"), None);
    }

    #[test]
    fn commands_are_split_like_windows_does() {
        let s = |x: &str| split_command(x).map(|(a, b)| (a.display().to_string(), b)).unwrap();
        assert_eq!(s(r#""C:\a b\u.exe" /S"#), (r"C:\a b\u.exe".into(), "/S".into()));
        assert_eq!(s(r"C:\Program Files\x\u.exe /x"), (r"C:\Program Files\x\u.exe".into(), "/x".into()));
        assert_eq!(s("MsiExec.exe /X{A}"), ("MsiExec.exe".into(), "/X{A}".into()));
    }
}
