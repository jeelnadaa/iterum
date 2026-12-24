//! The parts of a PC, their drivers, and what changes when a backup meets different parts.
//! Hardware ids decide what is the same. Product names are only shown.

use crate::items::Item;
use crate::machine::{Hive, Machine};
use crate::win;
use iterum_format::{Code, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub instance: String,
    pub name: String,
    pub class: String,
    pub maker: String,
    /// `Started`, `Problem`, `Stopped`, `Disconnected`.
    pub status: String,
    /// Most exact first.
    pub ids: Vec<String>,
    /// `oem17.inf`
    pub driver: String,
    pub driver_version: String,
}

/// A third-party driver package in Windows' driver store.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Driver {
    /// The name on this PC, such as `oem17.inf`. It is a different one on every PC.
    pub published: String,
    pub original: String,
    pub provider: String,
    pub class: String,
    pub date: String,
    pub version: String,
    pub signer: String,
    /// Devices that use it here.
    pub devices: Vec<String>,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hardware {
    pub maker: String,
    pub model: String,
    pub board: String,
    pub processor: String,
    pub cores: u32,
    pub arch: String,
    pub memory: u64,
    pub virtualization: Option<bool>,
    pub tpm: Option<bool>,
    pub devices: Vec<Device>,
    pub drivers: Vec<Driver>,
    /// False when Windows could not be asked. Then nothing is claimed to be the same.
    pub known: bool,
}

fn text(n: roxmltree::Node, tag: &str) -> String {
    n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).unwrap_or("").trim().to_string()
}

/// Reads `pnputil /enum-devices … /format xml`.
pub fn read_devices(xml: &str) -> Vec<Device> {
    let Ok(d) = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}').trim()) else { return vec![] };
    d.descendants()
        .filter(|n| n.has_tag_name("Device"))
        .map(|n| {
            let driver = text(n, "DriverName");
            let v = n.descendants().filter(|x| x.has_tag_name("DriverName") && x.attribute("DriverName") == Some(&driver)).map(|x| text(x, "DriverVersion")).next().unwrap_or_default();
            Device {
                instance: n.attribute("InstanceId").unwrap_or("").into(),
                name: text(n, "DeviceDescription"),
                class: text(n, "ClassName"),
                maker: text(n, "ManufacturerName"),
                status: text(n, "Status"),
                ids: n.descendants().filter(|x| x.has_tag_name("HardwareId")).filter_map(|x| x.text().map(|t| t.trim().to_uppercase())).collect(),
                driver,
                driver_version: v.split_once(' ').map_or(v.clone(), |x| x.1.into()),
            }
        })
        .collect()
}
/// Reads `pnputil /enum-drivers /format xml`.
pub fn read_drivers(xml: &str) -> Vec<Driver> {
    let Ok(d) = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}').trim()) else { return vec![] };
    d.descendants()
        .filter(|n| n.has_tag_name("Driver"))
        .map(|n| {
            let v = text(n, "DriverVersion");
            let (date, version) = v.split_once(' ').unwrap_or(("", &v));
            Driver { published: n.attribute("DriverName").unwrap_or("").into(), original: text(n, "OriginalName"), provider: text(n, "ProviderName"), class: text(n, "ClassName"), date: date.into(), version: version.into(), signer: text(n, "SignerName"), ..Default::default() }
        })
        .collect()
}

fn pnputil(args: &[&str]) -> Result<String> {
    let exe = win::known_folder(&windows::Win32::UI::Shell::FOLDERID_System).unwrap_or_else(|| r"C:\Windows\System32".into()).join("pnputil.exe");
    let r = win::run(&exe, args, Duration::from_secs(120))?;
    if r.ok() { Ok(r.out) } else { Err(Error::new(Code::IncompatibleWindows, format!("Windows did not list its devices (code {})", r.code))) }
}

pub fn installed_drivers(_: &Machine) -> Result<Vec<Driver>> {
    Ok(read_drivers(&pnputil(&["/enum-drivers", "/format", "xml"])?))
}

