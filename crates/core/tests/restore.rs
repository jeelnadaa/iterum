//! From one made-up PC to another: scan, save, plan, restore, repeat, retry and take back.
//! Programs are played by [`Shop`], which really changes the made-up PC, and sometimes misbehaves.

mod seeded;

use iterum_core::backup::Control;
use iterum_core::db::Db;
use iterum_core::exec::{self, Pick, Runner, State};
use iterum_core::files;
use iterum_core::format::Code;
use iterum_core::hands::Hands;
use iterum_core::install;
use iterum_core::items::*;
use iterum_core::machine::{Hive, Machine};
use iterum_core::places::Template;
use iterum_core::plan::{self, Action, Mode, Request};
use iterum_core::quarantine::Quarantine;
use iterum_core::save::Manifest;
use iterum_core::tasks;
use seeded::put;
use seeded::shop::*;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

#[test]
fn a_whole_pc_moves_to_another_one_and_back_out_again() {
    let s = setup();
    let shop = Shop::new(&s.new);
    let (m, home) = (&s.new.m, s.new.home());
    // Something is already here and must survive.
    put(home.join("Documents/Uni/thesis.docx"), "written here");
    s.new.key(r"User\Environment").set_value("Path", &r"C:\Mine\bin").unwrap();
    let before = everything(&s.new);

    let p = answered(&s, &shop, Request::default());
    assert_eq!(p.hash, make(&s, &shop, &p.request).hash, "the same inputs give the same plan");
    assert_eq!(everything(&s.new), before, "planning changes nothing");
    let place = |id: &str| p.places.iter().find(|x| x.id.contains(id)).and_then(|x| x.now.clone()).unwrap();
    assert_eq!(place("loc:documents"), home.join("Documents"));

    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    assert!(exec::start(&db, &p, "something else").is_err(), "only the approved plan runs");
    let run = exec::start(&db, &p, &p.hash).unwrap();
    let sum = go(&s, &shop, &db, &run);
    let all = show(&db, &run);
    // Personal files, wherever they belong now.
    assert_eq!(read(home.join("Documents/Uni/thesis.docx")), "written here", "kept, as chosen");
    assert_eq!(read(home.join("Desktop/todo.txt")), "milk");
    assert_eq!(read(home.join("loose note.txt")), "x");
    assert_eq!(read(home.join("Saved Games/Tiny Farm/slot1.sav")), "save");
    assert_eq!(read(s.new.d().join("Projects/shop-api/new.js")), "work in progress");
    assert_eq!(fs::read(s.new.d().join("Photos/b.jpg")).unwrap(), vec![3; 5000]);
    // The project that is safe elsewhere was fetched, not copied.
    assert!(s.new.d().join("Projects/site/package.json").is_file() && state(&db, &run, "clone:").state == State::Done, "{all}");
    // Apps and tools, with settings that point to new places.
    let set = read(m.roaming().join("Code/User/settings.json"));
    assert!(set.contains("// mine") && set.contains(&home.join("Documents").display().to_string().replace('\\', "\\\\")) && set.contains(r"Programs\\Python\\3.12\\python.exe") && !set.contains(r"\\old\\"), "{set}");
    assert_eq!(by_name(&db, &run, "install:", "Microsoft Visual Studio Code").state, State::Done, "{all}");
    assert_eq!(by_name(&db, &run, "install:", "Python 3.12").state, State::Done, "{all}");
    assert!(m.local().join("Programs/Python/3.12/Lib/site-packages/requests-2.32.0.dist-info").exists(), "{:#?}", shop.log.lock().unwrap());
    assert!(home.join("Documents/old-scraper/.venv/Lib/site-packages/flask-3.1.0.dist-info").exists(), "{all}");
    assert!(shop.log.lock().unwrap().iter().any(|l| l.contains("target add wasm32-unknown-unknown")));
    // PATH is merged, and secrets do not travel this way.
    let k = m.key(Hive::User, "Environment").unwrap();
    let path: String = k.get_value("Path").unwrap();
    assert!(path.starts_with(r"C:\Mine\bin") && !path.contains("OldTools"), "{path}");
    assert!(k.get_value::<String, _>("SHOP_API_TOKEN").is_err());
    assert_eq!(m.key(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced").unwrap().get_value::<u32, _>("HideFileExt").unwrap(), 0);
    // It never says complete while the person still has things to do.
    assert_eq!(sum.overall, "attention", "{all}");
    assert!(tasks::open(&db).unwrap().iter().any(|t| t.kind == "browser_passwords") && sum.essentials);
    for r in exec::rows(&db, &run).unwrap() {
        assert!(!matches!(r.state, State::Failed | State::Partly | State::Pending | State::Running), "{all}");
        assert!(!r.message.is_empty(), "{} says nothing", r.step.id);
    }

    // Chocolatey came first and brought its package. Scoop is for the person, and its app waits for that.
    assert_eq!((by_name(&db, &run, "install:", "Chocolatey").state, by_name(&db, &run, "install:", "hexyl").state), (State::Done, State::Done), "{all}");
    let bat = by_name(&db, &run, "install:", "bat");
    assert_eq!((bat.state, bat.message.as_str()), (State::WaitingItem, "Waiting for Scoop."));
    fs::create_dir_all(home.join("scoop/apps/scoop/current")).unwrap();
    with(&s, &shop, &db, &Control::default(), |r| r.check_again(&run, &by_name(&db, &run, "person:", "Scoop").step.id)).unwrap();
    go(&s, &shop, &db, &run);
    assert_eq!(by_name(&db, &run, "install:", "bat").state, State::Done, "{}", show(&db, &run));

    // A second run finds everything in place and changes nothing.
    let done = everything(&s.new);
    let again = answered(&s, &shop, Request::default());
    assert!(!again.steps.iter().any(|s| matches!(s.action, Action::Install { .. })), "{:#?}", again.steps.iter().map(|s| &s.id).collect::<Vec<_>>());
    let run2 = exec::start(&db, &again, &again.hash).unwrap();
    go(&s, &shop, &db, &run2);
    assert_eq!(diff(&done, &everything(&s.new)), Vec::<String>::new());

    // And back: what was here before is exactly as it was.
    with(&s, &shop, &db, &Control::default(), |r| r.undo(&run2, None, &HashSet::new())).unwrap();
    let u = with(&s, &shop, &db, &Control::default(), |r| r.undo(&run, None, &HashSet::new())).unwrap();
    let left = diff(&before, &everything(&s.new));
    println!("{left:#?}\n{}", show(&db, &run));
    assert!(!left.iter().any(|l| l.starts_with("gone")), "{left:#?}");
    // Only what the apps made themselves is left, and it is listed for review.
    let listed: Vec<String> = exec::rows(&db, &run).unwrap().iter().flat_map(|r| r.result["left"].as_array().cloned().unwrap_or_default()).map(|t| t["path"].as_str().unwrap().to_string()).collect();
    for l in left.iter().filter(|l| !l.contains(".iterum-quarantine") && !l.contains(r"\.cargo") && !l.contains(r"\.rustup") && !l.starts_with("reg ")) {
        let p = s.new.root.join(l);
        assert!(listed.iter().any(|x| p.starts_with(x)) || p.is_dir() || l.contains("scoop"), "{l} is left and nobody says so: {listed:#?}");
    }
    assert_eq!(k.get_value::<String, _>("Path").unwrap(), r"C:\Mine\bin");
    assert!(install::present(m, &shop, s.man.items.iter().find(|i| i.name.contains("Visual Studio Code")).unwrap(), Policy::Latest).is_none());
    assert!(matches!(u.overall.as_str(), "undone" | "undo_left"), "{u:?}");
    // What the undo took away is not gone.
    let q = Quarantine { db: &db, m, data: &s.data }.list().unwrap();
    assert!(q.iter().any(|h| h.original.ends_with("todo.txt")) && q.iter().any(|h| h.original.ends_with("site")));
}

#[test]
fn failures_stay_apart_and_can_be_tried_again() {
    let s = setup();
    let mut shop = Shop::new(&s.new);
    shop.offline.lock().unwrap().insert("Python.Python.3.12".into(), 2);
    shop.offline.lock().unwrap().insert("Discord.Discord".into(), 99);
    shop.liars.insert("Microsoft.VisualStudioCode".into());
    let p = answered(&s, &shop, Request::default());
    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    let run = exec::start(&db, &p, &p.hash).unwrap();
    let sum = go(&s, &shop, &db, &run);
    let all = show(&db, &run);
    let code = "Microsoft Visual Studio Code";
    assert_eq!(by_name(&db, &run, "install:", "Python 3.12").state, State::Done, "a short outage is survived: {all}");
    let v = by_name(&db, &run, "install:", code);
    assert_eq!((v.state, v.code), (State::Failed, Some(Code::VerifyFailed)), "an installer is not believed: {all}");
    let waits = by_name(&db, &run, "packages:", code);
    assert_eq!((waits.state, waits.code), (State::WaitingItem, Some(Code::WaitingOnItem)), "{all}");
    assert!(waits.message.contains("Visual Studio Code") && sum.overall == "attention");
    assert_eq!(read(s.new.home().join("Desktop/todo.txt")), "milk", "the rest went on");
    let d = by_name(&db, &run, "install:", "Discord");
    assert_eq!((d.state, d.code), (State::Failed, Some(Code::NetworkUnavailable)), "{all}");

    let net = Pick { codes: vec![Code::NetworkUnavailable], ..Default::default() };
    assert_eq!((exec::retry_count(&db, &run, &net).unwrap(), exec::retry_count(&db, &run, &Pick::default()).unwrap()), (1, 2), "{all}");
    // Trying the same way again and again ends in advice.
    for _ in 0..2 {
        exec::retry(&db, &run, &net).unwrap();
        go(&s, &shop, &db, &run);
    }
    assert!(by_name(&db, &run, "install:", "Discord").message.contains("another source"));
    assert_eq!(exec::attempts(&db, &run, &d.step.id).unwrap().len(), 3);
    shop.offline.lock().unwrap().clear();
    shop.liars.clear();
    let installs = |shop: &Shop| shop.log.lock().unwrap().iter().filter(|l| l.contains("Python.Python.3.12") && l.starts_with("winget install")).count();
    let n = installs(&shop);
    assert_eq!(exec::retry(&db, &run, &Pick::default()).unwrap(), 2);
    let sum = go(&s, &shop, &db, &run);
    let all = show(&db, &run);
    assert_eq!(installs(&shop), n, "finished things are not installed again");
    assert_eq!(by_name(&db, &run, "packages:", code).state, State::Done, "what waited went on: {all}");
    assert!(sum.categories.iter().all(|c| c.failed == 0), "{all}");
}

#[test]
fn an_open_app_an_edited_file_and_a_stubborn_uninstaller() {
    let s = setup();
    let mut shop = Shop::new(&s.new);
    let code = "Microsoft Visual Studio Code";
    shop.open.lock().unwrap().push("code.exe".into());
    shop.sticky.insert("Microsoft.VisualStudioCode".into());
    let p = answered(&s, &shop, Request::default());
    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    let run = exec::start(&db, &p, &p.hash).unwrap();
    go(&s, &shop, &db, &run);
    let f = by_name(&db, &run, "files:", code);
    assert_eq!((f.state, f.code), (State::Failed, Some(Code::FileInUse)));
    shop.open.lock().unwrap().clear();
    exec::retry(&db, &run, &Pick { steps: vec![f.step.id.clone()], ..Default::default() }).unwrap();
    go(&s, &shop, &db, &run);
    assert!(state(&db, &run, &f.step.id).state.worked());

    let todo = s.new.home().join("Desktop/todo.txt");
    fs::write(&todo, "milk and bread").unwrap();
    let ids: HashSet<String> = exec::rows(&db, &run).unwrap().iter().filter(|r| r.step.name == "Desktop" || r.step.name == code).map(|r| r.step.id.clone()).collect();
    let see = exec::undo_preview(&db, &run, Some(&ids)).unwrap();
    assert!(see.iter().any(|u| u.level == plan::Undo::A) && see.iter().any(|u| u.level == plan::Undo::B));
    let undo = |shop: &Shop, also: &HashSet<PathBuf>| with(&s, shop, &db, &Control::default(), |r| r.undo(&run, Some(&ids), also)).unwrap();
    assert_eq!(undo(&shop, &HashSet::new()).overall, "undo_left");
    let desk = by_name(&db, &run, "files:", "Desktop");
    assert_eq!((desk.state, desk.code), (State::UndoStuck, Some(Code::ModifiedSince)));
    assert_eq!(read(todo.clone()), "milk and bread", "your changes are not taken away");
    let v = by_name(&db, &run, "install:", code);
    assert_eq!((v.state, v.code), (State::UndoStuck, Some(Code::UninstallerFailed)), "{}", v.message);
    let t = tasks::open(&db).unwrap().into_iter().find(|t| t.kind == "uninstall").unwrap();
    assert!(t.exact.iter().any(|e| e.1 == code));
    // The person uninstalls it, and allows the file to go.
    shop.sticky.clear();
    shop.winget(&["uninstall", "--id", "Microsoft.VisualStudioCode"].map(String::from));
    let v = with(&s, &shop, &db, &Control::default(), |r| r.check_again(&run, &v.step.id)).unwrap();
    assert_eq!(v.state, State::Undone, "{}", v.message);
    assert!(!tasks::open(&db).unwrap().iter().any(|t| t.kind == "uninstall"));
    undo(&shop, &HashSet::from([todo.clone()]));
    assert!(!todo.exists());
    // The shortcut it left behind can be reviewed and put away, and nothing that was not listed.
    let link = s.new.m.folder("start_menu").unwrap().join("Visual Studio Code.lnk");
    let r = with(&s, &shop, &db, &Control::default(), |r| r.clear(&run, &v.step.id, &[link.clone(), s.new.home().join("Desktop")])).unwrap();
    assert!(r[0].1.is_none() && r[1].1.is_some() && !link.exists() && s.new.home().join("Desktop").exists(), "{r:?}");
}

#[test]
fn an_older_version_that_was_here_is_not_simply_uninstalled() {
    let s = setup();
    let shop = Shop::new(&s.new);
    shop.winget(&["install", "--id", "Python.Python.3.12", "--version", "3.12.1"].map(String::from));
    let py = s.man.items.iter().find(|i| i.version == "3.12.8").unwrap().id.clone();
    let r = Request { items: Some([py.clone()].into()), versions: BTreeMap::from([(py, Policy::Exact)]), ..Default::default() };
    let p = answered(&s, &shop, r);
    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    let run = exec::start(&db, &p, &p.hash).unwrap();
    go(&s, &shop, &db, &run);
    assert_eq!(state(&db, &run, "install:").state, State::Done, "{}", show(&db, &run));
    with(&s, &shop, &db, &Control::default(), |r| r.undo(&run, None, &HashSet::new())).unwrap();
    let i = state(&db, &run, "install:");
    assert!(i.state == State::Undone && i.message.contains("3.12.1"), "{}", i.message);
    assert!(!shop.log.lock().unwrap().iter().any(|l| l.starts_with("winget uninstall")));
}

#[test]
fn the_person_decides_where_things_go_and_what_stays_out() {
    let s = setup();
    let shop = Shop::new(&s.new);
    let id = |n: &str| s.man.items.iter().find(|i| i.name.starts_with(n)).unwrap().id.clone();
    let mut t = Template::default();
    t.mappings.insert(r"D:\Projects".into(), s.new.c().join("Work").display().to_string());
    let r = Request {
        template: t,
        destinations: BTreeMap::from([(id("Photos"), s.new.c().join("My photos").display().to_string()), (id("Microsoft Visual Studio Code"), s.new.d().join("Code").display().to_string())]),
        items: Some(["Photos", "shop-api", "Documents", "Microsoft Visual Studio Code", "Environment variables"].map(id).into()),
        ..Default::default()
    };
    let p = answered(&s, &shop, r);
    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    let run = exec::start(&db, &p, &p.hash).unwrap();
    let sum = go(&s, &shop, &db, &run);
    let all = show(&db, &run);
    assert!(s.new.c().join("My photos/b.jpg").is_file() && s.new.c().join("Work/shop-api/new.js").is_file(), "{all}\n{:#?}", p.places);
    assert!(s.new.m.roaming().join("Code/User/settings.json").is_file() && !s.new.d().join("Code/settings.json").exists(), "settings stay where the app looks for them: {all}");
    assert!(s.new.d().join("Code/Code.exe").is_file(), "{all}\n{:#?}", shop.log.lock().unwrap());
    assert!(s.new.home().join("Documents/Uni/thesis.docx").is_file());
    assert!(!s.new.home().join("Documents/old-scraper").exists(), "a project that was not chosen stays out of its folder");
    assert!(!s.new.home().join("Desktop/todo.txt").exists());
    assert_eq!(sum.overall, "complete", "{all}");
}

#[test]
fn questions_block_the_start() {
    let s = setup();
    let shop = Shop::new(&s.new);
    put(s.new.home().join("Desktop/todo.txt"), "something else");
    let p = make(&s, &shop, &Request { mode: Mode::Smart, ..Default::default() });
    let q = p.questions.iter().find(|q| q.kind == "conflict").unwrap();
    assert_eq!((q.count, q.name.as_str()), (1, "Desktop"));
    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    assert!(!p.can_be_approved() && exec::start(&db, &p, &p.hash).is_err());
    assert!(p.space.iter().all(|x| x.enough) && !p.space.is_empty());
}

/// The part that is killed: carries on with the run in the folder named by the environment.
#[test]
#[ignore = "started by the test below"]
fn child() {
    let root = PathBuf::from(std::env::var("ITERUM_CHILD").unwrap());
    let j: serde_json::Value = serde_json::from_slice(&fs::read(root.join("run.json")).unwrap()).unwrap();
    let m: Machine = serde_json::from_value(j["machine"].clone()).unwrap();
    let pc = std::mem::ManuallyDrop::new(seeded::Pc::again(m, &root.join("new")));
    let repo = open_repo(&root.join("repo"));
    let snap = repo.snapshots().unwrap().remove(0);
    let man: Manifest = repo.record(&snap, "manifest").unwrap();
    let shop = Shop::new(&pc);
    let hands: &dyn Hands = &shop;
    let data = pc.m.local().join("Iterum");
    let db = Db::open(&data.join("iterum.db")).unwrap();
    let r = Runner { repo: &repo, snapshot: &snap, manifest: &man, db: &db, data: &data, hands, ctl: &Control::default(), tell: &|_| {}, pause: Duration::from_millis(1) };
    let run = j["run"].as_str().unwrap();
    if std::env::var_os("ITERUM_UNDO").is_some() { r.undo(run, None, &HashSet::new()).unwrap() } else { r.go(run).unwrap() };
}

#[test]
fn a_power_cut_at_any_moment_is_survived() {
    let exe = std::env::current_exe().unwrap();
    let s = setup();
    let root = s.dir.path().to_path_buf();
    let shop = Shop::new(&s.new);
    let r = Request { items: Some(s.man.items.iter().filter(|i| i.selected && i.kind != Kind::Project).map(|i| i.id.clone()).collect()), ..Default::default() };
    s.new.key(r"User\Environment").set_value("Path", &r"C:\Mine\bin").unwrap();
    let before = everything(&s.new);
    let p = answered(&s, &shop, r);
    let start = |undo: bool, after: u32| {
        let mut c = std::process::Command::new(&exe);
        c.args(["--exact", "child", "--ignored", "--nocapture"]).env("ITERUM_CHILD", &root).env("ITERUM_FAULT_AFTER", after.to_string()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        if undo {
            c.env("ITERUM_UNDO", "1");
        }
        c.status().unwrap().success()
    };
    let db = Db::open(&s.data.join("iterum.db")).unwrap();
    let run = exec::start(&db, &p, &p.hash).unwrap();
    fs::write(root.join("run.json"), serde_json::json!({ "machine": s.new.m, "run": run }).to_string()).unwrap();
    // One restore that is cut off again and again, at changing distances.
    let steps = [11, 17, 23, 13, 29, 19, 37, 14, 31];
    let mut cuts = 0;
    while !start(false, steps[cuts % steps.len()]) {
        cuts += 1;
        assert!(cuts < 400, "it never gets anywhere: {}", show(&db, &run));
    }
    assert!(cuts > 10, "{cuts}");
    let all = show(&db, &run);
    for r in exec::rows(&db, &run).unwrap() {
        assert!(r.state.worked() || r.state == State::NeedsYou || r.message == "Waiting for Scoop.", "{all}");
    }
    assert_eq!(read(s.new.home().join("Desktop/todo.txt")), "milk");
    assert!(exec::interrupted(&db).unwrap().is_empty());
    // The same for the way back.
    let mut cuts = 0;
    while !start(true, steps[cuts % steps.len()]) {
        cuts += 1;
        assert!(cuts < 400, "it never gets anywhere: {}", show(&db, &run));
    }
    let path: String = s.new.m.key(Hive::User, "Environment").unwrap().get_value("Path").unwrap();
    assert_eq!(path, r"C:\Mine\bin", "variables are put back even when the record was cut off");
    let left = diff(&before, &everything(&s.new));
    assert!(!left.iter().any(|l| l.starts_with("gone")) && !left.iter().any(|l| l.contains("Desktop") || l.ends_with("Code.exe")), "{left:#?}");
    let _ = files::boundary;
}
