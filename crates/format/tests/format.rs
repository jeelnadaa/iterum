use iterum_format::archive::{self, Archive};
use iterum_format::crypto::{Kdf, Key};
use iterum_format::keys::RecoveryKey;
use iterum_format::repo::*;
use iterum_format::store::{LocalDir, Storage};
use iterum_format::tree::*;
use iterum_format::vault::*;
use iterum_format::{Code, now};
use proptest::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

fn fast() -> Kdf {
    Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)
}
/// Repeatable bytes that do not compress.
fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut v = vec![0; len];
    blake3::Hasher::new().update(&seed.to_le_bytes()).finalize_xof().fill(&mut v);
    v
}
fn make(dir: &Path) -> (Arc<Repo>, RecoveryKey) {
    let (r, k) = Repo::init(Arc::new(LocalDir::new(dir)), "pass", fast()).unwrap();
    (Arc::new(r), k)
}
fn reopen(dir: &Path) -> Arc<Repo> {
    Arc::new(Repo::open(Arc::new(LocalDir::new(dir)), "pass").unwrap())
}
fn file(w: &Writer, name: &str, data: &[u8]) -> Node {
    let mut content = vec![];
    let (size, hash) = w.stream(data, &mut |_, c| { content.extend(c); Ok(()) }).unwrap();
    Node { name: name.into(), size, hash: Some(hash), content, ..Default::default() }
}
fn dir(w: &Writer, name: &str, nodes: Vec<Node>) -> Node {
    Node { name: name.into(), kind: NodeKind::Dir, tree: Some(w.tree(&Tree { nodes }).unwrap()), ..Default::default() }
}
fn snap(r: &Arc<Repo>, w: &Writer, time: i64, nodes: Vec<Node>) -> Snapshot {
    let g = r.write_lock("test").unwrap();
    let tree = w.tree(&Tree { nodes }).unwrap();
    let root = Root { location: "loc:docs".into(), name: "Documents".into(), original: "C:\\Docs".into(), known_folder: None, volume: Default::default(), tree, single: false, files: 0, bytes: 0 };
    r.commit(&g, w, Snapshot { time, computer: "PC".into(), user: "sam".into(), made_with: "test".into(), roots: vec![root], ..Default::default() }).unwrap()
}
fn content(r: &Repo, s: &Snapshot, path: &str) -> Vec<u8> {
    let n = r.find(&s.roots[0].tree, path).unwrap().expect(path);
    let mut v = vec![];
    r.read_file(&n, &mut v).unwrap();
    v
}
static GO: AtomicBool = AtomicBool::new(false);
fn check(r: &Repo, d: Depth) -> Verdict {
    r.verify(d, &GO, &|_, _| {}).unwrap()
}

#[test]
fn what_goes_in_comes_out_the_same() {
    let d = tempfile::tempdir().unwrap();
    let big = noise(1, 23 * 1024 * 1024 + 17);
    let s = {
        let (r, _) = make(d.path());
        let w = Writer::new(&r);
        let inner = dir(&w, "Photos", vec![file(&w, "big.raw", &big), file(&w, "empty", b""), file(&w, "ü 文件.txt", "héllo".as_bytes())]);
        snap(&r, &w, now(), vec![inner, file(&w, "a.txt", b"a")])
    };
    let r = reopen(d.path());
    let got = r.snapshots().unwrap().pop().unwrap();
    assert_eq!(got.id, s.id);
    assert_eq!(content(&r, &got, "Photos/big.raw"), big);
    assert_eq!(content(&r, &got, "photos/BIG.RAW"), big, "Windows ignores case");
    assert_eq!(content(&r, &got, "Photos/empty"), b"");
    assert_eq!(content(&r, &got, "Photos/ü 文件.txt"), "héllo".as_bytes());
    assert!(r.find(&got.roots[0].tree, "Photos/none").unwrap().is_none());
    assert!(check(&r, Depth::Full).is_good());
}

