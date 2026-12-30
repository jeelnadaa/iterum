//! Everything through the one door the window and the command line use, on made-up PCs.

mod seeded;

use iterum_core::engine::Engine;
use iterum_core::format::crypto::Kdf;
use iterum_core::format::{Code, Error, Result};
use iterum_core::hands::Hands;
use iterum_core::machine::{Hive, Machine};
use seeded::shop::{Setup, Shop, diff, everything, read, setup, unplugged};
use seeded::{Pc, put};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PASS: &str = "correct horse battery";

/// Hands that live as long as the engine's threads.
struct Lent(&'static Shop<'static>);
impl Hands for Lent {
    fn run(&self, exe: &str, a: &[String], dir: Option<&Path>, limit: Duration) -> Result<iterum_core::win::Ran> {
        self.0.run(exe, a, dir, limit)
    }
    fn install(&self, exe: &Path, a: &[String], limit: Duration, done: &dyn Fn() -> bool) -> Result<iterum_core::win::Ran> {
        self.0.install(exe, a, limit, done)
    }
    fn admin(&self, op: &iterum_core::admin::Op) -> Result<Value> {
        self.0.admin(op)
    }
    fn find(&self, n: &str) -> Option<PathBuf> {
        self.0.find(n)
    }
    fn machine(&self) -> Machine {
        self.0.machine()
    }
    fn open(&self, w: &str) -> Result<()> {
        self.0.open(w)
    }
    fn running(&self) -> Vec<String> {
        self.0.running()
    }
}

struct App {
    e: Arc<Engine>,
    shop: &'static Shop<'static>,
    said: Arc<Mutex<Vec<(String, Value)>>>,
}
impl App {
    fn on(m: &Machine, root: &Path, data: &Path) -> Self {
        // The real owner removes the registry keys. This one is never dropped.
        let pc: &'static Pc = Box::leak(Box::new(Pc::again(m.clone(), root)));
        let shop: &'static Shop<'static> = Box::leak(Box::new(Shop::new(pc)));
        let said: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let s = said.clone();
        let e = Engine::open(data, Arc::new(Lent(shop)), Box::new(move |w, v| s.lock().unwrap().push((w.into(), v.clone())))).unwrap();
        *e.kdf.lock().unwrap() = Some(Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1));
        Self { e, shop, said }
    }
    #[track_caller]
    fn ask(&self, cmd: &str, args: Value) -> Value {
        match self.e.call(cmd, args) {
            Ok(v) => v,
            Err(e) => panic!("{cmd}: {e:?}"),
        }
    }
    #[track_caller]
    fn no(&self, cmd: &str, args: Value) -> Error {
        self.e.call(cmd, args).expect_err(cmd)
    }
    /// A command that takes a while, and what came out of it.
    #[track_caller]
    fn job(&self, cmd: &str, args: Value) -> Value {
        self.ask(cmd, args);
        match self.e.wait() {
            Ok(j) => j.result,
            Err(e) => panic!("{cmd}: {e:?}"),
        }
    }
    /// Answers every question of a plan the first way that is offered.
    fn planned(&self) -> Value {
        let mut r = json!({ "conflict": "keep", "destinations": {} });
        for _ in 0..6 {
            let p = self.ask("plan", json!({ "request": r }));
            let q = p["questions"].as_array().unwrap();
            if q.is_empty() {
                return p;
            }
            for q in q {
                assert_eq!(q["kind"], "place", "{q:#}");
                r["destinations"][q["about"].as_str().unwrap()] = q["options"][0]["path"].clone();
            }
        }
        panic!("the questions never end");
    }
}
#[track_caller]
fn id<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("no {k} in {v:#}"))
}
#[track_caller]
fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not a list: {v:#}"))
}
#[track_caller]
fn pick<'a>(v: &'a Value, k: &str, is: impl Fn(&str) -> bool) -> &'a Value {
    list(v).iter().find(|x| x[k].as_str().is_some_and(&is)).unwrap_or_else(|| panic!("not among {:#?}", list(v).iter().map(|x| &x[k]).collect::<Vec<_>>()))
}
fn walk(d: &Path) -> Vec<PathBuf> {
    fs::read_dir(d).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
}
fn folder(p: PathBuf) -> Value {
    json!({ "kind": "folder", "path": p })
}

/// The old PC with a vault, a place without backups yet, and a finished look at it.
fn first_day(s: &Setup) -> (App, String, String) {
    let app = App::on(&s.old.m, &s.old.root, &s.old.m.local().join("Iterum"));
    app.ask("settings_change", json!({ "with": { "looking": { "online": false } } }));
    let rk = id(&app.ask("vault_create", json!({ "password": PASS })), "recovery").to_string();
    app.ask("vault_save", json!({ "entry": { "kind": "login", "title": "Shop", "fields": [{ "name": "Username", "kind": "text", "value": "sam" }, { "name": "Password", "kind": "hidden", "value": "s3cret-value" }] } }));
    let made = app.ask("place_new", json!({ "at": folder(s.dir.path().join("usb")), "name": "Stick", "passphrase": PASS, "remember": true }));
    assert!(made["recovery"].is_null(), "the paper that opens the vault opens this place too");
    let place = id(&made["place"], "id").to_string();
    let n = app.job("scan", json!({}));
    assert!(n["items"].as_u64().unwrap() > 40, "{n}");
    // The distribution needs a real WSL to be exported.
    let found = app.ask("found", json!({}));
    let wsl: Vec<&str> = list(&found["items"]).iter().filter(|i| i["kind"] == "wsl").map(|i| id(i, "id")).collect();
    app.ask("choose", json!({ "ids": wsl, "on": false }));
    (app, place, rk)
}

