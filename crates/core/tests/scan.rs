//! The seeded PC test: everything planted is found, in the right group, with an honest label.

mod seeded;

use iterum_core::backup::{Control, Exclude};
use iterum_core::items::*;
use iterum_core::scan::{self, Options};
use seeded::Pc;
use std::collections::{HashMap, HashSet};

fn look(pc: &Pc, o: &Options) -> Scan {
    scan::run(&pc.m, o, &Control::default(), &|_| {}).unwrap()
}
fn by<'a>(s: &'a Scan, name: &str) -> &'a Item {
    s.items.iter().find(|i| i.name.starts_with(name)).unwrap_or_else(|| panic!("{name} was not found among {:#?}", s.items.iter().map(|i| &i.name).collect::<Vec<_>>()))
}

#[test]
fn every_planted_thing_is_found() {
    let d = tempfile::tempdir().unwrap();
    let pc = Pc::seeded(d.path());
    let s = look(&pc, &Options { use_history: true, ..Default::default() });
    let check = |name: &str, group: Group, returns: Return, selected: bool| {
        let i = by(&s, name);
        assert_eq!((i.group, i.returns, i.selected), (group, returns, selected), "{name}: {i:#?}");
        assert!(!i.why.is_empty(), "{name} does not say why it is here");
    };
    // Only copies are always selected, however old.
    check("Documents", Group::Only, Return::Auto, true);
    assert!(!s.items.iter().any(|i| i.name.contains("Projects") || i.name.contains("Tools") || i.name.contains("Languages")), "folders whose content is listed are not copied around it");
    check("RAW", Group::Only, Return::Auto, true);
    check("Photos", Group::Only, Return::Auto, true);
    check("shop-api", Group::Only, Return::Auto, true);
    check("old-scraper", Group::Only, Return::Auto, true);
    check("label-printer", Group::Only, Return::Untested, true);
    check("quick", Group::Only, Return::Auto, true);
    check("Tiny Farm", Group::Only, Return::Auto, true);
    check("Moon", Group::Only, Return::Auto, true);
    check("Sticky Notes", Group::Only, Return::Auto, true);
    check("1 unsaved Notepad tab", Group::Only, Return::Untested, true);
    check("passwords.kdbx", Group::Only, Return::Auto, true);
    check("old.pst", Group::Only, Return::Auto, true);
    check("WSL: Ubuntu", Group::Only, Return::Auto, true);
    check("site", Group::Again, Return::Auto, true);
    check("Microsoft Visual Studio Code", Group::Hard, Return::Auto, true);
    check("Discord", Group::Again, Return::Help, true);
    check("Photo editor", Group::Again, Return::Own, true);
    check("Firefox", Group::Hard, Return::Auto, true);
    check("Google Chrome, Work", Group::Hard, Return::Help, true);
    check("1 font you added", Group::Hard, Return::Auto, true);
    check("Windows: File Explorer", Group::Hard, Return::Auto, true);
    check("Network drives", Group::Hard, Return::Help, true);
    check("Settings of 1 other program", Group::Hard, Return::Untested, true);
    // Unknown things are shown for a decision and never hidden or silently included.
    check("xfer", Group::Unsure, Return::Auto, false);
    check("Downloads", Group::Unsure, Return::Auto, false);
    check("Unrecognised tool: zz.exe", Group::Unsure, Return::None, false);
    check("node_modules, 1 folder", Group::Junk, Return::Auto, false);
    // Keys are named, and offered to the vault instead of the ordinary backup.
    let k = by(&s, "id_ed25519");
    assert_eq!((by(&s, "hexyl").source.kind.as_str(), by(&s, "bat").source.id.as_str()), ("choco", "main/bat"));
    assert_eq!((by(&s, "fd").source.id.as_str(), by(&s, "fd").version.as_str()), ("extras/fd", "10.3.0"));
    assert!(!s.items.iter().any(|i| i.name.starts_with("KB") || i.name == "hexyl.portable") && by(&s, "Chocolatey").source.kind == "winget" && by(&s, "Scoop").source.kind.is_empty());
    assert!(by(&s, "shop.key").why.iter().any(|w| w.contains("shop-api")) && by(&s, "Sign-in for npm").group == Group::Again);
    assert!(!k.selected && k.parts.is_empty() && k.detail == "SSH key" && k.group == Group::Only);

    assert!(by(&s, "shop-api").why.iter().any(|w| w.contains(".env")) && by(&s, "shop-api").why.iter().any(|w| w.contains("committed")));
    assert!(by(&s, "quick").source.id == "example/quick" && by(&s, "quick").source.release == "v2.0");
    assert_eq!(by(&s, "pixel-snap").tab, Tab::Mine);
    assert_eq!(by(&s, "Microsoft Visual Studio Code").source.id, "Microsoft.VisualStudioCode");
    assert_eq!(by(&s, "Microsoft Visual Studio Code").facts["extensions"][0], "rust-lang.rust-analyzer@0.4.1");
    assert!(!s.items.iter().any(|i| i.name.contains("Visual C++")), "runtimes are not somebody's choice");
    assert!(s.notes.iter().any(|n| n.text.contains("robin")), "{:?}", s.notes);
    assert!(s.no_history);
}