pub fn here(m: &Machine) -> Hardware {
    let mut h = Hardware { arch: m.arch.clone(), memory: m.memory, ..Default::default() };
    if let Some(k) = m.key(Hive::System, r"Control\SystemInformation") {
        let s = |n: &str| k.get_value::<String, _>(n).unwrap_or_default().trim().to_string();
        (h.maker, h.model) = (s("SystemManufacturer"), s("SystemProductName"));
    }
    if !m.live {
        return h;
    }
    let machine = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    if let Ok(k) = machine.open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor") {
        h.cores = k.enum_keys().count() as u32;
        h.processor = k.open_subkey("0").and_then(|c| c.get_value::<String, _>("ProcessorNameString")).unwrap_or_default().trim().into();
    }
    if let Ok(k) = machine.open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS") {
        let s = |n: &str| k.get_value::<String, _>(n).unwrap_or_default().trim().to_string();
        h.board = format!("{} {}", s("BaseBoardManufacturer"), s("BaseBoardProduct")).trim().into();
        if h.maker.is_empty() {
            (h.maker, h.model) = (s("SystemManufacturer"), s("SystemProductName"));
        }
    }
    h.virtualization = Some(win::virtualization());
    if let (Ok(d), Ok(p)) = (pnputil(&["/enum-devices", "/connected", "/ids", "/drivers", "/format", "xml"]), pnputil(&["/enum-drivers", "/format", "xml"])) {
        (h.devices, h.drivers) = (read_devices(&d), read_drivers(&p));
        h.known = !h.devices.is_empty();
        for d in &mut h.drivers {
            for x in h.devices.iter().filter(|x| x.driver.eq_ignore_ascii_case(&d.published)) {
                d.devices.push(x.name.clone());
                d.ids.extend(x.ids.iter().take(4).cloned());
            }
            d.devices.sort();
            d.devices.dedup();
        }
        h.tpm = Some(h.devices.iter().any(|d| d.class == "SecurityDevices"));
    }
    h
}

/// Saves driver packages. Reading the driver store this way needs an administrator.
pub fn export(drivers: &[Driver], to: &Path) -> Vec<(String, Result<()>)> {
    drivers
        .iter()
        .map(|d| {
            let dir = to.join(d.original.trim_end_matches(".inf")).join(&d.version);
            let r = check_name(&d.published).and_then(|_| {
                std::fs::create_dir_all(&dir)?;
                pnputil(&["/export-driver", &d.published, &dir.to_string_lossy()]).map(|_| ())
            });
            (d.published.clone(), r)
        })
        .collect()
}
pub fn check_name(n: &str) -> Result<()> {
    let ok = n.to_lowercase().strip_prefix("oem").and_then(|r| r.strip_suffix(".inf")).is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()));
    if ok { Ok(()) } else { Err(Error::new(Code::PolicyBlocked, "only added driver packages can be changed")) }
}

/// The name of a package's own file, as a backup remembers it.
pub fn check_inf(n: &str) -> Result<()> {
    let ok = n.to_lowercase().strip_suffix(".inf").is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) && !r.contains(".."));
    if ok { Ok(()) } else { Err(Error::new(Code::PolicyBlocked, "that is not the name of a driver package")) }
}

/// Where the driver store keeps a package. Readable without administrator rights, unlike the export.
pub fn store_folder(m: &Machine, original: &str) -> Option<PathBuf> {
    let base = m.folder("windows")?.join(r"System32\DriverStore\FileRepository");
    let want = format!("{}_", original.to_lowercase());
    std::fs::read_dir(base).ok()?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with(&want))).max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

// ---- comparing -------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    Same,
    Similar,
    Different,
    Missing,
    /// Here, but not on the old PC.
    New,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub part: String,
    pub result: Match,
    pub was: String,
    pub now: String,
    pub effect: String,
    /// Items that may not work because of it.
    pub items: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Comparison {
    /// `same`, `changed`, `different` or `uncertain`.
    pub overall: String,
    pub parts: Vec<Part>,
}

