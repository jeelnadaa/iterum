//! Iterum's own records: runs, steps, tasks, settings. Never the only copy of anything in a backup.

use iterum_format::{Code, Error, Result, now};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Each entry brings the records one version further. Entries are only ever added.
const STEPS: &[&str] = &["
create table kv (key text primary key, value text not null);
create table runs (
  id text primary key, kind text not null, name text not null, state text not null,
  started integer not null, ended integer, plan text not null default 'null', summary text not null default 'null');
create table steps (
  run text not null, seq integer not null, id text not null, item text not null, name text not null, category text not null,
  action text not null, needs text not null default '[]', state text not null, code text, message text not null default '',
  undo text not null default 'null', result text not null default 'null', tries integer not null default 0,
  primary key (run, id));
create table attempts (run text not null, step text not null, time integer not null, state text not null, code text, message text not null, log text not null default '');
create table files (
  run text not null, step text not null, seq integer not null, target text not null, action text not null, state text not null,
  temp text, old text, hash text, size integer not null default 0, code text, message text,
  primary key (run, step, seq));
create unique index files_by_target on files (run, step, target);
create table quarantine (
  id text primary key, original text not null, stored text not null, kind text not null, size integer not null, time integer not null,
  reason text not null, run text, extra text not null default 'null');
create table tasks (id text primary key, state text not null, created integer not null, later integer, body text not null);
create table log (time integer not null, area text not null, message text not null, admin integer not null default 0);
"];

pub struct Db {
    c: Mutex<Connection>,
    path: PathBuf,
}

impl From<rusqlite::Error> for Fault {
    fn from(e: rusqlite::Error) -> Self {
        Self(e.to_string())
    }
}
/// Lets `?` turn a record problem into the shared error type.
pub struct Fault(String);
impl From<Fault> for Error {
    fn from(f: Fault) -> Self {
        Error::new(Code::Unknown, format!("Iterum’s own records: {}", f.0))
    }
}
pub fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|e| Fault::from(e).into())
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let c = sql(Connection::open(path))?;
        sql(c.busy_timeout(std::time::Duration::from_secs(10)))?;
        sql(c.pragma_update(None, "journal_mode", "wal"))?;
        // Intents must be on the disk before the change they announce.
        sql(c.pragma_update(None, "synchronous", "full"))?;
        let have = sql(c.query_row("pragma user_version", [], |r| r.get::<_, i64>(0)))? as usize;
        if have > STEPS.len() {
            return Err(Error::new(Code::FormatUnsupported, "these records were made by a newer version of Iterum"));
        }
        if have > 0 && have < STEPS.len() {
            // An older Iterum must be able to go back to these.
            let copy = path.with_extension(format!("v{have}.db"));
            let _ = std::fs::remove_file(&copy);
            sql(c.execute("vacuum into ?1", [copy.to_string_lossy()]))?;
        }
        for (i, s) in STEPS.iter().enumerate().skip(have) {
            sql(c.execute_batch(&format!("begin; {s} pragma user_version = {}; commit;", i + 1)))?;
        }
        Ok(Self { c: Mutex::new(c), path: path.into() })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.c.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let s: Option<String> = sql(self.lock().query_row("select value from kv where key = ?1", [key], |r| r.get(0)).optional())?;
        Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
    }
    pub fn set<T: Serialize>(&self, key: &str, v: &T) -> Result<()> {
        sql(self.lock().execute("insert into kv values (?1, ?2) on conflict (key) do update set value = ?2", params![key, serde_json::to_string(v)?]))?;
        Ok(())
    }
    pub fn unset(&self, key: &str) -> Result<()> {
        sql(self.lock().execute("delete from kv where key = ?1", [key]))?;
        Ok(())
    }
    /// What was changed, when, and with which rights. Callers never pass secrets.
    /// A whole copy in one file, before an update changes how the records look.
    pub fn copy_to(&self, to: &Path) -> Result<()> {
        let _ = std::fs::remove_file(to);
        sql(self.lock().execute("vacuum into ?1", [to.display().to_string()]))?;
        Ok(())
    }
    pub fn note(&self, area: &str, message: &str, admin: bool) {
        let _ = self.lock().execute("insert into log values (?1, ?2, ?3, ?4)", params![now(), area, message, admin]);
    }
}
