//! Windows settings from a fixed list. Nothing outside that list is ever read or written.

use crate::items::*;
use crate::machine::{Hive, Machine};
use crate::win;
use iterum_format::{Code, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::LazyLock;
use std::time::Duration;
use winreg::RegValue;
use winreg::enums::{KEY_READ, KEY_WRITE, RegType};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Setting {
    pub id: String,
    pub group: String,
    pub name: String,
    pub key: String,
    pub value: String,
    pub from: u32,
    /// `explorer` or `sign-in`: what has to restart before it shows.
    pub effect: String,
}
pub static LIST: LazyLock<Vec<Setting>> = LazyLock::new(|| serde_yaml_ng::from_str(include_str!("../catalogue/windows.yaml")).expect("the built-in list is checked by a test"));

/// One saved value. Only numbers and text are kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub id: String,
    pub name: String,
    pub number: Option<u32>,
    pub text: Option<String>,
}

fn get(m: &Machine, s: &Setting) -> Option<Saved> {
    let v = m.key(Hive::User, &s.key)?.get_raw_value(&s.value).ok()?;
    let mut o = Saved { id: s.id.clone(), name: s.name.clone(), ..Default::default() };
    match v.vtype {
        RegType::REG_DWORD => o.number = Some(u32::from_le_bytes(v.bytes.get(..4)?.try_into().ok()?)),
        RegType::REG_SZ => o.text = m.key(Hive::User, &s.key)?.get_value::<String, _>(&s.value).ok(),
        _ => return None,
    }
    Some(o)
}

/// What a setting was before. `None` means it did not exist.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Was(pub Option<Saved>);

pub fn was(m: &Machine, id: &str) -> Was {
    Was(LIST.iter().find(|s| s.id == id).and_then(|s| get(m, s)))
}
pub fn set(m: &Machine, v: &Saved) -> Result<Was> {
    let s = LIST.iter().find(|s| s.id == v.id).ok_or_else(|| Error::new(Code::PolicyBlocked, "that setting is not on Iterum’s list"))?;
    if m.build > 0 && m.build < s.from {
        return Err(Error::new(Code::IncompatibleWindows, format!("“{}” does not exist on this Windows version", s.name)));
    }
    if v.text.as_ref().is_some_and(|t| t.len() > 200 || t.contains('\0')) {
        return Err(Error::new(Code::FormatUnsupported, "that value is not valid"));
    }
    let was = get(m, s);
    let same = was.as_ref().is_some_and(|w| w.number == v.number && w.text == v.text);
    if !same {
        write(m, s, v)?;
    }
    Ok(Was(was))
}
fn write(m: &Machine, s: &Setting, v: &Saved) -> Result<()> {
    let k = match m.key_with(Hive::User, &s.key, KEY_READ | KEY_WRITE) {
        Ok(k) => k,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && m.live => winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(&s.key)?.0,
        Err(e) => return Err(e.into()),
    };
    let r = match (v.number, &v.text) {
        (Some(n), _) => RegValue { bytes: n.to_le_bytes().to_vec().into(), vtype: RegType::REG_DWORD },
        (_, Some(t)) => RegValue { bytes: t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>().into(), vtype: RegType::REG_SZ },
        _ => return Ok(()),
    };
    k.set_raw_value(&s.value, &r)?;
    Ok(())
}
/// Puts the earlier value back, unless somebody changed it since.
pub fn put_back(m: &Machine, set: &Saved, was: &Was) -> Result<()> {
    let s = LIST.iter().find(|s| s.id == set.id).ok_or_else(|| Error::new(Code::PolicyBlocked, "that setting is not on Iterum’s list"))?;
    let now = get(m, s);
    let same = |a: &Option<Saved>, b: &Saved| a.as_ref().is_some_and(|a| a.number == b.number && a.text == b.text);
    if now == was.0 {
        return Ok(());
    }
    if !same(&now, set) {
        return Err(Error::new(Code::ModifiedSince, format!("“{}” was changed after the restore", s.name)));
    }
    match &was.0 {
        Some(w) => write(m, s, w),
        None => Ok(m.key_with(Hive::User, &s.key, KEY_READ | KEY_WRITE)?.delete_value(&s.value)?),
    }
}