/// How exactly two devices match: the same model, or only the same maker and kind.
pub fn device_match(a: &Device, b: &Device) -> Match {
    // `PCI\VEN_8086&DEV_51F0&SUBSYS_…&REV_01`: the revision and board may differ in one model.
    let model = |s: &String| -> Option<String> {
        let mut p = s.split('&');
        let (x, y) = (p.next()?, p.next());
        let y = y.filter(|y| y.starts_with("DEV_") || y.starts_with("PID_"));
        match y {
            Some(y) => Some(format!("{x}&{y}")),
            None if !s.contains("CC_") && !s.contains("VEN_") => Some(s.clone()),
            None => None,
        }
    };
    let maker = |s: &String| s.split('&').next().filter(|x| x.contains("VEN_") || x.contains("VID_")).map(str::to_string);
    let shares = |f: &dyn Fn(&String) -> Option<String>| a.ids.iter().filter_map(f).any(|x| b.ids.iter().filter_map(f).any(|y| x == y));
    if a.ids.is_empty() || b.ids.is_empty() {
        Match::Unknown
    } else if shares(&model) {
        Match::Same
    } else if a.class == b.class && shares(&maker) {
        Match::Similar
    } else {
        Match::Different
    }
}

const WATCHED: [(&str, &str, &str); 10] = [
    ("Display", "Graphics", "GPU tools, some games, video and AI settings."),
    ("Net", "Network", "The old network driver will not be used."),
    ("MEDIA", "Audio", "Sound settings start fresh."),
    ("Bluetooth", "Bluetooth", "Pair your Bluetooth devices again."),
    ("Camera", "Camera", "Camera settings start fresh."),
    ("Biometric", "Fingerprint reader", "Set up Windows Hello another way."),
    ("Monitor", "Displays", "Window layouts, scaling and colour profiles."),
    ("SCSIAdapter", "Storage controller", "The old storage driver will not be used."),
    ("Printer", "Printers", "Add the printer again when it is connected."),
    ("SecurityDevices", "Security chip", "Windows Hello, passkeys and some licences have to be set up again."),
];

fn shown<'a>(h: &'a Hardware, class: &str) -> Vec<&'a Device> {
    // Windows' own virtual adapters say nothing about the hardware.
    h.devices.iter().filter(|d| d.class.eq_ignore_ascii_case(class) && (d.instance.starts_with("PCI\\") || d.instance.starts_with("USB\\") || d.instance.starts_with("HDAUDIO\\") || d.instance.starts_with("INTELAUDIO\\") || d.instance.starts_with("DISPLAY\\") || d.instance.starts_with("ACPI\\"))).collect()
}

