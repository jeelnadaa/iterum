//! Opens a backup without Iterum. It needs nothing but this one file, and only reads.

use iterum_format::archive::Archive;
use iterum_format::keys::RecoveryKey;
use iterum_format::repo::{Depth, Root};
use iterum_format::tree::{ChunkId, Node, NodeKind};
use iterum_format::vault::{self, Contents, FieldKind};
use iterum_format::{Code, Error, LocalDir, Repo, Result, Snapshot, safe, shares};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

const HELP: &str = "Opens an Iterum backup without Iterum.

  iterum-recover                                 asks you step by step
  iterum-recover list    <backup>                the backups in it
  iterum-recover files   <backup> [--find TEXT]  what is in a backup
  iterum-recover check   <backup>                reads everything back
  iterum-recover extract <backup> --to <folder> [--only PATH]
  iterum-recover vault   <backup or vault file> [--csv FILE]

<backup> is the folder with the backup, or an .iterum file.
--backup ID picks one from the list. Without it the newest is used.

It asks for your passphrase or your recovery key. When the input is not a
keyboard, both are read from it, one line each. Nothing in the backup is changed.";

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let alone = a.is_empty();
    let r = if alone { by_hand() } else { command(&mut a) };
    let bad = match r {
        Ok(good) => !good,
        Err(e) => {
            eprintln!("\n{}", e.message);
            true
        }
    };
    if alone && io::stdin().is_terminal() {
        let _ = ask("\nPress Enter to close.");
    }
    std::process::exit(i32::from(bad));
}

fn usage(m: &str) -> Error {
    Error::new(Code::Unknown, format!("{m}\n\n{HELP}"))
}
/// Takes `--name value` out of the list.
fn option(a: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    let Some(i) = a.iter().position(|x| x == name) else { return Ok(None) };
    a.remove(i);
    if i < a.len() { Ok(Some(a.remove(i))) } else { Err(usage(&format!("{name} needs a value."))) }
}

fn command(a: &mut Vec<String>) -> Result<bool> {
    let what = a.remove(0);
    let (id, find, only, to, csv) = (option(a, "--backup")?, option(a, "--find")?, option(a, "--only")?, option(a, "--to")?, option(a, "--csv")?);
    if matches!(what.as_str(), "help" | "--help" | "-h" | "/?") {
        println!("{HELP}");
        return Ok(true);
    }
    if !["list", "files", "check", "extract", "vault"].contains(&what.as_str()) {
        return Err(usage(&format!("There is no command “{what}”.")));
    }
    let [path] = a.as_slice() else { return Err(usage("Name one backup.")) };
    let path = PathBuf::from(path);
    if what == "vault" && path.is_file() && path.extension().is_none_or(|e| e != "iterum") {
        return show_vault(&fs::read(&path)?, csv.as_deref().map(Path::new));
    }
    if what == "extract" && to.is_none() {
        return Err(usage("Say where to with --to."));
    }
    let r = open(&path)?;
    if what == "list" {
        return list(&r).map(|_| true);
    }
    let s = match &id {
        Some(i) => pick(&r, i)?,
        None => newest(&r)?,
    };
    match what.as_str() {
        "files" => files(&r, &s, find.as_deref()).map(|_| true),
        "check" => check(&r),
        "extract" => extract(&r, &s, Path::new(&to.expect("checked above")), only.as_deref()),
        _ => vault_of(&r, &s, csv.as_deref().map(Path::new)),
    }
}

// ---- asking ----------------------------------------------------------------------------

fn ask(q: &str) -> Result<String> {
    print!("{q} ");
    io::stdout().flush()?;
    let mut s = String::new();
    if io::stdin().read_line(&mut s)? == 0 {
        return Err(Error::new(Code::AuthRequired, "There was no answer."));
    }
    Ok(s.trim().trim_matches('"').to_string())
}
fn secret(q: &str) -> Result<String> {
    if !io::stdin().is_terminal() {
        let mut s = String::new();
        if io::stdin().read_line(&mut s)? == 0 {
            return Err(Error::new(Code::AuthRequired, "There was no passphrase."));
        }
        return Ok(s.trim_end_matches(['\r', '\n']).into());
    }
    Ok(rpassword::prompt_password(format!("{q} (it stays invisible) "))?)
}
enum Answer {
    Pass(String),
    Paper(RecoveryKey),
}
fn who_are_you(what: &str) -> Result<Answer> {
    let s = secret(&format!("{what}:"))?;
    if let Ok(k) = RecoveryKey::parse(&s) {
        return Ok(Answer::Paper(k));
    }
    let Ok(p) = shares::Part::parse(&s) else { return Ok(Answer::Pass(s)) };
    // One part of a shared recovery key. The parts know how many of them are needed.
    let mut all = vec![p];
    loop {
        match shares::join(&all) {
            Ok(k) => return Ok(Answer::Paper(k)),
            Err(e) if all.len() > 20 => return Err(e),
            Err(e) => println!("{}", e.message),
        }
        all.push(shares::Part::parse(&secret("The next part:")?)?);
    }
}