#[test]
fn nothing_readable_leaks_into_the_storage() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let w = Writer::new(&r);
    snap(&r, &w, now(), vec![file(&w, "SECRET-NAME.txt", b"SECRET-CONTENT SECRET-CONTENT")]);
    for (n, _) in r.storage().list("").unwrap() {
        let b = r.storage().get(&n).unwrap();
        for word in ["SECRET", "Documents", "sam"] {
            assert!(!b.windows(word.len()).any(|x| x == word.as_bytes()), "{word} is readable in {n}");
        }
    }
}

#[test]
fn a_second_backup_only_adds_what_changed() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let mut data = noise(2, 40 * 1024 * 1024);
    let w = Writer::new(&r);
    let a = snap(&r, &w, 1000, vec![file(&w, "movie", &data)]);
    // Ten bytes inserted near the front shift everything after them.
    data.splice(5_000_000..5_000_000, *b"0123456789");
    let w = Writer::new(&r);
    let b = snap(&r, &w, 2000, vec![file(&w, "movie", &data), file(&w, "copy of movie", &data)]);
    assert!(b.stats.added < 9 * 1024 * 1024, "added {} bytes of 40 MB", b.stats.added);
    assert!(a.stats.added > 40 * 1024 * 1024);
    assert_eq!(content(&r, &b, "copy of movie"), data);
}

#[test]
fn stream_cuts_do_not_depend_on_how_the_data_arrives() {
    struct Drip<'a>(&'a [u8], usize);
    impl std::io::Read for Drip<'_> {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.1.min(b.len()).min(self.0.len());
            b[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let data = noise(3, 20 * 1024 * 1024);
    let w = Writer::new(&r);
    let whole = file(&w, "x", &data).content;
    let mut drip = vec![];
    w.stream(Drip(&data, 7919), &mut |_, c| { drip.extend(c); Ok(()) }).unwrap();
    assert_eq!(whole, drip);
}

#[test]
fn an_interrupted_run_leaves_no_snapshot_and_its_data_is_reused() {
    let d = tempfile::tempdir().unwrap();
    let data = noise(4, 300 * 1024 * 1024);
    {
        let (r, _) = make(d.path());
        let w = Writer::new(&r);
        file(&w, "x", &data);
        // Dropped without a flush, as if the process was killed.
    }
    let r = reopen(d.path());
    assert!(r.snapshots().unwrap().is_empty());
    let w = Writer::new(&r);
    let s = snap(&r, &w, 1, vec![file(&w, "x", &data)]);
    assert!(s.stats.added < 80 * 1024 * 1024, "sent {} again", s.stats.added);
    assert_eq!(content(&r, &s, "x"), data);
}

#[test]
fn damage_is_found_named_and_repaired_from_the_source() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let (a, b) = (noise(5, 3_000_000), noise(6, 3_000_000));
    let w = Writer::new(&r);
    let fa = file(&w, "a", &a);
    w.flush().unwrap(); // a and b end up in different packs
    let s = snap(&r, &w, 1, vec![fa, file(&w, "b", &b)]);
    drop(r);
    let pack = {
        let r = reopen(d.path());
        r.storage().list("packs/").unwrap().into_iter().find(|(n, _)| {
            let p = d.path().join(n);
            let good = fs::read(&p).unwrap();
            let mut bad = good.clone();
            bad[1000] ^= 1;
            fs::write(&p, bad).unwrap();
            let hit = r.verify(Depth::Full, &GO, &|_, _| {}).unwrap().affected.iter().any(|(_, f)| f == "Documents/a");
            fs::write(&p, good).unwrap();
            hit
        }).unwrap().0
    };
    let p = d.path().join(&pack);
    let mut bytes = fs::read(&p).unwrap();
    bytes[1000] ^= 1;
    fs::write(&p, bytes).unwrap();
    let r = reopen(d.path());
    assert!(check(&r, Depth::Quick).is_good(), "a quick check does not read the data");
    let v = check(&r, Depth::Full);
    assert_eq!(v.affected, [(s.hex(), "Documents/a".to_string())]);
    assert_eq!(content(&r, &s, "b"), b, "undamaged files stay readable");
    let n = r.find(&s.roots[0].tree, "a").unwrap().unwrap();
    assert_eq!(r.read_file(&n, &mut vec![]).unwrap_err().code, Code::DataCorrupt);
    // The next backup stores the damaged part again, which heals the old snapshot too.
    r.drop_damaged(&r.write_lock("t").unwrap(), &v).unwrap();
    let w = Writer::new(&r);
    snap(&r, &w, 2, vec![file(&w, "a", &a)]);
    assert_eq!(content(&r, &s, "a"), a);
    assert!(check(&r, Depth::Full).is_good());
    // A missing pack is noticed even by the quick check.
    fs::remove_file(d.path().join(r.storage().list("packs/").unwrap()[0].0.as_str())).unwrap();
    assert!(!check(&r, Depth::Quick).is_good());
}