/// Compares the PC in the backup with this one, and names the items a difference may affect.
pub fn compare(old: &Hardware, new: &Hardware, items: &[Item]) -> Comparison {
    let mut c = Comparison::default();
    let names = |f: &dyn Fn(&Item) -> bool| items.iter().filter(|i| i.selected && f(i)).map(|i| i.name.clone()).collect::<Vec<_>>();
    let virtual_ones = |i: &Item| matches!(i.fact("tool"), "docker" | "podman" | "virtualbox" | "vmware") || i.kind == crate::items::Kind::Wsl || i.adapter == "core.docker";
    if !old.arch.is_empty() && !new.arch.is_empty() {
        let same = old.arch == new.arch;
        c.parts.push(Part { part: "Processor type".into(), result: if same { Match::Same } else { Match::Different }, was: old.arch.clone(), now: new.arch.clone(), effect: if same { String::new() } else { "Drivers, some apps, compilers and virtual machines are made for one type.".into() }, items: if same { vec![] } else { names(&|i| i.arch == old.arch && !i.arch.is_empty()) } });
    }
    if !old.processor.is_empty() && !new.processor.is_empty() {
        let maker = |s: &str| ["Intel", "AMD", "Qualcomm", "Snapdragon"].iter().find(|m| s.contains(**m)).copied().unwrap_or("");
        let result = if old.processor == new.processor { Match::Same } else if maker(&old.processor) == maker(&new.processor) { Match::Similar } else { Match::Different };
        let m = maker(&old.processor);
        c.parts.push(Part { part: "Processor".into(), result, was: old.processor.clone(), now: new.processor.clone(), effect: if result == Match::Different { format!("Tools made for {m} processors may not work.") } else { String::new() }, items: if result == Match::Different && !m.is_empty() { names(&|i| i.name.contains(m) || i.publisher.contains(m)) } else { vec![] } });
    }
    if !old.maker.is_empty() {
        let same = old.maker == new.maker && old.model == new.model;
        c.parts.push(Part { part: "PC model".into(), result: if same { Match::Same } else { Match::Different }, was: format!("{} {}", old.maker, old.model), now: format!("{} {}", new.maker, new.model), effect: if same { String::new() } else { "Its maker’s own fan, battery, hotkey and lighting tools may not work.".into() }, items: if old.maker == new.maker { vec![] } else { let first = old.maker.split([' ', ',']).next().unwrap_or("").to_string(); names(&|i| first.len() > 2 && i.publisher.to_lowercase().starts_with(&first.to_lowercase())) } });
    }
    if old.memory > 0 {
        let less = new.memory + (1 << 30) < old.memory;
        c.parts.push(Part { part: "Memory".into(), result: if less { Match::Different } else { Match::Same }, was: gib(old.memory), now: gib(new.memory), effect: if less { "Virtual machines, containers and local AI models may not fit.".into() } else { String::new() }, items: if less { names(&virtual_ones) } else { vec![] } });
    }
    if old.virtualization == Some(true) && new.virtualization == Some(false) {
        c.parts.push(Part { part: "Virtualization".into(), result: Match::Missing, was: "On".into(), now: "Off or not available".into(), effect: "WSL, Docker and virtual machines need it. It can often be turned on in the PC’s setup screen.".into(), items: names(&virtual_ones) });
    }
    if old.known && new.known {
        for (class, part, effect) in WATCHED {
            let (a, b) = (shown(old, class), shown(new, class));
            let mut taken = vec![false; b.len()];
            for d in &a {
                let best = b.iter().enumerate().filter(|(i, _)| !taken[*i]).map(|(i, x)| (i, device_match(d, x))).min_by_key(|(_, r)| match r { Match::Same => 0, Match::Similar => 1, Match::Different => 2, _ => 3 });
                let (result, now) = match best {
                    Some((i, r)) => {
                        taken[i] = true;
                        (r, b[i].name.clone())
                    }
                    None => (Match::Missing, String::new()),
                };
                let mut p = Part { part: part.into(), result, was: d.name.clone(), now, ..Default::default() };
                if !matches!(result, Match::Same) {
                    p.effect = effect.into();
                    if class == "Display" && !b.iter().any(|x| x.ids.iter().any(|i| i.contains("VEN_10DE"))) && d.ids.iter().any(|i| i.contains("VEN_10DE")) {
                        p.items = names(&|i| i.fact("hardware") == "nvidia" || i.publisher.to_lowercase().contains("nvidia"));
                    }
                } else {
                    p.effect = "The saved driver can be used.".into();
                }
                c.parts.push(p);
            }
            for (i, x) in b.iter().enumerate().filter(|(i, _)| !taken[*i]) {
                let _ = i;
                c.parts.push(Part { part: part.into(), result: Match::New, now: x.name.clone(), ..Default::default() });
            }
        }
    }
    let count = |m: Match| c.parts.iter().filter(|p| p.result == m).count();
    let same_pc = c.parts.iter().any(|p| p.part == "PC model" && p.result == Match::Same);
    c.overall = if !old.known || !new.known {
        "uncertain"
    } else if same_pc && count(Match::Different) + count(Match::Missing) + count(Match::Similar) == 0 {
        "same"
    } else if same_pc {
        "changed"
    } else {
        "different"
    }
    .into();
    c
}
fn gib(b: u64) -> String {
    format!("{} GB", (b as f64 / (1u64 << 30) as f64).round())
}