fn by_hand() -> Result<bool> {
    println!("Iterum recovery {}. It opens a backup without Iterum and only reads.\n", env!("CARGO_PKG_VERSION"));
    let here = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_path_buf())).and_then(|p| place(&p).ok());
    let path = match here {
        Some(p) => {
            let a = ask(&format!("Found a backup: {}\nPress Enter to open it, or type another folder or file:", p.display()))?;
            if a.is_empty() { p } else { a.into() }
        }
        None => ask("Folder with the backup, or the .iterum file:")?.into(),
    };
    let r = open(&path)?;
    let mut s = newest(&r)?;
    loop {
        println!("\nChosen: {}\n  1  Copy everything out of it\n  2  Copy one file or folder\n  3  Look for a file\n  4  Open the vault\n  5  Check that everything can be read\n  6  Choose another backup\n  0  Close", title(&s));
        let done = match ask("Number:")?.as_str() {
            "1" => extract(&r, &s, Path::new(&ask("Copy to which folder?")?), None),
            "2" => {
                let only = ask("Its path, as “Look for a file” shows it:")?;
                extract(&r, &s, Path::new(&ask("Copy to which folder?")?), Some(&only))
            }
            "3" => files(&r, &s, Some(&ask("Part of its name:")?)).map(|_| true),
            "4" => vault_of(&r, &s, None),
            "5" => check(&r),
            "6" => list(&r).and_then(|_| ask("Number of the backup:")).and_then(|n| pick(&r, &n)).map(|x| {
                s = x;
                true
            }),
            "0" => return Ok(true),
            _ => Ok(true),
        };
        if let Err(e) = done {
            println!("{}", e.message);
        }
    }
}

// ---- opening ---------------------------------------------------------------------------

fn is_backup(p: &Path) -> bool {
    Repo::exists(&LocalDir::new(p)).unwrap_or(false)
}
/// People name the drive or the folder around the backup as often as the backup itself.
fn place(p: &Path) -> Result<PathBuf> {
    if p.is_file() {
        return Ok(p.into());
    }
    if !p.is_dir() {
        return Err(Error::new(Code::NeverSeen, format!("{} is not there.", p.display())));
    }
    for d in [p.to_path_buf(), p.join("Iterum backup")] {
        if is_backup(&d) {
            return Ok(d);
        }
    }
    let mut found: Vec<PathBuf> = [p.to_path_buf(), p.join("Backup"), p.join("Iterum").join("Backup")].iter().flat_map(fs::read_dir).flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "iterum")).collect();
    found.sort();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(Error::new(Code::NeverSeen, format!("There is no backup in {}.", p.display()))),
        _ => Err(Error::new(Code::DestinationAmbiguous, format!("There are several backups. Name one of them:\n{}", found.iter().map(|p| format!("  {}\n", p.display())).collect::<String>()))),
    }
}
fn open(p: &Path) -> Result<Arc<Repo>> {
    let p = place(p)?;
    println!("Opening {}", p.display());
    let store: Arc<dyn iterum_format::Storage> = if p.is_file() { Arc::new(Archive::open(&p)?) } else { Arc::new(LocalDir::new(&p)) };
    Ok(Arc::new(match who_are_you("Passphrase or recovery key")? {
        Answer::Pass(s) => Repo::open(store, &s)?,
        Answer::Paper(k) => Repo::open_with_recovery(store, &k)?,
    }))
}

// ---- backups ---------------------------------------------------------------------------