#[test]
fn parts_of_a_check_add_up_to_a_full_one() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let w = Writer::new(&r);
    snap(&r, &w, 1, vec![file(&w, "a", &noise(7, 100 * 1024 * 1024))]);
    let full = check(&r, Depth::Full).bytes;
    let parts: u64 = (0..3).map(|n| check(&r, Depth::Part { n, of: 3 }).bytes).sum();
    assert_eq!(full, parts);
}

#[test]
fn a_lost_or_broken_index_is_rebuilt() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let data = noise(8, 3_000_000);
    let w = Writer::new(&r);
    let s = snap(&r, &w, 1, vec![file(&w, "a", &data)]);
    let n = r.storage().list("index/").unwrap()[0].0.clone();
    fs::write(d.path().join(&n), b"garbage").unwrap();
    assert_eq!(content(&reopen(d.path()), &s, "a"), data);
}

#[test]
fn cleanup_frees_space_but_never_what_is_still_needed() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let (keep, go) = (noise(9, 2_000_000), noise(10, 28_000_000));
    let w = Writer::new(&r);
    let s1 = snap(&r, &w, 1, vec![file(&w, "keep", &keep), file(&w, "go", &go)]);
    let w = Writer::new(&r);
    let s2 = snap(&r, &w, 2, vec![file(&w, "keep", &keep)]);
    let before = r.stored();
    r.trash(&s1.hex()).unwrap();
    assert_eq!(r.snapshots().unwrap().len(), 1);
    // Within the grace period nothing is lost and it can come back.
    r.cleanup(&r.write_lock("t").unwrap(), 3600).unwrap();
    assert_eq!(r.stored(), before);
    r.untrash(&s1.hex()).unwrap();
    assert_eq!(content(&r, &s1, "go"), go);
    r.trash(&s1.hex()).unwrap();
    let c = r.cleanup(&r.write_lock("t").unwrap(), 0).unwrap();
    assert_eq!(c.snapshots, 1);
    assert!(r.stored() < before / 5, "{} of {before} left", r.stored());
    assert_eq!(content(&r, &s2, "keep"), keep);
    let r = reopen(d.path());
    assert_eq!(content(&r, &s2, "keep"), keep);
    assert!(check(&r, Depth::Full).is_good());
}

#[test]
fn pinned_snapshots_outlive_every_rule() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let w = Writer::new(&r);
    let day = 86_400;
    let s: Vec<_> = (0..60).map(|i| snap(&r, &w, 1_700_000_000 + i * day, vec![])).collect();
    r.pin(&s[0].hex(), true).unwrap();
    let keep = Keep { last: 1, daily: 7, weekly: 0, monthly: 0 };
    let gone: HashSet<_> = r.beyond(&keep).unwrap().iter().map(|s| s.hex()).collect();
    assert_eq!(gone.len(), 60 - 7 - 1);
    assert!(!gone.contains(&s[0].hex()) && !gone.contains(&s[59].hex()));
    assert_eq!(r.trash(&s[0].hex()).unwrap_err().code, Code::PolicyBlocked);
    r.pin(&s[0].hex(), false).unwrap();
    assert_eq!(r.beyond(&keep).unwrap().len(), 60 - 7);
}

#[test]
fn only_one_writer_at_a_time() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let other = reopen(d.path());
    let g = r.write_lock("Sam’s laptop").unwrap();
    let e = other.write_lock("me").err().unwrap();
    assert!(e.code == Code::FileInUse && e.message.contains("Sam’s laptop"));
    drop(g);
    drop(other.write_lock("me").unwrap());
    // One cut off by a crash while being written does not block for ever.
    fs::write(d.path().join("lock"), b"half").unwrap();
    assert!(other.write_lock("me").is_ok());
}