#[test]
fn versions_stay_separate_and_projects_decide() {
    let d = tempfile::tempdir().unwrap();
    let pc = Pc::seeded(d.path());
    let s = look(&pc, &Options::default());
    let py: Vec<&Item> = s.items.iter().filter(|i| i.family == "tool-python").collect();
    assert_eq!(py.len(), 3);
    let v = |x: &str| *py.iter().find(|i| i.version == x).unwrap();
    assert!(v("3.12.8").is_default && v("3.12.8").selected);
    assert!(v("3.10.11").selected && v("3.10.11").why[0].contains("old-scraper"));
    assert!(!v("3.9.13").selected && v("3.9.13").why.iter().any(|w| w.contains("Not used")));
    assert_eq!(v("3.12.8").facts["packages"][0]["name"], "requests");
    assert_eq!(v("3.10.11").source.id, "Python.Python.3.10");
    let node = s.items.iter().find(|i| i.family == "tool-node").unwrap();
    assert!(node.version == "24.4.0" && node.source.kind == "fnm" && node.used_by.len() == 2, "{node:#?}");
    let rust = s.items.iter().find(|i| i.family == "tool-rust").unwrap();
    assert_eq!(rust.facts["toolchains"][0]["targets"], serde_json::json!(["x86_64-pc-windows-msvc", "wasm32-unknown-unknown"]));
    assert_eq!(rust.facts["packages"][0]["url"], "git+https://github.com/example/cat-feeder#abc");
    assert!(s.items.iter().any(|i| i.family == "tool-java" && i.version == "21.0.5") && s.items.iter().any(|i| i.family == "tool-go" && i.version == "1.24.3"));
}

