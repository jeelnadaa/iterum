//! A second made-up PC, and programs that really change it.

use super::{Pc, put};
use iterum_core::admin::{self, Op};
use iterum_core::apps;
use iterum_core::backup::Control;
use iterum_core::db::Db;
use iterum_core::exec::{self, Event, Runner, Summary};
use iterum_core::files;
use iterum_core::format::{Code, Error, Repo, Result, Snapshot, crypto::Kdf, store::LocalDir};
use iterum_core::hands::Hands;
use iterum_core::hardware::Hardware;
use iterum_core::items::*;
use iterum_core::machine::Machine;
use iterum_core::plan::{self, Plan, Request};
use iterum_core::save::{self, Manifest};
use iterum_core::win::{self, Ran};
use iterum_core::{env, install, scan};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use winreg::RegKey;

/// Plays WinGet, Python, rustup and VS Code on a made-up PC.
pub struct Shop<'a> {
    pub pc: &'a Pc,
    pub log: Mutex<Vec<String>>,
    /// Package → how many times its download fails first.
    pub offline: Mutex<HashMap<String, u32>>,
    /// Packages that say they worked but did nothing.
    pub liars: HashSet<String>,
    /// Packages whose uninstaller does nothing.
    pub sticky: HashSet<String>,
    pub open: Mutex<Vec<String>>,
}
fn ran(code: u32, err: &str) -> Ran {
    Ran { code: code as i32, err: err.into(), ..Default::default() }
}
impl<'a> Shop<'a> {
    pub fn new(pc: &'a Pc) -> Self {
        Self { pc, log: Mutex::default(), offline: Mutex::default(), liars: HashSet::new(), sticky: HashSet::new(), open: Mutex::default() }
    }
    pub fn winget(&self, a: &[String]) -> Ran {
        let after = |n: &str| a.iter().position(|x| x == n).map(|i| a[i + 1].clone());
        let id = after("--id").unwrap();
        let pc = self.pc;
        // Without a version it is the newest one, which for Python is still of the same line.
        let version = after("--version").unwrap_or_else(|| id.strip_prefix("Python.Python.").map_or("9.9.9".into(), |l| format!("{l}.99")));
        match a[0].as_str() {
            "install" => {
                if let Some(n) = self.offline.lock().unwrap().get_mut(&id).filter(|n| **n > 0) {
                    *n -= 1;
                    return ran(0x8A150008, "");
                }
                if self.liars.contains(&id) {
                    return ran(0, "");
                }
                let pf = pc.c().join("Program Files");
                let to = after("--location").map(PathBuf::from);
                let s = |p: &Path| p.to_str().unwrap().to_string();
                if let Some(line) = id.strip_prefix("Python.Python.") {
                    let at = to.unwrap_or(pc.m.local().join("Programs/Python").join(line));
                    put(at.join("python.exe"), "MZ");
                    pc.key(&format!(r"User\Software\Python\PythonCore\{line}")).set_value("Version", &version).unwrap();
                    pc.key(&format!(r"User\Software\Python\PythonCore\{line}\InstallPath")).set_value("", &s(&at)).unwrap();
                    pc.app("User", &id, &[("DisplayName", &format!("Python {version}")), ("DisplayVersion", &version), ("InstallLocation", &s(&at)), ("Publisher", "Python")]);
                } else if id == "Microsoft.VisualStudioCode" {
                    let at = to.unwrap_or(pf.join("Microsoft VS Code"));
                    put(at.join("Code.exe"), "MZ");
                    put(pc.m.folder("start_menu").unwrap().join("Visual Studio Code.lnk"), "x");
                    pc.app("Machine", "{EA457B21}", &[("DisplayName", "Microsoft Visual Studio Code"), ("DisplayVersion", &version), ("InstallLocation", &s(&at)), ("Publisher", "Microsoft Corporation")]);
                } else if id == "Rustlang.Rustup" {
                    let h = pc.home();
                    put(h.join(".cargo/bin/rustup.exe"), "MZ");
                    put(h.join(".cargo/bin/cargo.exe"), "MZ");
                    put(h.join(".rustup/settings.toml"), "default_toolchain = \"stable-x86_64-pc-windows-msvc\"\n");
                    put(h.join(".rustup/toolchains/stable-x86_64-pc-windows-msvc/lib/rustlib/components"), "rustc-x86_64-pc-windows-msvc\n");
                } else if id.starts_with("GoLang") {
                    put(pf.join("Go/VERSION"), format!("go{version}\n"));
                    put(pf.join("Go/bin/go.exe"), "MZ");
                    pc.app("Machine", &id, &[("DisplayName", "Go Programming Language"), ("DisplayVersion", &version), ("InstallLocation", &s(&pf.join("Go")))]);
                } else if id.starts_with("EclipseAdoptium") {
                    let at = pf.join("Eclipse Adoptium").join(format!("jdk-{version}"));
                    put(at.join("release"), format!("IMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_VERSION=\"{version}\"\n"));
                    put(at.join("bin/javac.exe"), "MZ");
                    put(at.join("bin/java.exe"), "MZ");
                    pc.app("Machine", &id, &[("DisplayName", "Eclipse Temurin JDK"), ("DisplayVersion", &version), ("InstallLocation", &s(&at))]);
                } else if id.starts_with("OpenJS") {
                    put(pf.join("nodejs/node.exe"), "MZ");
                    pc.app("Machine", &id, &[("DisplayName", "Node.js"), ("DisplayVersion", &version), ("InstallLocation", &s(&pf.join("nodejs")))]);
                } else if id == "Chocolatey.Chocolatey" {
                    put(pc.c().join("ProgramData/chocolatey/bin/choco.exe"), "MZ");
                } else {
                    let name = match id.as_str() {
                        "Google.Chrome" => "Google Chrome",
                        "Mozilla.Firefox" => "Mozilla Firefox (x64 en-US)",
                        i => i.rsplit('.').next().unwrap(),
                    };
                    let at = to.unwrap_or(pf.join(name));
                    put(at.join("app.exe"), "MZ");
                    put(pc.m.roaming().join(name).join("state"), "made by the app");
                    pc.app("User", &id, &[("DisplayName", name), ("DisplayVersion", &version), ("InstallLocation", &s(&at)), ("Publisher", name)]);
                }
                ran(0, "")
            }
            "uninstall" => {
                if self.sticky.contains(&id) {
                    return ran(0, "");
                }
                if id == "Chocolatey.Chocolatey" {
                    let _ = fs::remove_dir_all(pc.c().join("ProgramData/chocolatey"));
                }
                let key = if id == "Microsoft.VisualStudioCode" { "{EA457B21}".to_string() } else { id.clone() };
                if let Some(e) = apps::entries(&pc.m).into_iter().find(|e| e.key == key) {
                    let _ = fs::remove_dir_all(&e.location);
                    let base = if e.hive == "user" { r"User\Software" } else { "Software" };
                    pc.key(&format!(r"{base}\Microsoft\Windows\CurrentVersion\Uninstall")).delete_subkey(&e.key).unwrap();
                }
                if let Some(line) = id.strip_prefix("Python.Python.") {
                    let _ = pc.key(r"User\Software\Python\PythonCore").delete_subkey_all(line);
                }
                ran(0, "")
            }
            _ => ran(0x8A150014, ""),
        }
    }
}
/// Chocolatey and Scoop work only when they are there themselves.
impl Shop<'_> {
    fn choco(&self, a: &[String]) -> Ran {
        let root = self.pc.c().join("ProgramData/chocolatey");
        if !root.join("bin/choco.exe").is_file() {
            return ran(1, "no choco");
        }
        let lib = root.join("lib").join(&a[1]);
        match a[0].as_str() {
            "install" => drop(put(lib.join(format!("{}.nuspec", a[1])), format!("<id>{}</id><title>{}</title><version>0.18.0</version>", a[1], a[1]))),
            _ => drop(fs::remove_dir_all(lib)),
        }
        ran(0, "")
    }
    fn package(&self, p: &install::Package, a: &[String]) -> Ran {
        if p.by == "choco" { self.choco(a) } else { self.winget(a) }
    }
}
impl Hands for Shop<'_> {
    fn run(&self, exe: &str, a: &[String], dir: Option<&Path>, limit: Duration) -> Result<Ran> {
        self.log.lock().unwrap().push(format!("{} {}", Path::new(exe).file_stem().unwrap().to_string_lossy(), a.join(" ")));
        let name = Path::new(exe).file_stem().unwrap().to_string_lossy().to_lowercase();
        Ok(match name.as_str() {
            "winget" => self.winget(a),
            "git" => {
                let url = a.iter().find(|x| x.starts_with("https://example.com/")).cloned().unwrap_or_default();
                let hex = url.split('/').nth(3).unwrap_or("").as_bytes();
                let to: Vec<u8> = hex.chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
                let instead = format!("url.{}.insteadOf={url}", String::from_utf8(to).unwrap());
                let a = if url.is_empty() { a.to_vec() } else { [&["-c".to_string(), instead][..], a].concat() };
                return win::run_plain(exe, &a, dir, limit);
            }
            "python" if a.get(1).is_some_and(|x| x == "venv") => {
                let at = PathBuf::from(&a[2]);
                put(at.join("pyvenv.cfg"), "version = 3.10.11");
                put(at.join("Scripts/python.exe"), "MZ");
                ran(0, "")
            }
            "python" => {
                let at = Path::new(exe).parent().unwrap();
                let at = if at.ends_with("Scripts") { at.parent().unwrap() } else { at };
                let site = at.join("Lib/site-packages");
                for p in a.iter().filter_map(|x| x.split_once("==")) {
                    put(site.join(format!("{}-{}.dist-info/REQUESTED", p.0, p.1)), "");
                }
                if a.get(2).is_some_and(|x| x == "uninstall") {
                    for e in fs::read_dir(site).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{}-", a.last().unwrap()))) {
                        fs::remove_dir_all(e.path()).unwrap();
                    }
                }
                ran(0, "")
            }
            "rustup" | "cargo" | "code" => ran(0, ""),
            "scoop" if self.pc.home().join("scoop/apps/scoop/current").is_dir() => {
                let at = self.pc.home().join("scoop/apps").join(a[1].rsplit('/').next().unwrap());
                if a[0] == "install" { drop(put(at.join("current/manifest.json"), "{}")) } else { fs::remove_dir_all(at)? }
                ran(0, "")
            }
            _ => return Err(Error::new(Code::NeverSeen, format!("{exe} is not on this PC"))),
        })
    }
    fn install(&self, _: &Path, _: &[String], _: Duration, _: &dyn Fn() -> bool) -> Result<Ran> {
        Ok(ran(1, ""))
    }
    fn admin(&self, op: &Op) -> Result<serde_json::Value> {
        let name = serde_json::to_value(op)?["op"].as_str().unwrap().to_string();
        self.log.lock().unwrap().push(format!("admin {name}"));
        match op {
            Op::Package { package } => Ok(serde_json::json!({ "code": self.package(package, &package.install_args()).code })),
            Op::PackageRemove { package } => Ok(serde_json::json!({ "code": self.package(package, &package.remove_args()).code })),
            Op::Variable { .. } | Op::VariableBack { .. } | Op::Take { .. } => admin::perform(&self.pc.m, op),
            Op::Uninstall { .. } => Ok(serde_json::json!({ "code": 1 })),
            _ => Err(Error::new(Code::AdminRequired, "not on a made-up PC")),
        }
    }
    fn find(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn machine(&self) -> Machine {
        self.pc.m.clone()
    }
    fn open(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn running(&self) -> Vec<String> {
        self.open.lock().unwrap().clone()
    }
}

pub struct Setup {
    pub old: Pc,
    pub new: Pc,
    pub repo: Arc<Repo>,
    pub snap: Snapshot,
    pub man: Manifest,
    pub data: PathBuf,
    pub dir: tempfile::TempDir,
}
pub fn open_repo(at: &Path) -> Arc<Repo> {
    let s = Arc::new(LocalDir::new(at));
    Arc::new(if at.join("config").exists() { Repo::open(s, "p").unwrap() } else { Repo::init(s, "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0 })
}
/// Saves the seeded PC and sets up another one with another user and other drives.
pub fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let old = Pc::seeded(&dir.path().join("old"));
    // Settings that name an old folder, and a Python environment that belongs to a project.
    let json = |p: PathBuf| serde_json::to_string(&p.display().to_string()).unwrap();
    put(old.m.roaming().join("Code/User/settings.json"), format!("{{\n  // mine\n  \"python.path\": {},\n  \"files.dir\": {}\n}}", json(old.d().join(r"Languages\Python312\python.exe")), json(old.home().join("Documents"))));
    put(old.home().join("Documents/old-scraper/.venv/pyvenv.cfg"), "version = 3.10.11\n");
    put(old.home().join("Documents/old-scraper/.venv/Scripts/python.exe"), "MZ");
    put(old.home().join("Documents/old-scraper/.venv/Lib/site-packages/flask-3.1.0.dist-info/REQUESTED"), "");
    let mut s = scan::run(&old.m, &scan::Options::default(), &Control::default(), &|_| {}).unwrap();
    let e = env::read(&old.m, &s.items);
    let h = Hardware::default();
    s.items.extend(save::more_items(&old.m, &h, &e));
    // The distribution needs a real WSL to be exported.
    s.items.iter_mut().filter(|i| i.kind == Kind::Wsl).for_each(|i| i.selected = false);
    let repo = open_repo(&dir.path().join("repo"));
    let data = old.m.local().join("Iterum");
    let o = {
        let shop = Shop::new(&old);
        let x = save::Input { m: &old.m, hands: &shop, scan: &s, hardware: &h, environment: &e, recipes: &[], choices: &Default::default(), records: BTreeMap::new(), data: &data, shadows: HashMap::new() };
        save::run(&repo, x, &Control::default(), &|_| {}).unwrap()
    };
    assert!(o.problems.is_empty(), "{:#?}", o.problems);
    assert!(o.items.contains_key("windows:variables") && o.items.values().all(Vec::is_empty));
    assert!(fs::read_dir(data.join("staging")).is_ok_and(|mut d| d.next().is_none()) || !data.join("staging").exists());
    let man: Manifest = repo.record(&o.snapshot, "manifest").unwrap();
    let new = Pc::empty(&dir.path().join("new"), "samira");
    let data = new.m.local().join("Iterum");
    Setup { old, new, repo, snap: o.snapshot, man, data, dir }
}

pub fn make(s: &Setup, shop: &Shop, r: &Request) -> Plan {
    let versions: HashMap<String, Vec<String>> = [("Python.Python.3.12", "3.12.8"), ("Python.Python.3.10", "3.10.11"), ("Microsoft.VisualStudioCode", "1.120.0"), ("GoLang.Go", "1.24.3"), ("OpenJS.NodeJS.24", "24.4.0"), ("EclipseAdoptium.Temurin.21.JDK", "21.0.5")].map(|(a, b)| (a.to_string(), vec![b.to_string()])).into();
    let present = s.man.items.iter().filter_map(|i| Some((i.id.clone(), install::present(&s.new.m, shop, i, i.policy)?))).collect();
    let preview = |l: &str, p: &str, to: &Path, c: &files::Choices| {
        let (t, d, c) = files::locate(&s.repo, s.snap.roots.iter().find(|r| r.location == l).unwrap(), p, to, c)?;
        files::preview(&s.repo, &t, &d, &c)
    };
    plan::make(&plan::Input { m: &s.new.m, hardware: &Hardware::default(), snapshot: &s.snap, manifest: &s.man, place: "p1", present: &present, versions: &versions, has: &HashSet::new(), preview: &preview }, r).unwrap()
}
/// Answers every question the first way that is offered.
pub fn answered(s: &Setup, shop: &Shop, mut r: Request) -> Plan {
    r.conflict = r.conflict.or(Some(files::Choice::Keep));
    for _ in 0..5 {
        let p = make(s, shop, &r);
        if p.questions.is_empty() {
            return p;
        }
        for q in &p.questions {
            assert_eq!(q.kind, "place", "{q:#?}");
            r.destinations.insert(q.about.clone(), q.options.first().unwrap_or_else(|| panic!("{q:#?}")).path.display().to_string());
        }
    }
    panic!("questions never end: {:#?}", make(s, shop, &r).questions);
}
pub fn with<T>(s: &Setup, shop: &Shop, db: &Db, ctl: &Control, f: impl FnOnce(&Runner) -> T) -> T {
    f(&Runner { repo: &s.repo, snapshot: &s.snap, manifest: &s.man, db, data: &s.data, hands: shop, ctl, tell: &|_: &Event| {}, pause: Duration::from_millis(1) })
}
pub fn state(db: &Db, run: &str, step: &str) -> exec::Row {
    let all = exec::rows(db, run).unwrap();
    all.iter().find(|r| r.step.id.starts_with(step)).cloned().unwrap_or_else(|| panic!("{step} is not among {:#?}", all.iter().map(|r| &r.step.id).collect::<Vec<_>>()))
}
pub fn by_name(db: &Db, run: &str, kind: &str, name: &str) -> exec::Row {
    let all = exec::rows(db, run).unwrap();
    all.iter().find(|r| r.step.id.starts_with(kind) && r.step.name.starts_with(name)).cloned().unwrap_or_else(|| panic!("{kind} {name} is not among\n{}", show(db, run)))
}
pub fn go(s: &Setup, shop: &Shop, db: &Db, run: &str) -> Summary {
    with(s, shop, db, &Control::default(), |r| r.go(run)).unwrap()
}
pub fn read(p: PathBuf) -> String {
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}
pub fn show(db: &Db, run: &str) -> String {
    exec::rows(db, run).unwrap().iter().map(|r| format!("{:?} {} [{}] {}\n", r.state, r.step.id, r.step.name, r.message)).collect()
}

/// Every file with its content, and the registry of the made-up PC, without Iterum's own records.
pub fn everything(pc: &Pc) -> BTreeMap<String, String> {
    fn go(base: &Path, d: &Path, out: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            if rel.ends_with(r"Local\Iterum") {
                continue;
            }
            if p.is_dir() {
                out.insert(rel, "folder".into());
                go(base, &p, out);
            } else if !rel.contains(r"\.git\") {
                out.insert(rel, blake3::hash(&fs::read(&p).unwrap()).to_hex()[..12].to_string());
            }
        }
    }
    fn reg(k: &winreg::RegKey, at: &str, out: &mut BTreeMap<String, String>) {
        for (n, v) in k.enum_values().flatten() {
            out.insert(format!("reg {at}\\{n}"), format!("{v:?}"));
        }
        for n in k.enum_keys().flatten() {
            reg(&k.open_subkey(&n).unwrap(), &format!("{at}\\{n}"), out);
        }
    }
    let mut out = BTreeMap::new();
    go(&pc.root, &pc.root, &mut out);
    reg(&pc.key(""), "", &mut out);
    out
}
pub fn diff(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    let mut v: Vec<String> = a.iter().filter(|(k, x)| b.get(*k) != Some(x)).map(|(k, _)| format!("gone or changed: {k}")).collect();
    v.extend(b.keys().filter(|k| !a.contains_key(*k)).cloned());
    v
}

/// Turns a made-up PC into the disk of a Windows that does not run: real registry files, real
/// folder names, and paths that start with `C:`.
pub fn unplugged(s: &Setup) -> (Machine, PathBuf) {
    let root = s.old.c();
    let was = [(root.display().to_string(), "C:"), (s.old.d().display().to_string(), "D:")];
    let config = root.join(r"Windows\System32\config");
    fs::create_dir_all(&config).unwrap();
    fn copy(from: &RegKey, to: &RegKey, was: &[(String, &str)]) {
        for (n, mut v) in from.enum_values().flatten() {
            if matches!(v.vtype, winreg::enums::RegType::REG_SZ | winreg::enums::RegType::REG_EXPAND_SZ) {
                let mut t: String = from.get_value(&n).unwrap();
                was.iter().for_each(|(a, b)| t = t.replace(a, b));
                v.bytes = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>().into();
            }
            to.set_raw_value(n, &v).unwrap();
        }
        for k in from.enum_keys().flatten() {
            copy(&from.open_subkey(&k).unwrap(), &to.create_subkey(&k).unwrap().0, was);
        }
    }
    let hive = |f: PathBuf| RegKey::load_app_key(f, true).unwrap();
    let soft = hive(config.join("SOFTWARE"));
    copy(&s.old.key("Software"), &soft, &was);
    let v = soft.create_subkey(r"Microsoft\Windows NT\CurrentVersion").unwrap().0;
    v.set_value("ProductName", &"Windows 10 Pro").unwrap();
    v.set_value("CurrentBuildNumber", &"26100").unwrap();
    v.create_subkey(r"ProfileList\S-1-5-21-1-2-3-1001").unwrap().0.set_value("ProfileImagePath", &format!(r"C:\Users\{}", s.old.m.user)).unwrap();
    let sys = hive(config.join("SYSTEM"));
    sys.create_subkey("Select").unwrap().0.set_value("Current", &2u32).unwrap();
    copy(&s.old.key("System"), &sys.create_subkey("ControlSet002").unwrap().0, &was);
    sys.create_subkey(r"ControlSet002\Control\ComputerName\ComputerName").unwrap().0.set_value("ComputerName", &"OLD-PC").unwrap();
    let dev = sys.create_subkey("MountedDevices").unwrap().0;
    let id = |n: u8| winreg::RegValue { bytes: vec![n; 24].into(), vtype: winreg::enums::RegType::REG_BINARY };
    dev.set_raw_value(r"\DosDevices\C:", &id(1)).unwrap();
    dev.set_raw_value(r"\DosDevices\D:", &id(2)).unwrap();
    dev.set_raw_value(r"\DosDevices\F:", &id(9)).unwrap();
    copy(&s.old.key("User"), &hive(s.old.home().join("NTUSER.DAT")), &was);
    // The file with paths in it says `C:` too.
    let f = s.old.m.roaming().join("Code/User/settings.json");
    let mut t = read(f.clone());
    was.iter().for_each(|(a, b)| t = t.replace(&a.replace('\\', "\\\\"), b));
    fs::write(f, t).unwrap();

    // The new PC sees the old disks as X: and Y:.
    let mut here = s.new.m.clone();
    for (l, p, n) in [("X", &root, 1), ("Y", &s.old.d(), 2)] {
        here.volumes.push(iterum_core::machine::Drive { mount: p.clone(), volume: iterum_core::win::Volume { letter: format!("{l}:"), serial: format!("dddd000{n}"), kind: "fixed".into(), total: 1 << 40, model: "Old Disk".into(), ..Default::default() } });
        s.new.key("MountedDevices").set_raw_value(format!(r"\DosDevices\{l}:"), &id(n)).unwrap();
    }
    (here, root)
}