fn day(t: i64) -> String {
    // Civil date from days since 1970, so this tool needs no calendar library.
    let (d, s) = (t.div_euclid(86_400) + 719_468, t.rem_euclid(86_400));
    let era = d.div_euclid(146_097);
    let doe = d.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{}-{month:02}-{day:02} {:02}:{:02} UTC", yoe + era * 400 + i64::from(month <= 2), s / 3600, s / 60 % 60)
}
fn size(b: u64) -> String {
    let (mut v, mut u) = (b as f64, 0);
    while v >= 1024.0 && u < 4 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{b} bytes") } else { format!("{v:.1} {}", ["", "KB", "MB", "GB", "TB"][u]) }
}
fn title(s: &Snapshot) -> String {
    let name = if s.name.is_empty() { String::new() } else { format!("“{}”, ", s.name) };
    format!("{name}{} on {}, {}, {}", s.user, s.computer, day(s.time), size(s.stats.bytes))
}
fn all(r: &Repo) -> Result<Vec<Snapshot>> {
    let (mut v, bad) = r.all_snapshots()?;
    if !bad.is_empty() {
        println!("{} can’t be read any more.", if bad.len() == 1 { "One backup".into() } else { format!("{} backups", bad.len()) });
    }
    v.sort_by_key(|s| s.time);
    Ok(v)
}
fn newest(r: &Repo) -> Result<Snapshot> {
    all(r)?.pop().ok_or_else(|| Error::new(Code::NeverSeen, "There is no backup in it."))
}
fn pick(r: &Repo, id: &str) -> Result<Snapshot> {
    let v = all(r)?;
    if let Some(s) = id.parse::<usize>().ok().and_then(|n| v.get(n.wrapping_sub(1))) {
        return Ok(s.clone());
    }
    let mut hits = v.into_iter().filter(|s| id.len() >= 6 && s.hex().starts_with(id));
    match (hits.next(), hits.next()) {
        (Some(s), None) => Ok(s),
        _ => Err(Error::new(Code::NeverSeen, format!("There is no backup “{id}”. Use its number or the first letters of its name from the list."))),
    }
}
fn list(r: &Repo) -> Result<()> {
    for (n, s) in all(r)?.iter().enumerate() {
        println!("{:>4}  {}  {}{}", n + 1, &s.hex()[..12], title(s), if s.stats.problems > 0 { format!(", {} files missing", s.stats.problems) } else { String::new() });
    }
    Ok(())
}

/// Every top folder gets a name of its own, the same in listings and on the disk.
fn tops(s: &Snapshot) -> Vec<(String, &Root)> {
    let mut used = HashSet::new();
    s.roots
        .iter()
        .map(|r| {
            let base = safe::safe_name(if r.name.is_empty() { &r.location } else { &r.name });
            let name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") }).find(|n| used.insert(n.to_lowercase())).expect("some number is free");
            (name, r)
        })
        .collect()
}
fn files(r: &Repo, s: &Snapshot, find: Option<&str>) -> Result<()> {
    let find = find.unwrap_or("").to_lowercase();
    let (mut n, mut o) = (0u64, BufWriter::new(io::stdout().lock()));
    for (top, root) in tops(s) {
        if find.is_empty() {
            writeln!(o, "{top}  (was {})", root.original)?;
        }
        r.walk(&root.tree, &mut |rel, node| {
            if !node.is_dir() && (find.is_empty() || rel.to_lowercase().contains(&find)) {
                let why = if node.is_saved() { String::new() } else { format!("  NOT SAVED: {}", node.problem.unwrap_or(Code::NeverSeen)) };
                let _ = writeln!(o, "{top}/{rel}  {}{why}", size(node.size));
                n += 1;
            }
            Ok(true)
        })?;
    }
    writeln!(o, "{n} files")?;
    Ok(())
}
fn check(r: &Repo) -> Result<bool> {
    let show = io::stderr().is_terminal();
    let v = r.verify(Depth::Full, &AtomicBool::new(false), &|a, b| {
        if show {
            eprint!("\r{} of {}      ", size(a), size(b));
        }
    })?;
    if show {
        eprintln!();
    }
    for (s, p) in v.affected.iter().take(200) {
        println!("Damaged in {}: {p}", &s[..12.min(s.len())]);
    }
    for s in &v.unreadable_snapshots {
        println!("The backup {s} can’t be read.");
    }
    println!("{}", if v.is_good() { format!("Everything can be read: {} in {} pieces.", size(v.bytes), v.packs) } else { "Some of it is damaged. Everything else can still be copied out.".into() });
    Ok(v.is_good())
}

// ---- copying out -----------------------------------------------------------------------