#[test]
fn from_the_first_start_to_a_safe_reset() {
    let s = setup();
    let (app, place, rk) = first_day(&s);
    assert_eq!(app.no("place_new", json!({ "at": folder(s.dir.path().join("x")), "passphrase": "short" })).code, Code::PolicyBlocked);
    assert_eq!(app.no("no_such_thing", json!({})).message, "Iterum has no “no_such_thing”");
    let v = app.job("wipe_check", json!({}));
    assert_eq!((id(&v, "result"), id(&v["checks"][0], "id")), ("not_ready", "backup"));

    // A backup, read back at once.
    let will = app.ask("preview_backup", json!({}));
    let b = app.job("backup", json!({ "place": place, "name": "Before the reset" }));
    assert_eq!([&b["checked"], &b["good"], &b["problem_count"], &b["vault"]], [&json!(true), &json!(true), &json!(0), &json!(true)], "{b:#}");
    assert_eq!([&b["stats"]["files"], &b["stats"]["bytes"]], [&will["files"], &will["bytes"]], "what was announced is what was saved");
    let all = app.ask("backups", json!({}));
    let one = &all["backups"][0];
    assert_eq!([&one["name"], &one["verified"], &one["copies"]], [&json!("Before the reset"), &json!(true), &json!(1)]);
    let snap = id(one, "id").to_string();

    // Looking inside, and one file out of it, never on top of another.
    let root = app.ask("look", json!({ "place": place }));
    assert!(list(&root).len() > 5, "{root:#}");
    let hits = app.ask("look_search", json!({ "place": place, "text": "thesis" }));
    let hit = &hits[0];
    assert!(id(hit, "path").ends_with("thesis.docx"), "{hit:#}");
    let to = s.dir.path().join("out");
    for name in ["thesis.docx", "thesis (2).docx"] {
        let o = app.job("look_out", json!({ "place": place, "picks": [{ "location": hit["location"], "path": hit["path"] }], "to": to }));
        assert_eq!(o["files"], 1, "{o:#}");
        assert_eq!(read(to.join(name)), "only copy");
    }
    let note = app.ask("look_search", json!({ "place": place, "text": "todo.txt" }))[0].clone();
    assert_eq!(app.ask("look_preview", json!({ "place": place, "location": note["location"], "path": note["path"] }))["text"], "milk");
    let f = app.ask("find", json!({ "text": "thesis" }));
    assert!(list(&f["found"]).iter().any(|x| x["place"] == place.as_str()), "{f:#}");

    // What changed since then.
    put(s.old.home().join("Desktop/todo.txt"), "milk and bread");
    app.job("scan", json!({}));
    let c = app.ask("compare", json!({ "place": place, "with": "now" }));
    assert!(list(&c["rows"]).iter().any(|r| r["path"] == "todo.txt" && r["change"] == "changed"), "{c:#}");

    // A second copy, then a single file, which is a place of its own.
    let far = id(&app.ask("place_new", json!({ "at": folder(s.dir.path().join("far")), "name": "Far", "passphrase": PASS }))["place"], "id").to_string();
    assert_eq!(app.job("copy", json!({ "place": place, "to": far }))["copied"], 1);
    assert_eq!(app.job("copy", json!({ "place": place, "to": far }))["copied"], 0, "it is there already");
    assert_eq!(app.ask("backups", json!({}))["backups"][0]["copies"], 2);
    let file = s.dir.path().join("one.iterum");
    let w = app.job("archive", json!({ "place": place, "file": file }));
    assert_eq!(list(&w["files"]).len(), 1);
    let at = json!({ "kind": "file", "path": file });
    assert_eq!(app.ask("place_look", json!({ "at": at }))["exists"], true);
    let single = id(&app.ask("place_open", json!({ "at": at, "passphrase": PASS }))["place"], "id").to_string();
    assert_eq!(list(&app.ask("look_search", json!({ "place": single, "text": "cat.jpg" }))).len(), 1);
    app.ask("backup", json!({ "place": single }));
    assert_eq!(app.e.wait().unwrap_err().code, Code::DestinationUnsupported);
    app.ask("place_forget", json!({ "id": single }));

    // Before the reset: the list says what is missing, and only real answers remove it.
    let missing = |v: &Value| list(&v["checks"]).iter().filter(|c| c["must"] == true && c["ok"] == false).cloned().collect::<Vec<_>>();
    let v = app.job("wipe_check", json!({}));
    let first = missing(&v);
    assert_eq!(v["result"], "not_ready", "{v:#}");
    assert!(first.iter().all(|c| c["id"] != "backup"), "it was read back: {v:#}");
    app.ask("drives_set", json!({ "drives": [{ "letter": "C:", "fate": "erase" }, { "letter": "D:", "fate": "erase" }], "confirmed": true }));
    app.job("backup", json!({ "place": place }));
    let v = app.job("wipe_check", json!({}));
    let left = missing(&v);
    for c in &left {
        println!("{}: {} {}", c["id"], c["title"], c["list"]);
    }
    assert!(left.len() < first.len() && left.iter().all(|c| c["can_accept"] == true || !c["button"].is_null()), "{v:#}");
    app.ask("accept", json!({ "ids": left.iter().map(|c| &c["id"]).collect::<Vec<_>>() }));
    let v = app.job("wipe_check", json!({}));
    assert_eq!(v["result"] == "not_ready", missing(&v).iter().any(|c| c["can_accept"] == false), "{v:#}");

    // The sheet names the places but no secret, unless it was picked and the password was just typed.
    let sheet = app.ask("sheet", json!({}));
    let sheet = sheet.as_str().unwrap();
    assert!(sheet.contains("Stick") && sheet.contains("Far") && !sheet.contains("s3cret-value") && !sheet.contains(&rk[..12]));
    let entry = app.ask("vault_list", json!({}))[0].clone();
    app.ask("vault_prove", json!({ "password": PASS }));
    assert!(app.ask("sheet", json!({ "entries": [entry["id"]] })).as_str().unwrap().contains("s3cret-value"));

    // A window that opens later sees the same.
    app.e.close();
    let data = s.old.m.local().join("Iterum");
    let sealed = fs::read(data.join("scan.dat")).unwrap();
    assert!(!sealed.windows(6).any(|w| w == b"thesis"), "the list of files is not readable for others");
    let app = App::on(&s.old.m, &s.old.root, &data);
    let st = app.ask("state", json!({}));
    assert_eq!([&st["places"], &st["vault"]["open"], &st["vault"]["exists"]], [&json!(2), &json!(false), &json!(true)]);
    let all = app.ask("backups", json!({}));
    assert_eq!(list(&all["closed"]).len(), 1, "Far was not to be remembered");
    assert_eq!(list(&all["closed"][0]["known"]).len(), 1, "but what was in it is still known");
    assert!(list(&all["backups"]).iter().any(|b| b["id"] == snap.as_str()));
    assert_eq!(app.no("place_open", json!({ "id": far, "passphrase": "something else" })).code, Code::AuthRequired);
    app.ask("place_open", json!({ "id": far, "recovery": rk }));
    assert_eq!(list(&app.ask("runs", json!({}))).iter().filter(|r| r["kind"] == "backup" && r["state"] == "ended").count(), 2);
}

