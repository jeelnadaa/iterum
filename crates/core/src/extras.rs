//! Browsers and the things people forget: saves, mail, unsaved notes, keys, virtual disks,
//! fonts, tasks, and other people's accounts.

use crate::items::*;
use crate::machine::{Hive, Machine, starts_with};
use crate::walk::Found;
use crate::win;
use iterum_format::Code;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn list(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}
use crate::items::count;
fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn part(m: &Machine, role: &str, location: String, path: &Path) -> Part {
    Part { role: role.into(), location, known: m.known_for(path).map(|(n, r)| (n.into(), r)), path: path.into(), ..Default::default() }
}
fn drive(m: &Machine, p: &Path) -> String {
    m.drive_of(p).map(|d| d.volume.letter.clone()).unwrap_or_default()
}
/// An item for personal files that exist nowhere else.
fn only(m: &Machine, kind: Kind, id: String, title: String, at: &Path, f: &Found) -> Item {
    let s = f.sum(at).unwrap_or_else(|| measure(at));
    let mut p = part(m, "data", format!("loc:{}", id.replace(':', "-")), at);
    (p.bytes, p.files) = (s.bytes, s.files);
    Item { id, kind, tab: Tab::Files, name: title, detail: at.display().to_string(), location: at.into(), drive: drive(m, at), bytes: s.bytes, files: s.files, last_used: (s.newest > 0).then_some(s.newest), group: Group::Only, selected: true, returns: Return::Auto, support: Support::Full, adapter: "core.folder".into(), parts: vec![p], forgotten: true, ..Default::default() }
}
/// For places the walk did not go into, such as single files.
pub fn measure(p: &Path) -> crate::walk::Sum {
    let mut s = crate::walk::Sum::default();
    let Ok(md) = fs::symlink_metadata(win::verbatim(p)) else { return s };
    let t = |m: &fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    if md.is_file() {
        return crate::walk::Sum { bytes: md.len(), files: 1, newest: t(&md), ..Default::default() };
    }
    if md.is_dir() && !md.file_type().is_symlink() {
        for e in fs::read_dir(win::verbatim(p)).into_iter().flatten().flatten() {
            s += measure(&e.path());
        }
    }
    s
}

// ---- browsers --------------------------------------------------------------------------

/// `(recipe id, name, winget, folder in, path, program, page for passwords)`
pub const CHROMIUM: [(&str, &str, &str, &str, &str, &str, &str); 6] = [
    ("chrome", "Google Chrome", "Google.Chrome", "local_app_data", r"Google\Chrome\User Data", "chrome.exe", "chrome://password-manager/settings"),
    ("edge", "Microsoft Edge", "Microsoft.Edge", "local_app_data", r"Microsoft\Edge\User Data", "msedge.exe", "edge://wallet/passwords/settings"),
    ("brave", "Brave", "Brave.Brave", "local_app_data", r"BraveSoftware\Brave-Browser\User Data", "brave.exe", "brave://password-manager/settings"),
    ("vivaldi", "Vivaldi", "Vivaldi.Vivaldi", "local_app_data", r"Vivaldi\User Data", "vivaldi.exe", "vivaldi://password-manager/settings"),
    ("opera", "Opera", "Opera.Opera", "roaming_app_data", r"Opera Software\Opera Stable", "opera.exe", "opera://password-manager/settings"),
    ("opera-gx", "Opera GX", "Opera.OperaGX", "roaming_app_data", r"Opera Software\Opera GX Stable", "opera.exe", "opera://password-manager/settings"),
];