/// Features that can be turned on again. Old and unsafe ones, such as SMB 1, are left out on purpose.
pub const FEATURES: [(&str, &str); 9] = [
    ("Microsoft-Windows-Subsystem-Linux", "Windows Subsystem for Linux"),
    ("VirtualMachinePlatform", "Virtual Machine Platform"),
    ("HypervisorPlatform", "Windows Hypervisor Platform"),
    ("Microsoft-Hyper-V-All", "Hyper-V"),
    ("Containers-DisposableClientVM", "Windows Sandbox"),
    ("Containers", "Containers"),
    ("NetFx3", ".NET Framework 3.5"),
    ("TelnetClient", "Telnet client"),
    ("ServicesForNFS-ClientOnly", "NFS client"),
];
pub fn features(m: &Machine) -> Vec<String> {
    if !m.live {
        return vec![];
    }
    let q = "Get-CimInstance Win32_OptionalFeature -Filter 'InstallState=1' | ForEach-Object Name";
    let r = win::run("powershell", &["-NoProfile", "-NonInteractive", "-Command", q], Duration::from_secs(60)).map(|r| r.out).unwrap_or_default();
    FEATURES.iter().filter(|f| r.lines().any(|l| l.trim() == f.0)).map(|f| f.0.to_string()).collect()
}