#[test]
fn a_new_pc_gets_everything_back_and_can_give_it_up_again() {
    let s = setup();
    let (app, place, rk) = first_day(&s);
    app.job("backup", json!({ "place": place }));
    app.e.close();

    let app = App::on(&s.new.m, &s.new.root, &s.data);
    app.ask("settings_change", json!({ "with": { "looking": { "online": false } } }));
    put(s.new.home().join("Desktop/todo.txt"), "written here");
    let before = everything(&s.new);
    // Only the sheet of paper came along.
    let p = app.ask("place_open", json!({ "at": folder(s.dir.path().join("usb")), "recovery": rk }));
    let place = id(&p["place"], "id").to_string();
    assert_eq!(app.no("backup_vault", json!({ "place": place, "password": "wrong password" })).code, Code::AuthRequired);
    app.ask("backup_vault", json!({ "place": place, "password": rk }));
    let l = app.ask("vault_list", json!({}));
    assert_eq!(app.ask("vault_field", json!({ "id": l[0]["id"], "name": "Password" })), "s3cret-value");
    // Its own settings are offered, not simply taken.
    let o = app.ask("backup_settings", json!({ "place": place }));
    assert!(o.to_string().len() > 10, "{o}");

    app.job("restore_look", json!({ "place": place }));
    let about = app.ask("restore_about", json!({}));
    assert_eq!([&about["user"], &about["same_pc"], &about["vault"]], [&json!("sam"), &json!(false), &json!(true)]);
    let p = app.planned();
    assert_eq!(p["ok"], true, "{:#}", p["space"]);
    assert_eq!(diff(&before, &everything(&s.new)), Vec::<String>::new(), "nothing happens before the yes");
    app.no("restore_start", json!({ "hash": "another" }));
    let r = app.job("restore_start", json!({ "hash": p["hash"] }));
    let run = id(&r, "run").to_string();
    let rows = app.ask("restore_rows", json!({ "run": run }));
    for x in list(&rows["rows"]) {
        assert!(!matches!(id(x, "state"), "failed" | "partly" | "pending" | "running"), "{x:#}");
    }
    assert_eq!(read(s.new.home().join("Desktop/todo.txt")), "written here");
    assert_eq!(read(s.new.home().join("Documents/Uni/thesis.docx")), "only copy");
    assert_eq!(rows["summary"]["overall"], "attention");
    let t = app.ask("tasks", json!({}));
    app.ask("task_set", json!({ "id": t[0]["id"], "state": "done" }));
    {
        let said = app.said.lock().unwrap();
        assert!(said.iter().any(|(w, _)| w == "job") && said.iter().any(|(w, _)| w == "step"));
    }
    // The report is for somebody else, so it holds no names and folders.
    let rep = app.ask("run_report", json!({ "run": run }));
    let rep = rep.as_str().unwrap();
    assert!(rep.contains("restore") && !rep.contains("samira") && !rep.contains("MADE-UP"), "{rep}");
    // The answers are still there when the wizard opens again.
    assert_eq!(app.job("restore_look", json!({ "place": place }))["asked"]["conflict"], "keep");

    // The check of this PC finds what went missing and brings it back through the same steps.
    fs::remove_file(s.new.home().join("Documents/Uni/thesis.docx")).unwrap();
    app.job("health_check", json!({}));
    let h = app.ask("health", json!({}));
    let c = list(&h["checks"]).iter().find(|c| c["fix"].is_object() && id(c, "id").ends_with("folder:documents")).unwrap_or_else(|| panic!("{h:#}"));
    app.job("health_fix", json!({ "id": c["id"] }));
    assert_eq!(read(s.new.home().join("Documents/Uni/thesis.docx")), "only copy");

    app.ask("undo_preview", json!({ "run": run }));
    app.job("undo", json!({ "run": run }));
    assert!(!s.new.home().join("Documents/Uni/thesis.docx").exists());
    assert_eq!(read(s.new.home().join("Desktop/todo.txt")), "written here");
    let gone: Vec<String> = diff(&before, &everything(&s.new)).into_iter().filter(|l| l.starts_with("gone")).collect();
    assert_eq!(gone, Vec::<String>::new());
    let q = app.ask("quarantine", json!({}));
    let back = app.ask("quarantine_back", json!({ "id": q[0]["id"] }));
    assert!(Path::new(back.as_str().unwrap()).exists());
}

#[test]
fn one_thing_at_a_time_and_every_stop_is_clean() {
    let s = setup();
    let (app, place, _) = first_day(&s);
    for n in 0..400usize {
        let noise: Vec<u8> = (0..40u64).flat_map(|k| *blake3::hash(&(n as u64 * 1000 + k).to_le_bytes()).as_bytes()).collect();
        put(s.old.home().join(format!("Documents/many/{n}.bin")), noise.repeat(30));
    }
    app.job("scan", json!({}));
    app.ask("backup", json!({ "place": place }));
    assert_eq!(app.no("scan", json!({})).code, Code::WaitingOnItem);
    app.ask("job_pause", json!({}));
    assert_eq!(app.ask("job", json!({}))["state"], "paused");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(app.ask("job", json!({}))["state"], "paused");
    app.ask("job_stop", json!({}));
    app.e.wait().unwrap_err();
    assert_eq!(app.ask("job", json!({}))["state"], "stopped");
    assert_eq!(app.ask("runs", json!({}))[0]["state"], "stopped");
    assert_eq!(app.ask("backups", json!({}))["backups"], json!([]), "half a backup is no backup");
    // The next one goes on, and is whole.
    let b = app.job("backup", json!({ "place": place, "check": "full" }));
    assert_eq!(b["good"], true, "{b:#}");

    // Damage on the drive is found, named, and repaired from what is still here.
    let pack = walk(&s.dir.path().join("usb")).into_iter().filter(|p| p.display().to_string().contains("packs")).max_by_key(|p| fs::metadata(p).unwrap().len()).unwrap();
    let mut bytes = fs::read(&pack).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 0x40;
    let _ = std::process::Command::new("attrib").arg("-r").arg(&pack).status();
    fs::write(&pack, bytes).unwrap();
    let v = app.job("verify", json!({ "place": place }));
    assert_eq!(v["good"], false);
    assert!(!list(&v["affected"]).is_empty(), "{v:#}");
    let row = app.ask("backups", json!({}))["backups"][0].clone();
    assert!(row["verified"] == false && !list(&row["damaged"]).is_empty(), "{row:#}");
    app.job("place_repair", json!({ "place": place }));
    let b = app.job("backup", json!({ "place": place }));
    assert_eq!([&b["good"], &b["checked"]], [true, true], "{b:#}");
    assert_eq!(app.job("verify", json!({ "place": place }))["good"], true);

    // Backups go to the trash, can come back, and leave for good after a week or a clear yes.
    let old = id(&app.ask("backups", json!({}))["backups"][1], "id").to_string();
    let trashed = || list(&app.ask("backups", json!({}))["backups"]).iter().filter(|b| !b["trashed"].is_null()).count();
    app.ask("trash", json!({ "place": place, "id": old }));
    assert_eq!(trashed(), 1);
    app.ask("untrash", json!({ "place": place, "id": old }));
    assert_eq!(trashed(), 0);
    app.ask("trash", json!({ "place": place, "id": old }));
    assert_eq!(app.job("cleanup", json!({ "place": place }))["snapshots"], 0, "a week to change one's mind");
    assert_eq!(app.job("cleanup", json!({ "place": place, "now": true }))["snapshots"], 1);
    assert_eq!(app.job("verify", json!({ "place": place }))["good"], true);
}