#[test]
fn compare_names_every_kind_of_change() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let w = Writer::new(&r);
    let same = dir(&w, "same", vec![file(&w, "x", b"x")]);
    let a = snap(&r, &w, 1, vec![same.clone(), file(&w, "edit", b"1"), file(&w, "gone", b"g"), dir(&w, "old", vec![file(&w, "moved", b"mmm")])]);
    let b = snap(&r, &w, 2, vec![same, file(&w, "edit", b"22"), file(&w, "new", b"n"), dir(&w, "fresh", vec![file(&w, "moved", b"mmm")])]);
    let mut d: Vec<_> = r.compare(Some(&a.roots[0].tree), Some(&b.roots[0].tree)).unwrap().into_iter().map(|d| (d.path, d.change, d.from)).collect();
    d.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(d, [
        ("edit".into(), Change::Changed, None),
        ("fresh".into(), Change::Added, None),
        ("fresh/moved".into(), Change::Moved, Some("old/moved".to_string())),
        ("gone".into(), Change::Removed, None),
        ("new".into(), Change::Added, None),
        ("old".into(), Change::Removed, None),
    ]);
}

#[test]
fn a_very_long_folder_list_survives() {
    let d = tempfile::tempdir().unwrap();
    let (r, _) = make(d.path());
    let w = Writer::new(&r);
    let many: Vec<Node> = (0..60_000).map(|i| Node { name: format!("a file with a rather long name number {i:06}.txt"), size: i, modified: i * 7, ..Default::default() }).collect();
    let s = snap(&r, &w, 1, vec![dir(&w, "many", many)]);
    let t = r.find(&s.roots[0].tree, "many").unwrap().unwrap().tree.unwrap();
    assert_eq!(r.tree(&t).unwrap().nodes.len(), 60_000);
    r.cleanup(&r.write_lock("t").unwrap(), 0).unwrap();
    assert_eq!(reopen(d.path()).tree(&t).unwrap().nodes.len(), 60_000);
}

#[test]
fn passphrases_and_recovery_keys_open_a_repository() {
    let d = tempfile::tempdir().unwrap();
    let (r, rk) = make(d.path());
    let st: Arc<dyn Storage> = Arc::new(LocalDir::new(d.path()));
    assert_eq!(Repo::open(st.clone(), "wrong").err().unwrap().code, Code::AuthRequired);
    assert!(Repo::open_with_recovery(st.clone(), &rk).is_ok());
    r.change_passphrase("neu 新 пароль", fast()).unwrap();
    assert!(Repo::open(st.clone(), "pass").is_err());
    assert!(Repo::open(st.clone(), "neu 新 пароль").is_ok());
    assert_eq!(Repo::init(st, "again", fast()).err().unwrap().code, Code::PreexistingItem);
}

#[test]
fn an_archive_holds_the_same_backup_whole_or_split() {
    let d = tempfile::tempdir().unwrap();
    let (r, rk) = make(&d.path().join("repo"));
    let data = noise(11, 40 * 1024 * 1024);
    let w = Writer::new(&r);
    let old = snap(&r, &w, 1, vec![file(&w, "other", &noise(12, 40 * 1024 * 1024))]);
    w.flush().unwrap();
    let w = Writer::new(&r);
    let s = snap(&r, &w, 2, vec![file(&w, "a", &data)]);
    for limit in [None, Some(10 * 1024 * 1024)] {
        let p = d.path().join(format!("me{}.iterum", limit.unwrap_or(0)));
        let files = archive::export(&r, std::slice::from_ref(&s), &p, limit, &|_, _| {}).unwrap();
        assert_eq!(files.len() > 1, limit.is_some());
        let a = Repo::open(Arc::new(Archive::open(&p).unwrap()), "pass").unwrap();
        assert_eq!(content(&a, &s, "a"), data);
        assert_eq!(a.snapshots().unwrap().len(), 1);
        assert!(a.snapshot(&old.hex()).is_err());
        assert!(check(&a, Depth::Full).is_good());
        assert!(a.storage().put("x", b"").is_err(), "looking never changes it");
        assert!(Repo::open_with_recovery(Arc::new(Archive::open(&p).unwrap()), &rk).is_ok());
        // An existing file is never replaced.
        assert!(archive::export(&r, std::slice::from_ref(&s), &p, limit, &|_, _| {}).is_err());
        assert!(files.iter().all(|f| f.exists()));
        // Cut short: say so, and still open what is whole.
        let last = files.last().unwrap();
        fs::OpenOptions::new().write(true).open(last).unwrap().set_len(fs::metadata(last).unwrap().len() - 60).unwrap();
        let cut = Archive::open(&p).unwrap();
        assert!(cut.salvaged);
        assert_eq!(content(&Repo::open(Arc::new(cut), "pass").unwrap(), &s, "a"), data);
    }
    assert!(Archive::open(&d.path().join("none.iterum")).is_err());
}

