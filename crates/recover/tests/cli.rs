//! Runs the real program on backups made here, the way a person without Iterum would.

use iterum_format::crypto::Kdf;
use iterum_format::keys::RecoveryKey;
use iterum_format::repo::{Root, Stats, Writer};
use iterum_format::tree::{Node, NodeKind, Tree};
use iterum_format::vault::{Entry, EntryKind, Field, FieldKind, Secret, Vault, Version};
use iterum_format::{LocalDir, Repo, archive, shares};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

const PASS: &str = "four random words here";

fn tool(a: &[&str], typed: &str) -> (i32, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_iterum-recover")).args(a).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let _ = c.stdin.take().unwrap().write_all(typed.as_bytes());
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}
fn file(w: &Writer, name: &str, data: &[u8]) -> Node {
    let mut content = vec![];
    let (size, hash) = w.stream(data, &mut |_, c| {
        content.extend(c);
        Ok(())
    })
    .unwrap();
    Node { name: name.into(), size, hash: Some(hash), content, modified: 133_500_000_000_000_000, ..Default::default() }
}

/// One backup with a folder, a single file, names that want to escape, and a vault.
fn made(at: &Path) -> (Arc<Repo>, RecoveryKey) {
    let kdf = || Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1);
    let (r, rk) = Repo::init(Arc::new(LocalDir::new(at)), PASS, kdf()).unwrap();
    let r = Arc::new(r);
    let vault = at.with_extension("vault");
    let (v, mut o) = Vault::create(&vault, "vault password", kdf(), &rk).unwrap();
    let f = |n: &str, k, s: &str| Field { name: n.into(), kind: k, value: Secret::new(s) };
    o.contents.save(Entry { kind: EntryKind::Login, now: Version { title: "Shop".into(), fields: vec![f("Website", FieldKind::Link, "https://example.com"), f("Username", FieldKind::Text, "sam"), f("Password", FieldKind::Hidden, "p,w\"1"), f("PIN", FieldKind::Hidden, "0000")], ..Default::default() }, ..Default::default() });
    v.save(&o).unwrap();

    let w = Writer::new(&r);
    let big: Vec<u8> = (0..3_000_000u32).flat_map(|n| (n ^ (n >> 7)).to_le_bytes()).collect();
    let deep = w.tree(&Tree { nodes: vec![file(&w, "note.txt", b"deep"), file(&w, "empty", b"")], ..Default::default() }).unwrap();
    let docs = w
        .tree(&Tree {
            nodes: vec![
                file(&w, "big.bin", &big),
                Node { name: "Letters".into(), kind: NodeKind::Dir, tree: Some(deep), ..Default::default() },
                file(&w, "..\\..\\evil.txt", b"out"),
                file(&w, "CON", b"device"),
                Node { name: "link".into(), kind: NodeKind::Link, target: Some("C:\\Windows".into()), ..Default::default() },
            ],
            ..Default::default()
        })
        .unwrap();
    let one = w.tree(&Tree { nodes: vec![file(&w, "todo.txt", b"milk")], ..Default::default() }).unwrap();
    let root = |name: &str, tree, single| Root { location: format!("loc:{name}"), name: name.into(), original: format!("C:\\Users\\sam\\{name}"), known_folder: None, volume: Default::default(), tree, single, files: 1, bytes: 1 };
    let vault_blob = w.blob(&v.bytes().unwrap()).unwrap();
    w.flush().unwrap();
    let mut s = iterum_format::Snapshot { name: "Before the reset".into(), computer: "OLD".into(), user: "sam".into(), time: 1_798_121_653, roots: vec![root("Documents", docs, false), root("todo", one, true)], stats: Stats { files: 6, bytes: big.len() as u64, ..Default::default() }, ..Default::default() };
    s.records.insert("vault".into(), vault_blob);
    let g = r.write_lock("test").unwrap();
    r.commit(&g, &w, s).unwrap();
    drop(g);
    (r, rk)
}