#[test]
fn schedules_run_by_themselves_and_leave_new_things_for_a_person() {
    let s = setup();
    let (app, place, _) = first_day(&s);
    app.job("backup", json!({ "place": place }));
    let far = id(&app.ask("place_new", json!({ "at": folder(s.dir.path().join("far")), "passphrase": PASS }))["place"], "id").to_string();
    assert_eq!(app.no("schedule_set", json!({ "schedule": { "place": far, "on": true, "when": "daily" } })).code, Code::AuthRequired, "nobody could type its passphrase");
    let sc = app.ask("schedule_set", json!({ "schedule": { "place": place, "on": true, "when": "daily" } }));
    // Otherwise it practises a restore when nobody uses the PC that runs this test.
    app.ask("settings_change", json!({ "with": { "backup": { "drill_days": 0 } } }));
    app.e.tick().unwrap();
    assert!(!app.e.is_busy(), "a new schedule does not start at once");
    // The PC was off for days.
    let mut v = app.ask("settings", json!({}));
    (v["schedules"][0]["last_try"], v["schedules"][0]["last_good"]) = (json!(1), json!(1));
    app.e.db().set("settings", &v).unwrap();
    put(s.old.home().join("Pictures/2024/dog.jpg"), "woof");
    s.old.app("User", "Newcomer", &[("DisplayName", "Newcomer"), ("DisplayVersion", "1.0"), ("Publisher", "Example")]);
    app.e.tick().unwrap();
    let j = app.e.wait().unwrap();
    assert_eq!((j.kind.as_str(), &j.result["scheduled"]), ("backup", &json!(true)));
    assert!(list(&j.result["waiting"]).iter().any(|w| w == "Newcomer"), "{:#}", j.result);
    assert_eq!(list(&app.ask("look_search", json!({ "place": place, "text": "dog.jpg" }))).len(), 1, "new files in a known folder come along");
    let row = app.ask("schedules", json!({}))[0].clone();
    assert!(row["schedule"]["last_good"].as_i64().unwrap() > 1000 && row["schedule"]["id"] == sc["id"], "{row:#}");
    app.e.tick().unwrap();
    assert!(!app.e.is_busy());
    app.ask("schedule_remove", json!({ "id": sc["id"] }));
    assert_eq!(app.ask("schedules", json!({})), json!([]));
    // Warnings can wait, and then they are quiet.
    for w in list(&app.ask("warnings", json!({}))) {
        app.ask("warning_later", json!({ "id": w["id"], "days": 7 }));
    }
    assert_eq!(app.ask("warnings", json!({})), json!([]));
}

#[test]
fn the_vault_the_paper_and_its_parts() {
    let s = setup();
    let (app, place, rk) = first_day(&s);
    let pc = &s.old;
    app.ask("vault_lock", json!({}));
    assert_eq!(app.no("vault_list", json!({})).code, Code::AuthRequired);
    assert_eq!(app.no("vault_unlock", json!({ "password": "wrong password" })).code, Code::AuthRequired);
    app.ask("vault_unlock_recovery", json!({ "recovery": rk }));
    assert_eq!(app.ask("recovery_show", json!({}))["recovery"], rk);

    // Any two of three friends.
    let parts = app.ask("shares_make", json!({ "needed": 2, "of": 3 }));
    let t = |n: usize| parts[n]["text"].clone();
    assert_eq!(app.ask("shares_join", json!({ "parts": [t(2), t(0)] }))["recovery"], rk);
    app.no("shares_join", json!({ "parts": [t(1)] }));
    app.ask("vault_lock", json!({}));
    app.ask("vault_unlock_recovery", json!({ "parts": [t(0), t(1)] }));

    // A new paper for the vault and every open place. The old one is worth nothing then.
    app.ask("vault_prove", json!({ "password": PASS }));
    let n = app.ask("recovery_new", json!({}));
    assert_eq!([&n["changed"], &n["left"]], [&json!(["Stick"]), &json!([])]);
    let new = id(&n, "recovery").to_string();
    assert_ne!(new, rk);
    app.no("recovery_check", json!({ "recovery": rk }));
    app.ask("recovery_check", json!({ "recovery": new }));
    let path = s.dir.path().join("usb");
    assert_eq!(app.no("place_open", json!({ "at": folder(path.clone()), "recovery": rk })).code, Code::AuthRequired);
    assert_eq!(id(&app.ask("place_open", json!({ "at": folder(path), "recovery": new }))["place"], "id"), place, "it is still the same place");
    app.no("vault_password", json!({ "old": "wrong password", "new": "another long one" }));
    app.ask("vault_password", json!({ "old": PASS, "new": "another long one" }));
    app.ask("vault_lock", json!({}));
    app.no("vault_unlock", json!({ "password": PASS }));
    app.ask("vault_unlock", json!({ "password": "another long one" }));
    app.ask("place_passphrase", json!({ "id": place, "old": PASS, "new": "a new passphrase" }));
    app.no("prove", json!({ "place": place, "passphrase": PASS }));
    app.ask("prove", json!({ "place": place, "passphrase": "a new passphrase" }));

    // Entries: change, look at what was before, go back.
    let e = app.ask("vault_list", json!({}))[0].clone();
    app.ask("vault_save", json!({ "entry": { "id": e["id"], "kind": "login", "title": "Shop", "fields": [{ "name": "Username", "kind": "text", "value": "sam" }, { "name": "Password", "kind": "hidden", "value": "changed" }] } }));
    let v = app.ask("vault_versions", json!({ "id": e["id"] }));
    assert_eq!(list(&v).len(), 1);
    app.ask("vault_revert", json!({ "id": e["id"], "rev": v[0]["rev"] }));
    assert_eq!(app.ask("vault_field", json!({ "id": e["id"], "name": "Password" })), "s3cret-value");

    // Many at once, from text and from another program's export.
    let look = app.ask("vault_paste_look", json!({ "text": "sam@example.com:hunter22\nno password here" }));
    assert_eq!([&look[0]["sure"], &look[1]["sure"]], [true, false]);
    app.ask("vault_paste", json!({ "service": "Mail", "rows": [look[0]] }));
    let csv = put(pc.home().join("Downloads/export.csv"), "name,url,username,password\nExample,https://example.com,sam,pw-1\n");
    assert_eq!(app.ask("vault_csv_look", json!({ "path": csv }))["count"], 1);
    app.no("pass_shred", json!({ "path": csv }));
    app.ask("vault_csv", json!({ "path": csv }));
    let other = put(pc.home().join("Downloads/letter.txt"), "mine");
    app.no("pass_shred", json!({ "path": other }));
    app.ask("pass_shred", json!({ "path": csv }));
    assert!(!csv.exists() && other.exists());
    assert_eq!(list(&app.ask("vault_list", json!({}))).len(), 3);
    let small = put(pc.home().join("Documents/codes.txt"), "1111 2222");
    let f = app.ask("vault_file", json!({ "path": small }));
    let kept = app.ask("vault_save", json!({ "entry": { "kind": "file", "title": "Codes", "fields": [{ "name": f["name"], "kind": "file", "value": f["value"] }] } }));
    let to = s.dir.path().join("codes back.txt");
    app.ask("vault_file_save", json!({ "id": kept, "name": "codes.txt", "to": to }));
    assert_eq!(read(to), "1111 2222");
    assert_eq!(app.ask("generate", json!({ "length": 24, "symbols": true })).as_str().unwrap().len(), 24);
    assert_eq!(app.ask("vault", json!({}))["saved"], false, "there is no backup yet");
    app.job("backup", json!({ "place": place }));
    assert_eq!(app.ask("vault", json!({}))["saved"], true);

    // Only the vault, without looking at anything else. It is no stand-in for a whole backup.
    let whole = app.ask("state", json!({}))["last_backup"].clone();
    app.ask("vault_delete", json!({ "id": kept }));
    let r = app.job("backup", json!({ "place": place, "only": "vault", "name": "Only the vault" }));
    assert_eq!([&r["stats"]["files"], &r["vault"], &r["checked"]], [&json!(0), &json!(true), &json!(true)], "{r:#}");
    assert_eq!(app.ask("vault", json!({}))["saved"], true);
    assert_eq!(app.ask("state", json!({}))["last_backup"], whole);
}