pub fn items(m: &Machine, f: &[String]) -> Vec<Item> {
    let mut out: Vec<Item> = vec![];
    let base = |id: &str, name: &str, adapter: &str| Item { id: format!("windows:{id}"), kind: Kind::Windows, tab: Tab::Files, name: name.into(), group: Group::Hard, selected: true, returns: Return::Auto, support: Support::Full, adapter: adapter.into(), ..Default::default() };
    let mut groups: Vec<&str> = vec![];
    for s in LIST.iter() {
        if !groups.contains(&s.group.as_str()) {
            groups.push(&s.group);
        }
    }
    for g in groups {
        let v: Vec<Saved> = LIST.iter().filter(|s| s.group == g && (m.build == 0 || m.build >= s.from)).filter_map(|s| get(m, s)).collect();
        if !v.is_empty() {
            let mut i = base(&slug(g), &format!("Windows: {g}"), "core.windows.settings");
            i.detail = count(v.len() as u64, "setting", "settings");
            i.why = vec![v.iter().take(3).map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ") + "."];
            i.facts = json!({ "values": v });
            out.push(i);
        }
    }
    if !f.is_empty() {
        let mut i = base("features", "Optional Windows features", "core.windows.features");
        i.detail = f.iter().filter_map(|f| FEATURES.iter().find(|x| x.0 == f)).map(|x| x.1).collect::<Vec<_>>().join(", ");
        i.why = vec!["Turned on here, off on a new PC.".into()];
        i.facts = json!({ "features": f });
        out.push(i);
    }
    let shares: Vec<serde_json::Value> = m
        .key(Hive::User, "Network")
        .iter()
        .flat_map(|k| k.enum_keys().flatten().filter_map(|l| Some(json!({ "letter": format!("{}:", l.to_uppercase()), "path": k.open_subkey(&l).ok()?.get_value::<String, _>("RemotePath").ok()? }))).collect::<Vec<_>>())
        .collect();
    if !shares.is_empty() {
        let mut i = base("shares", "Network drives", "core.windows.shares");
        i.detail = shares.iter().map(|s| format!("{} {}", s["letter"].as_str().unwrap_or(""), s["path"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", ");
        i.returns = Return::Help;
        i.why = vec!["Folders on other computers that you gave a letter.".into()];
        i.limits.push(Limit { code: Some(Code::AuthRequired), text: "Windows may ask for the network password again.".into() });
        i.facts = json!({ "shares": shares });
        out.push(i);
    }
    let pins: Vec<String> = std::fs::read_dir(m.roaming().join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "lnk")).filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned())).collect();
    if !pins.is_empty() {
        let mut i = base("pins", "Taskbar pins", "core.windows.pins");
        i.detail = pins.join(", ");
        i.why = vec!["So you can pin them again.".into()];
        i.returns = Return::Own;
        i.support = Support::Listed;
        i.limits.push(Limit { code: Some(Code::PolicyBlocked), text: "Windows lets only you pin apps. Iterum shows you the list.".into() });
        i.facts = json!({ "pins": pins });
        out.push(i);
    }
    let choices: Vec<serde_json::Value> = [".pdf", ".html", ".jpg", ".png", ".mp4", ".mp3", ".txt", ".zip"]
        .iter()
        .filter_map(|e| Some(json!({ "type": e, "app": m.key(Hive::User, &format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{e}\UserChoice"))?.get_value::<String, _>("ProgId").ok()? })))
        .collect();
    if !choices.is_empty() {
        let mut i = base("defaults", "Default apps", "core.windows.defaults");
        i.detail = count(choices.len() as u64, "file type", "file types");
        i.why = vec!["Which app opens what.".into()];
        i.returns = Return::Help;
        i.limits.push(Limit { code: Some(Code::PolicyBlocked), text: "Windows protects this choice. Iterum opens the right page and shows what you had.".into() });
        i.facts = json!({ "choices": choices });
        out.push(i);
    }
    out
}

/// Names of saved Wi-Fi networks, and their profiles without passwords.
pub fn wifi(m: &Machine) -> Vec<Item> {
    if !m.live {
        return vec![];
    }
    let Ok(d) = tempfile::tempdir() else { return vec![] };
    let _ = win::run("netsh", &["wlan", "export", "profile", &format!("folder={}", d.path().display())], Duration::from_secs(30));
    let v: Vec<serde_json::Value> = std::fs::read_dir(d.path()).into_iter().flatten().flatten().filter_map(|e| std::fs::read_to_string(e.path()).ok()).filter_map(|x| Some(json!({ "name": wifi_name(&x)?, "xml": x }))).collect();
    if v.is_empty() {
        return vec![];
    }
    let mut i = Item { id: "windows:wifi".into(), kind: Kind::Windows, tab: Tab::Files, name: "Wi-Fi networks".into(), group: Group::Hard, selected: true, returns: Return::Help, support: Support::Full, adapter: "core.windows.wifi".into(), ..Default::default() };
    i.detail = if v.len() == 1 { "1 network".into() } else { format!("{} networks", v.len()) };
    i.why = vec!["Names and kinds of security. Passwords only go to the vault, when you ask for it.".into()];
    i.limits.push(Limit { code: Some(Code::AuthRequired), text: "You type each Wi-Fi password again, unless you add them to the vault.".into() });
    i.facts = json!({ "networks": v });
    vec![i]
}
pub fn wifi_name(xml: &str) -> Option<String> {
    let d = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    d.root_element().children().find(|n| n.tag_name().name() == "name")?.text().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    #[test]
    fn the_list_only_names_harmless_places() {
        let mut ids: Vec<_> = LIST.iter().map(|s| &s.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), LIST.len());
        for s in LIST.iter() {
            assert!(s.key.starts_with("Control Panel\\") || s.key.starts_with("Software\\Microsoft\\"), "{}", s.key);
            assert!(!s.key.contains("Run") && !s.key.contains("Policies") && !s.key.contains("Winlogon"), "{}", s.key);
        }
        assert!(FEATURES.iter().all(|f| !f.0.contains("SMB1")));
    }

    #[test]
    fn a_setting_goes_there_and_back() {
        let d = tempfile::tempdir().unwrap();
        let mut m = Machine::made_up(d.path(), "sam");
        let root = format!(r"Software\IterumTest\prefs-{}", std::process::id());
        m.registry = Some(root.clone());
        let v = |n: u32| Saved { id: "extensions".into(), number: Some(n), ..Default::default() };
        let was = set(&m, &v(0)).unwrap();
        assert_eq!(was, Was(None));
        assert_eq!(items(&m, &[]).iter().find(|i| i.id == "windows:file-explorer").unwrap().facts["values"][0]["number"], 0);
        set(&m, &v(1)).unwrap();
        assert_eq!(put_back(&m, &v(0), &was).unwrap_err().code, Code::ModifiedSince);
        set(&m, &v(0)).unwrap();
        put_back(&m, &v(0), &was).unwrap();
        assert!(get(&m, LIST.iter().find(|s| s.id == "extensions").unwrap()).is_none());
        assert_eq!(set(&m, &Saved { id: "anything".into(), ..Default::default() }).unwrap_err().code, Code::PolicyBlocked);
        m.build = 19045;
        assert_eq!(set(&m, &Saved { id: "taskbar-align".into(), number: Some(0), ..Default::default() }).unwrap_err().code, Code::IncompatibleWindows);
        RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&root).unwrap();
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(r"Software\IterumTest");
    }
}
