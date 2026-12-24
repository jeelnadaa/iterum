//! Moved, not deleted. Things wait here until their time is up and somebody confirms.

use crate::db::{Db, sql};
use crate::machine::{Hive, Machine};
use crate::{env, guard, win};
use iterum_format::{Code, Error, Result, crypto, now};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::{KEY_READ, KEY_WRITE};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub id: String,
    pub original: PathBuf,
    pub stored: PathBuf,
    /// `file`, `folder`, or `registry`, `service`, `task` with their definition in `extra`.
    pub kind: String,
    pub size: u64,
    pub time: i64,
    pub reason: String,
    pub run: Option<String>,
    pub extra: serde_json::Value,
}

/// A folder on the same drive, so moving is quick and needs no extra room.
pub fn store_for(m: &Machine, data: &Path, p: &Path) -> Result<PathBuf> {
    let same = |a: &Path, b: &Path| m.drive_of(a).map(|d| &d.mount) == m.drive_of(b).map(|d| &d.mount);
    if m.drive_of(p).is_none() || same(p, data) {
        let d = data.join("quarantine");
        fs::create_dir_all(&d)?;
        return Ok(d);
    }
    let d = m.drive_of(p).expect("checked above").mount.join(".iterum-quarantine");
    if fs::create_dir_all(&d).is_ok() {
        let _ = win::set_attributes(&d, win::HIDDEN);
        // Other accounts on this PC have no business in here.
        if let Some(sid) = win::my_sid() {
            let _ = win::set_security(&d, &format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"));
        }
        return Ok(d);
    }
    let d = data.join("quarantine");
    fs::create_dir_all(&d)?;
    Ok(d)
}

pub fn size_of(p: &Path) -> u64 {
    let Ok(m) = fs::symlink_metadata(win::verbatim(p)) else { return 0 };
    if !m.is_dir() || m.is_symlink() {
        return m.len();
    }
    fs::read_dir(win::verbatim(p)).map(|r| r.flatten().map(|e| size_of(&e.path())).sum()).unwrap_or(0)
}

/// Renames, or copies and then removes when the target is on another drive.
pub fn move_path(from: &Path, to: &Path) -> Result<()> {
    if let Some(d) = to.parent() {
        fs::create_dir_all(win::verbatim(d))?;
    }
    let (f, t) = (win::verbatim(from), win::verbatim(to));
    if fs::symlink_metadata(&t).is_ok() {
        return Err(Error::new(Code::PreexistingItem, format!("{} already exists", to.display())));
    }
    match fs::rename(&f, &t) {
        Err(e) if e.raw_os_error() == Some(17) => {
            copy_all(&f, &t)?;
            let r = if fs::symlink_metadata(&f)?.is_dir() { fs::remove_dir_all(&f) } else { fs::remove_file(&f) };
            r.map_err(Into::into)
        }
        r => r.map_err(|e| Error::from(e).at(from.display())),
    }
}
fn copy_all(f: &Path, t: &Path) -> Result<()> {
    if fs::symlink_metadata(f)?.is_dir() {
        fs::create_dir_all(t)?;
        for e in fs::read_dir(f)? {
            let e = e?;
            copy_all(&e.path(), &t.join(e.file_name()))?;
        }
    } else {
        fs::copy(f, t)?; // CopyFileEx keeps times, attributes and extra streams
    }
    Ok(())
}

pub struct Quarantine<'a> {
    pub db: &'a Db,
    pub m: &'a Machine,
    pub data: &'a Path,
}