#[test]
fn a_setup_for_a_friend_and_an_old_disk() {
    let s = setup();
    let (app, ..) = first_day(&s);
    let d = app.ask("share_draft", json!({ "name": "My tools" }));
    let text = id(&d, "text").to_string();
    assert!(text.contains("Microsoft.VisualStudioCode") && d["findings"] == json!([]), "{d:#}");
    let file = s.dir.path().join("tools.yaml");
    let bad = text.replacen("My tools", "sam@example.com", 1);
    assert_eq!(list(&app.ask("share_look", json!({ "text": bad }))).len(), 1);
    assert_eq!(app.no("share_save", json!({ "text": bad, "to": file })).code, Code::PolicyBlocked);
    app.ask("share_save", json!({ "text": text, "to": file }));
    app.e.close();

    let friend = App::on(&s.new.m, &s.new.root, &s.data);
    friend.ask("settings_change", json!({ "with": { "looking": { "online": false } } }));
    let o = friend.ask("share_open", json!({ "path": file }));
    assert_eq!(o["name"], "My tools");
    friend.job("restore_look", json!({ "place": o["place"], "snapshot": o["snapshot"] }));
    let p = friend.planned();
    let r = friend.job("restore_start", json!({ "hash": p["hash"] }));
    let rows = friend.ask("restore_rows", json!({ "run": r["run"] }));
    let code = list(&rows["rows"]).iter().find(|r| id(&r["step"], "name").contains("Visual Studio Code")).unwrap_or_else(|| panic!("{rows:#}"));
    assert_eq!(code["state"], "done", "{code:#}");
    assert!(list(&friend.ask("places", json!({}))).is_empty(), "somebody's setup is no backup place");
    friend.e.close();

    // The old disk in the new PC: found, read, and saved like a PC.
    let (here, root) = unplugged(&s);
    let x = App::on(&here, &s.new.root, &s.data);
    let f = x.ask("rescue_find", json!({}));
    let old = pick(&f["found"], "computer", |c| c == "OLD-PC").clone();
    assert_eq!(old["root"], json!(root));
    let who = pick(&old["people"], "name", |n| n == s.old.m.user);
    let n = x.job("rescue_open", json!({ "root": root, "profile": who["profile"] }));
    assert!(n["items"].as_u64().unwrap() > 40, "{n}");
    assert_eq!(x.no("found", json!({})).code, Code::NeverSeen, "this PC itself was not looked at");
    let found = x.ask("found", json!({ "from": "old" }));
    let wsl: Vec<&str> = list(&found["items"]).iter().filter(|i| i["kind"] == "wsl").map(|i| id(i, "id")).collect();
    x.ask("choose", json!({ "ids": wsl, "on": false, "from": "old" }));
    let at = folder(s.dir.path().join("rescued"));
    let place = id(&x.ask("place_new", json!({ "at": at, "passphrase": PASS }))["place"], "id").to_string();
    let b = x.job("backup", json!({ "place": place, "from": "old" }));
    assert_eq!([&b["good"], &b["problem_count"]], [&json!(true), &json!(0)], "{b:#}");
    assert_eq!(x.ask("backups", json!({}))["backups"][0]["computer"], "OLD-PC");
    assert_eq!(x.ask("place_look", json!({ "at": at }))["exists"], true);
    x.e.close();
}