#[test]
fn secrets_stay_out_of_what_is_copied() {
    let d = tempfile::tempdir().unwrap();
    let pc = Pc::seeded(d.path());
    let s = look(&pc, &Options::default());
    let (roots, _) = scan::roots(&pc.m, &s.items, &Exclude::default());
    let repo = {
        use iterum_core::format::{Repo, crypto::Kdf, store::LocalDir};
        std::sync::Arc::new(Repo::init(std::sync::Arc::new(LocalDir::new(d.path().join("repo"))), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0)
    };
    let job = iterum_core::backup::Job { roots, ..Default::default() };
    let (snap, problems) = iterum_core::backup::run(&repo, &pc.m, &job, &Control::default(), &|_| {}).unwrap();
    assert!(problems.is_empty(), "{problems:#?}");
    let mut names = vec![];
    for r in &snap.roots {
        repo.walk(&r.tree, &mut |p, n| {
            if n.problem.is_none() {
                names.push(format!("{}/{p}", r.location));
            }
            Ok(true)
        })
        .unwrap();
    }
    let has = |x: &str| names.iter().any(|n| n.ends_with(x));
    for x in ["thesis.docx", "cat.jpg", "a.cr2", "new.js", "slot1.sav", "1.dat", "settings.json", "logins.json", "Bookmarks", "plum.sqlite", "Hand.ttf", "quick.exe", "label-printer.exe", "loose note.txt", "tiny-tool/config.ini", "passwords.kdbx"] {
        assert!(has(x) || names.iter().any(|n| n.contains(x)), "{x} is missing from {names:#?}");
    }
    for x in ["Login Data", "id_ed25519", "state.vscdb", "node_modules/x/index.js", "unknown.dat", "manual.pdf", "private.txt", "Cache/x"] {
        assert!(!has(x), "{x} should not be there");
    }
}

#[test]
fn left_out_and_kept_folders_can_be_nested() {
    let d = tempfile::tempdir().unwrap();
    let pc = Pc::seeded(d.path());
    let s = look(&pc, &Options::default());
    let docs = by(&s, "Documents").id.clone();
    let scraper = by(&s, "old-scraper").id.clone();
    let mut items = s.items.clone();
    let pick = |items: &mut Vec<Item>, on: &[&str]| items.iter_mut().for_each(|i| i.selected = on.contains(&i.id.as_str()));
    pick(&mut items, &[&docs, &scraper]);
    let (r, at) = scan::roots(&pc.m, &items, &Exclude::default());
    assert_eq!(r.len(), 1, "nothing is copied twice");
    assert_eq!(at[&scraper], [("loc:documents".to_string(), "old-scraper".to_string())]);
    pick(&mut items, &[&docs]);
    let (r, _) = scan::roots(&pc.m, &items, &Exclude::default());
    assert!(r[0].exclude.paths.iter().any(|p| p.ends_with("old-scraper")));
    // A file kept inside a folder that was left out is still copied.
    items.push(Item { id: "x".into(), selected: true, parts: vec![Part { location: "loc:x".into(), path: pc.home().join("Documents/old-scraper/requirements.txt"), ..Default::default() }], ..Default::default() });
    let (r, _) = scan::roots(&pc.m, &items, &Exclude::default());
    assert!(r.iter().any(|r| r.location == "loc:x"));
}

#[test]
fn coverage_puts_everything_in_one_group_and_names_what_would_be_lost() {
    let d = tempfile::tempdir().unwrap();
    let pc = Pc::seeded(d.path());
    let s = look(&pc, &Options::default());
    let all = |_: &str| true;
    let before = scan::coverage(&s, &HashMap::new(), &HashMap::new(), &all, &HashSet::new());
    assert_eq!(before.rows.iter().map(|r| &r.id).collect::<HashSet<_>>().len(), before.rows.len());
    assert!(before.lost.iter().any(|r| r.name == "Documents"));
    // After a backup of everything selected only the undecided and the left-out remain.
    let saved: scan::Saved = s.items.iter().filter(|i| i.selected).map(|i| (i.id.clone(), vec![])).collect();
    let after = scan::coverage(&s, &saved, &HashMap::new(), &all, &HashSet::new());
    let lost: Vec<&str> = after.lost.iter().map(|r| r.name.as_str()).collect();
    assert!(!lost.contains(&"Documents") && lost.contains(&"xfer") && lost.contains(&"id_ed25519"), "{lost:?}");
    assert!(after.rows.iter().any(|r| r.name.ends_with("robin") && r.state == Coverage::NotChecked && r.lost), "{:#?}", after.rows.iter().map(|r| &r.name).collect::<Vec<_>>());
    // A drive that stays loses nothing.
    let c_only = scan::coverage(&s, &HashMap::new(), &HashMap::new(), &|l| l == "C:", &HashSet::new());
    assert!(!c_only.lost.iter().any(|r| r.name == "Photos") && c_only.lost.iter().any(|r| r.name == "RAW"));
    let ok: HashSet<String> = after.lost.iter().map(|r| r.id.clone()).collect();
    assert!(scan::coverage(&s, &saved, &HashMap::new(), &all, &ok).lost.is_empty());
}
