//! Talks to a real S3 server. Run with `ITERUM_S3_SERVER=<path to s3s-fs>` and `--ignored`.

use iterum_core::format::store::Storage;
use iterum_core::format::{Code, Repo, crypto::Kdf, repo::Depth};
use iterum_core::storage::{Bucket, S3};
use iterum_core::{backup, files, machine::Machine};
use std::process::{Child, Command};
use std::sync::{Arc, atomic::AtomicBool};

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "needs an S3 server"]
fn a_backup_goes_to_an_s3_server_and_comes_back() {
    let exe = std::env::var("ITERUM_S3_SERVER").expect("ITERUM_S3_SERVER names the test server");
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("store/backups")).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let _s = Server(Command::new(exe).args(["--host", "127.0.0.1", "--port", &port.to_string(), "--access-key", "test", "--secret-key", "test-secret"]).arg(d.path().join("store")).spawn().unwrap());
    let start = std::time::Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed().as_secs() < 20, "the server did not start");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let b = Bucket { endpoint: format!("http://127.0.0.1:{port}"), bucket: "backups".into(), prefix: "my pc".into(), key_id: "test".into(), ..Default::default() };
    assert_eq!(S3::new(&b, "wrong", false).unwrap().list("").unwrap_err().code, Code::AuthRequired);
    // Where nothing is deleted, uploads carry a checksum, and the lock is written over instead.
    let strict = Bucket { prefix: "strict".into(), ..b.clone() };
    let only: Arc<dyn Storage> = Arc::new(iterum_core::storage::AddOnly(Arc::new(S3::new(&strict, "test-secret", true).unwrap())));
    let r = Arc::new(Repo::init(only.clone(), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
    for _ in 0..2 {
        drop(r.write_lock("me").unwrap());
    }
    assert_eq!(only.delete("config").unwrap_err().code, Code::PolicyBlocked);
    let store: Arc<dyn Storage> = Arc::new(S3::new(&b, "test-secret", false).unwrap());
    assert!(!Repo::exists(&*store).unwrap());
    let repo = Arc::new(Repo::init(store.clone(), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
    assert!(Repo::init(store.clone(), "q", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).is_err(), "an existing backup is never replaced");

    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    std::fs::write(docs.join("grüße.txt"), "hello").unwrap();
    std::fs::write(docs.join("big.bin"), (0..3_000_000u32).flat_map(u32::to_le_bytes).collect::<Vec<_>>()).unwrap();
    let job = backup::Job { roots: vec![backup::JobRoot { location: "loc:documents".into(), name: "Documents".into(), path: docs.clone(), ..Default::default() }], ..Default::default() };
    let (snap, problems) = backup::run(&repo, &m, &job, &Default::default(), &|_| {}).unwrap();
    assert!(problems.is_empty());
    // One writer at a time, also online.
    let g = repo.write_lock("one").unwrap();
    assert_eq!(repo.write_lock("two").err().unwrap().code, Code::FileInUse);
    drop(g);

    let again = Repo::open(store, "p").unwrap();
    assert!(again.verify(Depth::Full, &AtomicBool::new(false), &|_, _| {}).unwrap().is_good());
    let db = iterum_core::db::Db::open(&d.path().join("x.db")).unwrap();
    let to = d.path().join("back");
    let r = files::Restore { repo: &again, db: &db, m: &m, data: d.path(), run: "r", step: "s", ctl: &Default::default(), moved: &|_| None, old_sid: None };
    let out = r.folder(&snap.roots[0].tree, &to, &Default::default(), &|_, _, _| {}).unwrap();
    assert!(out.problems.is_empty() && out.created == 2, "{out:?}");
    for f in ["grüße.txt", "big.bin"] {
        assert!(std::fs::read(docs.join(f)).unwrap() == std::fs::read(to.join(f)).unwrap());
    }
    let raw: Vec<u8> = walk(&d.path().join("store"));
    assert!(!raw.windows(5).any(|w| w == b"hello"), "the provider never sees content");
}
/// `ITERUM_DAV_SERVER` is the path to `dufs`, a file server that speaks WebDAV.
#[test]
#[ignore = "needs a WebDAV server"]
fn a_backup_goes_to_an_online_folder_and_comes_back() {
    use iterum_core::dav::{Dav, Folder};
    let exe = std::env::var("ITERUM_DAV_SERVER").expect("ITERUM_DAV_SERVER names the test server");
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("store")).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let _s = Server(Command::new(exe).args(["--bind", "127.0.0.1", "--port", &port.to_string(), "--allow-all", "--auth", "sam:test word@/:rw"]).arg(d.path().join("store")).stdout(std::process::Stdio::null()).spawn().unwrap());
    let start = std::time::Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed().as_secs() < 20, "the server did not start");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // A folder that does not exist yet, with a space in it.
    let f = Folder { url: format!("http://127.0.0.1:{port}/Backups/My PC"), user: "sam".into() };
    assert_eq!(Dav::new(&f, "wrong").unwrap().put("config", b"x").unwrap_err().code, Code::AuthRequired);
    let s = Dav::new(&f, "test word").unwrap();
    assert!(!Repo::exists(&s).unwrap() && s.list("").unwrap().is_empty());
    assert!(s.put_new("lock", b"one").unwrap() && !s.put_new("lock", b"two").unwrap() && s.get("lock").unwrap() == b"one", "only the first one gets the lock");
    s.put("lock", b"three").unwrap();
    s.put("packs/aa/aabb", b"0123456789").unwrap();
    s.put("packs/bb/bbcc", b"x").unwrap();
    assert_eq!(s.list("packs/").unwrap(), [("packs/aa/aabb".to_string(), 10), ("packs/bb/bbcc".to_string(), 1)]);
    assert_eq!(s.list("").unwrap().len(), 3);
    assert_eq!(s.get_range("packs/aa/aabb", 3, 4).unwrap(), b"3456");
    assert_eq!((s.get_range("packs/aa/aabb", 8, 4).unwrap_err().code, s.get("packs/none").unwrap_err().code), (Code::DataCorrupt, Code::NeverSeen));
    for n in ["lock", "packs/aa/aabb", "packs/bb/bbcc", "packs/none"] {
        s.delete(n).unwrap();
    }

    let store: Arc<dyn Storage> = Arc::new(s);
    let repo = Arc::new(Repo::init(store.clone(), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    std::fs::write(docs.join("grüße.txt"), "hello").unwrap();
    std::fs::write(docs.join("big.bin"), (0..3_000_000u32).flat_map(u32::to_le_bytes).collect::<Vec<_>>()).unwrap();
    let job = backup::Job { roots: vec![backup::JobRoot { location: "loc:documents".into(), name: "Documents".into(), path: docs.clone(), ..Default::default() }], ..Default::default() };
    let (snap, problems) = backup::run(&repo, &m, &job, &Default::default(), &|_| {}).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    let g = repo.write_lock("one").unwrap();
    assert_eq!(repo.write_lock("two").err().unwrap().code, Code::FileInUse);
    drop(g);
    let again = Repo::open(store, "p").unwrap();
    assert!(again.verify(Depth::Full, &AtomicBool::new(false), &|_, _| {}).unwrap().is_good());
    let db = iterum_core::db::Db::open(&d.path().join("x.db")).unwrap();
    let to = d.path().join("back");
    let r = files::Restore { repo: &again, db: &db, m: &m, data: d.path(), run: "r", step: "s", ctl: &Default::default(), moved: &|_| None, old_sid: None };
    assert!(r.folder(&snap.roots[0].tree, &to, &Default::default(), &|_, _, _| {}).unwrap().problems.is_empty());
    for f in ["grüße.txt", "big.bin"] {
        assert!(std::fs::read(docs.join(f)).unwrap() == std::fs::read(to.join(f)).unwrap());
    }
    let raw = walk(&d.path().join("store"));
    assert!(!raw.windows(5).any(|w| w == b"hello") && !raw.windows(6).any(|w| w == b".part-"), "nothing readable, and nothing half done");
}

/// `ITERUM_LOCKED_S3` is `endpoint|bucket|key|secret` of a bucket that keeps every version and lets nobody delete one.
#[test]
#[ignore = "needs an S3 server with an object lock"]
fn storage_that_never_forgets_takes_backup_after_backup() {
    let v = std::env::var("ITERUM_LOCKED_S3").expect("ITERUM_LOCKED_S3 names the bucket");
    let [endpoint, bucket, key, secret] = v.split('|').collect::<Vec<_>>().try_into().unwrap();
    let d = tempfile::tempdir().unwrap();
    let b = Bucket { endpoint: endpoint.into(), bucket: bucket.into(), prefix: "pc".into(), key_id: key.into(), ..Default::default() };
    let plain: Arc<dyn Storage> = Arc::new(S3::new(&b, secret, true).unwrap());
    let store: Arc<dyn Storage> = Arc::new(iterum_core::storage::AddOnly(plain.clone()));
    let repo = Arc::new(Repo::init(store.clone(), "p", Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1)).unwrap().0);
    let m = Machine::made_up(&d.path().join("pc"), "sam");
    let docs = m.folder("documents").unwrap().to_path_buf();
    let job = backup::Job { roots: vec![backup::JobRoot { location: "loc:documents".into(), name: "Documents".into(), path: docs.clone(), ..Default::default() }], ..Default::default() };
    let mut last = None;
    for text in ["one", "two", "three"] {
        std::fs::write(docs.join("note.txt"), text).unwrap();
        let (s, problems) = backup::run(&repo, &m, &job, &Default::default(), &|_| {}).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        last = Some(s);
    }
    let again = Repo::open(store.clone(), "p").unwrap();
    assert_eq!(again.snapshots().unwrap().len(), 3);
    assert!(again.verify(Depth::Full, &AtomicBool::new(false), &|_, _| {}).unwrap().is_good() && last.is_some());
    let pack = store.list("packs").unwrap()[0].0.clone();
    assert_eq!(store.delete(&pack).unwrap_err().code, Code::PolicyBlocked);
    println!("PACK {}/{pack}", b.prefix);
}
fn walk(p: &std::path::Path) -> Vec<u8> {
    std::fs::read_dir(p).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { [e.file_name().to_string_lossy().as_bytes(), &std::fs::read(e.path()).unwrap()].concat() }).collect()
}
