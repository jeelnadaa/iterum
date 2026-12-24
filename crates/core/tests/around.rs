//! What surrounds a backup and a restore: looking inside, passwords, health, sharing, rescue and
//! the drive for a new Windows.

mod seeded;

use iterum_core::backup::Control;
use iterum_core::db::Db;
use iterum_core::exec::State;
use iterum_core::format::archive::Archive;
use iterum_core::format::store::Storage;
use iterum_core::format::{Code, Error, Repo, Result};
use iterum_core::hands::Hands;
use iterum_core::hardware::Hardware;
use iterum_core::health::{self, Doctor, Fix};
use iterum_core::items::*;
use iterum_core::machine::{Hive, Machine};
use iterum_core::passwords::{self, Desk};
use iterum_core::plan::{Action, Request};
use iterum_core::quarantine::Quarantine;
use iterum_core::save::{self, Manifest};
use iterum_core::vault::Service;
use iterum_core::win::Ran;
use iterum_core::{admin::Op, env, exec, files, look, rescue, scan, share, usb};
use seeded::shop::*;
use seeded::{Pc, put};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use winreg::RegKey;

/// Saves a PC as it is now into the same backup.
fn again(s: &Setup) -> iterum_core::format::Snapshot {
    let m = &s.old.m;
    let x = scan::run(m, &scan::Options::default(), &Control::default(), &|_| {}).unwrap();
    let mut x = x;
    x.items.iter_mut().filter(|i| i.kind == Kind::Wsl).for_each(|i| i.selected = false);
    let e = env::read(m, &x.items);
    x.items.extend(save::more_items(m, &Hardware::default(), &e));
    let shop = Shop::new(&s.old);
    let i = save::Input { m, hands: &shop, scan: &x, hardware: &Hardware::default(), environment: &e, recipes: &[], choices: &Default::default(), records: BTreeMap::new(), data: &m.local().join("Iterum"), shadows: HashMap::new() };
    save::run(&s.repo, i, &Control::default(), &|_| {}).unwrap().snapshot
}

#[test]
fn a_backup_can_be_looked_into_compared_and_searched() {
    let s = setup();
    let top = look::list(&s.repo, &s.snap, "", "").unwrap();
    let docs = top.iter().find(|l| l.name == "Documents").unwrap();
    let inside = look::list(&s.repo, &s.snap, &docs.location, "Uni").unwrap();
    let thesis = inside.iter().find(|l| l.name == "thesis.docx").unwrap();
    assert!(thesis.kind == "file" && thesis.size > 0 && thesis.was.ends_with(r"Documents\Uni\thesis.docx"), "{thesis:?}");
    assert_eq!(look::list(&s.repo, &s.snap, &docs.location, "Nope").unwrap_err().code, Code::NeverSeen);

    let hit = look::search(&s.repo, &s.snap, "TODO", 10).unwrap();
    assert!(hit.iter().any(|l| l.name == "todo.txt"), "{hit:?}");
    let t = hit.iter().find(|l| l.name == "todo.txt").unwrap();
    let p = look::preview(&s.repo, &s.snap, &t.location, &t.path).unwrap();
    assert_eq!((p.kind.as_str(), p.text.as_str(), p.cut), ("text", "milk", false));

    // Something changes on the PC.
    let home = s.old.home();
    std::thread::sleep(Duration::from_millis(1100));
    put(home.join("Desktop/todo.txt"), "milk and bread");
    put(home.join("Desktop/new plan.txt"), "x");
    fs::remove_file(home.join("loose note.txt")).unwrap();
    s.old.key(r"User\Environment").set_value("ITERUM_NEW", &"yes").unwrap();
    s.old.app("User", "Fresh.App", &[("DisplayName", "Fresh App"), ("DisplayVersion", "1.0")]);
    let b = again(&s);
    let v = look::versions(&s.repo, &t.location, &t.path).unwrap();
    assert_eq!(v.iter().map(|e| (e.size, e.snapshot.clone())).collect::<Vec<_>>(), [(14, b.hex()), (4, s.snap.hex())]);
    let c = look::compare(&s.repo, &s.snap, &b).unwrap();
    let has = |g: &str, ch: &str, n: &str| c.rows.iter().any(|r| r.group == g && r.change == ch && r.name.contains(n));
    assert!(has("files", "changed", "todo.txt") && has("files", "added", "new plan.txt") && has("files", "removed", "loose note.txt"), "{:#?}", c.rows);
    assert!(has("apps", "added", "Fresh App") && has("variables", "added", "ITERUM_NEW"), "{:#?}", c.rows.iter().filter(|r| r.group != "files").collect::<Vec<_>>());
    assert_eq!(c.rows.iter().filter(|r| r.group == "apps").count(), 1, "nothing else changed");
    let same = look::compare(&s.repo, &b, &b).unwrap();
    assert!(same.rows.is_empty(), "{:#?}", same.rows);

    let f = look::in_backup(&s.repo, &b, "p1", "todo").unwrap();
    assert!(f.iter().any(|f| f.state == "backup" && f.path.ends_with(r"Desktop\todo.txt")), "{f:#?}");
}

