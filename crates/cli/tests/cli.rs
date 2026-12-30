//! The real program on made-up PCs, from an empty one to a restored one.

use iterum_core::machine::Machine;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PASS: &str = "four random words here";

struct Pc {
    root: PathBuf,
    m: Machine,
}
fn pc(root: PathBuf, user: &str) -> Pc {
    let mut m = Machine::made_up(&root, user);
    // Nothing is ever written there, so the made-up registry is empty.
    m.registry = Some(format!(r"Software\IterumTest\cli-{}", std::process::id()));
    fs::write(root.join("machine.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    Pc { root, m }
}
impl Pc {
    fn cli(&self, a: &[&str], typed: &str) -> (i32, String, String) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_iterum-cli")).args(a).env("ITERUM_MACHINE", self.root.join("machine.json")).env("ITERUM_DATA", self.root.join("data")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let _ = c.stdin.take().unwrap().write_all(typed.as_bytes());
        let o = c.wait_with_output().unwrap();
        (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    }
    #[track_caller]
    fn ok(&self, a: &[&str], typed: &str) -> String {
        let (code, out, err) = self.cli(a, typed);
        assert_eq!(code, 0, "{a:?}\n{out}\n{err}");
        out
    }
}
fn put(p: PathBuf, b: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, b).unwrap();
}

#[test]
fn a_backup_and_a_restore_without_a_window() {
    let d = tempfile::tempdir().unwrap();
    let old = pc(d.path().join("old"), "sam");
    put(old.m.profile().join("Documents/thesis.docx"), "only copy");
    put(old.m.profile().join("Desktop/todo.txt"), "milk");
    let usb = d.path().join("usb");
    let usb: &Path = &usb;
    let at = usb.to_str().unwrap();

    assert_eq!(old.cli(&["melt"], "").0, 1);
    assert_eq!(old.cli(&["backup"], "").0, 1, "there is no place yet");
    old.ok(&["call", "settings_change", r#"{"with":{"looking":{"online":false}}}"#], "");
    let out = old.ok(&["add", at, "--name", "Stick"], &format!("{PASS}\n"));
    let key = out.lines().map(str::trim).find(|l| l.len() > 60 && l.contains('-')).unwrap_or_else(|| panic!("{out}")).to_string();
    let out = old.ok(&["backup", "stick"], "");
    assert!(out.contains("Saved 2 files") && out.contains("It was read back and is whole."), "{out}");
    assert!(old.ok(&["found"], "").contains("Documents"));
    assert!(old.ok(&["backups"], "").contains("Stick"));
    assert!(old.ok(&["verify"], "").contains("Everything can be read"));
    assert!(old.ok(&["drill"], "").contains("2 files came back"));
    let thesis = old.m.profile().join("Documents/thesis.docx");
    assert!(old.ok(&["versions", thesis.to_str().unwrap()], "").contains("Stick, backup"));
    let (code, out, _) = old.cli(&["reset-check"], "");
    assert!(code == 1 && out.contains("Do not reset this PC yet."), "nobody confirmed the drives: {out}");

    // A key that is only here. Built from two halves, so that nothing here looks like a real one.
    let pem = format!("-----BEGIN {0}-----\nMC4CAQAwBQYDK2VwBCIEIAcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcH\n-----END {0}-----\n", ["PRIVATE", "KEY"].join(" "));
    put(old.m.profile().join("Documents/server.pem"), &pem);
    old.ok(&["scan"], "");
    let (code, out, err) = old.cli(&["keys"], "");
    assert!(code == 1 && out.contains("server.pem") && out.contains("1 would be lost"), "{out} {err}");
    old.ok(&["call", "vault_create", &format!(r#"{{"password":"{PASS}"}}"#)], "");
    assert!(old.ok(&["keys", "keep"], &format!("{PASS}\n")).contains("1 of 1 are in the vault"));
    assert_eq!(old.cli(&["keys"], "").0, 0);
    fs::remove_file(old.m.profile().join("Documents/server.pem")).unwrap();
    assert!(old.ok(&["keys", "back"], &format!("{PASS}\n")).contains("server.pem is back"));
    assert_eq!(fs::read_to_string(old.m.profile().join("Documents/server.pem")).unwrap(), pem);

    // Two at once would work on the same records.
    let hold = iterum_core::engine::Engine::open(&old.root.join("data"), std::sync::Arc::new(Nothing(old.m.clone())), Box::new(|_, _| {})).unwrap();
    let (code, _, err) = old.cli(&["places"], "");
    assert!(code == 1 && err.contains("open already"), "{err}");
    hold.close();

    let new = pc(d.path().join("new"), "samira");
    put(new.m.profile().join("Desktop/todo.txt"), "milk");
    assert_eq!(new.cli(&["add", at], "not the passphrase\n").0, 1);
    new.ok(&["add", at], &format!("{key}\n"));
    new.ok(&["call", "settings_change", r#"{"with":{"looking":{"online":false}}}"#], "");
    let (code, out, err) = new.cli(&["restore", "--first"], "");
    assert!(code == 3 && out.contains("Documents") && err.contains("Nothing was changed"), "{code}\n{out}\n{err}");
    let doc = new.m.profile().join("Documents/thesis.docx");
    assert!(!doc.exists());
    let v: Value = serde_json::from_str(new.ok(&["restore", "--first", "--yes", "--json"], "").split_once("\n}\n").unwrap().1.trim()).unwrap();
    assert_eq!(fs::read_to_string(&doc).unwrap(), "only copy");
    let run = v["run"].as_str().unwrap();
    assert!(new.ok(&["report", run], "").contains("restore"));
    assert_eq!(new.cli(&["undo", run], "").0, 3);
    assert!(doc.exists());
    new.ok(&["undo", run, "--yes"], "");
    assert!(!doc.exists() && new.m.profile().join("Desktop/todo.txt").exists(), "what was there before stays");
}

struct Nothing(Machine);
impl iterum_core::hands::Hands for Nothing {
    fn run(&self, _: &str, _: &[String], _: Option<&Path>, _: std::time::Duration) -> iterum_core::format::Result<iterum_core::win::Ran> {
        unreachable!()
    }
    fn install(&self, _: &Path, _: &[String], _: std::time::Duration, _: &dyn Fn() -> bool) -> iterum_core::format::Result<iterum_core::win::Ran> {
        unreachable!()
    }
    fn admin(&self, _: &iterum_core::admin::Op) -> iterum_core::format::Result<Value> {
        unreachable!()
    }
    fn find(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn machine(&self) -> Machine {
        self.0.clone()
    }
    fn open(&self, _: &str) -> iterum_core::format::Result<()> {
        unreachable!()
    }
    fn running(&self) -> Vec<String> {
        vec![]
    }
}
