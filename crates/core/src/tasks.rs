//! The Action Center: everything Iterum cannot do alone, in one list that survives restarts.

use crate::db::{Db, sql};
use iterum_format::{Code, Error, Result, now};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Something to press. `open` names a page, folder or settings screen, `copy` a text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Button {
    pub label: String,
    /// `open`, `copy`, `attach`, `vault_csv`, `uninstall`, `show`.
    pub does: String,
    pub with: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: String,
    pub kind: String,
    /// What is needed, in one sentence.
    pub title: String,
    /// Why Iterum cannot do it alone.
    pub why: String,
    pub steps: Vec<String>,
    pub buttons: Vec<Button>,
    /// Exact names and paths, each worth copying.
    pub exact: Vec<(String, String)>,
    pub if_skipped: String,
    pub run: String,
    pub step: String,
    pub item: String,
    pub facts: Value,
    pub created: i64,
    /// `open`, `done`, `skipped`.
    pub state: String,
    /// Hidden until then.
    pub later: Option<i64>,
}

pub fn put(db: &Db, t: &Task) -> Result<()> {
    let state = if t.state.is_empty() { "open" } else { &t.state };
    let t = Task { state: state.into(), created: if t.created == 0 { now() } else { t.created }, ..t.clone() };
    sql(db.lock().execute("insert or replace into tasks (id, state, created, later, body) values (?1, ?2, ?3, ?4, ?5)", params![t.id, t.state, t.created, t.later, serde_json::to_string(&t)?]))?;
    Ok(())
}
pub fn list(db: &Db) -> Result<Vec<Task>> {
    let c = db.lock();
    let mut q = sql(c.prepare("select body, state, later from tasks order by created, rowid"))?;
    let r = sql(q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?))))?;
    let mut out = vec![];
    for x in r {
        let (b, state, later) = sql(x)?;
        // A record from another version that cannot be read is left alone, not shown wrongly.
        if let Ok(t) = serde_json::from_str::<Task>(&b) {
            out.push(Task { state, later, ..t });
        }
    }
    Ok(out)
}
pub fn get(db: &Db, id: &str) -> Result<Task> {
    list(db)?.into_iter().find(|t| t.id == id).ok_or_else(|| Error::new(Code::NeverSeen, "that task is gone"))
}
/// What needs the person now.
pub fn open(db: &Db) -> Result<Vec<Task>> {
    let n = now();
    Ok(list(db)?.into_iter().filter(|t| t.state == "open" && t.later.is_none_or(|l| l <= n)).collect())
}
pub fn set(db: &Db, id: &str, state: &str, later: Option<i64>) -> Result<Task> {
    let t = Task { state: state.into(), later, ..get(db, id)? };
    put(db, &t)?;
    Ok(t)
}
pub fn forget_run(db: &Db, run: &str) -> Result<()> {
    for t in list(db)?.into_iter().filter(|t| t.run == run && t.state == "open") {
        set(db, &t.id, "skipped", None)?;
    }
    Ok(())
}

fn button(label: &str, does: &str, with: &str) -> Button {
    Button { label: label.into(), does: does.into(), with: with.into() }
}

