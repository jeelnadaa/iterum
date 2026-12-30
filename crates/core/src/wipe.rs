//! “Is it safe to reset this PC now?” Every answer comes from facts gathered just before, and the
//! person can accept a risk only one by one. Also the recovery sheet, which never holds a secret.

use crate::items::{count, human};
use crate::scan::Row;
use crate::tasks::Button;
use crate::vault::Trap;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

/// The newest backup, and what is known about it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Newest {
    pub place: String,
    pub name: String,
    pub time: i64,
    pub problems: u64,
    /// Read back from the place after it was made.
    pub verified: bool,
    pub damaged: bool,
    /// Every place that holds it is on a drive that will be erased.
    pub erased: bool,
    /// The same disk as an erased one, although another partition.
    pub same_disk: bool,
    pub copies: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DriveFacts {
    pub letter: String,
    pub label: String,
    /// `erase`, `stay` or `unsure`.
    pub fate: String,
    /// `on`, `off`, `locked` or empty when Windows did not say.
    pub bitlocker: String,
    pub is_windows: bool,
    pub efs_files: u64,
    /// The key that opens those files is in the vault, and that is in a backup.
    pub efs_safe: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Export {
    pub item: String,
    pub name: String,
    pub done: bool,
}
/// Everything the check looks at. Lists hold what is wrong, so an empty list is good news.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Facts {
    pub now: i64,
    pub scan_time: i64,
    pub newest: Option<Newest>,
    pub drives: Vec<DriveFacts>,
    pub drives_confirmed: bool,
    /// Not reviewed, not checked or not saved, on a drive that will be erased.
    pub lost: Vec<Row>,
    pub limits: Vec<(String, String)>,
    pub passphrase_proven: bool,
    pub exports: Vec<Export>,
    pub vault_exists: bool,
    pub traps: Vec<Trap>,
    /// Repositories with work that is neither pushed nor in the backup.
    pub repositories: Vec<(String, String)>,
    pub plaintext: Vec<PathBuf>,
    pub changed: u64,
    pub newer: Vec<String>,
    pub unread: Vec<String>,
    pub large_left_out: Vec<(String, u64)>,
    pub machines_left_out: Vec<String>,
    pub licences: Vec<String>,
    pub sign_out: Vec<String>,
    pub passkeys: Vec<String>,
    /// `None` when hardware could not be read.
    pub network_drivers: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    pub id: String,
    /// Has to be right before a reset. The others are worth a look.
    pub must: bool,
    pub ok: bool,
    /// The person said that they know about it.
    pub accepted: bool,
    /// Some things nobody should accept, such as having no backup.
    pub can_accept: bool,
    pub title: String,
    pub text: String,
    pub list: Vec<String>,
    /// How many there are in all; the list is cut.
    pub count: u64,
    pub button: Option<Button>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Verdict {
    /// `ready`, `accepted` or `not_ready`.
    pub result: String,
    pub checks: Vec<Check>,
    /// What still has to be done.
    pub blockers: u64,
    pub accepted: Vec<String>,
    pub time: i64,
}

pub fn check(f: &Facts, accepted: &HashSet<String>) -> Verdict {
    let mut v = Verdict { time: f.now, ..Default::default() };
    let page = |label: &str, with: &str| Some(Button { label: label.into(), does: "page".into(), with: with.into() });
    let names = |l: &[String]| l.iter().take(50).cloned().collect::<Vec<_>>();
    let mut add = |must: bool, ok: bool, id: &str, title: &str, text: String, list: &[String], can: bool, button: Option<Button>| {
        let taken = !ok && can && accepted.contains(id);
        v.checks.push(Check { id: id.into(), must, ok, accepted: taken, can_accept: can, title: title.into(), text, list: names(list), count: list.len() as u64, button: if ok { None } else { button } });
    };
    // ---- must pass ----
    match &f.newest {
        None => add(true, false, "backup", "There is no backup", "Everything on this PC would be gone.".into(), &[], false, page("Make a backup", "backups/create")),
        Some(n) => {
            let ok = n.verified && !n.damaged;
            let text = if n.damaged { format!("The check of {} found damaged parts.", n.name) } else if ok { format!("On {}, and read back.", n.name) } else { format!("It is on {}, but was not read back yet.", n.name) };
            add(true, ok, "backup", if ok { "Your backup is whole" } else { "Your backup is not proven" }, text, &[], false, page("Check it now", "wipe/verify"));
            let ok = !n.erased && !n.same_disk;
            add(true, ok, "elsewhere", if ok { "Your backup survives the reset" } else { "The reset would erase your backup" }, if n.erased { "Its only copy is on a drive you want to erase.".into() } else if n.same_disk { "It is on another partition of the disk with Windows. Deleting partitions during setup erases both.".into() } else { "It is not on a drive that will be erased.".to_string() }, &[], !n.erased, page("Copy it to another drive", "backups/copy"));
            add(true, n.problems == 0, "problems", if n.problems == 0 { "Everything you chose was saved" } else { "Some files were not saved" }, if n.problems == 0 { "No file was left out by mistake.".into() } else { format!("{} could not be read.", count(n.problems, "file", "files")) }, &f.unread, true, page("See them", "backups"));
        }
    }
    let unsure: Vec<String> = f.drives.iter().filter(|d| d.fate != "erase" && d.fate != "stay").map(|d| format!("{} {}", d.letter, d.label).trim().to_string()).collect();
    let ok = f.drives_confirmed && unsure.is_empty();
    add(true, ok, "drives", if ok { "You confirmed which drives are erased" } else { "Say which drives will be erased" }, f.drives.iter().map(|d| format!("{} {}", d.letter, if d.fate == "erase" { "is erased" } else if d.fate == "stay" { "stays" } else { "is not decided" })).collect::<Vec<_>>().join(", ") + ".", &unsure, false, page("Go through your drives", "pc/drives"));
    // Each thing that would be lost is accepted by itself, under its own id.
    let open: Vec<&Row> = f.lost.iter().filter(|r| r.key && !accepted.contains(&r.id)).collect();
    let l: Vec<String> = open.iter().map(|r| format!("{} ({}). {}", r.name, r.detail, r.reason)).collect();
    add(true, open.is_empty(), "keys", if open.is_empty() { "Your keys are safe" } else { "Some keys exist only on this PC" }, if open.is_empty() { "Nothing that signs, opens or logs in is left behind.".into() } else { format!("{} would be gone for good. Nobody can make the same key again.", count(open.len() as u64, "key", "keys")) }, &l, false, page("See your keys", "vault/keys"));
    let open: Vec<&Row> = f.lost.iter().filter(|r| !r.key && !accepted.contains(&r.id)).collect();
    let taken: Vec<&Row> = f.lost.iter().filter(|r| accepted.contains(&r.id)).collect();
    let l: Vec<String> = open.iter().map(|r| if r.bytes > 0 { format!("{}, {}. {}", r.name, human(r.bytes), r.reason) } else { format!("{}. {}", r.name, r.reason) }).collect();
    add(true, open.is_empty(), "lost", if open.is_empty() { "Nothing is lost that you don’t know about" } else { "Some things would be lost" }, if open.is_empty() { if taken.is_empty() { "Everything on the erased drives is saved or can be installed again.".into() } else { format!("You accepted {}.", count(taken.len() as u64, "loss", "losses")) } } else { "They are on an erased drive and in no backup. Save them, or accept each one.".to_string() }, &l, false, page("Go through them", "home/lost"));
    for d in f.drives.iter().filter(|d| d.fate == "stay" && matches!(d.bitlocker.as_str(), "on" | "locked")) {
        add(true, accepted.contains(&format!("saved:bitlocker:{}", d.letter)), &format!("bitlocker:{}", d.letter), &format!("The BitLocker key of {}", d.letter), format!("{} stays, but may be locked after the reset. Without its key nobody can open it. Save the key somewhere else than on this PC.", d.letter), &[], false, Some(Button { label: "Open BitLocker settings".into(), does: "open".into(), with: "control:/name Microsoft.BitLockerDriveEncryption".into() }));
    }
    for d in f.drives.iter().filter(|d| d.fate == "stay" && d.efs_files > 0) {
        add(true, d.efs_safe || accepted.contains(&format!("saved:efs:{}", d.letter)), &format!("efs:{}", d.letter), &format!("The key for encrypted files on {}", d.letter), if d.efs_safe { "It is in your vault, and in your backup.".into() } else { format!("{} on {} open only with the key of this Windows account. Put that key into your vault first.", count(d.efs_files, "file", "files"), d.letter) }, &[], false, page("See your keys", "vault/keys"));
    }
    add(true, f.passphrase_proven, "passphrase", if f.passphrase_proven { "You know your passphrase" } else { "Type your passphrase once more" }, if f.passphrase_proven { "You typed it correctly.".into() } else { "Without it, or the recovery key, nobody can open your backup. Not even Iterum.".to_string() }, &[], false, page("Try it", "wipe/passphrase"));
    let left: Vec<&Export> = f.exports.iter().filter(|e| !e.done).collect();
    add(true, left.is_empty(), "passwords", if left.is_empty() { "Browser passwords are dealt with" } else { "Passwords are still only in a browser" }, if left.is_empty() { "They are in your vault, move with their browser, or you skipped them.".into() } else { "Your browser keeps them for this PC only.".to_string() }, &left.iter().map(|e| e.name.clone()).collect::<Vec<_>>(), true, page("Export them", "home/passwords"));
    for t in f.traps.iter().filter(|t| t.blocks) {
        add(true, false, &format!("trap:{}", t.id), &t.title, t.text.clone(), &[], true, page("Open your vault", "vault"));
    }
    if f.vault_exists && !f.traps.iter().any(|t| t.blocks) {
        add(true, true, "vault", "Your vault is in the backup", "Nothing in it locks you out.".into(), &[], false, None);
    }
    add(true, f.repositories.is_empty(), "repositories", if f.repositories.is_empty() { "No work is left in a repository" } else { "Some work exists only here" }, if f.repositories.is_empty() { "Everything is pushed or in the backup.".into() } else { "It is not pushed, and not in the backup.".to_string() }, &f.repositories.iter().map(|(n, w)| format!("{n}: {w}")).collect::<Vec<_>>(), true, page("Add it", "home/lost"));
    add(true, f.plaintext.is_empty(), "plaintext", if f.plaintext.is_empty() { "No password file is lying around" } else { "A file with readable passwords is still here" }, if f.plaintext.is_empty() { "Iterum cleaned up after itself.".into() } else { "Finish the export or delete it.".to_string() }, &f.plaintext.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(), false, page("Deal with it", "home/passwords"));

    // ---- worth a look ----
    let n = f.changed + f.newer.len() as u64;
    add(false, n == 0, "changed", if n == 0 { "Nothing changed since the backup" } else { "Things changed since the backup" }, if n == 0 { String::new() } else { format!("{} and {}. One more backup takes them along.", count(f.changed, "changed file", "changed files"), count(f.newer.len() as u64, "new thing", "new things")) }, &f.newer, true, page("Back up once more", "backups/create"));
    let l: Vec<String> = f.limits.iter().map(|(n, t)| format!("{n}: {t}")).collect();
    add(false, l.is_empty(), "limits", if l.is_empty() { "Nothing needs you afterwards" } else { "Things you will have to do again" }, "Iterum can’t save these. Better to know now.".into(), &l, true, None);
    let l: Vec<String> = f.large_left_out.iter().map(|(n, b)| format!("{n}, {}", human(*b))).collect();
    add(false, l.is_empty(), "large", if l.is_empty() { "No large folder was left out" } else { "Large folders you left out" }, String::new(), &l, true, page("Look again", "backups/create"));
    let simple: [(&str, &[String], &str, &str); 4] = [
        ("machines", &f.machines_left_out, "Linux systems and containers that are not saved", "Everything inside them would be gone."),
        ("licences", &f.licences, "Licences to give back", "Deactivate them, so you can use them on the new PC."),
        ("sign_out", &f.sign_out, "Apps that count this PC", "Sign out where the number of PCs is limited."),
        ("passkeys", &f.passkeys, "Passkeys on this PC", "They can’t be moved. Add another way to sign in first."),
    ];
    for (id, l, title, text) in simple.into_iter().filter(|x| !x.1.is_empty()) {
        add(false, false, id, title, text.into(), l, true, None);
    }
    if f.drives.iter().any(|d| d.is_windows && d.bitlocker == "on") {
        add(false, false, "windows_bitlocker", "BitLocker protects your Windows drive", "Windows may ask for its key when you start the reset. Iterum never collects these keys, so save it yourself.".into(), &[], true, Some(Button { label: "Open BitLocker settings".into(), does: "open".into(), with: "control:/name Microsoft.BitLockerDriveEncryption".into() }));
    }
    match f.network_drivers {
        Some(true) => add(false, true, "network", "Network drivers are in the backup", "A new Windows can get online with them.".into(), &[], true, None),
        Some(false) => add(false, false, "network", "Network drivers are not in the backup", "If the new Windows doesn’t know your network card, it can’t download anything.".into(), &[], true, page("Add them", "backups/create")),
        None => {}
    }
    if let Some(n) = &f.newest {
        add(false, n.copies > 1, "second", if n.copies > 1 { "You have a second copy" } else { "There is only one copy" }, if n.copies > 1 { format!("Your backup is in {}.", count(n.copies, "place", "places")) } else { "Drives break. A second copy costs little.".into() }, &[], true, page("Make a second copy", "backups/copy"));
    }

    let open = |c: &&Check| c.must && !c.ok && !c.accepted;
    v.blockers = v.checks.iter().filter(open).count() as u64;
    v.accepted = v.checks.iter().filter(|c| c.accepted && c.must).map(|c| c.title.clone()).chain(taken.iter().map(|r| r.name.clone())).collect();
    v.result = if v.blockers > 0 { "not_ready" } else if v.accepted.is_empty() { "ready" } else { "accepted" }.into();
    v
}

// ---- the recovery sheet ----------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub computer: String,
    /// Already written for people, such as “21 December 2026, 20:14”.
    pub date: String,
    /// Name and where to find it.
    pub places: Vec<(String, String)>,
    pub has_recovery_key: bool,
    pub shares: Option<(u8, u8)>,
    pub drives: Vec<(String, String)>,
    pub tasks: Vec<String>,
    pub limits: Vec<String>,
    /// Vault entries the person chose to print, after a warning.
    pub entries: Vec<(String, Vec<(String, String)>)>,
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
pub const HOME: &str = "https://github.com/jeelnadaa/iterum/releases";
/// A page for printing. It says where everything is, and holds neither passphrase nor recovery key.
pub fn sheet(s: &Sheet) -> String {
    let li = |v: &[String]| v.iter().map(|x| format!("<li>{}</li>", esc(x))).collect::<String>();
    let rows = |v: &[(String, String)]| v.iter().map(|(a, b)| format!("<tr><th>{}</th><td>{}</td></tr>", esc(a), esc(b))).collect::<String>();
    let mut o = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Iterum recovery sheet</title><style>
@page{{margin:18mm}}body{{font:11pt/1.5 'Segoe UI',sans-serif;color:#111;max-width:170mm;margin:0 auto}}h1{{font-size:26pt;margin:0 0 2mm}}h2{{font-size:13pt;margin:7mm 0 1mm;border-bottom:1px solid #999}}
th{{text-align:left;padding:1mm 5mm 1mm 0;vertical-align:top;white-space:nowrap}}td{{padding:1mm 0;word-break:break-word}}ol,ul{{margin:1mm 0;padding-left:6mm}}.box{{border:1.5px solid #111;padding:3mm 4mm;margin:4mm 0}}code{{font:10pt Consolas,monospace}}
</style><h1>Getting {} back</h1><p>Made on {}. Keep this paper away from the PC.</p>",
        esc(&s.computer),
        esc(&s.date)
    );
    o += &format!("<h2>Your backup</h2><table>{}</table>", rows(&s.places));
    o += &format!("<h2>What to do</h2><ol><li>Install Windows and connect to the internet.</li><li>Get Iterum: <code>{HOME}</code>, or run it from your Reset USB.</li><li>Connect the drive with your backup.</li><li>Open Iterum, choose <b>Restore</b> and pick the backup.</li><li>Type your passphrase. Iterum shows a plan before it changes anything.</li></ol>");
    o += "<div class=\"box\">";
    o += "Your passphrase is <b>not</b> on this paper. ";
    o += if s.has_recovery_key { "If you forget it, your recovery key opens the backup. It is on its own sheet." } else { "You have no recovery key, so without the passphrase nobody can open the backup." };
    if let Some((k, n)) = s.shares {
        o += &format!(" {k} of the {n} people you gave a part to can open it together.");
    }
    o += "</div>";
    if !s.drives.is_empty() {
        o += &format!("<h2>Drives</h2><table>{}</table>", rows(&s.drives));
    }
    if !s.tasks.is_empty() {
        o += &format!("<h2>Still open</h2><ul>{}</ul>", li(&s.tasks));
    }
    if !s.limits.is_empty() {
        o += &format!("<h2>You will have to do these again</h2><ul>{}</ul>", li(&s.limits));
    }
    if !s.entries.is_empty() {
        o += "<h2>From your vault</h2><p><b>Anyone holding this paper can read these.</b></p>";
        for (n, f) in &s.entries {
            o += &format!("<h3>{}</h3><table>{}</table>", esc(n), rows(f));
        }
    }
    o + "<h2>Without Iterum</h2><p>The file <code>iterum-recover.exe</code> on the same page opens the backup from a command line. Its format is public.</p></html>"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Facts {
        Facts {
            newest: Some(Newest { name: "Stick".into(), verified: true, copies: 2, ..Default::default() }),
            drives: vec![DriveFacts { letter: "C:".into(), fate: "erase".into(), is_windows: true, ..Default::default() }, DriveFacts { letter: "D:".into(), fate: "stay".into(), ..Default::default() }],
            drives_confirmed: true,
            passphrase_proven: true,
            network_drivers: Some(true),
            ..Default::default()
        }
    }
    fn run(f: &Facts, a: &[&str]) -> Verdict {
        check(f, &a.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn only_proven_facts_make_it_ready() {
        assert_eq!(run(&good(), &[]).result, "ready");
        assert_eq!(run(&Facts::default(), &["backup", "drives", "passphrase"]).result, "not_ready", "these cannot be accepted away");
        let blocks = |f: Facts, id: &str| {
            let v = run(&f, &[]);
            assert_eq!(v.result, "not_ready", "{id}");
            assert_eq!(v.checks.iter().filter(|c| c.must && !c.ok).map(|c| c.id.as_str()).collect::<Vec<_>>(), [id]);
        };
        let n = |f: &dyn Fn(&mut Newest)| {
            let mut g = good();
            f(g.newest.as_mut().unwrap());
            g
        };
        blocks(n(&|n| n.verified = false), "backup");
        blocks(n(&|n| n.damaged = true), "backup");
        blocks(n(&|n| n.erased = true), "elsewhere");
        blocks(n(&|n| n.problems = 2), "problems");
        blocks(Facts { drives_confirmed: false, ..good() }, "drives");
        blocks(Facts { passphrase_proven: false, ..good() }, "passphrase");
        blocks(Facts { plaintext: vec!["C:\\x.csv".into()], ..good() }, "plaintext");
        blocks(Facts { repositories: vec![("shop".into(), "2 commits".into())], ..good() }, "repositories");
        blocks(Facts { exports: vec![Export { name: "Edge".into(), ..Default::default() }], ..good() }, "passwords");
        blocks(Facts { traps: vec![Trap { id: "own-key".into(), blocks: true, title: "t".into(), text: "x".into() }], ..good() }, "trap:own-key");
        let mut f = good();
        f.drives[1].bitlocker = "on".into();
        blocks(f.clone(), "bitlocker:D:");
        assert_eq!(run(&f, &["saved:bitlocker:D:"]).result, "ready");
        // Things worth a look never block.
        let v = run(&Facts { changed: 4, licences: vec!["Editor".into()], network_drivers: Some(false), ..good() }, &[]);
        assert!(v.result == "ready" && v.checks.iter().any(|c| c.id == "licences" && !c.must));
    }

    #[test]
    fn risks_are_accepted_one_by_one_and_stay_listed() {
        let row = |id: &str| Row { id: id.into(), name: format!("Thing {id}"), lost: true, ..Default::default() };
        let f = Facts { lost: vec![row("a"), row("b")], exports: vec![Export { name: "Edge".into(), ..Default::default() }], ..good() };
        assert_eq!(run(&f, &["a"]).result, "not_ready");
        assert_eq!(run(&f, &["lost", "passwords"]).result, "not_ready", "not all at once");
        let v = run(&f, &["a", "b", "passwords"]);
        assert_eq!((v.result.as_str(), v.accepted.len()), ("accepted", 3), "{:?}", v.accepted);
    }

    #[test]
    fn the_sheet_says_where_things_are_and_escapes_names() {
        let h = sheet(&Sheet { computer: "<b>PC".into(), places: vec![("Stick".into(), "F:\\Backups".into())], shares: Some((2, 3)), has_recovery_key: true, tasks: vec!["Sign in & go".into()], ..Default::default() });
        assert!(h.contains("&lt;b&gt;PC") && h.contains("F:\\Backups") && h.contains("Sign in &amp; go") && h.contains("2 of the 3") && !h.contains("From your vault"));
    }
}
