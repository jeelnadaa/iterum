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
    // Windows Server has none. Where they are on, the point has to be in Windows' own list afterwards.
    let listed = || ps("@(Get-ComputerRestorePoint | Where-Object Description -eq 'Before an Iterum restore').Count");
    match h.admin(&Op::RestorePoint) {
        Ok(v) => {
            println!("restore point: {v}");
            assert_eq!(v["made"] == true, listed() == "1", "{v}");
            // A second one within a day is not made, and that is said.
            let v = h.admin(&Op::RestorePoint).unwrap();
            assert!(v["made"] == false && v["earlier"].as_str().is_some_and(|t| t.starts_with("20")), "{v}");
        }
        Err(e) => println!("no restore point: {}", e.message),
    }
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
        assert!(ours[2]["facts"]["version"] == 2 && ours[2]["bytes"].as_u64() > Some(1 << 20), "{}", ours[2]);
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

// ---- keys --------------------------------------------------------------------------------------

fn ps(script: &str) -> String {
    let r = run("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", &format!("$ErrorActionPreference='Stop'; {script}")]);
    assert!(r.ok(), "{script}");
    r.out.trim().to_string()
}
const PASS: &str = "correct horse battery";
/// Offline, and without GitHub's own tools, which are a million files that nobody looks for here.
fn settle(app: &App) {
    let big = [r"C:\hostedtoolcache", r"C:\Android", r"C:\Miniconda", r"C:\msys64", r"C:\mingw64", r"C:\mingw32", r"C:\vcpkg", r"C:\Strawberry", r"C:\Program Files (x86)", r"C:\rtools45", r"C:\Julia", r"C:\ghcup", r"C:\tools", r"D:\a"];
    app.ask("settings_change", json!({ "with": { "looking": { "online": false, "private": big } } }));
}