const CHROME_CSV: &str = "name,url,username,password,note\nShop,https://shop.example,sam,Planted-1,\nBank,https://bank.example,sam@example.com,\"Planted,\"\"2\"\"\",hello\n";

#[test]
fn passwords_pass_through_a_private_file_that_is_gone_afterwards() {
    let d = tempfile::tempdir().unwrap();
    let pc = Pc::empty(d.path(), "sam");
    let data = pc.m.local().join("Iterum");
    let db = Db::open(&data.join("iterum.db")).unwrap();
    let shop = Shop::new(&pc);
    let vault = Service::new(&data);
    let desk = Desk { m: &pc.m, db: &db, data: &data, vault: &vault, hands: &shop };
    assert!(desk.begin_take("chrome", "Default", "").is_err(), "not without a vault");
    vault.create("vault pass", iterum_core::format::crypto::Kdf::with_cost(iterum_core::format::crypto::Kdf::MIN_MEMORY_KIB, 1)).unwrap();
    assert_eq!(desk.begin_take("chrome", "Default", "").unwrap_err().code, Code::NeverSeen, "Chrome is not installed");
    let exe = put(pc.c().join("Program Files/Google/Chrome/Application/chrome.exe"), "MZ");
    pc.key(r"Software\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe").set_value("", &exe.to_str().unwrap()).unwrap();
    assert!(desk.begin_take("chrome", "Default --evil\"", "").is_err());

    let w = desk.begin_take("chrome", "Profile 1", "Google Chrome, Work").unwrap();
    assert!(w.folder.is_dir() && w.page.starts_with("chrome://"));
    let who = String::from_utf8(std::process::Command::new("icacls").arg(&w.folder).output().unwrap().stdout).unwrap();
    assert!(!who.contains("BUILTIN\\Users") && !who.contains("(I)"), "only this account may look inside: {who}");
    assert!(desk.found(&w.id).unwrap().is_empty());
    // One lands in Downloads instead, where another list was already lying around.
    put(pc.home().join("Downloads/other.csv"), "a,b\n1,2\n");
    put(w.folder.join("Chrome Passwords.csv"), CHROME_CSV);
    let stray = put(pc.home().join("Downloads/Chrome Passwords.csv"), CHROME_CSV);
    let found = desk.found(&w.id).unwrap();
    assert_eq!(found.iter().map(|f| (f.count, f.private)).collect::<Vec<_>>(), [(2, true), (2, false)]);
    assert_eq!(desk.take(&w.id, &put(pc.home().join("Documents/x.csv"), CHROME_CSV)).unwrap_err().code, Code::PolicyBlocked);

    let t = desk.take(&w.id, &found[0].path).unwrap();
    assert!(t.new == 2 && t.deleted && t.left.is_none() && !w.folder.exists(), "{t:?}");
    assert!(passwords::list(&db).unwrap().is_empty());
    let all = vault.list(&db).unwrap();
    assert!(all.iter().any(|e| e.title == "Bank"));
    // The same file again adds nothing. It is one the person picked, and it goes too.
    let t = desk.import(&stray, "").unwrap();
    assert_eq!((t.same, t.new, t.deleted, stray.exists()), (2, 0, true, false));

    // Back into a browser.
    vault.prove("vault pass").unwrap();
    let g = desk.begin_give("chrome", "Default", "", None).unwrap();
    assert_eq!((g.entries, g.files.len()), (2, 1));
    let csv = fs::read_to_string(&g.files[0]).unwrap();
    assert!(csv.contains("\"Planted,\"\"2\"\"\""), "{csv}");
    assert_eq!(passwords::left_behind(&db, &data).unwrap(), g.files);
    // A crash here: the next start removes the copies by itself.
    assert_eq!(passwords::tidy(&db).unwrap(), 1);
    assert!(!g.folder.exists() && passwords::left_behind(&db, &data).unwrap().is_empty());
    // An unfinished export from a browser may be the only copy, so it stays until somebody decides.
    let w = desk.begin_take("chrome", "Default", "").unwrap();
    put(w.folder.join("p.csv"), CHROME_CSV);
    passwords::tidy(&db).unwrap();
    assert_eq!(passwords::left_behind(&db, &data).unwrap().len(), 1);
    desk.end(&w.id).unwrap();
    assert!(!w.folder.exists());
    // Nothing of it is in Iterum's own records.
    let raw = fs::read(data.join("iterum.db")).unwrap();
    assert!(memchr::memmem::find(&raw, b"Planted").is_none());
}

