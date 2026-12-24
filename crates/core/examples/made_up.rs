//! Makes PCs that exist only in a folder, to try the app without touching a real one.
//!
//! `cargo run -p iterum-core --example made_up -- make D:\try` writes `old.json` (a PC full of things)
//! and `new.json` (a fresh one). Start Iterum with `ITERUM_MACHINE=D:\try\old.json` and
//! `ITERUM_DATA=D:\try\old-data`. `clear D:\try` takes away the registry keys it used, which all lie
//! below `HKEY_CURRENT_USER\Software\IterumTest`.

#[path = "../tests/seeded/mod.rs"]
mod seeded;

use iterum_core::machine::Machine;
use seeded::Pc;
use std::path::PathBuf;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [what, dir] = a.as_slice() else { panic!("made_up make|clear <folder>") };
    let dir = PathBuf::from(dir);
    let (old, new) = (dir.join("old.json"), dir.join("new.json"));
    if what == "clear" {
        for f in [old, new].iter().filter(|f| f.exists()) {
            let m: Machine = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
            drop(Pc::again(m, &dir));
        }
        return;
    }
    assert!(!old.exists(), "there is one already. Clear it and use another folder");
    std::fs::create_dir_all(&dir).unwrap();
    let a = Pc::seeded(&dir.join("old"));
    let mut b = Pc::empty(&dir.join("new"), "samantha");
    b.m.computer = "NEW-PC".into();
    for (f, p) in [(old, a), (new, b)] {
        std::fs::write(f, serde_json::to_vec_pretty(&p.m).unwrap()).unwrap();
        std::mem::forget(p); // Its registry keys have to outlive this program.
    }
}