impl Quarantine<'_> {
    /// Moves something here after checking once more that it may go.
    pub fn take(&self, p: &Path, reason: &str, run: Option<&str>) -> Result<Held> {
        guard::may_remove(self.m, p)?;
        let meta = fs::symlink_metadata(win::verbatim(p)).map_err(|e| Error::from(e).at(p.display()))?;
        let id = crypto::hex(&crypto::random::<8>());
        let stored = store_for(self.m, self.data, p)?.join(&id).join(p.file_name().unwrap_or_default());
        let h = Held { id, original: p.into(), stored, kind: if meta.is_dir() { "folder" } else { "file" }.into(), size: size_of(p), time: now(), reason: reason.into(), run: run.map(Into::into), extra: serde_json::Value::Null };
        // Written first: after a crash the record leads to the file, wherever it is.
        self.record(&h)?;
        if let Err(e) = move_path(p, &h.stored) {
            self.forget(&h.id)?;
            return Err(e);
        }
        self.db.note("quarantine", &format!("moved {} here", p.display()), false);
        Ok(h)
    }
    /// Takes a program off the list of things that start with Windows.
    pub(crate) fn take_startup(&self, name: &str, run: &str) -> Result<()> {
        let k = self.m.key_with(Hive::User, RUN, KEY_READ | KEY_WRITE)?;
        let v: String = k.get_value(name)?;
        self.record(&Held { id: crypto::hex(&crypto::random::<8>()), original: name.into(), stored: PathBuf::new(), kind: "startup".into(), size: 0, time: now(), reason: "left over after an uninstall".into(), run: Some(run.into()), extra: serde_json::json!({ "value": v }) })?;
        k.delete_value(name)?;
        Ok(())
    }
    pub fn record(&self, h: &Held) -> Result<()> {
        sql(self.db.lock().execute(
            "insert into quarantine values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![h.id, h.original.to_string_lossy(), h.stored.to_string_lossy(), h.kind, h.size as i64, h.time, h.reason, h.run, h.extra.to_string()],
        ))?;
        Ok(())
    }
    pub(crate) fn forget(&self, id: &str) -> Result<()> {
        sql(self.db.lock().execute("delete from quarantine where id = ?1", [id]))?;
        Ok(())
    }
    pub fn list(&self) -> Result<Vec<Held>> {
        let c = self.db.lock();
        let mut q = sql(c.prepare("select id, original, stored, kind, size, time, reason, run, extra from quarantine order by time desc, rowid desc"))?;
        let r = sql(q.query_map([], |r| {
            Ok(Held {
                id: r.get(0)?,
                original: r.get::<_, String>(1)?.into(),
                stored: r.get::<_, String>(2)?.into(),
                kind: r.get(3)?,
                size: r.get::<_, i64>(4)? as u64,
                time: r.get(5)?,
                reason: r.get(6)?,
                run: r.get(7)?,
                extra: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
            })
        }))?;
        sql(r.collect())
    }
    pub fn get(&self, id: &str) -> Result<Held> {
        self.list()?.into_iter().find(|h| h.id == id).ok_or_else(|| Error::new(Code::NeverSeen, "that is no longer in quarantine"))
    }
    /// Puts it back where it was. Never over something that is there now.
    pub fn put_back(&self, id: &str) -> Result<PathBuf> {
        let h = self.get(id)?;
        match h.kind.as_str() {
            "startup" => {
                let k = self.m.key_with(Hive::User, RUN, KEY_READ | KEY_WRITE)?;
                k.set_value(&*h.original.to_string_lossy(), &h.extra["value"].as_str().unwrap_or(""))?;
                self.forget(id)?;
                return Ok(h.original);
            }
            "path" => {
                let (c, b): (env::Change, env::Before) = (serde_json::from_value(h.extra["change"].clone())?, serde_json::from_value(h.extra["before"].clone())?);
                if c.needs_admin() {
                    return Err(Error::new(Code::AdminRequired, "this PATH entry belongs to everybody on this PC"));
                }
                env::revert(self.m, &c, &b)?;
                self.forget(id)?;
                return Ok(h.original);
            }
            _ => {}
        }
        if h.stored.exists() || !h.original.exists() {
            move_path(&h.stored, &h.original)?;
        }
        let _ = fs::remove_dir(h.stored.parent().expect("it has its own folder"));
        self.forget(id)?;
        self.db.note("quarantine", &format!("put {} back", h.original.display()), false);
        Ok(h.original)
    }
    /// For good. Only ever called after the person confirmed this very list.
    pub fn delete_for_good(&self, ids: &[String]) -> Result<u64> {
        let mut freed = 0;
        for id in ids {
            let h = self.get(id)?;
            // The folder named by the random id is ours alone; nothing else is ever touched.
            let own = h.stored.parent().filter(|d| d.file_name().is_some_and(|n| n.to_string_lossy() == h.id));
            if let Some(d) = own
                && d.exists()
            {
                clear_read_only(d);
                fs::remove_dir_all(win::verbatim(d)).map_err(|e| Error::from(e).at(h.original.display()))?;
                freed += h.size;
            }
            self.forget(id)?;
            self.db.note("quarantine", &format!("deleted {} for good", h.original.display()), false);
        }
        Ok(freed)
    }
}

fn clear_read_only(p: &Path) {
    let Ok(m) = fs::symlink_metadata(win::verbatim(p)) else { return };
    if m.permissions().readonly() {
        let _ = win::set_attributes(p, 0);
    }
    if m.is_dir() && !m.is_symlink() {
        for e in fs::read_dir(win::verbatim(p)).into_iter().flatten().flatten() {
            clear_read_only(&e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_move_out_and_back_and_only_go_for_good_when_told() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let data = m.local().join("Iterum");
        let db = Db::open(&data.join("i.db")).unwrap();
        let q = Quarantine { db: &db, m: &m, data: &data };
        for root in ["C", "D"] {
            let p = d.path().join(root).join("Old tool");
            fs::create_dir_all(p.join("sub")).unwrap();
            fs::write(p.join("sub/a.txt"), "hello").unwrap();
            win::set_attributes(&p.join("sub/a.txt"), 1).unwrap();
            let h = q.take(&p, "left over", None).unwrap();
            assert!(!p.exists() && h.size == 5);
            assert_eq!(m.drive_of(&h.stored).unwrap().volume.letter, format!("{root}:"), "stays on its own drive");
            fs::create_dir(&p).unwrap();
            assert_eq!(q.put_back(&h.id).unwrap_err().code, Code::PreexistingItem);
            fs::remove_dir(&p).unwrap();
            q.put_back(&h.id).unwrap();
            assert_eq!(fs::read(p.join("sub/a.txt")).unwrap(), b"hello");
            let h = q.take(&p, "left over", None).unwrap();
            assert_eq!(q.delete_for_good(&[h.id]).unwrap(), 5);
            assert!(!h.stored.exists() && q.list().unwrap().is_empty());
        }
        assert!(q.take(&m.profile(), "no", None).is_err());
    }
}
