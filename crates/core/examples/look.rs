//! Scans this PC and prints only numbers, for measuring. Nothing is saved or sent.
use iterum_core::{backup::Control, items::*, machine::Machine, scan};
fn main() {
    let m = Machine::here();
    let t = std::time::Instant::now();
    let last = std::sync::Mutex::new(String::new());
    let s = scan::run(&m, &scan::Options { packages: true, use_history: true, ..Default::default() }, &Control::default(), &|k| {
        let mut l = last.lock().unwrap();
        if *l != k.stage {
            eprintln!("{:>6.1}s {}", t.elapsed().as_secs_f32(), k.stage);
            *l = k.stage;
        }
    })
    .unwrap();
    println!("{:.1}s, {} items, {} areas, {} notes", s.seconds, s.items.len(), s.areas.len(), s.notes.len());
    for g in [Group::Only, Group::Hard, Group::Again, Group::Junk, Group::Unsure] {
        let v: Vec<&Item> = s.items.iter().filter(|i| i.group == g).collect();
        println!("{g:?}: {} items, {} selected, {}", v.len(), v.iter().filter(|i| i.selected).count(), human(v.iter().map(|i| i.bytes).sum()));
    }
    for k in [Kind::App, Kind::MyApp, Kind::Tool, Kind::Project, Kind::Browser, Kind::Folder, Kind::File, Kind::Saves, Kind::Windows, Kind::Wsl, Kind::Keys] {
        println!("{k:?}: {}", s.items.iter().filter(|i| i.kind == k).count());
    }
    if std::env::args().any(|a| a == "--names") {
        for i in &s.items {
            println!("{:?}/{:?}\t{}\t{}\t{}\t{}\t{}", i.group, i.tab, if i.selected { "x" } else { " " }, i.name, i.detail, i.source.id, i.why.first().map(String::as_str).unwrap_or(""));
        }
    }
}
