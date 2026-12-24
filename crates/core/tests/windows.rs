//! Changes the PC it runs on: it installs and removes real apps, a driver and Windows features. So it
//! only starts on a PC that can be thrown away, which is what `ITERUM_THROWAWAY_PC=yes` says. GitHub
//! runs it on such a machine: `cargo test -p iterum-core --test windows -- --ignored --test-threads=1`.

use iterum_core::admin::Op;
use iterum_core::engine::Engine;
use iterum_core::env::{self, Change};
use iterum_core::hands::{Hands, Here};
use iterum_core::machine::Machine;
use iterum_core::{hardware, prefs, win};
use serde_json::{Value, json};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const LONG: Duration = Duration::from_secs(1200);

/// The real PC, with the real helper beside the test programs.
fn here() -> Here {
    assert_eq!(std::env::var("ITERUM_THROWAWAY_PC").as_deref(), Ok("yes"), "this test changes the PC. Only run it on one that can be thrown away");
    assert!(std::env::var_os("ITERUM_USE_HELPER").is_some(), "set ITERUM_USE_HELPER=1, so that administrator work goes through the helper");
    let exe = std::env::current_exe().unwrap();
    let helper = exe.ancestors().map(|d| d.join("iterum-helper.exe")).find(|p| p.is_file()).expect("build the helper first: cargo build -p iterum-helper");
    let mut h = Here::new().unwrap();
    h.helper_at = Some(helper);
    h
}
fn run(exe: &str, args: &[&str]) -> win::Ran {
    let r = win::run(exe, args, LONG).unwrap_or_else(|e| panic!("{exe} {args:?}: {e:?}"));
    println!("{exe} {args:?} → {}\n{}", r.code, r.both().trim());
    r
}