#[derive(Default)]
struct Copied {
    files: u64,
    bytes: u64,
    bad: Vec<String>,
}
fn extract(r: &Repo, s: &Snapshot, to: &Path, only: Option<&str>) -> Result<bool> {
    fs::create_dir_all(to)?;
    // On Windows this form also takes very long paths.
    let to = fs::canonicalize(to)?;
    let mut c = Copied::default();
    let only = only.map(|o| o.replace('\\', "/")).map(|o| o.trim_matches('/').to_string()).filter(|o| !o.is_empty());
    let tops = tops(s);
    let chosen: Vec<(String, &Root, String)> = match &only {
        None => tops.into_iter().map(|(n, r)| (n, r, String::new())).collect(),
        Some(o) => tops.into_iter().filter_map(|(n, r)| if *o == n { Some((n, r, String::new())) } else { o.strip_prefix(&format!("{n}/")).map(|rest| (n.clone(), r, rest.to_string())) }).collect(),
    };
    if chosen.is_empty() {
        return Err(Error::new(Code::NeverSeen, format!("“{}” is not in this backup. Look for it with: files --find", only.unwrap_or_default())));
    }
    for (name, root, rest) in chosen {
        if rest.is_empty() {
            let dir = if root.single { to.clone() } else { folder(&to, &name)? };
            tree(r, &root.tree, &dir, &name, 0, &mut c);
            continue;
        }
        let node = r.find(&root.tree, &rest)?.ok_or_else(|| Error::new(Code::NeverSeen, format!("“{name}/{rest}” is not in this backup.")))?;
        one(r, &node, &to, &format!("{name}/{rest}"), 0, &mut c);
    }
    println!("{} files, {}, in {}", c.files, size(c.bytes), to.display().to_string().trim_start_matches(r"\\?\"));
    for b in c.bad.iter().take(500) {
        println!("Not copied: {b}");
    }
    Ok(c.bad.is_empty())
}
/// A free name. Nothing that is already there is ever changed.
fn free(dir: &Path, name: &str) -> PathBuf {
    let name = safe::safe_name(name);
    let (stem, ext) = name.rsplit_once('.').filter(|x| !x.0.is_empty()).map_or((name.as_str(), String::new()), |x| (x.0, format!(".{}", x.1)));
    (1..).map(|n| dir.join(if n == 1 { name.clone() } else { format!("{stem} ({n}){ext}") })).find(|p| fs::symlink_metadata(p).is_err()).expect("some number is free")
}
fn folder(dir: &Path, name: &str) -> Result<PathBuf> {
    let p = free(dir, name);
    fs::create_dir(&p)?;
    Ok(p)
}
fn tree(r: &Repo, t: &ChunkId, dir: &Path, rel: &str, depth: usize, c: &mut Copied) {
    match r.tree(t) {
        Ok(_) if depth > 512 => c.bad.push(format!("{rel}: the folders are nested too deeply")),
        Ok(t) => t.nodes.iter().for_each(|n| one(r, n, dir, &format!("{rel}/{}", n.name), depth, c)),
        Err(e) => c.bad.push(format!("{rel}: {}", e.message)),
    }
}
fn one(r: &Repo, n: &Node, dir: &Path, rel: &str, depth: usize, c: &mut Copied) {
    let done = (|| -> Result<()> {
        match (n.kind, &n.tree) {
            (NodeKind::Dir, Some(t)) => {
                let d = folder(dir, &n.name)?;
                tree(r, t, &d, rel, depth + 1, c);
                Ok(())
            }
            (NodeKind::File, _) if n.is_saved() => {
                let p = free(dir, &n.name);
                let r = (|| -> Result<()> {
                    let mut f = BufWriter::with_capacity(1 << 20, File::create_new(&p)?);
                    r.read_file(n, &mut f)?;
                    let f = f.into_inner().map_err(|e| Error::from(e.into_error()))?;
                    if f.metadata()?.len() != n.size {
                        return Err(Error::corrupt("it is shorter than it was"));
                    }
                    // Windows counts tenths of microseconds since 1601.
                    if let Some(t) = n.modified.checked_sub(116_444_736_000_000_000) {
                        let _ = f.set_modified(SystemTime::UNIX_EPOCH + Duration::new(t / 10_000_000, (t % 10_000_000) as u32 * 100));
                    }
                    Ok(())
                })();
                if r.is_err() {
                    let _ = fs::remove_file(&p);
                }
                r?;
                c.files += 1;
                c.bytes += n.size;
                Ok(())
            }
            (NodeKind::Link | NodeKind::Junction, _) => Err(Error::new(Code::NeverSeen, format!("it was only a link to {}", n.target.as_deref().unwrap_or("another place")))),
            (NodeKind::CloudOnly, _) => Err(Error::new(Code::NeverSeen, "it was only online when the backup was made")),
            _ => Err(Error::new(Code::NeverSeen, "it could not be read when the backup was made")),
        }
    })();
    if let Err(e) = done {
        c.bad.push(format!("{rel}: {}", e.message));
    }
}

// ---- the vault -------------------------------------------------------------------------

fn vault_of(r: &Repo, s: &Snapshot, csv: Option<&Path>) -> Result<bool> {
    let b = s.records.get("vault").ok_or_else(|| Error::new(Code::NeverSeen, "This backup holds no vault."))?;
    show_vault(&r.read_blob(b)?, csv)
}
fn show_vault(data: &[u8], csv: Option<&Path>) -> Result<bool> {
    let (lock, body) = vault::read_parts(data)?;
    let key = match who_are_you("Vault password or recovery key")? {
        Answer::Pass(s) => lock.open(&s)?,
        Answer::Paper(k) => lock.open_with_recovery(&k)?,
    };
    let c = vault::unseal(body, &key)?;
    if let Some(p) = csv {
        return save_csv(&c, p);
    }
    for (n, e) in c.entries.iter().enumerate() {
        println!("{:>4}  {}  {}", n + 1, e.now.title, e.field("Username").or(e.field("Email")).unwrap_or(""));
    }
    if !io::stdin().is_terminal() {
        return Ok(true);
    }
    println!("\nWhat you open now stays visible in this window. Make sure nobody looks over your shoulder.");
    loop {
        let a = ask("Number of an entry, a file name ending in .csv to save all, or Enter to go back:")?;
        if a.is_empty() {
            return Ok(true);
        }
        if a.to_lowercase().ends_with(".csv") {
            save_csv(&c, Path::new(&a))?;
        } else if let Some(e) = a.parse::<usize>().ok().and_then(|n| c.entries.get(n.wrapping_sub(1))) {
            println!("\n{}", e.now.title);
            for f in &e.now.fields {
                if f.kind == FieldKind::File {
                    let b = data_encoding::BASE64.decode(f.value.expose().as_bytes()).map_err(|_| Error::corrupt("this file is damaged"))?;
                    println!("  {}: a file of {}. Name an existing folder to save it, or press Enter.", f.name, size(b.len() as u64));
                    let to = ask("  Folder:")?;
                    if !to.is_empty() {
                        let p = free(Path::new(&to), &f.name);
                        File::create_new(&p)?.write_all(&b)?;
                        println!("  Saved as {}", p.display());
                    }
                } else {
                    println!("  {}: {}", f.name, f.value.expose());
                }
            }
            println!();
        }
    }
}
/// The columns every password manager and browser reads, then everything else.
fn save_csv(c: &Contents, p: &Path) -> Result<bool> {
    let bad = |e: csv::Error| Error::new(Code::Unknown, format!("The file could not be written: {e}"));
    let mut w = csv::Writer::from_writer(File::create_new(p)?);
    w.write_record(["name", "url", "username", "password", "note", "folder", "kind", "other"]).map_err(bad)?;
    for e in &c.entries {
        let get = |n: &[&str]| n.iter().find_map(|n| e.field(n)).unwrap_or("").to_string();
        let main = ["website", "url", "username", "email", "password", "notes"];
        let user = get(&["Username", "Email"]);
        let more: Vec<String> = e.now.fields.iter().filter(|f| f.kind != FieldKind::File && !f.value.expose().is_empty() && (!main.contains(&f.name.to_lowercase().as_str()) || (f.name.eq_ignore_ascii_case("email") && f.value.expose() != user))).map(|f| format!("{}: {}", f.name, f.value.expose())).collect();
        w.write_record([&e.now.title, &get(&["Website", "url"]), &user, &get(&["Password"]), &get(&["Notes"]), &e.folder, &format!("{:?}", e.kind), &more.join("\n")]).map_err(bad)?;
    }
    w.flush()?;
    println!("{} entries are in {}. Everybody who opens this file can read them. Delete it as soon as you are done.", c.entries.len(), p.display());
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::day(0), "1970-01-01 00:00 UTC");
        assert_eq!(super::day(1_798_121_653), "2026-12-24 14:14 UTC");
        assert_eq!(super::day(951_782_399), "2000-02-28 23:59 UTC");
        assert_eq!(super::day(951_868_799), "2000-02-29 23:59 UTC");
    }
}