/// What to do with a saved driver on this PC, decided for each device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriverChoice {
    pub driver: Driver,
    pub result: Match,
    pub selected: bool,
    pub here: String,
    pub note: String,
}
pub fn choose(saved: &[Driver], here: &Hardware) -> Vec<DriverChoice> {
    saved
        .iter()
        .map(|d| {
            let fake = Device { ids: d.ids.clone(), class: d.class.clone(), ..Default::default() };
            let best = here.devices.iter().map(|x| (device_match(&fake, x), x)).filter(|(r, _)| matches!(r, Match::Same | Match::Similar)).min_by_key(|(r, _)| *r != Match::Same);
            let (result, now) = match best {
                Some((r, x)) => (r, x.driver_version.clone()),
                None if here.devices.iter().any(|x| x.class == d.class) => (Match::Different, String::new()),
                None => (Match::Missing, String::new()),
            };
            let newer = !now.is_empty() && newer(&now, &d.version);
            let note = match result {
                Match::Same if newer => format!("This PC already has a newer one ({now})."),
                Match::Same if now == d.version => "Already installed.".into(),
                Match::Same => "Made for this device.".into(),
                Match::Similar => "Made for a similar device. Windows decides whether it fits.".into(),
                Match::Missing => "The device isn’t connected. You can add the driver for later.".into(),
                _ => "This driver was made for a different device. Windows will probably not use it.".into(),
            };
            DriverChoice { selected: result == Match::Same && !newer && now != d.version, driver: d.clone(), result, here: now, note }
        })
        .collect()
}
fn newer(a: &str, b: &str) -> bool {
    let n = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) > n(b)
}

