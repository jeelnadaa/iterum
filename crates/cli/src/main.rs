//! Iterum without a window, for scripts and for people who like a terminal. It uses the same
//! records as the app, so only one of them can be open.

use iterum_core::engine::{Engine, data_folder};
use iterum_core::format::{Code, Error, Result};
use iterum_core::hands::Here;
use iterum_core::items::{count, human};
use serde_json::{Value, json};
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const HELP: &str = "Iterum without a window.

  iterum-cli scan                          looks at this PC
  iterum-cli found                         what it found, and what comes along
  iterum-cli places                        where backups go
  iterum-cli add <folder> [--name N]       a new place, or one that has backups already
  iterum-cli backup [place] [--name N]     backs up what is chosen
  iterum-cli backups [place]               lists the backups
  iterum-cli verify [place]                reads everything back
  iterum-cli drill [place]                 restores a sample, compares it and deletes it again
  iterum-cli versions <file>               the versions of a file that backups still have
  iterum-cli restore [place] [--backup ID] [--answers FILE] [--first] [--yes]
                                           shows the plan. With --yes it also runs
  iterum-cli runs                          what happened before
  iterum-cli report <run>                  a text without names and folders of yours
  iterum-cli undo <run> [--yes]            takes a restore back
  iterum-cli health                        checks this PC
  iterum-cli reset-check                   is it safe to reset this PC?
  iterum-cli keys                          private keys on this PC, and which are only here
  iterum-cli keys keep                     puts the ones that can't be made again into the vault
  iterum-cli keys back                     puts the vault's keys back where they belong
  iterum-cli tasks                         what only you can do
  iterum-cli call <command> [JSON]         anything the app itself can ask for

--json prints the raw answer. --first answers every question about a place with the
first suggestion. FILE holds the answers of a plan as JSON.
A passphrase is asked for, or read from the input when that is not a keyboard.
It ends with 0 when all is well, 1 when something failed, 3 when it needs an answer.";

struct App {
    e: Arc<Engine>,
    json: bool,
}

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let r = run(&mut a);
    std::process::exit(match r {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{}", e.message);
            1
        }
    });
}
fn flag(a: &mut Vec<String>, n: &str) -> bool {
    let had = a.len();
    a.retain(|x| x != n);
    had != a.len()
}
fn option(a: &mut Vec<String>, n: &str) -> Result<Option<String>> {
    let Some(i) = a.iter().position(|x| x == n) else { return Ok(None) };
    a.remove(i);
    if i < a.len() { Ok(Some(a.remove(i))) } else { Err(Error::new(Code::Unknown, format!("{n} needs a value"))) }
}