#[test]
fn this_pc_its_settings_and_recipes() {
    let s = setup();
    let (app, place, _) = first_day(&s);
    let pc = &s.old;
    // PATH and variables, each change with a way back.
    let path = || pc.m.key(Hive::User, "Environment").unwrap().get_value::<String, _>("Path").unwrap();
    let was = path();
    let dead = pc.c().join("OldTools/bin").display().to_string();
    let change = serde_json::to_value(iterum_core::env::Change::RemovePath { scope: "user".into(), path: dead }).unwrap();
    app.ask("environment_change", json!({ "changes": [change] }));
    assert!(!path().contains("OldTools"));
    let c = app.ask("environment", json!({}))["changes"].clone();
    app.ask("environment_undo", json!({ "id": c[0]["id"] }));
    assert_eq!(path(), was);
    app.no("environment_undo", json!({ "id": c[0]["id"] }));
    assert!(app.ask("what_runs", json!({ "name": "zz" }))[0].as_str().unwrap().ends_with("zz.exe"));

    // A folder that nobody could have guessed.
    put(pc.c().join("Odd place/model.bin"), "weights");
    let i = app.ask("add_item", json!({ "path": pc.c().join("Odd place") }));
    app.job("scan", json!({}));
    let found = app.ask("found", json!({}));
    assert_eq!(pick(&found["items"], "id", |n| n == id(&i, "id"))["selected"], true, "it is still there after the next look");
    // And a program tied to a folder by hand.
    let label = pick(&found["items"], "name", |n| n.contains("label-printer")).clone();
    app.ask("touch", json!({ "id": label["id"], "with": { "folders": [pc.c().join("xfer")] } }));
    assert!(pick(&app.ask("found", json!({}))["items"], "id", |n| n == id(&label, "id")).to_string().contains("xfer"));
    app.job("backup", json!({ "place": place }));
    assert_eq!(list(&app.ask("look_search", json!({ "place": place, "text": "model.bin" }))).len(), 1);

    // A recipe is tried first, and one that wants to run something is refused.
    let mut own = iterum_core::recipes::BUILT_IN[0].clone();
    assert_eq!(app.no("recipe_keep", json!({ "yaml": iterum_core::recipes::to_yaml(&own).unwrap() })).code, Code::PreexistingItem);
    own.id = "mine.vscode".into();
    let own = iterum_core::recipes::to_yaml(&own).unwrap();
    app.ask("recipe_try", json!({ "yaml": own }));
    app.ask("recipe_keep", json!({ "yaml": own }));
    assert_eq!(list(&app.ask("recipes", json!({}))["own"]).len(), 1);
    app.no("recipe_try", json!({ "yaml": format!("{own}\nrun: format c:") }));

    // Nobody knows where the label printer keeps its settings. So Iterum watches it once.
    app.job("habits_begin", json!({ "name": id(&label, "name") }));
    assert_eq!(app.ask("habits", json!({}))["on"]["name"], label["name"]);
    std::thread::sleep(Duration::from_millis(30));
    let kept = pc.m.roaming().join("Label Works/label-printer/paper.ini");
    put(kept.clone(), "size=A6");
    put(pc.m.local().join("Something Busy/state"), "1");
    app.job("habits_end", json!({}));
    let seen = app.ask("habits", json!({}))["found"].clone();
    assert!(app.ask("habits", json!({}))["on"].is_null());
    let mine = pick(&seen["changes"], "path", |p| p == "Label Works/label-printer").clone();
    assert_eq!((mine["grade"].as_str(), pick(&seen["changes"], "path", |p| p == "Something Busy")["grade"].as_str()), (Some("likely"), Some("uncertain")));
    app.ask("habits_keep", json!({ "name": seen["name"], "changes": [mine] }));
    app.job("scan", json!({}));
    assert!(pick(&app.ask("found", json!({}))["items"], "id", |n| n == id(&label, "id"))["parts"].to_string().contains("Label Works"));
    app.job("backup", json!({ "place": place }));
    assert_eq!(list(&app.ask("look_search", json!({ "place": place, "text": "paper.ini" }))).len(), 1);

    // Iterum's own settings to another PC and back.
    let file = s.dir.path().join("own.json");
    app.ask("settings_change", json!({ "with": { "look": { "theme": "night" } } }));
    app.no("settings_change", json!({ "with": { "look": { "theme": "purple" } } }));
    app.ask("own_export", json!({ "to": file }));
    assert!(!read(file.clone()).contains("s3cret"));
    let other = App::on(&s.new.m, &s.new.root, &s.data);
    let offer = other.ask("own_offer", json!({ "path": file }));
    println!("{offer:#}");
    let groups: Vec<Value> = list(&offer["groups"]).iter().map(|g| g["id"].clone()).collect();
    other.ask("own_take", json!({ "path": file, "groups": groups }));
    assert_eq!(other.ask("settings", json!({}))["look"]["theme"], "night");
    other.ask("own_undo", json!({}));
    assert_ne!(other.ask("settings", json!({}))["look"]["theme"], "night");
    // Not every word is a command, and none can be smuggled into “open”.
    assert_eq!(app.no("open", json!({ "what": "calc.exe" })).code, Code::PolicyBlocked);
    assert!(app.shop.log.lock().unwrap().iter().all(|l| !l.contains("calc")));
}

#[test]
fn keys_are_found_kept_missed_and_put_back() {
    let s = setup();
    let (app, place, _) = first_day(&s);
    app.job("backup", json!({ "place": place }));
    let state = |app: &App, name: &str| id(pick(&app.ask("keys", json!({}))["here"], "name", |n| n.starts_with(name)), "state").to_string();
    assert_eq!((state(&app, "id_ed25519"), state(&app, "shop.key")), ("nowhere".into(), "nowhere".into()));
    let check = |app: &App| pick(&app.job("wipe_check", json!({}))["checks"], "id", |i| i == "keys").clone();
    let c = check(&app);
    assert!(c["ok"] == false && c["can_accept"] == false && c["list"].to_string().contains("shop.key"), "{c:#}");
    let warns = |app: &App| list(&app.ask("warnings", json!({}))).iter().any(|w| w["id"] == "keys");
    assert!(warns(&app));

    // A closed vault takes nothing, and the list needs no open one.
    app.ask("vault_lock", json!({}));
    let k = app.ask("keys", json!({}));
    assert!(k["back"].is_null() && list(&k["here"]).len() >= 4);
    let pick_all: Vec<&Value> = list(&k["here"]).iter().filter(|x| x["key"]["weight"] != "easy").map(|x| &x["id"]).collect();
    assert_eq!(app.no("keys_keep", json!({ "ids": pick_all })).code, Code::AuthRequired);
    app.ask("vault_unlock", json!({ "password": PASS }));
    let r = app.ask("keys_keep", json!({ "ids": pick_all }));
    assert_eq!((r["kept"].as_u64(), list(&r["failed"]).len()), (Some(pick_all.len() as u64), 0));
    assert_eq!(state(&app, "shop.key"), "vault");
    assert!(!warns(&app) && check(&app)["ok"] == false, "the vault itself could still be lost");
    app.job("backup", json!({ "place": place, "only": "vault" }));
    app.ask("vault_lock", json!({}));
    assert_eq!((state(&app, "shop.key"), state(&app, "Sign-in for npm")), ("safe".into(), "nowhere".into()));
    assert_eq!(check(&app)["ok"], true);
    // Changed since then: the old one in the vault is not good enough.
    let at = s.old.home().join(".tauri/shop.key");
    let was = read(at.clone());
    put(at.clone(), was.replacen("dW50", "dW50dW50", 1));
    assert_eq!(state(&app, "shop.key"), "changed");
    put(at, was.clone());
    app.ask("vault_unlock", json!({ "password": PASS }));
    app.job("backup", json!({ "place": place }));
    // Nothing of a key is in what the scan wrote down.
    assert!(!app.ask("found", json!({})).to_string().contains(&was));
    app.e.close();

    let app = App::on(&s.new.m, &s.new.root, &s.data);
    app.ask("settings_change", json!({ "with": { "looking": { "online": false } } }));
    let place = id(&app.ask("place_open", json!({ "at": folder(s.dir.path().join("usb")), "passphrase": PASS }))["place"], "id").to_string();
    app.job("restore_look", json!({ "place": place }));
    let p = app.planned();
    let step = pick(&p["steps"], "id", |i| i == "person:keys");
    assert!(id(step, "detail").contains("from your vault"), "{step:#}");
    app.job("restore_start", json!({ "hash": p["hash"] }));
    let task = |app: &App| list(&app.ask("tasks", json!({}))).iter().find(|t| t["kind"] == "key").cloned().unwrap();
    assert_eq!((id(&task(&app), "state"), task(&app)["buttons"][0]["with"].as_str()), ("open", Some("vault/keys")));
    app.ask("backup_vault", json!({ "place": place, "password": PASS }));
    let back = app.ask("keys", json!({}))["back"].clone();
    assert_eq!(list(&back).len(), pick_all.len());
    for b in list(&back) {
        assert_eq!(app.ask("keys_back", json!({ "entry": b["entry"] }))["state"], "here", "{b:#}");
    }
    assert_eq!(read(s.new.home().join(".tauri/shop.key")), was);
    assert_eq!(read(s.new.home().join(".ssh/id_ed25519")), read(s.old.home().join(".ssh/id_ed25519")));
    assert_eq!(id(&task(&app), "state"), "done", "the task closes itself");
}