/// The texts for each kind of work that a restore leaves to the person.
pub fn describe(kind: &str, name: &str, f: &Value) -> Task {
    let s = |k: &str| f[k].as_str().unwrap_or("").to_string();
    let l = |k: &str, w: &str| f[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string).or_else(|| x[w].as_str().map(str::to_string))).collect::<Vec<_>>();
    let steps = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut t = Task { kind: kind.into(), facts: f.clone(), ..Default::default() };
    match kind {
        "browser_passwords" => {
            t.title = format!("Bring your passwords into {name}");
            t.why = "The browser only lets you import passwords yourself.".into();
            t.steps = steps(&["Unlock your vault in Iterum and choose Export for browser.", "Open the browser’s password page.", "Choose Import and pick the file.", "Come back, so Iterum can delete the file."]);
            t.buttons = vec![button("Export for browser", "vault_csv", &s("browser")), button("Open password page", "open_browser", &s("page"))];
            let e = l("extensions", "name");
            if !e.is_empty() {
                t.exact.push(("Extensions you had".into(), e.join(", ")));
            }
            t.if_skipped = "Your bookmarks and history are back. You sign in to each website again, and your passwords stay in the vault.".into();
        }
        "shares" => {
            t.title = "Connect your network drives".into();
            t.why = "Windows may ask for the password of the other computer.".into();
            t.steps = steps(&["Open This PC and choose Map network drive.", "Use the letters and paths below."]);
            t.exact = f["shares"].as_array().into_iter().flatten().map(|x| (x["letter"].as_str().unwrap_or("").into(), x["path"].as_str().unwrap_or("").into())).collect();
            t.buttons = vec![button("Open This PC", "open", "shell:MyComputerFolder")];
            t.if_skipped = "Programs that look for these letters won’t find them.".into();
        }
        "pins" => {
            t.title = "Pin your apps to the taskbar".into();
            t.why = "Windows lets only you pin apps.".into();
            t.steps = steps(&["Open each app.", "Right-click it on the taskbar and choose Pin to taskbar."]);
            t.exact = vec![("Your pins, from left to right".into(), l("pins", "name").join(", "))];
            t.if_skipped = "Your taskbar keeps Windows’ own icons.".into();
        }
        "defaults" => {
            t.title = "Choose your default apps".into();
            t.why = "Windows protects this choice from other programs.".into();
            t.steps = steps(&["Open the settings page.", "Search for each file type below and choose the app."]);
            t.exact = f["choices"].as_array().into_iter().flatten().map(|x| (x["type"].as_str().unwrap_or("").into(), x["app"].as_str().unwrap_or("").into())).collect();
            t.buttons = vec![button("Open Default apps", "open", "ms-settings:defaultapps")];
            t.if_skipped = "Files open in Windows’ own apps until you change it.".into();
        }
        "wifi" => {
            t.title = "Connect to your Wi-Fi networks".into();
            t.why = "Their passwords are not in the ordinary part of a backup.".into();
            t.steps = steps(&["Look in your vault for the passwords.", "Choose each network and type its password."]);
            t.exact = l("networks", "name").into_iter().map(|n| ("Network".into(), n)).collect();
            t.buttons = vec![button("Open Wi-Fi settings", "open", "ms-settings:network-wifi")];
            t.if_skipped = "You type the password the next time you are there.".into();
        }
        "scheduled_task" => {
            t.title = format!("Decide about {name}");
            t.why = "It starts a program by itself, so Iterum never adds it without you.".into();
            t.steps = steps(&["Look at what it runs.", "Open Task Scheduler and choose Import Task, or leave it."]);
            t.exact = vec![("Runs".into(), s("program")), ("Name".into(), s("task"))];
            t.buttons = vec![button("Save its file", "save_task", ""), button("Open Task Scheduler", "open", "taskschd.msc")];
            t.if_skipped = "It doesn’t run on this PC.".into();
        }
        "key" => {
            let names = l("names", "name");
            t.title = "Put your keys back".into();
            t.why = "Private keys come only out of your vault, and only when you say so.".into();
            t.steps = steps(&["Open your vault with its password.", "On the page Keys, choose Put them back. Each one goes to its old folder.", "For a key you never put into the vault, make a new one and tell the services that knew the old one."]);
            t.exact = if names.is_empty() { vec![("Where it was".into(), s("path"))] } else { vec![("Keys you had".into(), names.join(", "))] };
            t.buttons = vec![button("Open your keys", "page", "vault/keys")];
            t.if_skipped = "Servers that expect these keys won’t let you in, and you can’t sign with them.".into();
        }
        "sign_in" => {
            t.title = format!("Sign in to {name}");
            t.why = "A sign-in belongs to one PC and can’t be copied.".into();
            t.steps = steps(&["Open the app and sign in. Your vault may have the password."]);
            t.if_skipped = "The app works like a new one until you sign in.".into();
        }
        "licence" => {
            t.title = format!("Enter the licence of {name}");
            t.why = "Licences are tied to a PC or an account.".into();
            t.steps = steps(&["Open the app and enter the key. Your vault may have it.", "If it says the key is in use, remove the old PC in your account with the maker."]);
            t.if_skipped = "It may stop working after a trial.".into();
        }
        "android" => {
            t.title = "Install your Android SDK packages".into();
            t.why = "Google wants you to accept its licence yourself.".into();
            t.steps = steps(&["Open Android Studio, then SDK Manager.", "Check the packages below and accept the licence."]);
            t.exact = vec![("Packages".into(), l("packages", "name").join(", "))];
            t.if_skipped = "Android projects won’t build.".into();
        }
        "uninstall" => {
            t.title = format!("Uninstall {name}");
            t.why = s("why");
            t.steps = steps(&["Open its uninstaller and follow it.", "Choose Keep my data if it asks and you want your files.", "Come back and press Check again."]);
            t.exact = [("Name in Windows", "shown"), ("Publisher", "publisher"), ("Version", "version"), ("Folder", "location")].iter().filter(|(_, k)| !s(k).is_empty()).map(|(a, k)| (a.to_string(), s(k))).collect();
            t.buttons = vec![button("Open uninstaller", "uninstall", ""), button("Open Installed apps", "open", "ms-settings:appsfeatures"), button("Show folder", "show", &s("location"))];
            t.if_skipped = "The app stays on this PC.".into();
        }
        _ => {
            let (n, v) = (if s("name").is_empty() { name.to_string() } else { s("name") }, s("version"));
            t.title = format!("Install {n}");
            t.why = if s("why").is_empty() { "Iterum knows no source it could install this from by itself.".into() } else { format!("{}.", s("why").trim_end_matches('.')) };
            t.steps = steps(&["Get the installer from its maker.", "Run it, then press Check again."]);
            t.exact = [("Name", n), ("Version", v), ("Publisher", s("publisher"))].into_iter().filter(|x| !x.1.is_empty()).map(|(a, b)| (a.to_string(), b)).collect();
            t.buttons = if s("url").starts_with("http") { vec![button("Open its website", "open", &s("url"))] } else { vec![] };
            t.buttons.push(button("Attach an installer", "attach", ""));
            t.if_skipped = "The app stays missing. Its settings are still in the backup.".into();
        }
    }
    t
}