/// Answers for programs the made-up shop does not know.
struct Clinic<'a> {
    shop: Shop<'a>,
    broken: HashSet<&'static str>,
}
impl Hands for Clinic<'_> {
    fn run(&self, exe: &str, a: &[String], dir: Option<&Path>, _: Duration) -> Result<Ran> {
        let n = Path::new(exe).file_stem().unwrap().to_string_lossy().to_lowercase();
        if self.broken.contains(n.as_str()) {
            return Ok(Ran { code: 3, err: "a part is missing".into(), ..Default::default() });
        }
        let asks = a.iter().any(|a| a.trim_start_matches('-').to_lowercase().starts_with('v')) || a.is_empty() && n != "out";
        if n == "rustc" && dir.is_some() {
            put(dir.unwrap().join("out.exe"), "MZ");
        }
        Ok(Ran { out: if asks { format!("{n} 1.0") } else { "iterum-ok\n".into() }, ..Default::default() })
    }
    fn install(&self, a: &Path, b: &[String], c: Duration, d: &dyn Fn() -> bool) -> Result<Ran> {
        self.shop.install(a, b, c, d)
    }
    fn admin(&self, op: &Op) -> Result<serde_json::Value> {
        self.shop.admin(op)
    }
    fn find(&self, p: &str) -> Option<PathBuf> {
        self.shop.find(p)
    }
    fn machine(&self) -> Machine {
        self.shop.machine()
    }
    fn open(&self, w: &str) -> Result<()> {
        self.shop.open(w)
    }
}