#[test]
fn files_that_get_encrypted_raise_an_alarm_and_nothing_is_cleaned_up() {
    let s = setup();
    let photo = |n: usize| s.old.home().join(format!("Documents/Photos/{n}.jpg"));
    for n in 0..30 {
        put(photo(n), [&b"\xFF\xD8\xFF\xE0"[..], &[n as u8; 300]].concat());
    }
    let (app, place, _) = first_day(&s);
    let good = app.job("backup", json!({ "place": place }))["snapshot"].clone();
    assert!(app.ask("alarm", json!({})).is_null());
    for n in 0..30 {
        put(photo(n), [n as u8 ^ 0x5A; 300]);
    }
    for _ in 0..2 {
        app.job("scan", json!({}));
        assert_eq!(app.job("backup", json!({ "place": place }))["much_changed"], true);
        put(photo(1), [0x33; 300]);
    }
    let a = app.ask("alarm", json!({}));
    assert_eq!([&a["kind"], &a["before"], &a["pinned"]], [&json!("ruined"), &good, &json!(true)], "{a:#}");
    let pinned = |app: &App| list(&app.ask("backups", json!({}))["backups"]).iter().filter(|b| b["pinned"] == true).map(|b| b["id"].clone()).collect::<Vec<_>>();
    assert_eq!(pinned(&app), [good]);
    let w = app.ask("warnings", json!({}));
    assert!(w[0]["id"] == "much" && w[0]["bad"] == true && id(&w[0], "title").contains("encrypting"), "{w:#}");
    assert_eq!(app.no("cleanup", json!({ "place": place })).code, Code::PolicyBlocked);
    app.ask("alarm_over", json!({}));
    assert!(app.ask("alarm", json!({})).is_null() && pinned(&app).is_empty());
    app.job("cleanup", json!({ "place": place }));
}

/// `ITERUM_DAV_SERVER` is the path to `dufs`, a file server that speaks WebDAV.
#[test]
#[ignore = "needs a WebDAV server"]
fn an_online_folder_is_a_place_like_any_other() {
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let s = setup();
    let store = s.dir.path().join("cloud");
    fs::create_dir_all(&store).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let exe = std::env::var("ITERUM_DAV_SERVER").expect("ITERUM_DAV_SERVER names the test server");
    let _server = Server(std::process::Command::new(exe).args(["--bind", "127.0.0.1", "--port", &port.to_string(), "--allow-all", "--auth", "sam:word@/:rw"]).arg(&store).stdout(std::process::Stdio::null()).spawn().unwrap());
    let start = std::time::Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed().as_secs() < 20, "the server did not start");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let at = json!({ "kind": "dav", "url": format!("http://127.0.0.1:{port}/pc"), "user": "sam" });

    let (app, ..) = first_day(&s);
    assert_eq!(app.no("place_look", json!({ "at": at, "secret": "wrong" })).code, Code::AuthRequired);
    assert_eq!(app.ask("place_look", json!({ "at": at, "secret": "word" }))["exists"], false);
    let p = app.ask("place_new", json!({ "at": at, "name": "Cloud", "passphrase": PASS, "secret": "word", "remember": true }))["place"].clone();
    assert!(p["connected"] == true && p["needs_secret"] == false && !p.to_string().contains("word\""), "{p:#}");
    let b = app.job("backup", json!({ "place": p["id"] }));
    assert_eq!([&b["good"], &b["checked"], &b["problem_count"]], [&json!(true), &json!(true), &json!(0)], "{b:#}");
    app.e.close();
    // Opened again later, and from another PC.
    let app = App::on(&s.old.m, &s.old.root, &s.old.m.local().join("Iterum"));
    assert_eq!(list(&app.ask("look_search", json!({ "place": p["id"], "text": "thesis" }))).len(), 1);
    app.e.close();
    let new = App::on(&s.new.m, &s.new.root, &s.data);
    assert_eq!(new.ask("place_look", json!({ "at": at, "secret": "word" }))["exists"], true);
    let p = new.ask("place_open", json!({ "at": at, "secret": "word", "passphrase": PASS }))["place"].clone();
    new.job("restore_look", json!({ "place": p["id"] }));
    let plan = new.planned();
    new.job("restore_start", json!({ "hash": plan["hash"] }));
    assert_eq!(read(s.new.home().join("Documents/Uni/thesis.docx")), "only copy");
    new.e.close();
}

/// Now, with every place at hand and nobody at the keyboard.
fn quiet_moment(app: &App) -> iterum_core::watch::Moment {
    iterum_core::watch::Moment { time: iterum_core::format::now(), idle: 9999, reachable: list(&app.ask("places", json!({}))).iter().map(|p| id(p, "id").to_string()).collect(), ..Default::default() }
}