#[test]
#[ignore = "changes this PC"]
fn the_helper_does_its_work_as_administrator() {
    let h = here();
    let ask = |op: Op| h.admin(&op).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    assert_eq!(ask(Op::Hello)["admin"], true);

    // A variable of the PC, there and back.
    let name = "ITERUM_WINDOWS_TEST";
    let change = Change::Set { scope: env::MACHINE.into(), name: name.into(), value: "blue".into() };
    let before = serde_json::from_value(ask(Op::Variable { change: change.clone() })).unwrap();
    let value = || env::read(&Machine::here(), &[]).variables.into_iter().find(|v| v.name == name && v.scope == env::MACHINE).map(|v| v.value);
    assert_eq!(value().as_deref(), Some("blue"));
    ask(Op::VariableBack { change, before });
    assert_eq!(value(), None);

    // A file that another program holds shut can be read from a still picture of the drive.
    let d = tempfile::tempdir().unwrap();
    let f = d.path().canonicalize().unwrap().join("held.txt");
    fs::write(&f, "held").unwrap();
    let hold = fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&f).unwrap();
    assert!(fs::read(&f).is_err());
    let plain = PathBuf::from(f.to_str().unwrap().trim_start_matches(r"\\?\"));
    let s = ask(Op::Shadow { drive: plain.to_str().unwrap()[..2].into() });
    let seen = Path::new(s["at"].as_str().unwrap()).join(&plain.to_str().unwrap()[3..]);
    assert_eq!(fs::read_to_string(&seen).unwrap_or_else(|e| panic!("{}: {e}", seen.display())), "held");
    ask(Op::ShadowEnd { id: s["id"].as_str().unwrap().into() });
    assert!(fs::read(&seen).is_err(), "the picture is gone again");
    drop(hold);

    // A Windows feature, on and off.
    let on = || prefs::features(&Machine::here()).contains(&"TelnetClient".to_string());
    assert!(!on());
    ask(Op::Feature { name: "TelnetClient".into(), on: true });
    assert!(on());
    ask(Op::Feature { name: "TelnetClient".into(), on: false });
    assert!(!on());

    assert_eq!(h.admin(&Op::Feature { name: "SMB1Protocol".into(), on: true }).unwrap_err().code, iterum_core::format::Code::PolicyBlocked, "the list also counts on this side");
    println!("restore point: {:?}", h.admin(&Op::RestorePoint));
}

#[test]
#[ignore = "changes this PC"]
fn a_driver_is_saved_and_comes_back() {
    let (h, m) = (here(), Machine::here());
    let all = hardware::installed_drivers(&m).unwrap();
    println!("{:#?}", all.iter().map(|d| (&d.published, &d.original, &d.class)).collect::<Vec<_>>());
    let d = tempfile::tempdir().unwrap();
    // One that nothing uses right now, so that taking it out can't cut the PC off.
    let mut there = false;
    for x in &all {
        let to = d.path().join(&x.published);
        fs::create_dir_all(&to).unwrap();
        let saved = hardware::export(std::slice::from_ref(x), &to);
        assert!(saved.iter().all(|s| s.1.is_ok()), "{saved:?}");
        let inf = find(&to, &x.original).unwrap_or_else(|| panic!("{} is not in its export", x.original));
        if win::run("pnputil.exe", &["/delete-driver", &x.published], LONG).unwrap().code != 0 {
            continue; // In use.
        }
        let same = |d: &&hardware::Driver| d.original.eq_ignore_ascii_case(&x.original) && d.version == x.version;
        assert!(!hardware::installed_drivers(&m).unwrap().iter().any(|d| same(&d)));
        let r = h.admin(&Op::DriverAdd { inf }).unwrap();
        assert!(hardware::installed_drivers(&m).unwrap().iter().any(|d| same(&d) && r["published"] == d.published.as_str()), "{r}");
        println!("{} left and came back as {}", x.original, r["published"]);
        there = true;
        break;
    }
    if !there {
        println!("NOT TESTED: every one of the {} drivers here is in use", all.len());
    }
}
fn find(d: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(d).ok()?.flatten().find_map(|e| if e.path().is_dir() { find(&e.path(), name) } else { e.file_name().eq_ignore_ascii_case(name).then(|| e.path()) })
}

// ---- a whole run ---------------------------------------------------------------------------

struct App(Arc<Engine>);
impl App {
    #[track_caller]
    fn ask(&self, cmd: &str, a: Value) -> Value {
        self.0.call(cmd, a).unwrap_or_else(|e| panic!("{cmd}: {e:?}"))
    }
    #[track_caller]
    fn job(&self, cmd: &str, a: Value) -> Value {
        self.ask(cmd, a);
        self.0.wait().unwrap_or_else(|e| panic!("{cmd}: {e:?}")).result
    }
    fn found(&self) -> Vec<Value> {
        self.ask("found", json!({}))["items"].as_array().unwrap().clone()
    }
}

#[test]
#[ignore = "changes this PC"]
fn real_apps_and_a_linux_leave_and_come_back() {
    let h = here();
    let m = Machine::here();
    let d = tempfile::tempdir().unwrap();
    let get = |id: &str| assert!(run("winget", &["install", "--id", id, "--exact", "--source", "winget", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]).ok(), "{id} is needed for this test");

    // One app for everybody with an installer, one that is only unpacked for this person.
    get("Notepad++.Notepad++");
    get("ajeetdsouza.zoxide");
    let npp = m.folder("program_files").unwrap().join(r"Notepad++\notepad++.exe");
    let config = m.roaming().join(r"Notepad++\shortcuts.xml");
    let mine = "<NotepadPlus><InternalCommands /><Macros><Macro name=\"mine\" /></Macros></NotepadPlus>";
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, mine).unwrap();
    assert!(npp.is_file());

    // A small Linux, when the PC can run one.
    let linux = std::env::var("ITERUM_LINUX_ROOT").ok();
    let distro = "IterumTiny";
    if let Some(tar) = &linux {
        assert!(run("wsl.exe", &["--import", distro, d.path().join("tiny").to_str().unwrap(), tar]).ok());
        assert!(run("wsl.exe", &["-d", distro, "--", "sh", "-c", "echo tux > /root/mine.txt"]).ok());
    }

    let app = App(Engine::open(&d.path().join("data"), Arc::new(h), Box::new(|_, _| {})).unwrap());
    app.ask("settings_change", json!({ "with": { "looking": { "online": true } } }));
    let place = app.ask("place_new", json!({ "at": { "kind": "folder", "path": d.path().join("usb") }, "name": "Stick", "passphrase": "correct horse battery", "remember": true }))["place"]["id"].clone();
    println!("{:#}", app.job("scan", json!({})));

    let all = app.found();
    let named = |n: &str| all.iter().find(|i| i["name"].as_str().is_some_and(|x| x.to_lowercase().starts_with(n)) && matches!(i["kind"].as_str(), Some("app" | "tool" | "wsl"))).unwrap_or_else(|| panic!("{n} was not found among {:?}", all.iter().map(|i| &i["name"]).collect::<Vec<_>>()));
    let mut ours = vec![named("notepad++"), named("zoxide")];
    if linux.is_some() {
        ours.push(named("wsl: iterumtiny"));
    }
    println!("{ours:#?}");
    if linux.is_some() {
        assert!(ours[2]["facts"]["version"] == 1 && ours[2]["bytes"].as_u64() > Some(1 << 20), "{}", ours[2]);
    }
    assert!(ours[..2].iter().all(|i| i["source"]["kind"] == "winget"), "WinGet can bring both back");
    // Only these come along. Everything else on this PC belongs to GitHub.
    app.ask("choose", json!({ "ids": all.iter().map(|i| &i["id"]).collect::<Vec<_>>(), "on": false }));
    app.ask("choose", json!({ "ids": ours.iter().map(|i| &i["id"]).collect::<Vec<_>>(), "on": true }));
    let hold = fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&config).unwrap();
    let b = app.job("backup", json!({ "place": place, "open_files": true }));
    drop(hold);
    println!("{b:#}");
    assert!(b["good"] == true && b["problem_count"] == 0, "also the file that was held shut");

    // They are gone.
    assert!(run("winget", &["uninstall", "--id", "Notepad++.Notepad++", "--exact", "--silent", "--disable-interactivity"]).ok());
    assert!(run("winget", &["uninstall", "--id", "ajeetdsouza.zoxide", "--exact", "--silent", "--disable-interactivity"]).ok());
    let _ = fs::remove_dir_all(config.parent().unwrap());
    if linux.is_some() {
        assert!(run("wsl.exe", &["--unregister", distro]).ok());
    }
    assert!(!npp.exists() && !config.exists());

    // And back.
    app.job("scan", json!({}));
    app.job("restore_look", json!({ "place": place }));
    let mut r = json!({ "conflict": "keep", "destinations": {} });
    let plan = loop {
        let p = app.ask("plan", json!({ "request": r }));
        let q = p["questions"].as_array().unwrap().clone();
        if q.is_empty() {
            break p;
        }
        for q in q {
            assert!(q["options"][0]["path"].is_string() && r["destinations"][q["about"].as_str().unwrap()].is_null(), "{q:#}");
            r["destinations"][q["about"].as_str().unwrap()] = q["options"][0]["path"].clone();
        }
    };
    let did = |v: &Value, id: &str| v["steps"].as_array().unwrap().iter().any(|s| s["action"].to_string().contains(id));
    assert!(did(&plan, "Notepad++.Notepad++") && did(&plan, "ajeetdsouza.zoxide"), "{plan:#}");
    let done = app.job("restore_start", json!({ "hash": plan["hash"] }));
    let id = done["run"].clone();
    println!("{done:#}\n{:#}", app.ask("restore_rows", json!({ "run": id })));
    assert!(matches!(done["overall"].as_str(), Some("complete" | "attention")), "{}", done["message"]);
    assert!(npp.is_file(), "Notepad++ is installed again");
    assert_eq!(fs::read_to_string(&config).unwrap(), mine, "with its settings");
    assert!(run("winget", &["list", "--id", "ajeetdsouza.zoxide", "--exact"]).ok());
    if linux.is_some() {
        assert!(run("wsl.exe", &["-d", distro, "--", "cat", "/root/mine.txt"]).out.contains("tux"));
    }

    // Undo takes back exactly what the restore brought.
    let u = app.job("undo", json!({ "run": id }));
    println!("{u:#}\n{:#}", app.ask("restore_rows", json!({ "run": id })));
    assert!(!npp.exists(), "Notepad++ is gone again");
    assert!(!config.exists());
    assert!(!run("winget", &["list", "--id", "ajeetdsouza.zoxide", "--exact"]).ok());
    if linux.is_some() {
        assert!(!run("wsl.exe", &["--list", "--quiet"]).both().replace('\0', "").contains(distro));
    }
    app.0.close();
}