/// Extensions the person added, from their own description files.
pub fn chromium_extensions(profile: &Path) -> Vec<Value> {
    let mut out = vec![];
    for id in list(&profile.join("Extensions")) {
        let Some(v) = list(&id).pop() else { continue };
        let j: Value = fs::read(v.join("manifest.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut n = j["name"].as_str().unwrap_or("").to_string();
        // “__MSG_appName__” stands for a translated name in a file beside it.
        if let Some(k) = n.strip_prefix("__MSG_").and_then(|n| n.strip_suffix("__")) {
            let lang = j["default_locale"].as_str().unwrap_or("en");
            let t: Value = fs::read(v.join("_locales").join(lang).join("messages.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            n = t.as_object().and_then(|o| o.iter().find(|(x, _)| x.eq_ignore_ascii_case(k))).and_then(|(_, v)| v["message"].as_str()).unwrap_or(k).to_string();
        }
        // Parts of the browser itself are also kept here.
        if !n.is_empty() && !j["update_url"].is_null() && id.file_name().is_some_and(|i| i.len() == 32) {
            out.push(json!({ "id": name(&id), "name": n, "version": j["version"] }));
        }
    }
    out
}

/// Addresses of the tabs that were open, from Chromium's session file. Best effort: the format is
/// not documented and may change, so nothing depends on it.
pub fn open_tabs(b: &[u8]) -> Vec<String> {
    let mut out: std::collections::BTreeMap<i32, String> = Default::default();
    if b.get(..4) != Some(b"SNSS") {
        return vec![];
    }
    let int = |p: &[u8], at: usize| p.get(at..at + 4).map(|x| i32::from_le_bytes(x.try_into().expect("four bytes")));
    let mut at = 8;
    while let Some(len) = b.get(at..at + 2).map(|x| u16::from_le_bytes(x.try_into().expect("two bytes")) as usize) {
        let Some(c) = b.get(at + 2..at + 2 + len).filter(|c| !c.is_empty()) else { break };
        at += 2 + len;
        // Command 6: one page in one tab. After its own size come tab, position and address.
        if c[0] == 6
            && let (Some(tab), Some(n)) = (int(c, 5), int(c, 13))
            && let Some(u) = c.get(17..17usize.saturating_add(n.max(0) as usize)).and_then(|u| std::str::from_utf8(u).ok())
            && (u.starts_with("http://") || u.starts_with("https://"))
        {
            out.insert(tab, u.into());
        }
    }
    out.into_values().collect()
}

pub fn browsers(m: &Machine, f: &Found) -> Vec<Item> {
    let mut out = vec![];
    for (id, title, winget, root, path, exe, page) in CHROMIUM {
        let Some(data) = m.folder(root).map(|r| r.join(path)).filter(|d| d.is_dir()) else { continue };
        let state: Value = fs::read(data.join("Local State")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let known = &state["profile"]["info_cache"];
        let mut profiles: Vec<PathBuf> = list(&data).into_iter().filter(|p| p.join("Preferences").is_file() && !matches!(name(p).as_str(), "System Profile" | "Guest Profile")).collect();
        if profiles.is_empty() && data.join("Preferences").is_file() {
            profiles.push(data.clone()); // Opera keeps its only profile directly here.
        }
        for p in &profiles {
            let dir = name(p);
            let nice = known[&dir]["name"].as_str().unwrap_or(&dir).to_string();
            let ext = chromium_extensions(p);
            let bytes: u64 = ["Bookmarks", "History", "Favicons"].iter().filter_map(|n| fs::metadata(p.join(n)).ok()).map(|m| m.len()).sum();
            let tabs = list(&p.join("Sessions")).into_iter().rfind(|s| name(s).starts_with("Session_")).and_then(|s| {
                use std::io::Read;
                let mut b = vec![];
                win::open_shared(&s).ok()?.take(32 << 20).read_to_end(&mut b).ok()?;
                Some(open_tabs(&b))
            });
            let mut q = part(m, "data", format!("loc:browser-{id}-{}", slug(&dir)), p);
            q.include = ["Bookmarks", "Bookmarks.bak", "History", "Favicons", "Top Sites", "Preferences"].map(Into::into).into();
            (q.bytes, q.files) = (bytes, 5);
            let mut i = Item {
                id: format!("browser:{id}:{}", slug(&dir)),
                kind: Kind::Browser,
                tab: Tab::Apps,
                name: if profiles.len() == 1 { title.into() } else { format!("{title}, {nice}") },
                detail: format!("{}, {}", if profiles.len() == 1 { "1 profile".into() } else { format!("profile “{nice}”") }, count(ext.len() as u64, "extension", "extensions")),
                scope: "user".into(),
                location: p.clone(),
                drive: drive(m, p),
                bytes,
                group: Group::Hard,
                selected: true,
                returns: Return::Help,
                support: Support::Full,
                policy: Policy::Latest,
                adapter: "core.browser.chromium".into(),
                family: format!("browser-{id}"),
                source: Source { kind: "winget".into(), id: winget.into(), sure: 95, ..Default::default() },
                why: vec!["Bookmarks and history are saved. Passwords need one step from you.".into()],
                parts: vec![q],
                facts: json!({ "browser": id, "profile": dir, "profile_name": nice, "user_data": data, "exe_name": exe, "password_page": page, "extensions": ext, "open_tabs": tabs.unwrap_or_default(), "closes": [exe] }),
                forgotten: profiles.len() > 1 && dir != "Default",
                ..Default::default()
            };
            i.limit(Code::AppBound, "Saved passwords stay behind unless you export them. Iterum guides you through it.");
            i.limit(Code::SessionNotPortable, "You’ll need to sign in to websites again.");
            i.limit(Code::HardwareBound, "Passkeys saved on this PC can’t be moved. Add a new one, or use another way to sign in.");
            out.push(i);
        }
    }
    out.extend(firefox(m, f));
    out
}

fn firefox(m: &Machine, f: &Found) -> Vec<Item> {
    let base = m.roaming().join(r"Mozilla\Firefox");
    let ini = fs::read_to_string(base.join("profiles.ini")).unwrap_or_default();
    let mut found: Vec<(String, PathBuf, bool)> = vec![];
    let (mut n, mut p, mut rel, mut section) = (String::new(), String::new(), true, false);
    for l in ini.lines().chain(["["]) {
        if l.starts_with('[') {
            if section && !p.is_empty() {
                let at = if rel { base.join(p.replace('/', "\\")) } else { PathBuf::from(&p) };
                found.push((std::mem::take(&mut n), at, false));
            }
            (n, p, rel, section) = (String::new(), String::new(), true, l.starts_with("[Profile"));
        } else if let Some((k, v)) = l.split_once('=') {
            match k {
                "Name" => n = v.into(),
                "Path" => p = v.into(),
                "IsRelative" => rel = v == "1",
                _ => {}
            }
        }
    }
    // The installation names the profile it opens; the old mark can point somewhere else.
    let default = ini.lines().skip_while(|l| !l.starts_with("[Install")).find_map(|l| l.strip_prefix("Default=")).map(|d| base.join(d.replace('/', "\\")));
    found.retain(|(_, p, _)| p.join("prefs.js").is_file());
    let many = found.len() > 1;
    found
        .iter()
        .map(|(n, p, _)| {
            let s = f.sum(p).unwrap_or_else(|| measure(p));
            let is_default = default.as_ref().is_some_and(|d| crate::machine::same_path(d, p)) || !many;
            let mut q = part(m, "data", format!("loc:browser-firefox-{}", slug(&name(p))), p);
            q.exclude = ["parent.lock", "lock", "crashes/**", "minidumps/**", "datareporting/**", "saved-telemetry-pings/**", "storage/temporary/**", "cache2/**", "startupCache/**", "shader-cache/**"].map(Into::into).into();
            (q.bytes, q.files) = (s.bytes, s.files);
            let mut i = Item {
                id: format!("browser:firefox:{}", slug(&name(p))),
                kind: Kind::Browser,
                tab: Tab::Apps,
                name: if many { format!("Firefox, {n}") } else { "Firefox".into() },
                detail: format!("profile “{n}”"),
                scope: "user".into(),
                location: p.clone(),
                drive: drive(m, p),
                bytes: s.bytes,
                files: s.files,
                last_used: (s.newest > 0).then_some(s.newest),
                group: Group::Hard,
                selected: true,
                returns: Return::Auto,
                support: Support::Full,
                policy: Policy::Latest,
                adapter: "core.browser.firefox".into(),
                family: "browser-firefox".into(),
                source: Source { kind: "winget".into(), id: "Mozilla.Firefox".into(), sure: 95, ..Default::default() },
                why: vec!["Its passwords move with it.".into()],
                parts: vec![q],
                facts: json!({ "browser": "firefox", "profile": name(p), "profile_name": n, "default": is_default, "exe_name": "firefox.exe", "closes": ["firefox.exe"] }),
                forgotten: many && !is_default,
                ..Default::default()
            };
            i.limits.push(Limit { code: None, text: "If you set a Primary Password in Firefox, you still need it afterwards.".into() });
            i.limit(Code::HardwareBound, "Passkeys saved on this PC can’t be moved.");
            i
        })
        .collect()
}

// ---- forgotten things ------------------------------------------------------------------

pub fn saves(m: &Machine, f: &Found) -> Vec<Item> {
    let mut out = vec![];
    let mut add = |title: String, at: &Path| {
        let i = only(m, Kind::Saves, format!("saves:{}:{}", slug(&title), tag(&at.to_string_lossy())), title, at, f);
        if i.files > 0 {
            out.push(i.why("Game saves. Iterum can’t see whether they are also online, so it keeps them."));
        }
    };
    for d in m.folder("saved_games").map(list).unwrap_or_default().into_iter().filter(|p| p.is_dir()) {
        add(name(&d), &d);
    }
    for d in m.folder("documents").map(|p| list(&p.join("My Games"))).unwrap_or_default().into_iter().filter(|p| p.is_dir()) {
        add(name(&d), &d);
    }
    let mc = m.roaming().join(r".minecraft\saves");
    if mc.is_dir() {
        add("Minecraft worlds".into(), &mc);
    }
    // Unity games write to LocalLow\Maker\Game. Only those with something like a save in them.
    for maker in m.folder("local_low").map(list).unwrap_or_default().into_iter().filter(|p| p.is_dir()) {
        if matches!(name(&maker).as_str(), "Microsoft" | "Temp" | "Sun" | "Oracle" | "Adobe" | "NVIDIA Corporation" | "Mozilla") {
            continue;
        }
        for game in list(&maker).into_iter().filter(|p| p.is_dir()) {
            fn has(d: &Path, depth: u8) -> bool {
                list(d).iter().any(|p| {
                    let n = name(p).to_lowercase();
                    n.contains("save") || n.ends_with(".sav") || n.contains("profile") || (depth > 0 && p.is_dir() && has(p, depth - 1))
                })
            }
            if has(&game, 2) {
                add(name(&game), &game);
            }
        }
    }
    out
}

pub fn notes(m: &Machine, f: &Found) -> Vec<Item> {
    let mut out = vec![];
    let packages = m.local().join("Packages");
    let sticky = packages.join(r"Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe\LocalState");
    if sticky.join("plum.sqlite").is_file() {
        let mut i = only(m, Kind::Settings, "notes:sticky".into(), "Sticky Notes".into(), &sticky, f).why("Notes on your desktop. They are only online if you signed in.");
        i.parts[0].include = vec!["plum.sqlite*".into(), "Legacy/**".into()];
        i.facts = json!({ "closes": ["microsoft.notes.exe"] });
        out.push(i);
    }
    let tabs = packages.join(r"Microsoft.WindowsNotepad_8wekyb3d8bbwe\LocalState\TabState");
    let open: Vec<PathBuf> = list(&tabs).into_iter().filter(|p| p.extension().is_some_and(|e| e == "bin") && !name(p).contains(".0.") && !name(p).contains(".1.")).collect();
    // A tab with a saved file starts with “NP”, a zero and a one; without a file, with a zero.
    let unsaved = open.iter().filter(|p| fs::read(p).is_ok_and(|b| b.starts_with(b"NP") && b.get(3) == Some(&0) && b.len() > 12)).count();
    if !open.is_empty() {
        let mut i = only(m, Kind::Settings, "notes:notepad".into(), if unsaved == 1 { "1 unsaved Notepad tab".into() } else { format!("{unsaved} unsaved Notepad tabs") }, &tabs, f);
        if unsaved > 0 {
            i.why.push("Open in Notepad and saved nowhere else.".into());
            i.limits.push(Limit { code: None, text: "Save them as files to be sure. Notepad only opens them again if its version matches.".into() });
            i.returns = Return::Untested;
            i.facts = json!({ "unsaved": unsaved, "closes": ["notepad.exe"] });
            out.push(i);
        }
    }
    let ob: Value = fs::read(m.roaming().join(r"obsidian\obsidian.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for v in ob["vaults"].as_object().into_iter().flatten().filter_map(|(_, v)| v["path"].as_str()).map(PathBuf::from).filter(|p| p.is_dir()) {
        out.push(only(m, Kind::Folder, format!("notes:obsidian:{}", tag(&v.to_string_lossy())), format!("Obsidian vault “{}”", name(&v)), &v, f).why("Your notes in Obsidian."));
    }
    out
}

/// Files the walk noticed by their kind.
pub fn notable(m: &Machine, f: &Found) -> Vec<Item> {
    let mut out: Vec<Item> = vec![];
    let all = f.notable.lock().unwrap().clone();
    let windows_apps = |p: &Path| ["program_files", "program_files_x86", "windows"].iter().any(|d| m.folder(d).is_some_and(|w| starts_with(p, w)));
    for x in &all {
        let app_data = ["roaming_app_data", "local_app_data", "local_low", "program_data"].iter().any(|d| m.folder(d).is_some_and(|w| starts_with(&x.path, w)));
        if windows_apps(&x.path) || (app_data && !matches!(x.kind, "passwords" | "mail" | "phone" | "vpn")) {
            continue;
        }
        let n = name(&x.path);
        let mut i = only(m, Kind::File, format!("file:{}", tag(&x.path.to_string_lossy())), n.clone(), &x.path, f);
        i.last_used = Some(x.modified);
        match x.kind {
            "passwords" => i = i.why("A password manager keeps its vault in this file."),
            "mail" => {
                i.kind = Kind::Mail;
                i.facts = json!({ "closes": ["outlook.exe"] });
                i = i.why("Mail that Outlook keeps only on this PC.");
            }
            "disk" => {
                let p = x.path.to_string_lossy().to_lowercase();
                if p.contains(r"\docker\") || p.contains("ext4.vhdx") {
                    continue; // Listed with Docker and WSL.
                }
                i.group = Group::Unsure;
                i.selected = false;
                i.tab = Tab::Unsure;
                i = i.why("A virtual disk. Shut its machine down before the backup.");
            }
            "key" => {
                // `.pem` files are mostly public certificates.
                let private = |p: &Path| fs::read(p).is_ok_and(|b| b.windows(11).any(|w| w == b"PRIVATE KEY"));
                if n.to_lowercase().ends_with(".pem") && !(x.bytes < 1 << 20 && private(&x.path)) {
                    continue;
                }
                // Certificates that belong to apps are everywhere; only the person's own places count.
                if ["roaming_app_data", "local_app_data", "program_data"].iter().any(|d| m.folder(d).is_some_and(|w| starts_with(&x.path, w))) || f.projects.lock().unwrap().iter().any(|q| starts_with(&x.path, q)) || x.path.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
                    continue;
                }
                i.kind = Kind::Keys;
                i.selected = false;
                i.tab = Tab::Unsure;
                i.group = Group::Hard;
                i.limits.push(Limit { code: None, text: "A key file. Add it to the vault, where it needs its own unlock.".into() });
                i = i.why("A private key or certificate.");
            }
            "vpn" => i = i.why("A VPN connection."),
            "licence" => i = i.why("Looks like a licence file."),
            "catalogue" => i = i.why("A Lightroom catalogue. The photos themselves may lie elsewhere."),
            "model" => {
                i.group = Group::Again;
                i.selected = false;
                i = i.why("An AI model. It can usually be downloaded again.");
            }
            "phone" => {
                let d = x.path.parent().unwrap_or(&x.path);
                if out.iter().any(|o| o.location == d) {
                    continue;
                }
                i = only(m, Kind::Folder, format!("phone:{}", tag(&d.to_string_lossy())), "Phone backup".into(), d, f).why("An iPhone or iPad backup on this PC.");
                if !d.parent().is_some_and(|p| name(p) == "Backup") {
                    continue;
                }
            }
            _ => continue,
        }
        out.push(i);
    }
    // Many small ones of a kind only bury the rest.
    out.truncate(200);
    out
}

/// Names only. Keys never go into an ordinary backup by themselves.
pub fn keys(m: &Machine) -> Vec<Item> {
    let mut out = vec![];
    let ssh = m.profile().join(".ssh");
    let mut found: Vec<(String, PathBuf)> = vec![];
    for p in list(&ssh) {
        use std::io::Read;
        let mut b = [0; 64];
        let n = fs::File::open(&p).and_then(|mut f| f.read(&mut b)).unwrap_or(0);
        if b[..n].starts_with(b"-----BEGIN ") && b[..n].windows(11).any(|w| w == b"PRIVATE KEY") {
            found.push((format!("SSH key “{}”", name(&p)), p));
        }
    }
    let gpg = [m.roaming().join("gnupg"), m.profile().join(".gnupg")].into_iter().find(|d| list(&d.join("private-keys-v1.d")).iter().any(|p| p.extension().is_some_and(|e| e == "key")));
    found.extend(gpg.map(|d| ("GPG keys".to_string(), d)));
    for (title, p) in found {
        let s = measure(&p);
        out.push(Item {
            id: format!("key:{}", tag(&p.to_string_lossy())),
            kind: Kind::Keys,
            tab: Tab::Files,
            name: title,
            detail: p.display().to_string(),
            location: p.clone(),
            drive: drive(m, &p),
            bytes: s.bytes,
            files: s.files,
            group: Group::Only,
            returns: Return::Help,
            support: Support::Basic,
            adapter: "core.key".into(),
            why: vec!["A private key. It opens servers or signs work.".into()],
            limits: vec![Limit { code: None, text: "Not in the backup unless you add it to the vault.".into() }],
            forgotten: true,
            ..Default::default()
        });
    }
    out
}

pub fn wsl(m: &Machine) -> Vec<Item> {
    let Some(k) = m.key(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Lxss") else { return vec![] };
    k.enum_keys()
        .flatten()
        .filter_map(|id| {
            let e = k.open_subkey(&id).ok()?;
            let title: String = e.get_value("DistributionName").ok()?;
            let base = PathBuf::from(e.get_value::<String, _>("BasePath").ok()?.trim_start_matches(r"\\?\"));
            if title.starts_with("docker-desktop") {
                return None;
            }
            let disk = base.join(e.get_value::<String, _>("VhdFileName").unwrap_or_else(|_| "ext4.vhdx".into()));
            // Windows' own `Version` value here is another number: it counts the layout of the files.
            let version = if e.get_value::<u32, _>("Flags").unwrap_or(15) & 8 == 0 { 1 } else { 2 };
            let s = if version == 1 { measure(&base.join("rootfs")) } else { measure(&disk) };
            Some(Item {
                id: format!("wsl:{}", slug(&title)),
                kind: Kind::Wsl,
                tab: Tab::Dev,
                name: format!("WSL: {title}"),
                detail: format!("Linux, version {version}"),
                location: base.clone(),
                drive: drive(m, &base),
                bytes: s.bytes,
                files: s.files.max(1),
                last_used: (s.newest > 0).then_some(s.newest),
                group: Group::Only,
                selected: s.bytes < 40 << 30,
                returns: Return::Auto,
                support: Support::Full,
                adapter: "core.wsl".into(),
                why: vec!["A whole Linux system with its own files. Iterum exports it with Windows’ own tool.".into()],
                facts: json!({ "distribution": title, "version": version }),
                forgotten: true,
                ..Default::default()
            })
        })
        .collect()
}

/// Docker's volumes. Only asked when it runs, because starting it is not Iterum's decision.
pub fn docker(m: &Machine, running: &[String]) -> (Vec<Item>, Option<Limit>) {
    let there = m.folder("program_files").is_some_and(|p| p.join(r"Docker\Docker\Docker Desktop.exe").is_file());
    if !there || !m.live {
        return (vec![], None);
    }
    if !running.iter().any(|r| r.contains("docker")) {
        return (vec![], Some(Limit { code: Some(Code::Unknown), text: "Docker isn’t running, so its volumes could not be listed. Start it and scan again.".into() }));
    }
    let out = win::run("docker", &["volume", "ls", "--format", "{{.Name}}"], Duration::from_secs(30)).map(|r| r.out).unwrap_or_default();
    let v = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|v| Item {
            id: format!("docker:volume:{}", slug(v)),
            kind: Kind::Docker,
            tab: Tab::Dev,
            name: format!("Docker volume {v}"),
            group: Group::Only,
            // Names made of 64 letters belong to containers nobody named.
            selected: v.len() != 64,
            returns: Return::Auto,
            support: Support::Full,
            adapter: "core.docker.volume".into(),
            why: vec!["Data that containers keep.".into()],
            facts: json!({ "volume": v }),
            forgotten: true,
            ..Default::default()
        })
        .collect();
    (v, None)
}

pub fn fonts(m: &Machine, f: &Found) -> Vec<Item> {
    let d = m.local().join(r"Microsoft\Windows\Fonts");
    let n = list(&d).len();
    if n == 0 {
        return vec![];
    }
    let mut i = only(m, Kind::Fonts, "fonts:user".into(), if n == 1 { "1 font you added".into() } else { format!("{n} fonts you added") }, &d, f);
    i.adapter = "core.fonts".into();
    i.group = Group::Hard;
    vec![i.why("Fonts installed for you. Documents look different without them.")]
}

/// Scheduled tasks that did not come with Windows.
pub fn tasks(m: &Machine) -> Vec<Item> {
    if !m.live {
        return vec![];
    }
    let Ok(r) = win::run("schtasks", &["/query", "/xml", "ONE"], Duration::from_secs(60)) else { return vec![] };
    read_tasks(m, &r.out)
}
pub fn read_tasks(m: &Machine, xml: &str) -> Vec<Item> {
    let mut out = vec![];
    // One document per task, each after a comment with its name.
    for chunk in xml.split("<!-- ").skip(1) {
        let Some((path, body)) = chunk.split_once(" -->") else { continue };
        let Some(s) = body.find("<Task ") else { continue };
        let Some(e) = body.find("</Task>") else { continue };
        let body = &body[s..e + 7];
        let Ok(d) = roxmltree::Document::parse(body) else { continue };
        let get = |t: &str| d.descendants().find(|n| n.has_tag_name((d.root_element().tag_name().namespace().unwrap_or(""), t)) || n.tag_name().name() == t).and_then(|n| n.text()).unwrap_or("").trim().to_string();
        let (command, author) = (get("Command"), get("Author"));
        // Updaters make their own again; Windows' and system tasks are not anybody's work.
        if path.starts_with(r"\Microsoft\") || command.is_empty() || author.starts_with("$(") || author.to_lowercase().contains("system") || path.to_lowercase().contains("update") {
            continue;
        }
        let exe = PathBuf::from(crate::apps::expand(m, command.trim_matches('"')));
        // A task that an installed app made for itself comes back with that app.
        let mine = !m.user.is_empty() && author.to_lowercase().ends_with(&m.user.to_lowercase());
        if !mine && ["program_files", "program_files_x86", "windows"].iter().any(|d| m.folder(d).is_some_and(|w| starts_with(&exe, w))) {
            continue;
        }
        out.push(Item {
            id: format!("task:{}", slug(path)),
            kind: Kind::Windows,
            tab: Tab::Unsure,
            name: format!("Scheduled task “{}”", path.trim_start_matches('\\')),
            detail: format!("{command} {}", get("Arguments")).trim().into(),
            group: Group::Unsure,
            returns: Return::Help,
            support: Support::Basic,
            adapter: "core.task".into(),
            why: vec![if exe.is_absolute() && !exe.exists() { "Its program no longer exists.".into() } else { "Runs by itself. You decide whether it should again.".to_string() }],
            facts: json!({ "task": path, "xml": body, "program": exe }),
            forgotten: true,
            ..Default::default()
        });
    }
    out
}

/// Things worth telling that are not items: other accounts, the Recycle Bin, a changed hosts file.
pub fn notices(m: &Machine) -> Vec<Limit> {
    let mut out = vec![];
    let mut say = |code: Code, text: String| out.push(Limit { code: Some(code), text });
    if let Some(users) = m.profile().parent() {
        let me = name(&m.profile()).to_lowercase();
        let others: Vec<String> = list(users).into_iter().filter(|p| p.is_dir() && !fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())).map(|p| name(&p)).filter(|n| !matches!(n.to_lowercase().as_str(), "public" | "default" | "default user" | "all users" | "defaultapppool" | "wdagutilityaccount" | "defaultuser0") && n.to_lowercase() != me).collect();
        if !others.is_empty() {
            say(Code::OtherUserData, format!("Other people use this PC: {}. Their files are not covered. They can run Iterum while signed in.", others.join(", ")));
        }
    }
    let week = iterum_format::now() - 7 * 86400;
    let mut recent = 0;
    for v in &m.volumes {
        for user in list(&v.mount.join("$Recycle.Bin")) {
            recent += list(&user).iter().filter(|p| name(p).starts_with("$I") && measure(p).newest > week).count();
        }
    }
    if recent > 0 {
        say(Code::ExcludedByUser, format!("The Recycle Bin holds {recent} {} from the last week. It is not backed up.", if recent == 1 { "item" } else { "items" }));
    }
    let hosts = m.folder("windows").and_then(|w| fs::read_to_string(w.join(r"System32\drivers\etc\hosts")).ok()).unwrap_or_default();
    let own = hosts.lines().filter(|l| !l.trim().is_empty() && !l.trim().starts_with('#') && !l.contains("host.docker.internal") && !l.contains("gateway.docker.internal") && !l.contains("kubernetes.docker.internal")).count();
    if own > 0 {
        say(Code::NeverSeen, format!("Your hosts file has {own} {} of its own. It is saved for you to look at, and never put back by itself.", if own == 1 { "line" } else { "lines" }));
    }
    let mail = m.local().join(r"Microsoft\Outlook");
    if list(&mail).iter().any(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ost"))) {
        say(Code::ExportUnavailable, "Outlook keeps a copy of online mail here. It is downloaded again, so it is not saved. Folders marked “This computer only” need an export.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_are_read_from_a_session_file() {
        let mut b = b"SNSS\x03\0\0\0".to_vec();
        let mut add = |id: u8, tab: i32, u: &str| {
            let mut p = vec![id];
            p.extend(0u32.to_le_bytes());
            p.extend(tab.to_le_bytes());
            p.extend(0i32.to_le_bytes());
            p.extend((u.len() as i32).to_le_bytes());
            p.extend(u.as_bytes());
            b.extend((p.len() as u16).to_le_bytes());
            b.extend(p);
        };
        add(6, 1, "https://example.com/old");
        add(9, 1, "junk");
        add(6, 1, "https://example.com/new");
        add(6, 2, "chrome://settings");
        add(6, 3, "https://example.org/");
        assert_eq!(open_tabs(&b), ["https://example.com/new", "https://example.org/"]);
        for cut in 0..b.len() {
            open_tabs(&b[..cut]); // damaged files must not stop a scan
        }
        assert!(open_tabs(b"nope").is_empty());
    }

    #[test]
    fn only_tasks_people_made_are_listed() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let t = |path: &str, author: &str| format!("<!-- {path} -->\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\"><RegistrationInfo><Author>{author}</Author></RegistrationInfo><Actions><Exec><Command>C:\\nope\\x.exe</Command><Arguments>-a</Arguments></Exec></Actions></Task>\n");
        let xml = [t(r"\Microsoft\Windows\A", "Microsoft"), t(r"\Nightly copy", r"PC\sam"), t(r"\SomeUpdater", "x"), "<!-- \\broken --><Task ".into()].concat();
        let i = read_tasks(&m, &xml);
        assert_eq!(i.len(), 1);
        assert_eq!((i[0].name.as_str(), i[0].selected, i[0].why[0].as_str()), ("Scheduled task “Nightly copy”", false, "Its program no longer exists."));
    }
}