#[test]
#[ignore = "changes this PC"]
fn keys_open_what_they_opened_before() {
    let h = here();
    let m = Machine::here();
    let d = tempfile::tempdir().unwrap();
    let home = m.profile().to_path_buf();
    let cert = |name: &str, more: &str| ps(&format!(r"(New-SelfSignedCertificate -Subject 'CN={name}' -CertStoreLocation Cert:\CurrentUser\My {more}).Thumbprint"));
    let sign = cert("Iterum Test Signer", "-Type CodeSigningCert");
    let stuck = cert("Iterum Test Stuck", "-Type CodeSigningCert -KeyExportPolicy NonExportable");

    // A file that Windows encrypts for this account. Windows makes the certificate for it.
    let mine = home.join(r"Documents\sealed.txt");
    fs::create_dir_all(mine.parent().unwrap()).unwrap();
    fs::write(&mine, "only for me").unwrap();
    assert!(run("cipher.exe", &["/e", "/a", mine.to_str().unwrap()]).ok());
    let efs: Vec<String> = iterum_core::certs::list().into_iter().filter(|c| c.has(iterum_core::certs::EFS)).map(|c| c.thumb).collect();
    println!("EFS certificates: {efs:?}");
    assert_eq!(efs.len(), 1);

    // An SSH key made by OpenSSH itself, and a GPG key made by GPG.
    let ssh = home.join(".ssh");
    fs::create_dir_all(&ssh).unwrap();
    let id = ssh.join("id_iterum_test");
    assert!(run("ssh-keygen", &["-q", "-t", "ed25519", "-C", "sam@example.com", "-N", "", "-f", id.to_str().unwrap()]).ok());
    let public = |p: &Path| win::run("ssh-keygen", &["-y", "-P", "", "-f", p.to_str().unwrap()], LONG).unwrap();
    let was = public(&id);
    assert!(was.ok(), "{was:?}");
    let gpg = iterum_core::keys::gpg_program();
    println!("GPG: {gpg:?}");
    let gpg_run = |a: &[&str]| run(gpg.as_ref().unwrap().to_str().unwrap(), a);
    let prints = || -> Vec<String> { gpg_run(&["--batch", "--list-secret-keys", "--with-colons"]).out.lines().filter(|l| l.starts_with("fpr:")).map(|l| l.split(':').nth(9).unwrap().to_string()).collect() };
    if gpg.is_some() {
        assert!(gpg_run(&["--batch", "--pinentry-mode", "loopback", "--passphrase", "", "--quick-generate-key", "Sam Test <sam@example.com>", "default", "default", "never"]).ok());
    }
    let gpg_was = if gpg.is_some() { prints() } else { vec![] };

    let app = App(Engine::open(&d.path().join("data"), Arc::new(h), Box::new(|_, _| {})).unwrap());
    settle(&app);
    app.ask("vault_create", json!({ "password": PASS }));
    app.job("scan", json!({}));
    let keys = || app.ask("keys", json!({}))["here"].as_array().unwrap().clone();
    let all = keys();
    let by = |f: &dyn Fn(&Value) -> bool| all.iter().find(|k| f(k)).cloned().unwrap_or_else(|| panic!("not found among {:#?}", all.iter().map(|k| (&k["name"], &k["key"]["what"])).collect::<Vec<_>>()));
    let thumb = |t: &str| { let t = t.to_lowercase(); by(&move |k| k["key"]["thumb"].as_str().unwrap_or("").to_lowercase() == t) };
    let mut ours = vec![thumb(&sign), thumb(&efs[0]), by(&|k| k["name"].as_str().unwrap().starts_with("id_iterum_test"))];
    assert_eq!(thumb(&stuck)["state"], "stuck", "what Windows never gives out is said");
    if gpg.is_some() {
        ours.push(by(&|k| k["key"]["sort"] == "gpg"));
        assert!(ours[3]["name"].as_str().unwrap().contains("sam@example.com"), "{:#}", ours[3]);
    }
    // The scan of a slow PC takes longer than the five minutes after which the vault locks itself.
    app.ask("vault_unlock", json!({ "password": PASS }));
    let r = app.ask("keys_keep", json!({ "ids": ours.iter().map(|k| &k["id"]).collect::<Vec<_>>() }));
    assert_eq!((r["kept"].as_u64(), r["failed"].as_array().unwrap().len()), (Some(ours.len() as u64), 0), "{r:#}");

    // All of them are gone, as after a reset.
    for t in [&sign, &efs[0]] {
        ps(&format!(r"Remove-Item Cert:\CurrentUser\My\{t} -DeleteKey"));
    }
    run("cipher.exe", &["/flushcache"]);
    println!("without its certificate the sealed file says {:?}", fs::read_to_string(&mine));
    fs::remove_file(&id).unwrap();
    fs::remove_file(ssh.join("id_iterum_test.pub")).unwrap();
    if gpg.is_some() {
        run("gpgconf", &["--kill", "all"]);
        let at = PathBuf::from(ours[3]["key"]["root"].as_str().unwrap());
        fs::rename(&at, at.with_extension("away")).unwrap();
        // Another key is here already. It has to stay.
        assert!(gpg_run(&["--batch", "--pinentry-mode", "loopback", "--passphrase", "", "--quick-generate-key", "Robin Test <robin@example.com>", "default", "default", "never"]).ok());
    }

    let back = app.ask("keys", json!({}))["back"].as_array().unwrap().clone();
    assert_eq!(back.len(), ours.len());
    for b in &back {
        assert_eq!(b["state"], "missing", "{b:#}");
        let r = app.ask("keys_back", json!({ "entry": b["entry"] }));
        println!("{r:#}");
        assert_eq!(r["state"], "here");
    }

    // Every one does its work again.
    run("cipher.exe", &["/flushcache"]);
    assert_eq!(fs::read_to_string(&mine).unwrap(), "only for me", "Windows opens the file again");
    let script = d.path().join("hello.ps1");
    fs::write(&script, "'hello'").unwrap();
    assert_eq!(ps(&format!(r"(Set-AuthenticodeSignature '{}' (Get-Item Cert:\CurrentUser\My\{sign})).SignerCertificate.Thumbprint", script.display())).to_uppercase(), sign.to_uppercase());
    let now = public(&id);
    assert!(now.ok() && now.out.split(' ').take(2).eq(was.out.split(' ').take(2)), "OpenSSH takes the key: {now:?}");
    let text = fs::read(&id).unwrap();
    let open = ssh.join("id_open");
    fs::write(&open, text).unwrap();
    assert!(run("icacls", &[open.to_str().unwrap(), "/grant", "*S-1-1-0:R"]).ok());
    println!("a key that everybody can read: {:?}", public(&open));
    if gpg.is_some() {
        let now = prints();
        assert!(gpg_was.iter().all(|p| now.contains(p)) && now.len() > gpg_was.len(), "{gpg_was:?} {now:?}");
        let note = d.path().join("note.txt");
        fs::write(&note, "signed").unwrap();
        assert!(gpg_run(&["--batch", "--yes", "--local-user", &gpg_was[0], "--detach-sign", &note.to_str().unwrap().replace('\\', "/")]).ok());
    }
    app.0.close();
}

