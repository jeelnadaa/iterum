//! Backs up a difficult folder and restores it somewhere else, whole, interrupted and killed.

use iterum_core::backup::{self, Control, Exclude, Job, JobRoot};
use iterum_core::db::Db;
use iterum_core::files::{Choice, Choices, Outcome, Restore, hash_file, preview};
use iterum_core::format::crypto::Kdf;
use iterum_core::format::repo::Snapshot;
use iterum_core::format::store::LocalDir;
use iterum_core::format::{Code, Repo};
use iterum_core::machine::Machine;
use iterum_core::{quarantine::Quarantine, win};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut v = vec![0; len];
    blake3::Hasher::new().update(&seed.to_le_bytes()).finalize_xof().fill(&mut v);
    v
}
fn repo(at: &Path) -> Arc<Repo> {
    let s = Arc::new(LocalDir::new(at));
    Arc::new(if at.join("config").exists() { Repo::open(s, "p").unwrap() } else { Repo::init(s, "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0 })
}
fn job(path: &Path, exclude: Exclude) -> Job {
    Job { roots: vec![JobRoot { location: "loc:documents".into(), name: "Documents".into(), path: path.into(), known_folder: Some("documents".into()), exclude, ..Default::default() }], ..Default::default() }
}
fn save(r: &Arc<Repo>, m: &Machine, j: &Job) -> (Snapshot, Vec<backup::Problem>) {
    backup::run(r, m, j, &Control::default(), &|_| {}).unwrap()
}

/// Every kind of file that is easy to get wrong.
fn difficult(d: &Path) {
    fs::create_dir_all(d.join("Work/deep")).unwrap();
    fs::write(d.join("a.txt"), "hello").unwrap();
    fs::write(d.join("empty"), "").unwrap();
    fs::write(d.join("Work/ü 文件 🙂.txt"), "unicode").unwrap();
    fs::write(d.join("Work/big.bin"), noise(1, 9_000_000)).unwrap();
    fs::write(d.join("Work/setup.exe"), "MZ").unwrap();
    fs::write(d.join("Work/setup.exe:Zone.Identifier"), "[ZoneTransfer]\r\nHostUrl=https://example.com/setup.exe").unwrap();
    fs::write(d.join("hidden.ini"), "h").unwrap();
    win::set_attributes(&d.join("hidden.ini"), win::HIDDEN | win::SYSTEM | 1).unwrap();
    let long = (0..12).fold(d.join("Work/deep"), |p, i| p.join(format!("a rather long folder name {i:02}")));
    fs::create_dir_all(win::verbatim(&long)).unwrap();
    fs::write(win::verbatim(&long.join("at the end.txt")), "long").unwrap();
    assert!(long.as_os_str().len() > 300);
    fs::hard_link(d.join("Work/big.bin"), d.join("Work/big twin.bin")).unwrap();
    junction::create(d.join("Work"), d.join("to work")).unwrap();
    win::set_times(&d.join("a.txt"), win::filetime(1_000_000_000), win::filetime(1_200_000_000)).unwrap();
    win::set_times(&d.join("Work"), win::filetime(1_000_000_000), win::filetime(1_300_000_000)).unwrap();
}

/// Everything about a folder that should survive, by relative path.
fn picture(d: &Path) -> BTreeMap<String, String> {
    fn go(base: &Path, d: &Path, out: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(win::verbatim(d)).unwrap() {
            let e = e.unwrap();
            let p = d.join(e.file_name());
            let m = fs::symlink_metadata(win::verbatim(&p)).unwrap();
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            let t = win::unix(m.last_write_time());
            if junction::exists(&p).unwrap_or(false) {
                let to = junction::get_target(&p).unwrap();
                out.insert(rel, format!("junction {:?}", to.strip_prefix(base).unwrap_or(&to)));
            } else if m.is_dir() {
                out.insert(rel, format!("folder {t}"));
                go(base, &p, out);
            } else {
                let s: Vec<_> = win::streams(&p).into_iter().map(|(n, _)| (n.clone(), fs::read_to_string(format!("{}:{n}", win::verbatim(&p).display())).unwrap())).collect();
                out.insert(rel, format!("{:?} {t} {} {:x} {s:?}", hash_file(&p).unwrap(), m.len(), m.file_attributes() & 7));
            }
        }
    }
    let mut out = BTreeMap::new();
    go(d, d, &mut out);
    out
}

struct Target {
    m: Machine,
    db: Db,
    data: PathBuf,
}
fn target(root: &Path) -> Target {
    let m = Machine::made_up(root, "other");
    let data = m.local().join("Iterum");
    Target { db: Db::open(&data.join("iterum.db")).unwrap(), data, m }
}
impl Target {
    fn with<T>(&self, r: &Repo, moved: &(dyn Fn(&str) -> Option<PathBuf> + Sync), f: impl FnOnce(&Restore) -> T) -> T {
        f(&Restore { repo: r, db: &self.db, m: &self.m, data: &self.data, run: "run1", step: "docs", ctl: &Control::default(), moved, old_sid: None })
    }
    fn restore(&self, r: &Repo, s: &Snapshot, to: &Path, c: &Choices) -> iterum_core::Result<Outcome> {
        let from = PathBuf::from(&s.roots[0].original);
        let to2 = to.to_path_buf();
        self.with(r, &move |p| Path::new(p).strip_prefix(&from).ok().map(|x| to2.join(x)), |x| x.folder(&s.roots[0].tree, to, c, &|_, _, _| {}))
    }
}

#[test]
fn a_difficult_folder_comes_back_the_same_for_another_user_on_another_drive() {
    let d = tempfile::tempdir().unwrap();
    let old = Machine::made_up(&d.path().join("old"), "sam");
    let docs = old.folder("documents").unwrap().to_path_buf();
    difficult(&docs);
    let r = repo(&d.path().join("repo"));
    let (s, problems) = save(&r, &old, &job(&docs, Exclude::default()));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(s.is_complete() && s.stats.files == 8, "{:?}", s.stats);

    let t = target(&d.path().join("new"));
    let to = d.path().join("new/D/My documents");
    let p = preview(&r, &s.roots[0].tree, &to, &Default::default()).unwrap();
    assert_eq!((p.create, p.same, p.clashes.len()), (9, 0, 0), "eight files and a link");
    let o = t.restore(&r, &s, &to, &Choices::default()).unwrap();
    assert_eq!((o.created, o.problems.len()), (9, 0), "{:?}", o.problems);
    assert_eq!(picture(&docs), picture(&to));
    let twin = win::facts(&win::open_shared(&to.join("Work/big twin.bin")).unwrap()).unwrap();
    assert_eq!(twin.links, 2, "still one file with two names");

    // Undo leaves the place as it was: not there at all.
    let u = t.with(&r, &|_| None, |x| x.undo(&HashSet::new())).unwrap();
    assert!(u.left.is_empty(), "{:?}", u.left);
    assert!(!to.exists());
    assert_eq!(fs::read_to_string(docs.join("a.txt")).unwrap(), "hello", "the junction was removed, not what it points to");
}

#[test]
fn the_second_backup_reads_only_what_changed() {
    let d = tempfile::tempdir().unwrap();
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    difficult(&docs);
    let r = repo(&d.path().join("repo"));
    save(&r, &m, &job(&docs, Exclude::default()));
    fs::write(docs.join("a.txt"), "HELLO").unwrap();
    fs::write(docs.join("new.txt"), "n").unwrap();
    let read = std::sync::Mutex::new(backup::Progress::default());
    let (s, _) = backup::run(&r, &m, &job(&docs, Exclude::default()), &Control::default(), &|p| *read.lock().unwrap() = p.clone()).unwrap();
    assert_eq!((s.stats.new_files, s.stats.changed_files), (1, 1));
    assert!(s.stats.added < 60_000, "{}", s.stats.added);
    // Same size and time, other content: only a full reread can notice, and does.
    let (c, w) = (fs::metadata(docs.join("a.txt")).unwrap().creation_time(), fs::metadata(docs.join("a.txt")).unwrap().last_write_time());
    fs::write(docs.join("a.txt"), "HeLLo").unwrap();
    win::set_times(&docs.join("a.txt"), c, w).unwrap();
    let mut j = job(&docs, Exclude::default());
    j.reread = true;
    let (s, _) = save(&r, &m, &j);
    let n = r.find(&s.roots[0].tree, "a.txt").unwrap().unwrap();
    assert_eq!(r.peek(&n, 99).unwrap(), b"HeLLo");
}

#[test]
fn unreadable_and_skipped_files_are_named_and_never_called_complete() {
    let d = tempfile::tempdir().unwrap();
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    fs::write(docs.join("fine.txt"), "x").unwrap();
    fs::write(docs.join("locked.db"), "in use").unwrap();
    fs::create_dir_all(docs.join("app/node_modules/x")).unwrap();
    fs::write(docs.join("app/package.json"), "{}").unwrap();
    fs::write(docs.join("junk.tmp"), "x").unwrap();
    let _hold = fs::OpenOptions::new().read(true).write(true).share_mode(0).open(docs.join("locked.db")).unwrap();
    let r = repo(&d.path().join("repo"));
    let (s, p) = save(&r, &m, &job(&docs, Exclude { names: vec!["*.tmp".into()], rebuildable: true, ..Default::default() }));
    assert_eq!((p.len(), p[0].path.as_str(), p[0].code), (1, "locked.db", Code::FileInUse));
    assert!(p[0].message.contains("open in"), "names the program: {}", p[0].message);
    assert!(!s.is_complete());
    let saved: Vec<backup::Problem> = r.record(&s, "problems").unwrap();
    assert_eq!(saved, p);
    for (n, c) in [("app/node_modules", Code::ExcludedByUser), ("junk.tmp", Code::ExcludedByUser), ("locked.db", Code::FileInUse)] {
        assert_eq!(r.find(&s.roots[0].tree, n).unwrap().unwrap().problem, Some(c), "{n}");
    }
    let t = target(&d.path().join("new"));
    let o = t.restore(&r, &s, &d.path().join("new/D/x"), &Choices::default()).unwrap();
    assert_eq!((o.created, o.problems.len()), (2, 1));
}

#[test]
fn different_files_are_never_overwritten_without_an_answer() {
    let d = tempfile::tempdir().unwrap();
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    for n in ["same", "keep", "replace", "both", "unanswered"] {
        fs::write(docs.join(n), format!("{n} saved")).unwrap();
    }
    let r = repo(&d.path().join("repo"));
    let (s, _) = save(&r, &m, &job(&docs, Exclude::default()));
    let t = target(&d.path().join("new"));
    let to = t.m.folder("documents").unwrap().to_path_buf();
    for n in ["keep", "replace", "both", "unanswered"] {
        fs::write(to.join(n), format!("{n} here")).unwrap();
    }
    fs::write(to.join("same"), "same saved").unwrap();
    fs::write(to.join("stranger"), "mine").unwrap();
    let before = picture(&to);
    let p = preview(&r, &s.roots[0].tree, &to, &Default::default()).unwrap();
    assert_eq!((p.same, p.clashes.len(), p.clashes[0].here_is_newer), (1, 4, true));
    let c = Choices { all: None, each: [("keep", Choice::Keep), ("replace", Choice::Replace), ("both", Choice::Both)].map(|(a, b)| (a.to_string(), b)).into(), ..Default::default() };
    let o = t.restore(&r, &s, &to, &c).unwrap();
    assert_eq!((o.same, o.kept, o.replaced, o.created), (1, 1, 1, 1));
    assert_eq!((o.problems.len(), o.problems[0].code, o.problems[0].path.as_str()), (1, Code::ModifiedSince, "unanswered"));
    let read = |n: &str| fs::read_to_string(to.join(n)).unwrap();
    assert_eq!((read("keep"), read("replace"), read("both"), read("both (from backup)"), read("unanswered"), read("stranger")), ("keep here".into(), "replace saved".into(), "both here".into(), "both saved".into(), "unanswered here".into(), "mine".into()));

    // One restored file is edited before the undo, so it has to stay until somebody says otherwise.
    fs::write(to.join("both (from backup)"), "edited since").unwrap();
    let u = t.with(&r, &|_| None, |x| x.undo(&HashSet::new())).unwrap();
    assert_eq!((u.left.len(), u.left[0].code), (1, Code::ModifiedSince));
    assert_eq!(read("replace"), "replace here");
    let u = t.with(&r, &|_| None, |x| x.undo(&HashSet::from([to.join("both (from backup)")]))).unwrap();
    assert!(u.left.is_empty());
    assert_eq!(picture(&to), before, "exactly as before");
    let q = Quarantine { db: &t.db, m: &t.m, data: &t.data };
    assert!(q.list().unwrap().iter().any(|h| fs::read_to_string(&h.stored).unwrap() == "edited since"), "even that copy is kept in quarantine");
}

#[test]
fn a_hostile_backup_cannot_write_outside_its_folder() {
    use iterum_core::format::repo::Writer;
    use iterum_core::format::tree::{Node, Tree};
    let d = tempfile::tempdir().unwrap();
    let r = repo(&d.path().join("repo"));
    let w = Writer::new(&r);
    let mut content = vec![];
    let (size, hash) = w.stream(&b"evil"[..], &mut |_, c| { content.extend(c); Ok(()) }).unwrap();
    let nodes = ["../up", "..\\up2", "C:\\abs", "NUL", "x:stream", "dot.", "UP", "up"].iter().map(|n| Node { name: n.to_string(), size, hash: Some(hash), content: content.clone(), ..Default::default() }).collect();
    let tree = w.tree(&Tree { nodes }).unwrap();
    w.flush().unwrap();
    let t = target(&d.path().join("new"));
    let to = d.path().join("new/D/in");
    let o = t.with(&r, &|_| None, |x| x.folder(&tree, &to, &Choices::default(), &|_, _, _| {})).unwrap();
    assert_eq!(o.problems.len(), 0, "{:?}", o.problems);
    assert_eq!(fs::read_dir(&to).unwrap().count(), 8, "all eight are inside, under safe names");
    assert!(!d.path().join("new/D/up").exists() && !d.path().join("new/D/up2").exists());
    assert!(o.differences.len() >= 7);
}

#[test]
fn a_link_planted_in_the_destination_is_not_followed() {
    let d = tempfile::tempdir().unwrap();
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    fs::create_dir(docs.join("sub")).unwrap();
    fs::write(docs.join("sub/x"), "x").unwrap();
    fs::write(docs.join("y"), "y").unwrap();
    let r = repo(&d.path().join("repo"));
    let (s, _) = save(&r, &m, &job(&docs, Exclude::default()));
    let t = target(&d.path().join("new"));
    let (to, victim) = (d.path().join("new/D/to"), d.path().join("new/D/victim"));
    fs::create_dir_all(&to).unwrap();
    fs::create_dir_all(&victim).unwrap();
    junction::create(&victim, to.join("sub")).unwrap();
    let o = t.restore(&r, &s, &to, &Choices::default()).unwrap();
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
    assert_eq!((o.created, o.problems[0].code), (1, Code::DestinationAmbiguous));
}

/// Runs in a process of its own that ends itself at a journal boundary.
#[test]
#[ignore = "started by the test below"]
fn child() {
    let root = PathBuf::from(std::env::var_os("ITERUM_CHILD").unwrap());
    let r = repo(&root.join("repo"));
    let s = r.snapshots().unwrap().pop().unwrap();
    let t = target(&root.join("new"));
    let to = t.m.folder("documents").unwrap().to_path_buf();
    if std::env::var_os("ITERUM_UNDO").is_some() {
        t.with(&r, &|_| None, |x| x.undo(&HashSet::new())).unwrap();
    } else {
        let o = t.restore(&r, &s, &to, &Choices { all: Some(Choice::Replace), ..Default::default() }).unwrap();
        assert!(o.problems.is_empty(), "{:?}", o.problems);
    }
}

#[test]
fn killed_at_every_journal_boundary_it_still_ends_right() {
    let exe = std::env::current_exe().unwrap();
    let start = |root: &Path, after: Option<u32>, undo: bool| {
        let mut c = std::process::Command::new(&exe);
        c.args(["--exact", "child", "--ignored", "--nocapture"]).env("ITERUM_CHILD", root).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        if let Some(n) = after {
            c.env("ITERUM_FAULT_AFTER", n.to_string());
        }
        if undo {
            c.env("ITERUM_UNDO", "1");
        }
        c.status().unwrap().success()
    };
    let mut kills = 0;
    for undo in [false, true] {
        for n in 0.. {
            let d = tempfile::tempdir().unwrap();
            let m = Machine::made_up(&d.path().join("pc"), "sam");
            let docs = m.folder("documents").unwrap().to_path_buf();
            fs::create_dir(docs.join("sub")).unwrap();
            fs::write(docs.join("one"), "one saved").unwrap();
            fs::write(docs.join("sub/two"), noise(3, 400_000)).unwrap();
            fs::write(docs.join("three"), "three saved").unwrap();
            let r = repo(&d.path().join("repo"));
            save(&r, &m, &job(&docs, Exclude::default()));
            let to = target(&d.path().join("new")).m.folder("documents").unwrap().to_path_buf();
            fs::write(to.join("one"), "one here").unwrap();
            let before = picture(&to);
            if undo {
                assert!(start(d.path(), None, false));
            }
            let survived = start(d.path(), Some(n), undo);
            assert!(to.join("one").exists() || !survived);
            // After the power cut: run it again, and it finishes the job.
            assert!(start(d.path(), None, undo), "boundary {n}, undo {undo}");
            if undo {
                assert_eq!(picture(&to).keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>(), "boundary {n}");
                assert_eq!(fs::read_to_string(to.join("one")).unwrap(), "one here", "boundary {n}");
            } else {
                assert_eq!(picture(&to), picture(&docs), "boundary {n}");
                assert!(start(d.path(), None, true), "the undo after a cut-off restore");
                assert_eq!(fs::read_to_string(to.join("one")).unwrap(), "one here", "boundary {n}");
                assert_eq!(picture(&to).len(), 1, "boundary {n}: {:?}", picture(&to));
            }
            if survived {
                break;
            }
            kills += 1;
        }
    }
    assert!(kills > 12, "only {kills} boundaries were tried");
    eprintln!("killed {kills} times");
}

#[test]
fn a_stopped_backup_leaves_nothing_half_done() {
    let d = tempfile::tempdir().unwrap();
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    difficult(&docs);
    let r = repo(&d.path().join("repo"));
    let ctl = Control::default();
    ctl.stop();
    assert!(backup::run(&r, &m, &job(&docs, Exclude::default()), &ctl, &|_| {}).is_err());
    assert!(r.snapshots().unwrap().is_empty());
    assert!(r.write_lock("next").is_ok(), "the next run can start at once");
}

/// Windows' list of a folder keeps the old size and time of a file while a program holds it open, and
/// also when it was changed through its second name. The backup must not believe that list.
#[test]
fn a_change_that_the_folder_list_does_not_show_is_still_saved() {
    let d = tempfile::tempdir().unwrap();
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    fs::write(docs.join("mail.pst"), "first").unwrap();
    fs::write(docs.join("twin.txt"), "first").unwrap();
    fs::create_dir(d.path().join("elsewhere")).unwrap();
    let second = d.path().join("elsewhere/twin.txt");
    fs::hard_link(docs.join("twin.txt"), &second).unwrap();
    let r = repo(&d.path().join("repo"));
    save(&r, &m, &job(&docs, Exclude::default()));

    std::thread::sleep(std::time::Duration::from_millis(50));
    let mut mail = fs::OpenOptions::new().append(true).share_mode(7).open(docs.join("mail.pst")).unwrap();
    std::io::Write::write_all(&mut mail, b" and a new message").unwrap();
    fs::write(&second, "changed through the other name").unwrap();
    let listed: Vec<u64> = fs::read_dir(&docs).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).collect();
    println!("the list says {listed:?}");

    let (s, problems) = save(&r, &m, &job(&docs, Exclude::default()));
    assert!(problems.is_empty(), "{problems:?}");
    let t = target(&d.path().join("new"));
    let to = d.path().join("new/D/back");
    t.restore(&r, &s, &to, &Choices::default()).unwrap();
    assert_eq!(fs::read_to_string(to.join("mail.pst")).unwrap(), "first and a new message");
    assert_eq!(fs::read_to_string(to.join("twin.txt")).unwrap(), "changed through the other name");
}