#[test]
fn a_change_is_saved_soon_after_and_the_file_has_earlier_versions() {
    let s = setup();
    let (app, place, _) = first_day(&s);
    let doc = s.old.home().join("Documents/Uni/thesis.docx");
    let whole = app.job("backup", json!({ "place": place }));
    app.ask("schedule_set", json!({ "schedule": { "place": place, "on": true, "when": "change", "hour": 20 } }));
    app.ask("settings_change", json!({ "with": { "backup": { "drill_days": 0 } } }));
    let mut had = String::new();
    // Ticks until a quick backup ended.
    let mut quick = || {
        for _ in 0..200 {
            app.e.by_itself(&quiet_moment(&app));
            let j = app.ask("job", json!({}));
            if j["kind"] == "quick" && j["id"] != had.as_str() {
                let r = app.e.wait().unwrap();
                had = r.id;
                return r.result;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("nothing happened: {:#}", app.ask("job", json!({})));
    };
    // Nobody listened before, so everything is looked at once. Nothing is new.
    assert_eq!(quick()["saved"], false);
    for text in ["chapter two", "chapter three"] {
        put(doc.clone(), text);
        let r = quick();
        assert_eq!([&r["saved"], &r["good"], &r["much_changed"]], [&json!(true), &json!(true), &json!(false)], "{r:#}");
    }
    let all = app.ask("backups", json!({}));
    let kinds: Vec<bool> = list(&all["backups"]).iter().map(|b| b["quick"] == true).collect();
    assert_eq!(kinds.iter().filter(|q| **q).count(), 2, "{kinds:?}");
    let v = app.ask("versions_of", json!({ "path": doc }));
    let found = &v["found"][0];
    assert_eq!((list(&found["versions"]).len(), found["path"].as_str()), (3, Some("Uni/thesis.docx")), "{v:#}");
    let out = s.dir.path().join("older");
    app.job("look_out", json!({ "place": place, "snapshot": found["versions"][1]["snapshot"], "picks": [{ "location": found["location"], "path": found["path"] }], "to": out }));
    assert_eq!(read(out.join("thesis.docx")), "chapter two");
    assert!(list(&app.ask("versions_of", json!({ "path": s.old.home().join("Documents/never.txt") }))["found"]).is_empty());
    assert!(app.ask("places", json!({}))[0]["last_quick"].as_i64().unwrap() > 0);
    // A quick one is no reason to say that the PC can be wiped: apps and settings in it are older.
    let w = app.job("wipe_check", json!({}));
    assert!(w["newest"].is_null() || w["newest"]["time"] == whole["time"], "{:#}", w["newest"]);

    // Work of a person goes first.
    app.ask("schedule_set", json!({ "schedule": { "place": place, "on": true, "when": "daily", "hour": 20 } }));
    for n in 0..30 {
        put(s.old.home().join(format!("Documents/new {n}.txt")), "x");
    }
    app.job("scan", json!({}));
    app.job("backup", json!({ "place": place }));
}

#[test]
fn a_restore_is_practised_and_told_about() {
    let s = setup();
    let (app, place, _) = first_day(&s);
    app.job("backup", json!({ "place": place }));
    let before = everything(&s.old);
    let d = app.job("drill", json!({ "place": place }));
    assert!(d["files"].as_u64().unwrap() > 20 && d["bad"] == json!([]) && d["folders"] == d["of"], "{d:#}");
    let left: Vec<String> = diff(&before, &everything(&s.old)).into_iter().filter(|l| !l.contains(r"Local\Iterum")).collect();
    assert_eq!(left, Vec::<String>::new(), "practising changes nothing");
    assert_eq!(app.ask("places", json!({}))[0]["drill"]["files"], d["files"]);
    // By itself only when it is time again.
    let runs = |app: &App| list(&app.ask("runs", json!({}))).iter().filter(|r| r["kind"] == "drill").count();
    app.e.by_itself(&quiet_moment(&app));
    assert_eq!(runs(&app), 1);
    let later = iterum_core::watch::Moment { time: iterum_core::format::now() + 31 * 86_400, ..quiet_moment(&app) };
    app.e.by_itself(&iterum_core::watch::Moment { idle: 10, ..later.clone() });
    app.e.by_itself(&iterum_core::watch::Moment { on_battery: true, ..later.clone() });
    assert_eq!(runs(&app), 1, "not while somebody works or on battery");
    app.e.by_itself(&later);
    app.e.wait().unwrap();
    assert_eq!((runs(&app), list(&app.ask("drills", json!({ "place": place }))).len()), (2, 2));
}

#[test]
fn a_phone_hears_when_backups_stop() {
    use std::io::{Read, Write};
    let s = setup();
    let (app, place, _) = first_day(&s);
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    let got: Arc<Mutex<Vec<String>>> = Arc::default();
    let to = got.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let (mut all, mut b) = (vec![], [0; 4096]);
            c.set_read_timeout(Some(std::time::Duration::from_millis(300))).unwrap();
            while let Ok(n) = c.read(&mut b) {
                all.extend(&b[..n]);
                if n == 0 || all.ends_with(b"}") || all.starts_with(b"GET") {
                    break;
                }
            }
            to.lock().unwrap().push(String::from_utf8_lossy(&all).into_owned());
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        }
    });
    let heard = || std::mem::take(&mut *got.lock().unwrap());
    let c = app.ask("alert_save", json!({ "channel": { "kind": "ntfy", "on": true, "server": at }, "hidden": { "main": "iterum-made-up" } }));
    app.ask("alert_save", json!({ "channel": { "kind": "ping", "on": true }, "hidden": { "main": format!("{at}/alive") } }));
    assert!(!app.ask("alerts", json!({})).to_string().contains("made-up") && app.ask("alert_topic_of", json!({ "id": c["id"] })) == "iterum-made-up");
    app.ask("alert_test", json!({ "id": c["id"] }));
    assert!(heard()[0].contains("this is a test"));
    app.e.by_itself(&Default::default());
    assert_eq!(heard(), Vec::<String>::new(), "nothing is wrong yet, and nothing worked yet either");

    // Times are in whole seconds.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    app.job("backup", json!({ "place": place }));
    app.e.by_itself(&Default::default());
    assert!(heard()[0].starts_with("GET /alive"), "the watchdog hears that a backup worked");
    app.e.by_itself(&Default::default());
    assert_eq!(heard(), Vec::<String>::new());

    // Five days go by.
    let ago = |days: i64| {
        for k in ["places", "alerts"] {
            let mut v: Value = app.e.db().get(k).unwrap().unwrap();
            for x in v.as_array_mut().unwrap() {
                for f in ["last_backup", "added"] {
                    if x[f].as_i64().unwrap_or(0) > 0 {
                        x[f] = json!(iterum_core::format::now() - days * 86_400);
                    }
                }
            }
            app.e.db().set(k, &v).unwrap();
        }
    };
    ago(5);
    app.e.by_itself(&Default::default());
    let h = heard();
    assert!(h.len() == 1 && h[0].contains("Nothing has been backed up for 5 days.") && !h[0].contains("Stick"), "{h:?}");
    app.e.by_itself(&Default::default());
    assert_eq!(heard(), Vec::<String>::new(), "once");
    app.job("backup", json!({ "place": place }));
    app.e.by_itself(&Default::default());
    assert!(heard().iter().any(|m| m.contains("all is well again")));
    app.ask("alert_remove", json!({ "id": c["id"] }));
    assert_eq!(list(&app.ask("alerts", json!({}))).len(), 1);
}