// ---- an old drive ------------------------------------------------------------------------------

#[test]
#[ignore = "changes this PC"]
fn an_old_drive_with_real_records_is_read() {
    let h = here();
    let d = tempfile::tempdir().unwrap();
    let vhd = d.path().join("old.vhdx");
    let part = |text: String| {
        let f = d.path().join("diskpart.txt");
        fs::write(&f, text).unwrap();
        assert!(run("diskpart.exe", &["/s", f.to_str().unwrap()]).ok());
    };
    let file = vhd.display();
    part(format!("create vdisk file=\"{file}\" maximum=4000 type=expandable\nselect vdisk file=\"{file}\"\nattach vdisk\ncreate partition primary\nformat fs=ntfs quick label=OLDPC\nassign letter=R\n"));
    // The registry of this very Windows, as the old one would have left it.
    let config = Path::new(r"R:\Windows\System32\config");
    fs::create_dir_all(config).unwrap();
    let me = Path::new(r"R:\Users\sam");
    fs::create_dir_all(me.join("Documents")).unwrap();
    fs::write(me.join(r"Documents\novel.txt"), "chapter one").unwrap();
    for (from, to) in [("HKLM\\SOFTWARE", config.join("SOFTWARE")), ("HKLM\\SYSTEM", config.join("SYSTEM")), ("HKCU", me.join("NTUSER.DAT"))] {
        assert!(run("reg.exe", &["save", from, to.to_str().unwrap(), "/y"]).ok());
    }

    let app = App(Engine::open(&d.path().join("data"), Arc::new(h), Box::new(|_, _| {})).unwrap());
    settle(&app);
    let found = app.ask("rescue_find", json!({}));
    println!("{found:#}");
    let old = found["found"].as_array().unwrap().iter().find(|o| o["root"].as_str().unwrap().starts_with("R:")).expect("the old drive is seen").clone();
    assert_eq!(old["computer"].as_str().unwrap().to_uppercase(), std::env::var("COMPUTERNAME").unwrap().to_uppercase());
    assert!(old["windows"].as_str().unwrap().contains("Windows"), "{old:#}");
    let who = old["people"].as_array().unwrap().iter().find(|p| p["name"] == "sam").unwrap().clone();
    let n = app.job("rescue_open", json!({ "root": old["root"], "profile": who["profile"] }));
    println!("{n:#}");
    let items = app.ask("found", json!({ "from": "old" }))["items"].as_array().unwrap().clone();
    let apps = items.iter().filter(|i| i["kind"] == "app").count();
    println!("{apps} apps, {} things", items.len());
    assert!(apps > 10, "the list of apps comes out of the old registry");
    let docs = items.iter().find(|i| i["id"] == "folder:documents").unwrap_or_else(|| panic!("{:#?}", items.iter().map(|i| &i["id"]).collect::<Vec<_>>()));
    app.ask("choose", json!({ "ids": items.iter().map(|i| &i["id"]).collect::<Vec<_>>(), "on": false, "from": "old" }));
    app.ask("choose", json!({ "ids": [docs["id"]], "on": true, "from": "old" }));
    let place = app.ask("place_new", json!({ "at": { "kind": "folder", "path": d.path().join("saved") }, "passphrase": PASS }))["place"]["id"].clone();
    let b = app.job("backup", json!({ "place": place, "from": "old" }));
    assert!(b["good"] == true && b["problem_count"] == 0, "{b:#}");
    let hit = app.ask("look_search", json!({ "place": place, "text": "novel" }))[0].clone();
    assert_eq!(app.ask("look_preview", json!({ "place": place, "location": hit["location"], "path": hit["path"] }))["text"], "chapter one");
    app.0.close();
    // Windows may have let go of it by itself already.
    fs::write(d.path().join("diskpart.txt"), format!("select vdisk file=\"{file}\"\ndetach vdisk\n")).unwrap();
    run("diskpart.exe", &["/s", d.path().join("diskpart.txt").to_str().unwrap()]);
}