#[test]
fn copying_to_another_repository_seals_it_again() {
    let d = tempfile::tempdir().unwrap();
    let (a, _) = make(&d.path().join("a"));
    let (b, _) = make(&d.path().join("b"));
    let data = noise(13, 5_000_000);
    let w = Writer::new(&a);
    let mut n = file(&w, "x", &data);
    n.streams.push(Stream { name: "Zone.Identifier".into(), size: 3, content: w.blob(b"web").unwrap().content });
    let s = snap(&a, &w, 1, vec![dir(&w, "d", vec![n])]);
    a.copy_to(&b, &[s], "me", &|_| Ok(())).unwrap();
    let s = b.snapshots().unwrap().pop().unwrap();
    assert_eq!(content(&b, &s, "d/x"), data);
    assert!(check(&b, Depth::Full).is_good());
}

// ---- vault ---------------------------------------------------------------------------

fn login(title: &str, password: &str) -> Entry {
    let f = |n: &str, k, v: &str| Field { name: n.into(), kind: k, value: Secret::new(v) };
    Entry { kind: EntryKind::Login, now: Version { title: title.into(), fields: vec![f("Email", FieldKind::Email, "sam@example.com"), f("Password", FieldKind::Hidden, password)], ..Default::default() }, ..Default::default() }
}

#[test]
fn the_vault_keeps_odd_passwords_exactly() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("vault.bin");
    let odd = " , \"quote\" 'x' \\ \t 密码 🔑  ";
    let rk = RecoveryKey::random();
    let (v, mut o) = Vault::create(&p, "vault pass", fast(), &rk).unwrap();
    let id = o.contents.save(login("Mail", odd));
    v.save(&o).unwrap();
    let v = Vault::load(&p).unwrap().unwrap();
    assert_eq!(v.open("wrong").err().unwrap().code, Code::AuthRequired);
    assert_eq!(v.open("vault pass").unwrap().contents.get(&id).unwrap().field("password"), Some(odd));
    assert_eq!(v.open_with_recovery(&rk).unwrap().contents.entries.len(), 1);
    let raw = fs::read(&p).unwrap();
    for w in ["Mail", "sam@example.com", "quote"] {
        assert!(!raw.windows(w.len()).any(|x| x == w.as_bytes()), "{w} is readable");
    }
    assert!(!format!("{:?}", o.contents).contains("quote"), "nothing secret in a log");
    assert!(Vault::create(&p, "x", fast(), &rk).is_err());
    // The same sheet of paper opens a new backup place too, and only the open vault gives it away.
    let kept = rk.keep(o.key());
    let same = RecoveryKey::kept(&kept, o.key()).unwrap();
    assert_eq!(*same.text(), *rk.text());
    assert!(RecoveryKey::kept(&kept, &Key::random()).is_err());
    let d2 = tempfile::tempdir().unwrap();
    let store = Arc::new(LocalDir::new(d2.path()));
    drop(Repo::init_with(store.clone(), "p", fast(), &same).unwrap());
    Repo::open_with_recovery(store, &rk).unwrap();
}