/// A task that did not come from a restore.
pub fn own(id: &str, title: &str, why: &str, steps: &[&str], if_skipped: &str) -> Task {
    Task { id: id.into(), kind: "own".into(), title: title.into(), why: why.into(), steps: steps.iter().map(|s| s.to_string()).collect(), if_skipped: if_skipped.into(), facts: json!({}), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_says_what_why_and_what_if_not() {
        for k in ["browser_passwords", "shares", "pins", "defaults", "wifi", "scheduled_task", "key", "sign_in", "licence", "android", "uninstall", "install"] {
            let t = describe(k, "Acme", &json!({ "why": "Its uninstaller has no quiet mode.", "name": "Acme" }));
            assert!(!t.title.is_empty() && !t.why.is_empty() && !t.steps.is_empty() && !t.if_skipped.is_empty(), "{k}");
        }
    }

    #[test]
    fn tasks_survive_and_can_wait() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.db");
        let db = Db::open(&p).unwrap();
        put(&db, &Task { id: "a".into(), run: "r".into(), ..describe("pins", "", &json!({ "pins": ["Files", "Mail"] })) }).unwrap();
        drop(db);
        let db = Db::open(&p).unwrap();
        assert_eq!(open(&db).unwrap()[0].exact[0].1, "Files, Mail");
        set(&db, "a", "open", Some(now() + 3600)).unwrap();
        assert!(open(&db).unwrap().is_empty());
        set(&db, "a", "open", Some(now() - 1)).unwrap();
        assert_eq!(open(&db).unwrap().len(), 1);
        forget_run(&db, "r").unwrap();
        assert!(open(&db).unwrap().is_empty() && list(&db).unwrap().len() == 1);
    }
}