// ---- files that are only online ----------------------------------------------------------------

mod cloud {
    //! The smallest possible OneDrive: one folder, one file, and the bytes when somebody opens it.
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows::Win32::Foundation::NTSTATUS;
    use windows::Win32::Storage::CloudFilters::*;
    use windows::Win32::Storage::FileSystem::FILE_BASIC_INFO;
    use windows::core::{GUID, HSTRING, PCWSTR, w};

    pub static BYTES: [u8; 9000] = [b'c'; 9000];
    pub static ASKED: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn fetch(i: *const CF_CALLBACK_INFO, _: *const CF_CALLBACK_PARAMETERS) {
        ASKED.fetch_add(1, Ordering::SeqCst);
        let i = unsafe { &*i };
        let op = CF_OPERATION_INFO { StructSize: size_of::<CF_OPERATION_INFO>() as u32, Type: CF_OPERATION_TYPE_TRANSFER_DATA, ConnectionKey: i.ConnectionKey, TransferKey: i.TransferKey, RequestKey: i.RequestKey, ..Default::default() };
        let data = CF_OPERATION_PARAMETERS_0_0 { CompletionStatus: NTSTATUS(0), Buffer: BYTES.as_ptr() as *const c_void, Offset: 0, Length: BYTES.len() as i64, ..Default::default() };
        let mut p = CF_OPERATION_PARAMETERS { ParamSize: (std::mem::offset_of!(CF_OPERATION_PARAMETERS, Anonymous) + size_of::<CF_OPERATION_PARAMETERS_0_0>()) as u32, Anonymous: CF_OPERATION_PARAMETERS_0 { TransferData: data } };
        println!("the cloud was asked for the file: {:?}", unsafe { CfExecute(&op, &mut p) });
    }
    pub fn make(root: &Path, file: &str) {
        let (at, name) = (HSTRING::from(root.as_os_str()), HSTRING::from(file));
        let who = b"iterum-test";
        let r = CF_SYNC_REGISTRATION { StructSize: size_of::<CF_SYNC_REGISTRATION>() as u32, ProviderName: w!("Iterum Test"), ProviderVersion: w!("1"), SyncRootIdentity: who.as_ptr() as _, SyncRootIdentityLength: who.len() as u32, ProviderId: GUID::from_u128(0x5f0b_11de_a2b4_4d3c_9a55_1c2d_3e4f_5a6b), ..Default::default() };
        let mut p = CF_SYNC_POLICIES { StructSize: size_of::<CF_SYNC_POLICIES>() as u32, ..Default::default() };
        p.Hydration.Primary = CF_HYDRATION_POLICY_FULL;
        p.Population.Primary = CF_POPULATION_POLICY_ALWAYS_FULL;
        unsafe { CfRegisterSyncRoot(&at, &r, &p, CF_REGISTER_FLAG_NONE) }.unwrap();
        let mut one = CF_PLACEHOLDER_CREATE_INFO { RelativeFileName: PCWSTR(name.as_ptr()), FileIdentity: who.as_ptr() as _, FileIdentityLength: who.len() as u32, Flags: CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC, ..Default::default() };
        let t = 133_800_000_000_000_000;
        one.FsMetadata = CF_FS_METADATA { BasicInfo: FILE_BASIC_INFO { CreationTime: t, LastAccessTime: t, LastWriteTime: t, ChangeTime: t, FileAttributes: 0x80 }, FileSize: BYTES.len() as i64 };
        unsafe { CfCreatePlaceholders(&at, std::slice::from_mut(&mut one), CF_CREATE_FLAG_NONE, None) }.unwrap();
        one.Result.ok().unwrap();
    }
    pub fn connect(root: &Path) -> CF_CONNECTION_KEY {
        let table = [CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_FETCH_DATA, Callback: Some(fetch) }, CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_NONE, Callback: None }];
        unsafe { CfConnectSyncRoot(&HSTRING::from(root.as_os_str()), table.as_ptr(), None, CF_CONNECT_FLAG_NONE) }.unwrap()
    }
    pub fn end(root: &Path, k: CF_CONNECTION_KEY) {
        unsafe {
            CfDisconnectSyncRoot(k).unwrap();
            CfUnregisterSyncRoot(&HSTRING::from(root.as_os_str())).unwrap();
        }
    }
}