#[test]
fn older_wordings_can_come_back() {
    let mut c = Contents::default();
    let id = c.save(login("A", "one"));
    let mut e = c.get(&id).unwrap().clone();
    e.now.fields[1].value = Secret::new("two");
    c.save(e);
    let e = c.get(&id).unwrap().clone();
    assert_eq!((e.field("Password"), e.before.len()), (Some("two"), 1));
    c.save(e.clone());
    assert_eq!(c.get(&id).unwrap().before.len(), 1, "saving without a change adds no history");
    c.revert(&id, &e.before[0].rev.clone()).unwrap();
    assert_eq!(c.get(&id).unwrap().field("Password"), Some("one"));
    assert_eq!(c.get(&id).unwrap().before.len(), 2);
}

#[test]
fn two_pcs_merge_without_losing_either_side() {
    let mut a = Contents::default();
    let ids: Vec<String> = ["both", "mine", "theirs", "gone", "gone but edited"].iter().map(|t| a.save(login(t, "0"))).collect();
    let mut b = a.clone();
    let edit = |c: &mut Contents, id: &str, p: &str| {
        let mut e = c.get(id).unwrap().clone();
        e.now.fields[1].value = Secret::new(p);
        c.save(e);
    };
    edit(&mut a, &ids[0], "A");
    edit(&mut b, &ids[0], "B");
    edit(&mut a, &ids[1], "A");
    edit(&mut b, &ids[2], "B");
    b.delete(&ids[3]);
    b.delete(&ids[4]);
    edit(&mut a, &ids[4], "A");
    let fresh = b.save(login("new there", "n"));
    let twins = a.merge(b.clone());
    let pw = |id: &str| a.get(id).and_then(|e| e.field("Password")).map(str::to_string);
    assert_eq!(twins.len(), 1);
    assert_eq!((pw(&ids[0]), pw(&twins[0])), (Some("A".into()), Some("B".into())));
    assert_eq!((pw(&ids[1]), pw(&ids[2])), (Some("A".into()), Some("B".into())));
    assert_eq!((pw(&ids[3]), pw(&ids[4]), pw(&fresh)), (None, Some("A".into()), Some("n".into())));
    // An old copy does not bring a deleted entry back.
    let n = a.entries.len();
    let mut old = Contents::default();
    old.entries.push(Entry { id: ids[3].clone(), ..b.entries[0].clone() });
    old.entries[0].now.rev = a.deleted[&ids[3]][0].clone();
    a.merge(old);
    assert_eq!(a.entries.len(), n);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    /// Whatever a broken or hostile file contains, reading it ends in an error and never in a crash.
    #[test]
    fn broken_files_never_crash(mut junk in proptest::collection::vec(any::<u8>(), 0..400), cut in 0usize..400) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.iterum");
        for start in [&b""[..], b"PCBKAR01", b"PCBKVLT1"] {
            let mut b = start.to_vec();
            b.extend(&junk);
            fs::write(&p, &b).unwrap();
            let _ = Archive::open(&p);
            let _ = Vault::load(&p);
        }
        junk.extend(b"PCBKEND1");
        junk.truncate(cut.max(8));
        fs::write(&p, [b"PCBKAR01".as_slice(), &junk].concat()).unwrap();
        let _ = Archive::open(&p);
    }
    #[test]
    fn a_vault_with_a_changed_byte_does_not_open(at in any::<prop::sample::Index>(), bit in 0u8..8) {
        use std::sync::OnceLock;
        static V: OnceLock<Vec<u8>> = OnceLock::new();
        let d = tempfile::tempdir().unwrap();
        let good = V.get_or_init(|| {
            let p = d.path().join("v");
            let (v, mut o) = Vault::create(&p, "p", fast(), &RecoveryKey::random()).unwrap();
            o.contents.save(login("x", "y"));
            v.save(&o).unwrap();
            fs::read(&p).unwrap()
        });
        let mut b = good.clone();
        let i = at.index(b.len());
        b[i] ^= 1 << bit;
        let p = d.path().join("w");
        fs::write(&p, &b).unwrap();
        // Either it does not open, or the change was in the spare second way in and the contents are right.
        if let Ok(Some(v)) = Vault::load(&p) && let Ok(o) = v.open("p") {
            prop_assert_eq!(o.contents.entries[0].field("Password"), Some("y"));
        }
    }
}