/// Drivers a fresh Windows may need before it can go online or see its disks.
pub fn first_drivers(d: &[Driver]) -> Vec<Driver> {
    d.iter().filter(|d| matches!(d.class.to_lowercase().as_str(), "net" | "scsiadapter" | "hdc" | "bluetooth") && !d.devices.is_empty()).cloned().collect()
}
pub fn by_class(d: &[Driver]) -> BTreeMap<String, usize> {
    d.iter().fold(BTreeMap::new(), |mut m, d| {
        *m.entry(d.class.clone()).or_default() += 1;
        m
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICES: &str = r#"<?xml version="1.0"?><PnpUtil><Device InstanceId="PCI\VEN_10DE&amp;DEV_2504"><DeviceDescription>NVIDIA GeForce RTX 3060</DeviceDescription><ClassName>Display</ClassName><ManufacturerName>NVIDIA</ManufacturerName><Status>Started</Status><DriverName>oem5.inf</DriverName><HardwareIds><HardwareId>PCI\VEN_10DE&amp;DEV_2504&amp;SUBSYS_1</HardwareId></HardwareIds><MatchingDrivers><DriverName DriverName="oem5.inf"><DriverVersion>01/02/2026 32.0.15.8100</DriverVersion></DriverName></MatchingDrivers></Device></PnpUtil>"#;

    fn dev(class: &str, name: &str, id: &str) -> Device {
        Device { instance: id.into(), name: name.into(), class: class.into(), ids: vec![id.into()], ..Default::default() }
    }
    fn pc(model: &str, d: Vec<Device>) -> Hardware {
        Hardware { maker: "Example".into(), model: model.into(), processor: "Intel i7".into(), arch: "x64".into(), memory: 32 << 30, virtualization: Some(true), devices: d, known: true, ..Default::default() }
    }

    #[test]
    fn windows_lists_are_read() {
        let d = read_devices(DEVICES);
        assert_eq!((d.len(), d[0].driver.as_str(), d[0].driver_version.as_str()), (1, "oem5.inf", "32.0.15.8100"));
        assert_eq!(d[0].ids, [r"PCI\VEN_10DE&DEV_2504&SUBSYS_1"]);
        assert!(read_devices("not xml").is_empty() && read_drivers("").is_empty());
    }

    #[test]
    fn hardware_ids_decide_not_names() {
        let a = dev("Net", "Wi-Fi", r"PCI\VEN_8086&DEV_51F0&SUBSYS_00948086&REV_01");
        assert_eq!(device_match(&a, &dev("Net", "Another name", r"PCI\VEN_8086&DEV_51F0&SUBSYS_11118086&REV_02")), Match::Same);
        assert_eq!(device_match(&a, &dev("Net", "Wi-Fi", r"PCI\VEN_8086&DEV_2723&SUBSYS_1")), Match::Similar);
        assert_eq!(device_match(&a, &dev("Net", "Wi-Fi", r"PCI\VEN_10EC&DEV_8168&SUBSYS_1")), Match::Different);
        assert_eq!(device_match(&a, &Device::default()), Match::Unknown);
    }

    #[test]
    fn a_change_names_what_it_affects() {
        let nv = dev("Display", "NVIDIA RTX 3060", r"PCI\VEN_10DE&DEV_2504&SUBSYS_1");
        let amd = dev("Display", "AMD RX 7800 XT", r"PCI\VEN_1002&DEV_747E&SUBSYS_1");
        let wifi = dev("Net", "Wi-Fi", r"PCI\VEN_8086&DEV_51F0&SUBSYS_1");
        let finger = dev("Biometric", "Reader", r"USB\VID_27C6&PID_5395");
        let old = pc("One", vec![nv, wifi.clone(), finger]);
        let mut new = pc("Two", vec![amd, wifi]);
        new.virtualization = Some(false);
        let items = [
            Item { name: "CUDA".into(), selected: true, facts: serde_json::json!({"hardware": "nvidia"}), ..Default::default() },
            Item { name: "Docker".into(), selected: true, facts: serde_json::json!({"tool": "docker"}), ..Default::default() },
            Item { name: "Left out".into(), facts: serde_json::json!({"hardware": "nvidia"}), ..Default::default() },
        ];
        let c = compare(&old, &new, &items);
        let of = |p: &str| c.parts.iter().find(|x| x.part == p).unwrap();
        assert_eq!((of("Graphics").result, of("Graphics").items.clone()), (Match::Different, vec!["CUDA".to_string()]));
        assert_eq!((of("Network").result, of("Fingerprint reader").result), (Match::Same, Match::Missing));
        assert_eq!(of("Virtualization").items, ["Docker"]);
        assert_eq!(c.overall, "different");
        assert_eq!(compare(&old, &old, &items).overall, "same");
        assert_eq!(compare(&Hardware::default(), &old, &[]).overall, "uncertain", "nothing known is never called the same");
    }

    #[test]
    fn only_drivers_for_this_hardware_are_selected() {
        let mut wifi = dev("Net", "Wi-Fi", r"PCI\VEN_8086&DEV_51F0&SUBSYS_1");
        wifi.driver_version = "23.0.0.1".into();
        let here = pc("x", vec![wifi]);
        let d = |v: &str, id: &str, class: &str| Driver { version: v.into(), ids: vec![id.into()], class: class.into(), ..Default::default() };
        let c = choose(&[d("24.0.0.1", r"PCI\VEN_8086&DEV_51F0", "Net"), d("22.9.9.9", r"PCI\VEN_8086&DEV_51F0", "Net"), d("1.0", r"PCI\VEN_10EC&DEV_1", "Net"), d("1.0", r"USB\VID_1&PID_2", "Printer")], &here);
        assert_eq!(c.iter().map(|c| (c.selected, c.result)).collect::<Vec<_>>(), [(true, Match::Same), (false, Match::Same), (false, Match::Different), (false, Match::Missing)]);
        assert!(c[1].note.contains("newer"));
        assert!(check_name("oem12.inf").is_ok() && check_name("disk.inf").is_err() && check_name("oem1.inf & del").is_err());
    }
}