#[test]
#[ignore = "changes this PC"]
fn a_file_that_is_only_online_is_fetched_only_on_a_yes() {
    use iterum_core::backup::{self, Job, JobRoot};
    use iterum_core::format::{Repo, crypto::Kdf, store::LocalDir, tree::NodeKind};
    use std::sync::atomic::Ordering;
    let _ = here();
    let m = Machine::here();
    let d = tempfile::tempdir_in(m.profile()).unwrap();
    let root = d.path().join("Test Cloud");
    fs::create_dir_all(&root).unwrap();
    cloud::make(&root, "photo.raw");
    fs::write(root.join("here.txt"), "on this PC").unwrap();
    let repo = Arc::new(Repo::init(Arc::new(LocalDir::new(d.path().join("b"))), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
    let save = |yes: bool| {
        let j = Job { roots: vec![JobRoot { location: "loc:cloud".into(), name: "Cloud".into(), path: root.clone(), ..Default::default() }], download_cloud: yes, ..Default::default() };
        let (s, problems) = backup::run(&repo, &m, &j, &Default::default(), &|_| {}).unwrap();
        let n = repo.tree(&s.roots[0].tree).unwrap().nodes.iter().find(|n| n.name == "photo.raw").unwrap().clone();
        (n, problems)
    };
    let (n, p) = save(false);
    assert_eq!((n.kind, n.size, p.len(), cloud::ASKED.load(Ordering::SeqCst)), (NodeKind::CloudOnly, 9000, 0, 0), "nothing is downloaded behind somebody's back");
    // The cloud program is not running: that is a problem with a name, not a crash and not a success.
    let (n, p) = save(true);
    println!("without the cloud program: {p:?}");
    assert!(!n.is_saved() && p.len() == 1, "{n:?}");
    let k = cloud::connect(&root);
    let (n, p) = save(true);
    assert!(n.is_saved() && n.kind == NodeKind::File && p.is_empty() && cloud::ASKED.load(Ordering::SeqCst) > 0, "{n:?} {p:?}");
    let bytes: Vec<u8> = n.content.iter().flat_map(|c| repo.chunk(c).unwrap().to_vec()).collect();
    assert!(bytes == cloud::BYTES);
    cloud::end(&root, k);
}

// ---- Chocolatey and Scoop ----------------------------------------------------------------------

#[test]
#[ignore = "changes this PC"]
fn chocolatey_and_scoop_bring_their_apps_back() {
    let h = here();
    let m = Machine::here();
    let d = tempfile::tempdir().unwrap();
    assert!(run("choco", &["install", "hexyl", "-y", "--no-progress"]).ok());
    let script = d.path().join("scoop.ps1");
    ps(&format!("Invoke-RestMethod https://get.scoop.sh -OutFile '{0}'; Set-ExecutionPolicy -Scope Process Bypass -Force; & '{0}' -RunAsAdmin", script.display()));
    assert!(run("scoop", &["install", "main/hyperfine"]).ok());
    let (hexyl, hyperfine) = (m.folder("program_data").unwrap().join(r"chocolatey\lib\hexyl"), m.profile().join(r"scoop\apps\hyperfine\current\hyperfine.exe"));
    assert!(hexyl.is_dir() && hyperfine.is_file());

    let app = App(Engine::open(&d.path().join("data"), Arc::new(h), Box::new(|_, _| {})).unwrap());
    settle(&app);
    let place = app.ask("place_new", json!({ "at": { "kind": "folder", "path": d.path().join("usb") }, "passphrase": PASS, "remember": true }))["place"]["id"].clone();
    app.job("scan", json!({}));
    let all = app.found();
    let ours: Vec<Value> = ["hexyl", "hyperfine", "chocolatey", "scoop"].iter().map(|n| all.iter().find(|i| i["name"].as_str().unwrap().to_lowercase() == *n && i["kind"] == "app").unwrap_or_else(|| panic!("{n} was not found")).clone()).collect();
    println!("{ours:#?}");
    assert!(ours[0]["source"]["kind"] == "choco" && ours[1]["source"]["kind"] == "scoop");
    app.ask("choose", json!({ "ids": all.iter().map(|i| &i["id"]).collect::<Vec<_>>(), "on": false }));
    app.ask("choose", json!({ "ids": ours.iter().map(|i| &i["id"]).collect::<Vec<_>>(), "on": true }));
    let b = app.job("backup", json!({ "place": place }));
    assert!(b["good"] == true, "{b:#}");
    assert!(run("choco", &["uninstall", "hexyl", "-y"]).ok() && run("scoop", &["uninstall", "hyperfine"]).ok());
    assert!(!hexyl.exists() && !hyperfine.exists());

    app.job("restore_look", json!({ "place": place }));
    let p = app.ask("plan", json!({ "request": { "conflict": "keep", "destinations": {} } }));
    assert_eq!(p["questions"], json!([]), "{p:#}");
    let done = app.job("restore_start", json!({ "hash": p["hash"] }));
    println!("{:#}", app.ask("restore_rows", json!({ "run": done["run"] })));
    assert!(hexyl.is_dir() && hyperfine.is_file(), "both are back");
    app.job("undo", json!({ "run": done["run"] }));
    println!("{:#}", app.ask("restore_rows", json!({ "run": done["run"] })));
    assert!(!hexyl.exists() && !hyperfine.exists(), "and gone again");
    app.0.close();
}

// ---- Docker ------------------------------------------------------------------------------------

#[test]
#[ignore = "changes this PC, and needs Docker with Linux containers"]
fn a_docker_volume_comes_back() {
    let h = here();
    let docker = |a: &[&str]| run("docker", a);
    assert!(docker(&["version"]).ok());
    assert!(docker(&["volume", "create", "iterum-test"]).ok());
    let inside = |script: &str| docker(&["run", "--rm", "-v", "iterum-test:/v", "busybox", "sh", "-c", script]).ok();
    assert!(inside("mkdir -p /v/db && echo rows > /v/db/table && ln -s table /v/db/link && chown -R 999:998 /v/db && chmod 700 /v/db && chmod 600 /v/db/table"));
    let d = tempfile::tempdir().unwrap();
    let to = d.path().join("volume");
    iterum_core::save::volume_out(&h, "iterum-test", &to).unwrap();
    println!("saved: {:?}", fs::read_dir(&to).unwrap().flatten().map(|e| (e.file_name(), e.metadata().unwrap().len())).collect::<Vec<_>>());
    assert!(docker(&["volume", "rm", "iterum-test"]).ok());
    iterum_core::save::volume_in(&h, "iterum-test", &to).unwrap();
    assert!(inside("grep -q rows /v/db/table"), "the content is back");
    assert!(inside("test \"$(stat -c %a:%u:%g /v/db /v/db/table | tr '\\n' ' ')\" = '700:999:998 600:999:998 ' && test -L /v/db/link"), "with owners, permissions and links, or a database would not start");
    assert!(docker(&["ps", "-aq"]).out.trim().is_empty(), "no container is left behind");
}