#[test]
fn the_health_check_finds_what_broke_and_repairs_through_the_same_steps() {
    let s = setup();
    let shop = Shop::new(&s.new);
    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    let p = answered(&s, &shop, Request::default());
    let run = exec::start(&db, &p, &p.hash).unwrap();
    go(&s, &shop, &db, &run);
    let look = |broken: &[&'static str]| {
        let c = Clinic { shop: Shop::new(&s.new), broken: broken.iter().copied().collect() };
        Doctor { m: &s.new.m, hands: &c, db: &db, temp: s.dir.path(), run: Some((&run, &s.man)), stop: &|| false, tell: &|_| {} }.all().unwrap()
    };
    let r = look(&[]);
    let bad: Vec<_> = r.checks.iter().filter(|c| c.state == "bad").collect();
    assert!(bad.is_empty(), "{bad:#?}");
    let names: HashSet<&str> = r.checks.iter().map(|c| c.group.as_str()).collect();
    assert!(["tools", "apps", "variables", "settings", "files"].iter().all(|g| names.contains(g)), "{names:?}");

    // A file is lost, a settings file is damaged, and a tool does not start any more.
    let note = s.new.home().join("Documents/Uni/thesis.docx");
    let was = fs::read(&note).unwrap();
    fs::remove_file(&note).unwrap();
    let set = s.new.m.roaming().join("Code/User/settings.json");
    let good = read(set.clone());
    fs::write(&set, "{ \"a\": ").unwrap();
    s.new.key(r"User\Environment").set_value("OLD_HOME", &s.new.c().join("gone").to_str().unwrap()).unwrap();
    let r = look(&["go"]);
    let of = |g: &str| r.checks.iter().find(|c| c.id.starts_with(g) && c.state != "ok").unwrap_or_else(|| panic!("{g}: {:#?}", r.checks));
    assert!(!r.good() && of("tool:").name.starts_with("Go") && of("tool:").got.contains("a part is missing"));
    assert!(matches!(&of("var:").fix, Some(Fix::Variable { change: env::Change::Unset { name, .. } }) if name == "OLD_HOME"));

    let q = Quarantine { db: &db, m: &s.new.m, data: &s.data };
    let Some(Fix::Again { run: r1, step }) = &of("files:").fix else { panic!("{:?}", of("files:")) };
    exec::reopen(&db, &q, r1, step, None).unwrap();
    let Some(Fix::File { step, path, .. }) = &of("settings:").fix else { panic!("{:?}", of("settings:")) };
    exec::reopen(&db, &q, &run, step, Some(path)).unwrap();
    go(&s, &shop, &db, &run);
    assert_eq!(fs::read(&note).unwrap(), was);
    assert_eq!(read(set.clone()).len(), good.len(), "written again, and its paths fixed again: {}", read(set));
    assert_eq!(q.list().unwrap().len(), 1, "the damaged file is kept");
    // Known and accepted.
    let id = of("tool:").id.clone();
    health::ignore(&db, &id, true).unwrap();
    assert!(look(&["go"]).checks.iter().any(|c| c.id == id && c.ignored));
    let text = r.to_share(&s.new.m);
    assert!(!text.to_lowercase().contains("samira") && !text.contains(r"\Users\"), "{text}");
}

#[test]
fn a_shared_setup_holds_nothing_personal_and_installs_on_another_pc() {
    let s = setup();
    let site: HashSet<String> = s.man.items.iter().filter_map(|i| i.facts["repository"]["remotes"][0][1].as_str().map(Into::into)).collect();
    let d = share::draft(&s.man, &[], &site);
    let text = share::to_text(&d).unwrap();
    let low = text.to_lowercase();
    assert!(!low.contains(&s.old.m.user.to_lowercase()) && !low.contains("made-up") && !low.contains("users"), "{text}");
    assert!(d.apps.iter().any(|a| a.id == "Google.Chrome") && d.tools.iter().any(|a| a.tool == "python" && a.version == "3.12.8"), "{text}");
    assert!(share::winget_configuration(&d).contains("id: \"Google.Chrome\""));

    // Text the person added is looked at too.
    let mine = text.replace("name: My setup", "name: The setup of sam@example.com");
    let f = share::findings(&s.old.m, &s.man, &mine);
    assert_eq!(f.len(), 1, "{f:#?}");
    assert!(share::finish(&s.old.m, &s.man, &mine, &HashSet::new()).is_err());
    assert!(share::finish(&s.old.m, &s.man, &mine, &["name: The setup of sam@example.com".to_string()].into()).is_ok());

    for bad in ["iterum_setup: 1\nrun: calc.exe\n", "iterum_setup: 1\napps:\n- {name: x, source: winget, id: 'a & calc'}\n", "iterum_setup: 1\napps:\n- {name: x, source: powershell, id: a}\n", "iterum_setup: 9\n", "a: b\n", "iterum_setup: 1\nrepositories: ['https://user:pw@github.com/a/b']\n", "iterum_setup: 1\ntools:\n- {name: x, source: winget, id: A.B, tool: python, with: ['--index-url=http://evil']}\n"] {
        assert!(share::parse(bad).is_err(), "{bad}");
    }
    let man = share::to_manifest(&share::parse(&text).unwrap());
    let other = Setup { man, ..s };
    let shop = Shop::new(&other.new);
    let p = answered(&other, &shop, Request::default());
    assert!(p.steps.iter().all(|x| !matches!(x.action, Action::Files { .. } | Action::Registry { .. })));
    let db = Db::open(&other.data.join("iterum.db")).unwrap();
    let run = exec::start(&db, &p, &p.hash).unwrap();
    go(&other, &shop, &db, &run);
    assert_eq!(by_name(&db, &run, "install:", "Google Chrome").state, State::Done, "{}", show(&db, &run));
    assert_eq!(by_name(&db, &run, "install:", "Python").state, State::Done, "{}", show(&db, &run));
}

/// Turns a made-up PC into the disk of a Windows that does not run: real registry files, real
/// folder names, and paths that start with `C:`.
fn unplugged(s: &Setup) -> (Machine, PathBuf) {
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

#[test]
fn an_old_windows_is_read_saved_and_restored_without_changing_it() {
    let s = setup();
    let (here, root) = unplugged(&s);
    // Its registry on the made-up PC is no longer used.
    let before = everything(&s.old).into_iter().filter(|(k, _)| !k.starts_with("reg ")).collect::<BTreeMap<_, _>>();
    let olds = rescue::find(&here, &["Old Disk".into()]);
    let o = olds.iter().find(|o| o.root == root).unwrap_or_else(|| panic!("{olds:#?}"));
    assert_eq!((o.computer.as_str(), o.windows.as_str(), o.sick, o.needs_admin, o.is_windows_old), ("OLD-PC", "Windows 11 Pro", true, false, false));
    let who = o.people.iter().find(|p| p.name == s.old.m.user).unwrap();
    assert!(who.readable && who.sid == "S-1-5-21-1-2-3-1001");

    let data = s.new.m.local().join("Iterum");
    let x = rescue::open(&here, o, who, &data.join("rescue")).unwrap();
    assert!(x.notes.iter().any(|n| n.text.contains("F:")), "{:?}", x.notes);
    assert_eq!(x.machine.volumes.iter().map(|v| v.volume.letter.as_str()).collect::<Vec<_>>(), ["C:", "D:"]);
    assert!(x.machine.key(Hive::User, "Environment").is_some());
    let mut found = scan::run(&x.machine, &scan::Options::default(), &Control::default(), &|_| {}).unwrap();
    let e = env::read(&x.machine, &found.items);
    found.items.extend(save::more_items(&x.machine, &x.hardware, &e));
    found.items.iter_mut().filter(|i| i.kind == Kind::Wsl).for_each(|i| i.selected = false);
    // The same things as when that PC was still running.
    let names = |v: &[Item]| v.iter().filter(|i| matches!(i.kind, Kind::App | Kind::Tool | Kind::Project | Kind::Browser)).map(|i| format!("{:?} {} {}", i.kind, i.name, i.version)).collect::<std::collections::BTreeSet<_>>();
    let (a, b) = (names(&s.man.items), names(&found.items));
    assert_eq!(a.symmetric_difference(&b).collect::<Vec<_>>(), Vec::<&String>::new());

    let repo = open_repo(&s.dir.path().join("rescued"));
    let shop = Shop::new(&s.new);
    let i = save::Input { m: &x.machine, hands: &shop, scan: &found, hardware: &x.hardware, environment: &e, recipes: &[], choices: &Default::default(), records: BTreeMap::new(), data: &data, shadows: HashMap::new() };
    let o = save::run(&repo, i, &Control::default(), &|_| {}).unwrap();
    assert!(o.problems.is_empty(), "{:#?}", o.problems);
    let file = x.machine.hives.clone().unwrap();
    iterum_core::machine::close_hives(&file);
    assert!(!file.exists());

    let man: Manifest = repo.record(&o.snapshot, "manifest").unwrap();
    assert_eq!((man.computer.as_str(), man.sid.as_str()), ("OLD-PC", "S-1-5-21-1-2-3-1001"));
    let t = Setup { repo, snap: o.snapshot, man, ..s };
    let shop = Shop::new(&t.new);
    let db = Db::open(&t.data.join("iterum.db")).unwrap();
    let p = answered(&t, &shop, Request::default());
    let run = exec::start(&db, &p, &p.hash).unwrap();
    go(&t, &shop, &db, &run);
    let left: Vec<String> = show(&db, &run).lines().filter(|l| !l.starts_with("Done") && !l.starts_with("NeedsYou")).map(Into::into).collect();
    assert!(left.is_empty(), "{left:#?}");
    let home = t.new.home();
    assert_eq!(read(home.join("Desktop/todo.txt")), "milk");
    // Paths the old Windows wrote as `C:\…` point to the new places.
    let set = read(t.new.m.roaming().join("Code/User/settings.json"));
    assert!(set.contains(&home.join("Documents").display().to_string().replace('\\', "\\\\")) && !set.contains(r"C:\\Users\\sam\\") && !set.contains("\"D:"), "{set}");
    let after = everything(&t.old).into_iter().filter(|(k, _)| !k.starts_with("reg ")).collect::<BTreeMap<_, _>>();
    assert_eq!(diff(&before, &after), Vec::<String>::new(), "the old disk is only read");
}

#[test]
fn a_drive_for_the_new_windows_adds_one_folder_and_can_be_read_back() {
    let s = setup();
    let stick = s.dir.path().join("stick");
    put(stick.join("Iterum/holiday.jpg"), "mine");
    let setup_exe = put(s.dir.path().join("bin/setup.exe"), vec![7u8; 90_000]);
    let want = |load| usb::Want { to: &stick, load, setup: Some(&setup_exe), recover: None, drivers: &[], sheet: "<html>sheet</html>" };
    let made = usb::make(&s.new.m, Some((&s.repo, &s.snap)), &want(usb::Load::Full), &Control::default(), &|_, _, _| {}).unwrap();
    assert_eq!(made.folder, stick.join("Iterum 2"), "never into a folder that was there");
    assert!(made.notes.iter().any(|n| n.contains("recovery tool is missing")));
    assert_eq!(read(stick.join("Iterum/holiday.jpg")), "mine");
    let open = |f: &Path| {
        let file = fs::read_dir(f.join("Backup")).unwrap().next().unwrap().unwrap().path();
        let r = Repo::open(Arc::new(Archive::open(&file).unwrap()) as Arc<dyn Storage>, "p").unwrap();
        let s = r.snapshots().unwrap().remove(0);
        (r, s)
    };
    let (r, x) = open(&made.folder);
    assert!(look::search(&r, &x, "todo", 9).unwrap().iter().any(|l| l.name == "todo.txt"));

    // A smaller one leaves the big things out, says so, and leaves no trace in the backup itself.
    let (small, left) = usb::essentials(&s.repo, &s.snap, 200).unwrap();
    assert!(!left.is_empty() && small.stats.bytes <= 200 && small.roots.len() < s.snap.roots.len());
    let man: Manifest = s.repo.record(&small, "manifest").unwrap();
    assert!(man.items.iter().any(|i| i.selected && man.at.contains_key(&i.id)) && man.items.iter().any(|i| i.limits.iter().any(|l| l.code == Some(Code::InsufficientSpace))));
    s.repo.trash(&small.hex()).unwrap();
    let made = usb::make(&s.new.m, Some((&s.repo, &s.snap)), &want(usb::Load::Essentials), &Control::default(), &|_, _, _| {}).unwrap();
    let (_, x) = open(&made.folder);
    assert_eq!((x.name.as_str(), s.repo.snapshots().unwrap().len()), ("Essentials", 1));

    let ctl = Control::default();
    ctl.stop();
    assert!(usb::make(&s.new.m, Some((&s.repo, &s.snap)), &want(usb::Load::Full), &ctl, &|_, _, _| {}).is_err());
    assert!(!stick.join("Iterum 4").exists(), "an unfinished folder is taken away");
    assert_eq!(usb::make(&s.new.m, None, &usb::Want { to: &s.new.c(), ..want(usb::Load::Without) }, &Control::default(), &|_, _, _| {}).unwrap_err().code, Code::DestinationUnsupported);
}

#[test]
fn an_app_from_github_comes_back_from_github_or_from_the_backup() {
    /// GitHub with one release whose file may have been swapped.
    struct Hub<'a> {
        shop: Shop<'a>,
        file: Option<Vec<u8>>,
    }
    impl Hands for Hub<'_> {
        fn run(&self, e: &str, a: &[String], d: Option<&Path>, l: Duration) -> Result<Ran> {
            self.shop.run(e, a, d, l)
        }
        fn install(&self, exe: &Path, args: &[String], _: Duration, _: &dyn Fn() -> bool) -> Result<Ran> {
            assert!(args.contains(&"/VERYSILENT".to_string()));
            self.shop.log.lock().unwrap().push(format!("setup {}", fs::read(exe).unwrap().len()));
            let at = put(self.shop.pc.home().join("AppData/Local/Programs/Tiny/tiny.exe"), "MZ");
            self.shop.pc.app("User", "Tiny_is1", &[("DisplayName", "Tiny Tool"), ("DisplayVersion", "1.2.3"), ("InstallLocation", at.parent().unwrap().to_str().unwrap())]);
            Ok(Ran::default())
        }
        fn admin(&self, op: &Op) -> Result<serde_json::Value> {
            self.shop.admin(op)
        }
        fn find(&self, p: &str) -> Option<PathBuf> {
            self.shop.find(p)
        }
        fn machine(&self) -> Machine {
            self.shop.machine()
        }
        fn open(&self, w: &str) -> Result<()> {
            self.shop.open(w)
        }
        fn get(&self, url: &str) -> Result<String> {
            assert_eq!(url, "https://api.github.com/repos/sam/tiny/releases/tags/v1.2.3");
            let f = self.file.as_ref().ok_or_else(|| Error::new(Code::SourceRemoved, "gone"))?;
            Ok(serde_json::json!({ "tag_name": "v1.2.3", "assets": [{ "name": "tiny-1.2.3-setup.exe", "size": f.len(), "browser_download_url": "https://github.com/sam/tiny/releases/download/v1.2.3/tiny-1.2.3-setup.exe" }] }).to_string())
        }
        fn fetch(&self, _: &str, to: &Path, _: &dyn Fn(u64) -> Result<()>) -> Result<()> {
            Ok(fs::write(to, self.file.as_ref().unwrap())?)
        }
    }
    let s = setup();
    let good = [b"MZ".as_slice(), b"Inno Setup Setup Data (6.4)", &[1; 500]].concat();
    // An app with its saved installer, taken from a second backup.
    let file = put(s.dir.path().join("inst/tiny-1.2.3-setup.exe"), &good);
    let job = iterum_core::backup::Job { roots: vec![iterum_core::backup::JobRoot { location: "loc:installer-tiny".into(), name: "Tiny".into(), path: file.clone(), ..Default::default() }], ..Default::default() };
    let (snap, _) = iterum_core::backup::run(&s.repo, &s.old.m, &job, &Control::default(), &|_| {}).unwrap();
    let mut man = Manifest { folders: s.man.folders.clone(), ..Default::default() };
    man.items.push(Item { id: "app:tiny".into(), kind: Kind::App, name: "Tiny Tool".into(), version: "1.2.3".into(), selected: true, trusted: true, policy: Policy::Exact, scope: "user".into(), source: Source { kind: "github".into(), id: "sam/tiny".into(), release: "v1.2.3".into(), file: "tiny-1.2.3-setup.exe".into(), sure: 90, ..Default::default() }, facts: serde_json::json!({}), ..Default::default() });
    man.installers.insert("app:tiny".into(), ("loc:installer-tiny".into(), iterum_core::install::describe(&file, "1.2.3").unwrap()));
    let s = Setup { man, snap, ..s };
    for (n, (file, says)) in [(Some(good.clone()), "github.com/sam/tiny"), (None, "Using the copy"), (Some([good.as_slice(), b"evil"].concat()), "no longer the file you had")].into_iter().enumerate() {
        let hub = Hub { shop: Shop::new(&s.new), file };
        let p = make(&s, &hub.shop, &Request::default());
        assert!(matches!(&p.steps[0].action, Action::Release { saved: Some(_), .. }) && p.questions.is_empty(), "{p:#?}");
        let db = Db::open(&s.data.join(format!("g{n}.db"))).unwrap();
        let run = exec::start(&db, &p, &p.hash).unwrap();
        let ctl = Control::default();
        let r = exec::Runner { repo: &s.repo, snapshot: &s.snap, manifest: &s.man, db: &db, data: &s.data, hands: &hub, ctl: &ctl, tell: &|_| {}, pause: Duration::from_millis(1) };
        r.go(&run).unwrap();
        let row = state(&db, &run, "install:");
        assert_eq!(row.state, State::Done, "{row:#?}");
        let log = exec::attempts(&db, &run, &row.step.id).unwrap();
        assert!(format!("{log:?}").contains(says), "{log:?}");
        assert_eq!(hub.shop.log.lock().unwrap().iter().filter(|l| **l == format!("setup {}", good.len())).count(), 1, "only the known file is started");
        s.new.key(r"User\Software\Microsoft\Windows\CurrentVersion\Uninstall").delete_subkey_all("Tiny_is1").unwrap();
        fs::remove_dir_all(s.new.home().join("AppData/Local/Programs/Tiny")).unwrap();
    }
    let _ = files::Choices::default();
}