#[test]
fn a_backup_opens_without_iterum() {
    let d = tempfile::tempdir().unwrap();
    let at = d.path().join("Iterum backup");
    let (r, rk) = made(&at);
    let (p, pass) = (d.path().to_str().unwrap(), format!("{PASS}\n"));
    // Naming the drive is enough.
    let (code, t) = tool(&["list", p], &pass);
    assert!(code == 0 && t.contains("Before the reset") && t.contains("2026-12-24"), "{t}");
    assert_eq!(tool(&["list", p], "wrong one\n").0, 1);
    assert_eq!(tool(&["list", p], "").0, 1);
    let (code, t) = tool(&["files", p, "--find", "NOTE"], &pass);
    assert!(code == 0 && t.contains("Documents/Letters/note.txt  4 bytes") && t.contains("1 files"), "{t}");
    assert_eq!(tool(&["check", p], &pass).0, 0);

    // Everything out, with the paper instead of the passphrase, and nothing outside the folder.
    let to = d.path().join("out/here");
    let (code, t) = tool(&["extract", p, "--to", to.to_str().unwrap()], &format!("{}\n", *rk.text()));
    assert!(code == 1 && t.contains("Not copied: Documents/link"), "a link is no file, and that is said: {t}");
    assert_eq!(fs::read_to_string(to.join("Documents/Letters/note.txt")).unwrap(), "deep");
    assert_eq!(fs::read(to.join("Documents/big.bin")).unwrap().len(), 12_000_000);
    assert_eq!(fs::read(to.join("Documents/Letters/empty")).unwrap().len(), 0);
    assert_eq!(fs::read_to_string(to.join("todo.txt")).unwrap(), "milk");
    let changed = fs::metadata(to.join("todo.txt")).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(changed, 133_500_000_000_000_000 / 10_000_000 - 11_644_473_600);
    let names: Vec<String> = fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    assert!(!names.iter().any(|n| n.contains("evil")) && !d.path().join("out/evil.txt").exists());
    assert!(fs::read_dir(to.join("Documents")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("evil")), "it is there, with a harmless name");
    // Again: what is there stays as it is.
    fs::write(to.join("todo.txt"), "mine").unwrap();
    tool(&["extract", p, "--to", to.to_str().unwrap(), "--only", "todo"], &pass);
    assert_eq!(fs::read_to_string(to.join("todo.txt")).unwrap(), "mine");
    assert_eq!(fs::read_to_string(to.join("todo (2).txt")).unwrap(), "milk");
    let (code, _) = tool(&["extract", p, "--to", to.to_str().unwrap(), "--only", "Documents\\Letters", "--backup", "1"], &pass);
    assert!(code == 0 && to.join("Letters/note.txt").is_file());

    // One file with two of three parts of a shared key.
    let f = d.path().join("one.iterum");
    archive::export(&r, &r.snapshots().unwrap(), &f, None, &|_, _| {}).unwrap();
    let parts = shares::split(&rk, 2, 3).unwrap();
    let (code, t) = tool(&["check", f.to_str().unwrap()], &format!("{}\n{}\n", parts[0].text(), parts[2].text()));
    assert!(code == 0 && t.contains("Everything can be read"), "{t}");
}

#[test]
fn the_vault_opens_with_its_own_password() {
    let d = tempfile::tempdir().unwrap();
    let at = d.path().join("b");
    let (_, rk) = made(&at);
    let (b, csv) = (at.to_str().unwrap(), d.path().join("all.csv"));
    let (code, t) = tool(&["vault", b], &format!("{PASS}\nvault password\n"));
    assert!(code == 0 && t.contains("Shop") && !t.contains("p,w"), "a list shows no password: {t}");
    assert_eq!(tool(&["vault", b], &format!("{PASS}\n{PASS}\n")).0, 1);
    let (code, t) = tool(&["vault", at.with_extension("vault").to_str().unwrap(), "--csv", csv.to_str().unwrap()], &format!("{}\n", *rk.text()));
    assert!(code == 0, "{t}");
    let t = fs::read_to_string(&csv).unwrap();
    assert!(t.contains("Shop,https://example.com,sam,\"p,w\"\"1\"") && t.contains("PIN: 0000"), "{t}");
}

#[test]
fn damage_is_named_and_the_rest_still_comes_out() {
    let d = tempfile::tempdir().unwrap();
    let at = d.path().join("b");
    made(&at);
    let packs: Vec<_> = walk(&at).into_iter().filter(|p| p.to_string_lossy().contains("packs")).collect();
    let p = packs.iter().max_by_key(|p| fs::metadata(p).unwrap().len()).unwrap();
    let mut b = fs::read(p).unwrap();
    b[5000] ^= 1;
    fs::write(p, b).unwrap();
    let (code, t) = tool(&["check", at.to_str().unwrap()], &format!("{PASS}\n"));
    assert!(code == 1 && t.contains("big.bin"), "{t}");
    let to = d.path().join("out");
    let (code, t) = tool(&["extract", at.to_str().unwrap(), "--to", to.to_str().unwrap()], &format!("{PASS}\n"));
    assert!(code == 1 && t.contains("Not copied: Documents/big.bin") && !to.join("Documents/big.bin").exists(), "{t}");
    assert_eq!(fs::read_to_string(to.join("Documents/Letters/note.txt")).unwrap(), "deep");
}
fn walk(d: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(d).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
}

#[test]
fn wrong_use_explains_itself() {
    assert!(tool(&["--help"], "").1.contains("extract <backup> --to <folder>"));
    for a in [&["melt", "x"][..], &["list"], &["extract", "x"], &["list", "C:\\nowhere\\at\\all"]] {
        let (code, t) = tool(a, "");
        assert!(code == 1 && t.len() > 20, "{a:?}: {t}");
    }
}