fn run(a: &mut Vec<String>) -> Result<i32> {
    let (as_json, yes, first) = (flag(a, "--json"), flag(a, "--yes"), flag(a, "--first"));
    let (name, id, answers) = (option(a, "--name")?, option(a, "--backup")?, option(a, "--answers")?);
    let what = if a.is_empty() { "help".into() } else { a.remove(0) };
    if matches!(what.as_str(), "help" | "--help" | "-h" | "/?") {
        println!("{HELP}");
        return Ok(0);
    }
    if matches!(what.as_str(), "version" | "--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    let known = ["scan", "found", "places", "add", "backup", "backups", "verify", "drill", "versions", "restore", "runs", "report", "undo", "health", "reset-check", "keys", "tasks", "call"];
    if !known.contains(&what.as_str()) {
        return Err(Error::new(Code::Unknown, format!("There is no command “{what}”.\n\n{HELP}")));
    }
    let arg = a.first().cloned();
    let need = |what: &str| arg.clone().ok_or_else(|| Error::new(Code::Unknown, format!("Name {what}")));

    let hands = Arc::new(Here::new()?);
    let app = App { e: Engine::open(&data_folder(), hands, Box::new(|_, _| {}))?, json: as_json };
    let e = app.e.clone();
    let _ = ctrlc::set_handler(move || {
        // Once is a polite stop that leaves nothing half done.
        eprintln!("\nStopping.");
        let _ = e.call("job_stop", json!({}));
    });
    let r = app.command(&what, arg.clone(), &need, name, id, answers, (yes, first), a.get(1).cloned());
    app.e.close();
    r
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn n(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}
fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn when(t: &Value) -> String {
    let t = t.as_i64().unwrap_or(0);
    if t == 0 { "never".into() } else { iterum_core::engine::date(t) }
}

impl App {
    /// Asks the engine. Work that takes a while is waited for, with its progress on the error output.
    fn ask(&self, cmd: &str, args: Value) -> Result<Value> {
        let v = self.e.call(cmd, args)?;
        if v["state"] != "running" || v["started"].is_null() {
            return Ok(v);
        }
        let show = io::stderr().is_terminal();
        loop {
            let j = self.e.call("job", json!({}))?;
            if n(&j["ended"]) > 0 {
                if show {
                    eprint!("\r{:100}\r", "");
                }
                return self.e.wait().map(|j| j.result);
            }
            if show {
                let p = &j["progress"];
                let (done, total) = (n(&p["done"]).max(n(&p["bytes"])), n(&p["total"]).max(n(&p["total_bytes"])));
                let how = (done * 100).checked_div(total).map(|p| format!("{}%", p.min(100))).unwrap_or_default();
                let line: String = format!("{} {how} {}{}", s(&j, "name"), s(p, "what"), s(p, "now")).chars().take(98).collect();
                eprint!("\r{line:98}");
                let _ = io::stderr().flush();
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    fn keys(&self, what: Option<&str>) -> Result<i32> {
        let open = || -> Result<()> {
            if self.ask("state", json!({}))?["vault"]["open"] != true {
                self.ask("vault_unlock", json!({ "password": Self::secret("Vault password:")? }))?;
            }
            Ok(())
        };
        let lone = |v: &Value| list(&v["here"]).filter(|k| k["key"]["weight"] != "easy" && matches!(s(k, "state"), "nowhere" | "changed")).cloned().collect::<Vec<_>>();
        let print = |v: &Value, f: &dyn Fn(&Value)| if self.json { println!("{v:#}") } else { f(v) };
        match what {
            None => {
                let v = self.ask("keys", json!({}))?;
                print(&v, &|v| {
                    for k in list(&v["here"]) {
                        println!("{:<8} {}, {}", s(k, "state"), s(k, "name"), s(&k["key"], "what"));
                    }
                    match lone(v).len() {
                        0 => println!("None of them would be lost."),
                        n => println!("{n} would be lost with this PC. Save them with: iterum-cli keys keep"),
                    }
                });
                Ok(i32::from(!lone(&v).is_empty()))
            }
            Some("keep") => {
                let l = lone(&self.ask("keys", json!({}))?);
                if l.is_empty() {
                    println!("There is nothing to save.");
                    return Ok(0);
                }
                open()?;
                let r = self.ask("keys_keep", json!({ "ids": l.iter().map(|k| &k["id"]).collect::<Vec<_>>() }))?;
                print(&r, &|r| {
                    println!("{} of {} are in the vault. The next backup takes them along.", n(&r["kept"]), l.len());
                    list(&r["failed"]).for_each(|f| println!("{}: {}", s(f, "name"), s(&f["error"], "message")));
                });
                Ok(i32::from(list(&r["failed"]).next().is_some()))
            }
            Some("back") => {
                open()?;
                let v = self.ask("keys", json!({}))?;
                let (mut done, mut left) = (vec![], 0);
                for b in list(&v["back"]).filter(|b| b["state"] != "here") {
                    match self.ask("keys_back", json!({ "entry": b["entry"] })) {
                        Ok(r) if r["state"] == "here" => println!("{} is back in {}", s(b, "title"), s(&r, "to")),
                        Ok(_) => (left += 1, println!("{}: another one is there already. Decide that in the app.", s(b, "title"))).0,
                        Err(e) => (left += 1, println!("{}: {}", s(b, "title"), e.message)).0,
                    }
                    done.push(b["entry"].clone());
                }
                if done.is_empty() {
                    println!("Every key of the vault is here already.");
                }
                Ok(if left > 0 { 3 } else { 0 })
            }
            Some(_) => Err(Error::new(Code::Unknown, "Say “keys”, “keys keep” or “keys back”")),
        }
    }
    fn secret(q: &str) -> Result<String> {
        if io::stdin().is_terminal() {
            return Ok(rpassword::prompt_password(format!("{q} (it stays invisible) "))?);
        }
        let mut t = String::new();
        if io::stdin().read_line(&mut t)? == 0 {
            return Err(Error::new(Code::AuthRequired, format!("{q} There was no answer")));
        }
        Ok(t.trim_end_matches(['\r', '\n']).into())
    }

    /// A place by its name or number, opened. Without a name it must be the only one.
    fn place(&self, name: Option<&str>) -> Result<Value> {
        let all = self.ask("places", json!({}))?;
        let mut hits = list(&all).filter(|p| name.is_none_or(|n| s(p, "name").eq_ignore_ascii_case(n) || s(p, "id") == n));
        let p = match (hits.next(), hits.next()) {
            (Some(p), None) => p.clone(),
            (None, _) => return Err(Error::new(Code::NeverSeen, name.map_or("There is no place for backups yet. Add one with: iterum-cli add <folder>".into(), |n| format!("There is no place called “{n}”")))),
            _ => return Err(Error::new(Code::DestinationAmbiguous, format!("Name the place: {}", list(&all).map(|p| s(p, "name")).collect::<Vec<_>>().join(", ")))),
        };
        if p["open"] != true && p["remembered"] != true {
            return self.open(json!({ "id": p["id"] }), s(&p, "name"));
        }
        Ok(p)
    }
    fn open(&self, mut with: Value, name: &str) -> Result<Value> {
        let t = Self::secret(&format!("Passphrase or recovery key of {name}:"))?;
        let k = if iterum_core::format::keys::RecoveryKey::parse(&t).is_ok() { "recovery" } else { "passphrase" };
        with[k] = json!(t);
        Ok(self.ask("place_open", with)?["place"].clone())
    }

    #[allow(clippy::too_many_arguments)]
    fn command(&self, what: &str, arg: Option<String>, need: &dyn Fn(&str) -> Result<String>, name: Option<String>, id: Option<String>, answers: Option<String>, (yes, first): (bool, bool), second: Option<String>) -> Result<i32> {
        let print = |v: &Value, f: &dyn Fn(&Value)| {
            if self.json { println!("{v:#}") } else { f(v) }
        };
        match what {
            "scan" => print(&self.ask("scan", json!({}))?, &|v| println!("Found {} things in {} seconds.", n(&v["items"]), n(&v["seconds"]))),
            "found" => print(&self.ask("found", json!({}))?, &|v| {
                for i in list(&v["items"]) {
                    println!("{} {:<10} {:>9}  {} {}", if i["selected"] == true { "+" } else { "-" }, s(i, "kind"), human(n(&i["bytes"])), s(i, "name"), s(i, "version"));
                }
            }),
            "places" => print(&self.ask("places", json!({}))?, &|v| {
                for p in list(v) {
                    println!("{}  {}  {}, last backup {}", s(p, "name"), p["path"].as_str().unwrap_or(""), if p["connected"] == true { "connected" } else { "not connected" }, when(&p["last_backup"]));
                }
            }),
            "add" => {
                let at = json!({ "kind": "folder", "path": std::path::absolute(need("a folder")?)? });
                let look = self.ask("place_look", json!({ "at": at }))?;
                if look["exists"] == true {
                    let p = self.open(json!({ "at": at, "name": name, "remember": true }), s(&look, "target"))?;
                    print(&p, &|p| println!("Opened {} with {}.", s(p, "name"), count(n(&p["backups"]), "backup", "backups")));
                    return Ok(0);
                }
                for w in list(&look["warnings"]) {
                    eprintln!("{}", w.as_str().unwrap_or(""));
                }
                let pass = Self::secret("New passphrase:")?;
                if io::stdin().is_terminal() && Self::secret("Once more:")? != pass {
                    return Err(Error::new(Code::AuthRequired, "The two were not the same"));
                }
                let v = self.ask("place_new", json!({ "at": at, "name": name, "passphrase": pass, "remember": true }))?;
                print(&v, &|v| {
                    println!("Added {} in {}.", s(&v["place"], "name"), s(&v["place"], "path"));
                    if let Some(k) = v["recovery"].as_str() {
                        println!("\nWrite down this recovery key. It is shown only now, and is the only way in when you forget the passphrase:\n\n  {k}\n");
                    }
                });
            }
            "backup" => {
                let p = self.place(arg.as_deref())?;
                if self.ask("state", json!({}))?["scanned"].is_null() {
                    self.ask("scan", json!({}))?;
                }
                let v = self.ask("backup", json!({ "place": p["id"], "name": name.unwrap_or_default(), "scan": true }))?;
                print(&v, &|v| {
                    println!("Saved {}, {}, to {}.", count(n(&v["stats"]["files"]), "file", "files"), human(n(&v["stats"]["bytes"])), s(v, "place_name"));
                    for x in list(&v["problems"]) {
                        println!("Not saved: {}: {}", s(x, "path"), s(x, "message"));
                    }
                    println!("{}", if v["good"] == true { "It was read back and is whole." } else { "It could not be read back completely." });
                });
                return Ok(i32::from(v["good"] != true));
            }
            "backups" => {
                let of = match arg {
                    Some(a) => self.place(Some(&a))?["id"].clone(),
                    None => Value::Null,
                };
                print(&self.ask("backups", json!({ "place": of }))?, &|v| {
                    for b in list(&v["backups"]).filter(|b| b["trashed"].is_null()) {
                        println!("{}  {}  {}  {}  {}{}", &s(b, "id")[..12], when(&b["time"]), s(b, "place_name"), human(n(&b["bytes"])), s(b, "name"), if b["verified"] == true { "" } else { "  (not read back yet)" });
                    }
                    for c in list(&v["closed"]) {
                        println!("{}: {}", s(c, "name"), s(&c["error"], "message"));
                    }
                });
            }
            "verify" => {
                let p = self.place(arg.as_deref())?;
                let v = self.ask("verify", json!({ "place": p["id"] }))?;
                print(&v, &|v| {
                    println!("{}", if v["good"] == true { format!("Everything can be read: {}.", human(n(&v["bytes"]))) } else { "Some of it is damaged:".into() });
                    list(&v["affected"]).for_each(|a| println!("  {}", s(&json!({ "p": a[1] }), "p")));
                });
                return Ok(i32::from(v["good"] != true));
            }
            "drill" => {
                let p = self.place(arg.as_deref())?;
                let v = self.ask("drill", json!({ "place": p["id"] }))?;
                print(&v, &|v| {
                    println!("{} files came back, {} from {} of {} folders.", n(&v["files"]), human(n(&v["bytes"])), n(&v["folders"]), n(&v["of"]));
                    list(&v["bad"]).for_each(|b| println!("  {}: {}", s(b, "path"), s(b, "why")));
                });
                return Ok(i32::from(list(&v["bad"]).next().is_some()));
            }
            "versions" => {
                let file = std::path::absolute(need("a file")?)?;
                let v = self.ask("versions_of", json!({ "path": file }))?;
                print(&v, &|v| {
                    for f in list(&v["found"]) {
                        list(&f["versions"]).for_each(|x| println!("{}  {:>10}  {}, backup {}", when(&x["modified"]), human(n(&x["size"])), s(f, "place_name"), s(x, "snapshot").chars().take(8).collect::<String>()));
                    }
                    list(&v["closed"]).for_each(|c| println!("{} could not be opened.", s(c, "name")));
                });
                return Ok(i32::from(list(&v["found"]).next().is_none()));
            }
            "restore" => return self.restore(arg, id, answers, yes, first),
            "runs" => print(&self.ask("runs", json!({}))?, &|v| {
                for r in list(v) {
                    println!("{}  {}  {:<8} {}  {}", s(r, "id"), when(&r["started"]), s(r, "kind"), s(r, "state"), s(&r["summary"], "message"));
                }
            }),
            "report" => println!("{}", self.ask("run_report", json!({ "run": need("a run from the list of runs")? }))?.as_str().unwrap_or("")),
            "undo" => {
                let run = need("a run from the list of runs")?;
                if !yes {
                    println!("{:#}\nNothing was changed. Add --yes to take it back.", self.ask("undo_preview", json!({ "run": run }))?);
                    return Ok(3);
                }
                print(&self.ask("undo", json!({ "run": run }))?, &|v| println!("{}", s(v, "message")));
            }
            "health" => {
                self.ask("health_check", json!({}))?;
                let v = self.ask("health", json!({}))?;
                print(&v, &|v| {
                    for c in list(&v["checks"]) {
                        println!("{:<5} {}: {}", s(c, "state"), s(c, "name"), s(c, "got"));
                    }
                });
                return Ok(i32::from(list(&v["checks"]).any(|c| c["state"] == "bad" && c["ignored"] != true)));
            }
            "reset-check" => {
                let v = self.ask("wipe_check", json!({}))?;
                print(&v, &|v| {
                    for c in list(&v["checks"]) {
                        println!("{} {}: {}", if c["ok"] == true || c["accepted"] == true { "ok " } else if c["must"] == true { "NO " } else { "?  " }, s(c, "title"), s(c, "text"));
                    }
                    println!("{}", if s(v, "result") == "not_ready" { "Do not reset this PC yet." } else { "This PC can be reset." });
                });
                return Ok(i32::from(s(&v, "result") == "not_ready"));
            }
            "keys" => return self.keys(second.or(arg).as_deref()),
            "tasks" => print(&self.ask("tasks", json!({}))?, &|v| {
                for t in list(v).filter(|t| s(t, "state") == "open") {
                    println!("{}\n  {}", s(t, "title"), s(t, "why"));
                    list(&t["steps"]).enumerate().for_each(|(i, x)| println!("  {}. {}", i + 1, x.as_str().unwrap_or("")));
                }
            }),
            _ => {
                let args = match second {
                    Some(t) => serde_json::from_str(&t).map_err(|e| Error::new(Code::Unknown, format!("That is no JSON: {e}")))?,
                    None => json!({}),
                };
                println!("{:#}", self.ask(&need("a command")?, args)?);
            }
        }
        Ok(0)
    }

    fn restore(&self, place: Option<String>, id: Option<String>, answers: Option<String>, yes: bool, first: bool) -> Result<i32> {
        let p = self.place(place.as_deref())?;
        // The list shows only the beginning of a backup's name.
        let all = self.ask("backups", json!({ "place": p["id"] }))?;
        let snap = match &id {
            Some(i) => list(&all["backups"]).find(|b| i.len() >= 6 && s(b, "id").starts_with(i.as_str())).map(|b| b["id"].clone()).ok_or_else(|| Error::new(Code::NeverSeen, format!("There is no backup “{i}” in this place")))?,
            None => Value::Null,
        };
        self.ask("restore_look", json!({ "place": p["id"], "snapshot": snap }))?;
        let mut q = match answers {
            Some(f) => serde_json::from_slice(&std::fs::read(PathBuf::from(f))?).map_err(|e| Error::new(Code::Unknown, format!("The answers are no JSON: {e}")))?,
            None => json!({}),
        };
        let mut plan = self.ask("plan", json!({ "request": q }))?;
        for _ in 0..8 {
            let open: Vec<&Value> = list(&plan["questions"]).filter(|x| s(x, "kind") == "place" && x["options"][0]["path"].is_string()).collect();
            if !first || open.is_empty() {
                break;
            }
            if !q["destinations"].is_object() {
                q["destinations"] = json!({});
            }
            for x in open {
                q["destinations"][s(x, "about")] = x["options"][0]["path"].clone();
            }
            plan = self.ask("plan", json!({ "request": q }))?;
        }
        let asked = plan["questions"].as_array().is_some_and(|q| !q.is_empty());
        if self.json {
            println!("{plan:#}");
        } else {
            for x in list(&plan["steps"]) {
                println!("{:<12} {}  {}", s(&x["action"], "do"), s(x, "name"), s(x, "detail"));
            }
            for x in list(&plan["questions"]) {
                println!("\nQuestion about {} ({}): {}", s(x, "name"), s(x, "about"), s(x, "text"));
                list(&x["options"]).for_each(|o| println!("  {}", s(o, "path")));
            }
        }
        if asked {
            eprintln!("The plan needs answers. Write them into a file for --answers, or let --first choose the places.");
            return Ok(3);
        }
        if plan["ok"] != true {
            return Err(Error::new(Code::InsufficientSpace, "This plan can’t run as it is. See what it says about space"));
        }
        if !yes {
            eprintln!("Nothing was changed. Add --yes to run it.");
            return Ok(3);
        }
        let v = self.ask("restore_start", json!({ "hash": plan["hash"] }))?;
        if self.json { println!("{v:#}") } else { println!("{}\nTo take it back: iterum-cli undo {}", s(&v, "message"), s(&v, "run")) }
        let failed = list(&v["categories"]).any(|c| n(&c["failed"]) > 0);
        Ok(i32::from(failed || !matches!(s(&v, "overall"), "complete" | "attention")))
    }
}
