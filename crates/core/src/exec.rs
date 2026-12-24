//! Carries out an approved plan, one journalled step at a time, and takes it back.
//!
//! What a step replaces is written down before the change. After a crash or restart nothing is
//! assumed: each step looks at what is really there and goes on from that.

use crate::apps::Entry;
use crate::backup::Control;
use crate::db::{Db, sql};
use crate::env::{self, Change};
use crate::hands::{Hands, text as words};
use crate::install::{self, Answer, InstallerKind, Package, Present};
use crate::items::*;
use crate::machine::{Hive, Machine, same_path, starts_with};
use crate::packages::{self, Pack};
use crate::places::Moves;
use crate::plan::{Action, Plan, Step};
use crate::projects::{self, Repository};
use crate::quarantine::{Held, Quarantine};
use crate::save::Manifest;
use crate::traces::{self, Marks, Trace};
use crate::web::{self, Release};
use crate::{admin::Op, files, guard, hardware, prefs, regs, save, tasks, tools, win};
use iterum_format::repo::Root;
use iterum_format::{Code, Error, Repo, Result, Snapshot, crypto, now};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use winreg::enums::{KEY_READ, KEY_WRITE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Pending,
    Checking,
    Preparing,
    Running,
    Verifying,
    /// Its checks passed.
    Done,
    /// It works, but the version, place or a setting is not the one from before.
    Differs,
    Partly,
    NeedsYou,
    WaitingItem,
    WaitingRestart,
    Failed,
    Impossible,
    Skipped,
    Undone,
    /// Taken back only in part, or not at all.
    UndoStuck,
}
use State::*;
impl State {
    fn word(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(Into::into)).unwrap_or_default()
    }
    pub fn worked(self) -> bool {
        matches!(self, Done | Differs | Partly)
    }
    fn busy(self) -> bool {
        matches!(self, Checking | Preparing | Running | Verifying)
    }
    fn waits(self) -> bool {
        matches!(self, Pending | WaitingItem)
    }
}

/// What a step needs to be taken back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "was", rename_all = "snake_case")]
pub enum Back {
    #[default]
    Nothing,
    Files,
    Installed {
        before: Option<Present>,
        marks: Marks,
        #[serde(default)]
        package: Option<Package>,
        #[serde(default)]
        entry: Option<Entry>,
        #[serde(default)]
        traces: Vec<Trace>,
        /// False until Windows showed that it is there.
        #[serde(default)]
        arrived: bool,
    },
    Text { file: PathBuf, old: PathBuf, hash: String },
    Registry { before: regs::Before },
    Variables { list: Vec<(Change, env::Before)> },
    Settings { list: Vec<(prefs::Saved, prefs::Was)> },
    /// A folder Iterum made. It goes to quarantine.
    Folder { at: PathBuf, repository: bool },
    Driver { published: String },
    Feature { name: String },
    Fonts { names: Vec<(String, String)> },
    Packages { tool: String, exe: PathBuf, list: Vec<Pack> },
    Wsl { name: String },
    Volume { name: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row {
    pub seq: i64,
    pub step: Step,
    pub state: State,
    pub code: Option<Code>,
    pub message: String,
    pub back: Back,
    pub result: Value,
    pub tries: u32,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Attempt {
    pub time: i64,
    pub state: State,
    pub code: Option<Code>,
    pub message: String,
    pub log: String,
}

/// How a step ended.
struct End {
    state: State,
    code: Option<Code>,
    message: String,
    result: Value,
}
impl End {
    fn new(state: State, message: impl Into<String>) -> Self {
        Self { state, code: None, message: message.into(), result: Value::Null }
    }
    fn code(mut self, c: Code) -> Self {
        self.code = Some(c);
        self
    }
    fn with(mut self, v: Value) -> Self {
        self.result = v;
        self
    }
}

/// News about a run, for the window.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Event {
    pub run: String,
    pub step: String,
    pub state: State,
    pub message: String,
    pub done: u64,
    pub total: u64,
    /// The file or package being worked on.
    pub now: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tally {
    pub category: Kind,
    pub total: u64,
    pub done: u64,
    pub failed: u64,
    pub waiting: u64,
    pub skipped: u64,
}
/// One honest line about a run. `complete` only when every step that was not skipped passed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub run: String,
    /// `running`, `paused`, `stopped`, `ended`, `undone`, `interrupted`.
    pub state: String,
    /// `complete`, `attention`, `paused`, `stopped`, `running`, `undone`, `undo_left`.
    pub overall: String,
    pub message: String,
    pub total: u64,
    pub done: u64,
    pub attention: u64,
    pub differs: u64,
    pub skipped: u64,
    pub restart: bool,
    /// Everything needed to start working has been checked.
    pub essentials: bool,
    pub left: u64,
    pub categories: Vec<Tally>,
}

/// Which failed steps to try again. Empty lists mean no limit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub steps: Vec<String>,
    pub categories: Vec<Kind>,
    pub codes: Vec<Code>,
}
impl Pick {
    fn takes(&self, r: &Row) -> bool {
        let named = self.steps.contains(&r.step.id);
        let can = matches!(r.state, Failed | Partly | WaitingRestart) || (named && matches!(r.state, Differs | Skipped | Impossible | Undone));
        can && (self.steps.is_empty() || named) && (self.categories.is_empty() || self.categories.contains(&r.step.category)) && (self.codes.is_empty() || r.code.is_some_and(|c| self.codes.contains(&c)))
    }
}

/// What the person changes before trying again. Choosing it is the approval.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Other {
    Package { package: Package },
    Version { version: Option<String>, policy: Policy },
    Folder { to: Option<PathBuf> },
    /// The installer from this backup.
    Saved { location: String, saved: install::Saved },
}

// ---- records ---------------------------------------------------------------------------

/// Writes an approved plan down. Only the exact plan that was shown is accepted.
pub fn start(db: &Db, plan: &Plan, approved: &str) -> Result<String> {
    if plan.fingerprint() != approved || plan.hash != approved {
        return Err(Error::new(Code::PolicyBlocked, "this is not the plan that was approved. Look at it again"));
    }
    if !plan.can_be_approved() {
        return Err(Error::new(Code::DestinationAmbiguous, if plan.questions.is_empty() { "there is not enough room for this plan" } else { "some questions are still open" }));
    }
    let mut c = db.lock();
    let t = sql(c.transaction())?;
    sql(t.execute("insert into runs (id, kind, name, state, started, plan) values (?1, 'restore', ?2, 'paused', ?3, ?4)", params![plan.id, plan.snapshot, now(), serde_json::to_string(plan)?]))?;
    for (n, s) in plan.steps.iter().enumerate() {
        let category = serde_json::to_value(s.category)?.as_str().unwrap_or("").to_string();
        sql(t.execute("insert into steps (run, seq, id, item, name, category, action, needs, state) values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending')", params![plan.id, n as i64, s.id, s.item, s.name, category, serde_json::to_string(s)?, serde_json::to_string(&s.needs)?]))?;
    }
    sql(t.commit())?;
    drop(c);
    db.note("restore", &format!("started run {} with {}", plan.id, count(plan.steps.len() as u64, "step", "steps")), false);
    Ok(plan.id.clone())
}
pub fn rows(db: &Db, run: &str) -> Result<Vec<Row>> {
    let c = db.lock();
    let mut q = sql(c.prepare("select seq, action, state, code, message, undo, result, tries from steps where run = ?1 order by seq"))?;
    let all = sql(q.query_map([run], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, u32>(7)?))))?;
    let mut out = vec![];
    for r in all {
        let (seq, step, state, code, message, back, result, tries) = sql(r)?;
        out.push(Row { seq, step: serde_json::from_str(&step)?, state: serde_json::from_value(Value::String(state))?, code: code.and_then(|c| serde_json::from_value(Value::String(c)).ok()), message, back: serde_json::from_str(&back).unwrap_or_default(), result: serde_json::from_str(&result).unwrap_or_default(), tries });
    }
    Ok(out)
}
fn put(db: &Db, run: &str, r: &Row) -> Result<()> {
    let code = r.code.map(|c| serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default());
    let back = if r.back == Back::Nothing { "null".into() } else { serde_json::to_string(&r.back)? };
    sql(db.lock().execute(
        "update steps set action = ?3, state = ?4, code = ?5, message = ?6, undo = ?7, result = ?8, tries = ?9 where run = ?1 and id = ?2",
        params![run, r.step.id, serde_json::to_string(&r.step)?, r.state.word(), code, r.message, back, r.result.to_string(), r.tries],
    ))?;
    files::boundary();
    Ok(())
}
pub fn attempts(db: &Db, run: &str, step: &str) -> Result<Vec<Attempt>> {
    let c = db.lock();
    let mut q = sql(c.prepare("select time, state, code, message, log from attempts where run = ?1 and step = ?2 order by rowid"))?;
    let r = sql(q.query_map([run, step], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))))?;
    let mut out = vec![];
    for x in r {
        let (time, s, c, message, log) = sql(x)?;
        out.push(Attempt { time, state: serde_json::from_value(Value::String(s)).unwrap_or_default(), code: c.and_then(|c| serde_json::from_value(Value::String(c)).ok()), message, log });
    }
    Ok(out)
}
pub fn plan_of(db: &Db, run: &str) -> Result<Plan> {
    let s: String = db.lock().query_row("select plan from runs where id = ?1", [run], |r| r.get(0)).map_err(|_| Error::new(Code::NeverSeen, "that run is not in Iterum’s records"))?;
    Ok(serde_json::from_str(&s)?)
}
fn set_run(db: &Db, run: &str, state: &str, message: &str) -> Result<()> {
    let ended = matches!(state, "ended" | "undone" | "undo_left" | "stopped").then(now);
    sql(db.lock().execute("update runs set state = ?2, ended = ?3, summary = ?4 where id = ?1", params![run, state, ended, json!(message).to_string()]))?;
    Ok(())
}
/// Runs that were cut off by a crash, a restart or a power cut.
pub fn interrupted(db: &Db) -> Result<Vec<String>> {
    let c = db.lock();
    let mut q = sql(c.prepare("select id from runs where state in ('running', 'undoing') and kind = 'restore' order by started"))?;
    let r = sql(q.query_map([], |r| r.get(0)))?;
    sql(r.collect())
}

pub fn summary(db: &Db, run: &str) -> Result<Summary> {
    let (state, message): (String, String) = db.lock().query_row("select state, summary from runs where id = ?1", [run], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|_| Error::new(Code::NeverSeen, "that run is not in Iterum’s records"))?;
    let rows = rows(db, run)?;
    let mut s = Summary { run: run.into(), message: serde_json::from_str(&message).unwrap_or_default(), total: rows.len() as u64, ..Default::default() };
    let mut cats: BTreeMap<Kind, Tally> = BTreeMap::new();
    for r in &rows {
        let t = cats.entry(r.step.category).or_insert_with(|| Tally { category: r.step.category, ..Default::default() });
        t.total += 1;
        s.restart |= r.result["restart"] == true && r.state != Undone;
        match r.state {
            Done | Differs => {
                (s.done, t.done) = (s.done + 1, t.done + 1);
                s.differs += u64::from(r.state == Differs);
            }
            Skipped | Undone => (s.skipped, t.skipped) = (s.skipped + 1, t.skipped + 1),
            Failed | Partly | Impossible | UndoStuck => (s.attention, t.failed) = (s.attention + 1, t.failed + 1),
            NeedsYou | WaitingItem | WaitingRestart => (s.attention, t.waiting) = (s.attention + 1, t.waiting + 1),
            _ => s.left += 1,
        }
    }
    s.categories = cats.into_values().collect();
    s.essentials = rows.iter().any(|r| r.step.essential) && rows.iter().filter(|r| r.step.essential).all(|r| r.state.worked() || matches!(r.state, Skipped | NeedsYou));
    s.overall = match state.as_str() {
        "ended" if s.attention == 0 && s.left == 0 => "complete",
        "ended" => "attention",
        o => o,
    }
    .into();
    s.state = state;
    Ok(s)
}

/// How many steps a retry would include.
pub fn retry_count(db: &Db, run: &str, p: &Pick) -> Result<usize> {
    Ok(rows(db, run)?.iter().filter(|r| p.takes(r)).count())
}
/// Marks failed steps to be tried again. Finished ones stay finished.
pub fn retry(db: &Db, run: &str, p: &Pick) -> Result<usize> {
    let mut n = 0;
    for mut r in rows(db, run)?.into_iter().filter(|r| p.takes(r)) {
        (r.state, r.code, r.message) = (Pending, None, String::new());
        put(db, run, &r)?;
        n += 1;
    }
    Ok(n)
}
pub fn skip(db: &Db, run: &str, step: &str) -> Result<()> {
    let mut r = one(db, run, step)?;
    if r.state.worked() || r.state.busy() {
        return Err(Error::new(Code::PreexistingItem, "it is already done"));
    }
    (r.state, r.code, r.message) = (Skipped, Some(Code::ExcludedByUser), "Skipped by you.".into());
    let _ = tasks::set(db, &format!("{run}:{step}"), "skipped", None);
    put(db, run, &r)
}
/// Does a finished step once more, for something that broke later. Files that are gone come back;
/// `broken` is one that is there but cannot be used, and is set aside first.
pub fn reopen(db: &Db, q: &Quarantine, run: &str, step: &str, broken: Option<&Path>) -> Result<()> {
    let mut r = one(db, run, step)?;
    if r.state.busy() {
        return Err(Error::new(Code::PreexistingItem, "it is being done right now"));
    }
    if let Action::Files { to, .. } = &r.step.action {
        // The saved file names the old folders again, so those are put right once more, too.
        for mut p in rows(db, run)?.into_iter().filter(|p| matches!(&p.step.action, Action::Paths { file } if starts_with(file, to)) && p.state.worked()) {
            (p.state, p.message) = (Pending, String::new());
            put(db, run, &p)?;
        }
        let all: Vec<(i64, PathBuf)> = {
            let c = db.lock();
            let mut s = sql(c.prepare("select seq, target from files where run = ?1 and step = ?2 and state = 'done' and action <> 'folder'"))?;
            let x = sql(s.query_map([run, step], |r| Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))))?;
            sql(x.collect())?
        };
        if let Some(b) = broken {
            if !all.iter().any(|a| same_path(&a.1, b)) {
                return Err(Error::new(Code::PolicyBlocked, "that file is not part of this step"));
            }
            q.take(b, "it could not be read any more", Some(run))?;
        }
        for (seq, _) in all.iter().filter(|a| std::fs::symlink_metadata(win::verbatim(&a.1)).is_err()) {
            sql(db.lock().execute("update files set state = 'intent' where run = ?1 and step = ?2 and seq = ?3", rusqlite::params![run, step, seq]))?;
        }
    }
    (r.state, r.code, r.message) = (Pending, None, String::new());
    put(db, run, &r)
}
/// Keeps an outcome that is not perfect. It stays in the report.
pub fn accept(db: &Db, run: &str, step: &str) -> Result<()> {
    let mut r = one(db, run, step)?;
    if r.state != Partly {
        return skip(db, run, step);
    }
    r.state = Differs;
    r.message = format!("Accepted by you. {}", r.message);
    put(db, run, &r)
}
pub fn change(db: &Db, run: &str, step: &str, o: &Other) -> Result<()> {
    let mut r = one(db, run, step)?;
    let no = || Error::new(Code::DestinationUnsupported, "that does not fit this step");
    match (o, &mut r.step.action) {
        (Other::Package { package: new }, a @ (Action::Install { .. } | Action::Person { .. } | Action::Setup { .. } | Action::Release { .. })) => {
            new.check()?;
            *a = Action::Install { package: new.clone(), policy: Policy::Latest };
            (r.step.help, r.step.admin) = (1, new.machine);
        }
        (Other::Saved { location, saved }, a @ (Action::Install { .. } | Action::Person { .. } | Action::Release { .. })) => {
            *a = Action::Setup { location: location.clone(), saved: saved.clone(), folder: None };
            r.step.help = if matches!(saved.kind, InstallerKind::Other | InstallerKind::Msix) { 2 } else { 1 };
        }
        (Other::Version { version, policy: p }, Action::Install { package, policy }) => {
            (package.version, *policy) = (version.clone(), *p);
            package.check()?;
        }
        (Other::Folder { to: new }, Action::Install { package, .. }) => {
            package.folder = new.clone();
            package.check()?;
        }
        (Other::Folder { to: new }, Action::Setup { folder, .. } | Action::Release { folder, .. }) => *folder = new.clone(),
        (Other::Folder { to: Some(new) }, Action::Files { to, .. } | Action::Clone { to, .. } | Action::Wsl { to, .. }) if matches!(r.back, Back::Nothing) => *to = new.clone(),
        _ => return Err(no()),
    }
    (r.state, r.code, r.message) = (Pending, None, String::new());
    put(db, run, &r)
}
fn one(db: &Db, run: &str, step: &str) -> Result<Row> {
    rows(db, run)?.into_iter().find(|r| r.step.id == step).ok_or_else(|| Error::new(Code::NeverSeen, "that step is not in this run"))
}

// ---- running ---------------------------------------------------------------------------

pub struct Runner<'a> {
    pub repo: &'a Repo,
    pub snapshot: &'a Snapshot,
    pub manifest: &'a Manifest,
    pub db: &'a Db,
    pub data: &'a Path,
    pub hands: &'a dyn Hands,
    pub ctl: &'a Control,
    pub tell: &'a (dyn Fn(&Event) + Sync),
    /// How long to wait before a temporary failure is tried again.
    pub pause: Duration,
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(win::verbatim(&self.0));
    }
}

impl Runner<'_> {
    fn say(&self, run: &str, r: &Row, done: u64, total: u64, now: &str) {
        (self.tell)(&Event { run: run.into(), step: r.step.id.clone(), state: r.state, message: r.message.clone(), done, total, now: now.into() });
    }
    fn phase(&self, run: &str, r: &mut Row, s: State) -> Result<()> {
        self.ctl.check()?;
        r.state = s;
        put(self.db, run, r)?;
        self.say(run, r, 0, 0, "");
        Ok(())
    }

    /// Does everything that can be done now. Safe to call again at any time.
    pub fn go(&self, run: &str) -> Result<Summary> {
        let plan = plan_of(self.db, run)?;
        let _awake = win::Awake::new();
        // Cut off in the middle: look again instead of guessing how it ended.
        for mut r in rows(self.db, run)?.into_iter().filter(|r| r.state.busy()) {
            r.state = Pending;
            put(self.db, run, &r)?;
        }
        set_run(self.db, run, "running", "")?;
        if plan.restore_point && rows(self.db, run)?.iter().all(|r| r.tries == 0) {
            // A last resort only, so the restore goes on without it.
            let ok = self.hands.admin(&Op::RestorePoint);
            self.db.note("restore", &ok.map_or_else(|e| format!("no Windows restore point: {}", e.message), |_| "made a Windows restore point".into()), true);
        }
        let mut told = summary(self.db, run)?.essentials;
        loop {
            if self.ctl.check().is_err() {
                set_run(self.db, run, "stopped", "Stopped by you. Nothing that was finished is lost.")?;
                return summary(self.db, run);
            }
            let all = rows(self.db, run)?;
            let state = |id: &String| all.iter().find(|r| r.step.id == *id).map(|r| r.state);
            let ready = |r: &&Row| r.state.waits() && r.step.needs.iter().all(|n| state(n).is_none_or(State::worked));
            let free = |r: &&Row| ready(r) && r.step.after.iter().all(|n| !all.iter().any(|o| o.step.id == *n && ready(&o)));
            let Some(r) = all.iter().find(free).or_else(|| all.iter().find(ready)) else { break };
            let mut r = r.clone();
            if let Some(why) = self.one(&plan, run, &mut r)? {
                set_run(self.db, run, if self.ctl.is_stopped() { "stopped" } else { "paused" }, &why)?;
                return summary(self.db, run);
            }
            let s = summary(self.db, run)?;
            if s.essentials && !told {
                told = true;
                (self.tell)(&Event { run: run.into(), message: "essentials".into(), done: s.done, total: s.total, ..Default::default() });
            }
        }
        // Whatever is left waits for something that did not work.
        let all = rows(self.db, run)?;
        for mut r in all.iter().filter(|r| r.state.waits()).cloned() {
            let block = r.step.needs.iter().filter_map(|n| all.iter().find(|o| o.step.id == *n)).find(|o| !o.state.worked());
            if let Some(o) = block {
                let skipped = matches!(o.state, Skipped | Undone);
                (r.state, r.code) = if skipped { (Skipped, Some(Code::DependencyFailed)) } else { (WaitingItem, Some(Code::WaitingOnItem)) };
                r.message = if skipped { format!("{} was skipped, and this needs it.", o.step.name) } else { format!("Waiting for {}.", o.step.name) };
                put(self.db, run, &r)?;
                self.say(run, &r, 0, 0, "");
            }
        }
        set_run(self.db, run, "ended", "")?;
        let s = summary(self.db, run)?;
        self.db.note("restore", &format!("run {run} ended: {} of {} done, {} need attention", s.done, s.total, s.attention), false);
        Ok(s)
    }

    /// One step from start to end. A text means that the whole run has to wait.
    fn one(&self, plan: &Plan, run: &str, r: &mut Row) -> Result<Option<String>> {
        r.tries += 1;
        (r.code, r.message) = (None, String::new());
        self.phase(run, r, Checking).or_else(|e| if self.ctl.is_stopped() { Ok(()) } else { Err(e) })?;
        let mut log = String::new();
        let e = self.act(plan, run, r, &mut log);
        let mut halt = None;
        match e {
            Err(_) if self.ctl.is_stopped() => {
                r.state = Pending;
                put(self.db, run, r)?;
                return Ok(Some("Stopped by you. Nothing that was finished is lost.".into()));
            }
            Err(e) => {
                (r.state, r.code, r.message) = (Failed, Some(e.code), sentence(&e.message));
                if e.code == Code::InsufficientSpace && matches!(r.step.action, Action::Files { .. } | Action::Wsl { .. }) {
                    halt = Some(format!("Paused, because there is not enough room. {}", r.message));
                } else if Repo::read_lock(self.repo.storage().as_ref()).is_err() {
                    halt = Some("Paused, because the backup can’t be reached. Connect its drive and continue.".into());
                }
            }
            Ok(end) => (r.state, r.code, r.message, r.result) = (end.state, end.code, end.message, end.result),
        }
        sql(self.db.lock().execute("insert into attempts values (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![run, r.step.id, now(), r.state.word(), r.code.map(|c| serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_string))), r.message, log]))?;
        if r.state == Failed {
            // The same answer again and again needs another way, not another try.
            let same = attempts(self.db, run, &r.step.id)?.iter().rev().take_while(|a| a.code == r.code && a.state == Failed).count();
            if !r.result.is_object() {
                r.result = json!({});
            }
            r.result["same"] = json!(same);
            if same >= 3 {
                r.message += " It failed the same way several times, so another source, version or method is more likely to help.";
            }
        }
        if halt.is_some() {
            // It goes on right here when the reason is gone.
            r.state = Pending;
        }
        put(self.db, run, r)?;
        self.say(run, r, 0, 0, "");
        Ok(halt)
    }

    fn root(&self, location: &str) -> Result<&Root> {
        self.snapshot.roots.iter().find(|r| r.location == location).ok_or_else(|| Error::new(Code::NeverSeen, "its files are not in this backup"))
    }
    /// Unpacks a part of the backup that is only needed for a moment.
    fn unpack(&self, run: &str, r: &Row, location: &str) -> Result<(Staging, PathBuf)> {
        let root = self.root(location)?;
        let at = Staging(self.data.join("staging").join(format!("{run}-{}", tag(&r.step.id))));
        let _ = std::fs::remove_dir_all(win::verbatim(&at.0));
        std::fs::create_dir_all(&at.0)?;
        let m = self.hands.machine();
        let id = format!("{}:unpacked:{}", r.step.id, r.tries);
        let o = files::Restore { repo: self.repo, db: self.db, m: &m, data: self.data, run, step: &id, ctl: self.ctl, moved: &|_| None, old_sid: None }.folder(&root.tree, &at.0, &Default::default(), &|d, t, n| self.say(run, r, d, t, n))?;
        if let Some(p) = o.problems.first() {
            return Err(Error::new(p.code, format!("{}: {}", p.path, p.message)));
        }
        let one = root.single.then(|| std::fs::read_dir(&at.0).ok()?.flatten().next().map(|e| e.path())).flatten();
        let p = one.unwrap_or_else(|| at.0.clone());
        Ok((at, p))
    }
    fn item(&self, r: &Row) -> Result<&Item> {
        self.manifest.item(&r.step.item).ok_or_else(|| Error::new(Code::NeverSeen, "this item is not in the backup’s list"))
    }

    /// The approved moves, and where programs from the old PC ended up on this one.
    fn moves(&self, plan: &Plan, run: &str) -> Result<Moves> {
        let mut m = plan.moves.clone();
        for r in rows(self.db, run)?.iter().filter(|r| r.state.worked()) {
            let (Some(i), Some(now)) = (self.manifest.item(&r.step.item), r.result["location"].as_str()) else { continue };
            if i.location.components().count() > 2 && Path::new(now).components().count() > 2 {
                self.manifest.moved(&mut m, &i.location, Path::new(now));
            }
        }
        Ok(m)
    }
    fn act(&self, plan: &Plan, run: &str, r: &mut Row, log: &mut String) -> Result<End> {
        let moves = &self.moves(plan, run)?;
        let i = self.item(r)?.clone();
        // Settings written under an open app are lost when it closes.
        if matches!(r.step.action, Action::Files { .. } | Action::Registry { .. } | Action::Paths { .. }) {
            let open: Vec<String> = self.hands.running();
            let mine: Vec<&str> = i.facts["closes"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|c| open.contains(&c.to_lowercase())).collect();
            if !mine.is_empty() {
                return Err(Error::new(Code::FileInUse, format!("{} is open. Close it, then try again", i.name)));
            }
        }
        match r.step.action.clone() {
            Action::Install { package, policy } => self.install(run, r, &i, &package, policy, log),
            Action::Setup { location, saved, folder } => self.setup(run, r, &i, &location, &saved, folder.as_deref(), log),
            Action::Release { release, saved, folder } => self.release(run, r, &i, &release, saved.as_ref(), folder.as_deref(), log),
            Action::Files { location, path, to, choices } => self.files(moves, run, r, &location, &path, &to, &choices),
            Action::Paths { file } => self.paths(moves, run, r, &file),
            Action::Registry { key } => {
                let m = self.hands.machine();
                let t = self.manifest.registry.get(&key).ok_or_else(|| Error::new(Code::NeverSeen, "these settings are not in the backup"))?;
                let b = match &r.back {
                    Back::Registry { before } => before.clone(),
                    _ => regs::before(&m, &key, t, &|s| moves.value(s))?,
                };
                r.back = Back::Registry { before: b.clone() };
                self.phase(run, r, Running)?;
                regs::write(&m, &b)?;
                self.phase(run, r, Verifying)?;
                let now = regs::before(&m, &key, t, &|s| moves.value(s))?;
                let wrong = now.values.iter().filter(|w| w.old.as_ref() != Some(&w.new)).count();
                if wrong > 0 {
                    return Err(Error::new(Code::VerifyFailed, format!("{} did not stay", count(wrong as u64, "setting", "settings"))));
                }
                Ok(End::new(Done, format!("{} written.", count(b.values.len() as u64, "setting", "settings"))))
            }
            Action::Packages { tool, list, .. } => self.packages(run, r, &i, &tool, &list),
            Action::Environment { at, python, list } => self.environment(run, r, &at, &python, &list),
            Action::Variables { mut changes } => {
                // `JAVA_HOME` and the like name folders that are only known now.
                for c in &mut changes {
                    if let Change::Set { value, .. } | Change::AddPath { path: value, .. } = c {
                        *value = moves.value(value);
                    }
                }
                // What an installer did not bring needs no way to it.
                let m = self.hands.machine();
                let here = |v: &str| Path::new(&env::expand(&m, &self.manifest.environment.variables, v)).exists();
                let old = |v: &str| self.manifest.items.iter().any(|i| i.location.components().count() > 2 && matches!(i.kind, Kind::Tool | Kind::App) && crate::machine::starts_with(Path::new(v), &i.location));
                let all = changes.len();
                changes.retain(|c| match c {
                    Change::AddPath { path, .. } => here(path),
                    Change::Set { value, .. } => here(value) || !old(value),
                    _ => true,
                });
                self.variables(run, r, &changes, all - changes.len())
            }
            Action::Settings { values } => self.settings(run, r, &values),
            Action::Clone { repository, to } => self.clone(run, r, &repository, &to, log),
            Action::Driver { location, name, ids, .. } => self.driver(run, r, &location, &name, &ids),
            Action::Feature { name } => {
                if prefs::features(&self.hands.machine()).contains(&name) {
                    return Ok(End::new(Done, "It was already on."));
                }
                r.back = Back::Feature { name: name.clone() };
                self.phase(run, r, Running)?;
                let a = self.hands.admin(&Op::Feature { name, on: true })?;
                let again = a["restart"] == true;
                Ok(End::new(Done, if again { "On after the next restart." } else { "Turned on." }).with(json!({ "restart": again })))
            }
            Action::Fonts { folder } => self.fonts(run, r, &folder),
            Action::Wsl { location, name, to } => self.wsl(run, r, &location, &name, &to),
            Action::Volume { location, name } => {
                r.back = if r.back == Back::Nothing {
                    if self.volumes()?.contains(&name) {
                        return Err(Error::new(Code::PreexistingItem, format!("Docker already has a volume called {name}. It was left as it is")));
                    }
                    Back::Volume { name: name.clone() }
                } else {
                    r.back.clone()
                };
                self.phase(run, r, Preparing)?;
                let (_keep, from) = self.unpack(run, r, &location)?;
                self.phase(run, r, Running)?;
                save::volume_in(self.hands, &name, &from)?;
                self.phase(run, r, Verifying)?;
                if !self.volumes()?.contains(&name) {
                    return Err(Error::new(Code::VerifyFailed, "Docker does not list the volume"));
                }
                Ok(End::new(Done, "Its files are back in Docker."))
            }
            Action::Person { kind, facts } => {
                if kind == "install"
                    && let Some(p) = install::present(&self.hands.machine(), self.hands, &i, i.policy)
                {
                    return Ok(End::new(if install::good_enough(&i, i.policy, &p) { Done } else { Differs }, if p.version.is_empty() { "It is here.".into() } else { format!("Version {} is here.", p.version) }));
                }
                let t = tasks::Task { id: format!("{run}:{}", r.step.id), run: run.into(), step: r.step.id.clone(), item: i.id.clone(), ..tasks::describe(&kind, &i.name, &facts) };
                if tasks::get(self.db, &t.id).is_ok_and(|o| o.state == "done") {
                    return Ok(End::new(Done, "Done by you."));
                }
                tasks::put(self.db, &t)?;
                Ok(End::new(NeedsYou, t.title))
            }
        }
    }

    // ---- software ------------------------------------------------------------------------

    /// Writes down what is here before an installation, once.
    fn mark(&self, run: &str, r: &mut Row, package: Option<Package>, before: Option<Present>) -> Result<()> {
        if !matches!(r.back, Back::Installed { .. }) {
            r.back = Back::Installed { before, marks: traces::look(&self.hands.machine()), package, entry: None, traces: vec![], arrived: false };
        }
        self.phase(run, r, Preparing)
    }

    fn install(&self, run: &str, r: &mut Row, i: &Item, package: &Package, policy: Policy, log: &mut String) -> Result<End> {
        let here = install::present(&self.hands.machine(), self.hands, i, policy);
        let started = matches!(r.back, Back::Installed { .. });
        if let Some(p) = here.as_ref().filter(|p| install::good_enough(i, policy, p)) {
            // Either it was here all along, or an earlier attempt got further than it said.
            return if started { self.arrived(run, r, i, package.folder.as_deref(), Answer::default()) } else { Ok(End::new(Done, format!("Already on this PC{}.", if p.version.is_empty() { String::new() } else { format!(", version {}", p.version) }))) };
        }
        self.mark(run, r, Some(package.clone()), here)?;
        self.phase(run, r, Running)?;
        let as_admin = package.machine && matches!(package.by.as_str(), "winget" | "choco");
        let mut turn = 0;
        let answer = loop {
            turn += 1;
            let (code, out) = if as_admin {
                let v = self.hands.admin(&Op::Package { package: package.clone() })?;
                (v["code"].as_i64().unwrap_or(-1) as i32, v["out"].as_str().unwrap_or("").to_string())
            } else {
                package.check()?;
                let x = self.hands.run(package.program(), &package.install_args(), None, Duration::from_secs(3600)).map_err(|e| if e.code == Code::NeverSeen { Error::new(Code::DependencyFailed, format!("{} is not on this PC, and this comes from it", package.program())) } else { e })?;
                if x.timed_out {
                    return Err(Error::new(Code::Unknown, "it did not finish within an hour"));
                }
                (x.code, crate::admin::tail(&x.both()))
            };
            log.push_str(&format!("{} {}\n{out}\n", package.program(), package.install_args().join(" ")));
            let a = if matches!(package.by.as_str(), "winget" | "store") { install::winget_answer(code) } else { install::setup_answer(code) };
            // Only what is likely to pass by itself is tried again, and not for ever.
            if turn < 3 && matches!(a.code, Some(Code::NetworkUnavailable)) || (turn < 6 && matches!(code as u32, 0x8A150102 | 1618)) {
                self.wait(self.pause * turn)?;
                continue;
            }
            break a;
        };
        self.arrived(run, r, i, package.folder.as_deref(), answer)
    }
    fn wait(&self, d: Duration) -> Result<()> {
        let t = Instant::now();
        while t.elapsed() < d {
            self.ctl.check()?;
            std::thread::sleep(Duration::from_millis(100).min(d));
        }
        Ok(())
    }

    /// Looks at what is really there after an installer ended. Its own answer is only a hint.
    fn arrived(&self, run: &str, r: &mut Row, i: &Item, folder: Option<&Path>, a: Answer) -> Result<End> {
        self.phase(run, r, Verifying)?;
        let m = self.hands.machine();
        let Back::Installed { before, marks, .. } = r.back.clone() else { return Err(Error::new(Code::Unknown, "the record of what was here before is missing")) };
        let new = traces::new_entries(&m, &marks);
        let mut p = install::present(&m, self.hands, i, Policy::Latest);
        let unchanged = p.is_some() && p.as_ref().map(|p| &p.version) == before.as_ref().map(|p| &p.version);
        if p.is_none() || unchanged {
            // Installers are free to use another name than before. One new entry that fits is it.
            let word = i.name.split_whitespace().next().unwrap_or("").to_lowercase();
            if let Some(e) = new.iter().find(|e| word.len() > 2 && e.name.to_lowercase().contains(&word)).filter(|_| before.is_none()) {
                p = Some(Present { version: e.version.clone(), location: e.location.clone(), entry: Some(e.clone()), ..Default::default() });
            }
        }
        let Some(p) = p.filter(|_| !(unchanged && !a.already && before.is_some())) else {
            return if a.restart && a.code.is_some() {
                Ok(End::new(WaitingRestart, a.text).code(Code::RebootRequired).with(json!({ "restart": true })))
            } else if let Some(c) = a.code {
                Err(Error::new(c, a.text))
            } else if a.restart {
                Ok(End::new(WaitingRestart, "Windows has to restart before Iterum can check it.").code(Code::RebootRequired).with(json!({ "restart": true })))
            } else {
                Err(Error::new(Code::VerifyFailed, "the installer said it was done, but the app is not there"))
            };
        };
        let entry = p.entry.clone().or_else(|| new.first().filter(|_| new.len() == 1).cloned());
        let found = traces::since(&m, &marks, &i.name, &i.publisher, entry.as_ref());
        if let Back::Installed { entry: e, traces, arrived, .. } = &mut r.back {
            (*e, *traces, *arrived) = (entry, found, true);
        }
        let version = if p.version.is_empty() { "Installed.".to_string() } else { format!("Version {} is installed.", p.version) };
        let result = json!({ "version": p.version, "location": p.location, "restart": a.restart });
        let policy = if let Action::Install { policy, .. } = &r.step.action { *policy } else { i.policy };
        let mut diff = vec![];
        if !install::good_enough(i, policy, &p) || (policy != Policy::Latest && !i.version.is_empty() && !p.version.is_empty() && tools::tool(i.fact("tool")).is_some() && p.version != i.version) {
            diff.push((Code::VersionUnavailable, format!("It was version {} before.", i.version)));
        }
        if let Some(f) = folder.filter(|f| p.location.components().count() > 1 && !crate::machine::starts_with(&p.location, f)) {
            diff.push((Code::DestinationUnsupported, format!("It went to {} instead of {}.", p.location.display(), f.display())));
        }
        Ok(match diff.first() {
            Some((c, _)) => End::new(Differs, format!("{version} {}", diff.iter().map(|d| d.1.as_str()).collect::<Vec<_>>().join(" "))).code(*c).with(result),
            None => End::new(Done, version).with(result),
        })
    }

    fn setup(&self, run: &str, r: &mut Row, i: &Item, location: &str, saved: &install::Saved, folder: Option<&Path>, log: &mut String) -> Result<End> {
        let policy = i.policy;
        let here = install::present(&self.hands.machine(), self.hands, i, policy);
        if let Some(p) = here.as_ref().filter(|p| install::good_enough(i, policy, p)) {
            return if matches!(r.back, Back::Installed { .. }) { self.arrived(run, r, i, folder, Answer::default()) } else { Ok(End::new(Done, format!("Already on this PC, version {}.", p.version))) };
        }
        self.mark(run, r, None, here)?;
        self.saved_setup(run, r, i, location, saved, folder, log)
    }
    /// The same file from GitHub, or the copy in the backup when GitHub does not have it any more.
    #[allow(clippy::too_many_arguments)]
    fn release(&self, run: &str, r: &mut Row, i: &Item, release: &Release, saved: Option<&(String, install::Saved)>, folder: Option<&Path>, log: &mut String) -> Result<End> {
        let here = install::present(&self.hands.machine(), self.hands, i, i.policy);
        if let Some(p) = here.as_ref().filter(|p| install::good_enough(i, i.policy, p)) {
            return if matches!(r.back, Back::Installed { .. }) { self.arrived(run, r, i, folder, Answer::default()) } else { Ok(End::new(Done, format!("Already on this PC, version {}.", p.version))) };
        }
        self.mark(run, r, None, here)?;
        self.phase(run, r, Preparing)?;
        let dir = Staging(self.data.join("staging").join(format!("{run}-{}", tag(&r.step.id))));
        let _ = std::fs::remove_dir_all(win::verbatim(&dir.0));
        std::fs::create_dir_all(&dir.0)?;
        let got = release.find(self.hands).and_then(|a| {
            log.push_str(&format!("{} {} from github.com/{}\n", a.name, a.release, release.repo));
            let f = web::fetch(self.hands, &a, &dir.0, &|n| {
                self.say(run, r, n, a.size, &a.name);
                self.ctl.check()
            })?;
            let now = install::describe(&f, &a.release)?;
            // One release never changes. If its file did, somebody replaced it.
            if let Some((_, s)) = saved.filter(|s| !release.release.is_empty() && s.1.file == a.name && s.1.hash != now.hash) {
                return Err(Error::new(Code::SourceUntrusted, format!("{} on GitHub is no longer the file you had", s.file)));
            }
            if let Some((_, s)) = saved.filter(|s| s.1.signer.is_some() && s.1.signer != now.signer) {
                return Err(Error::new(Code::SourceUntrusted, format!("{} on GitHub is not signed by the same maker any more", s.file)));
            }
            Ok((f, now))
        });
        match (got, saved) {
            (Ok((f, now)), _) => self.start_setup(run, r, i, &f, &now, folder, log),
            (Err(e), Some((location, s))) if !self.ctl.is_stopped() => {
                log.push_str(&format!("GitHub: {}. Using the copy in the backup.\n", e.message));
                self.saved_setup(run, r, i, location, s, folder, log)
            }
            (Err(e), _) => Err(e),
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn saved_setup(&self, run: &str, r: &mut Row, i: &Item, location: &str, saved: &install::Saved, folder: Option<&Path>, log: &mut String) -> Result<End> {
        let (_keep, file) = self.unpack(run, r, location)?;
        let now = install::describe(&file, &saved.version)?;
        if now.hash != saved.hash || now.kind != saved.kind {
            return Err(Error::new(Code::SourceUntrusted, "the installer is not the one that was saved, so it was not started"));
        }
        if saved.signer.is_some() && now.signer != saved.signer {
            return Err(Error::new(Code::SourceUntrusted, "Windows no longer accepts the signature of this installer, so it was not started"));
        }
        self.start_setup(run, r, i, &file, saved, folder, log)
    }
    #[allow(clippy::too_many_arguments)]
    fn start_setup(&self, run: &str, r: &mut Row, i: &Item, file: &Path, saved: &install::Saved, folder: Option<&Path>, log: &mut String) -> Result<End> {
        self.phase(run, r, Running)?;
        let enough = || install::present(&self.hands.machine(), self.hands, i, Policy::Latest).is_some();
        let quiet = install::silent_args(saved.kind, file, folder);
        let code = match quiet {
            Some(_) if r.step.admin => {
                let v = self.hands.admin(&Op::Setup { path: file.into(), hash: saved.hash.clone(), kind: saved.kind, folder: folder.map(Into::into) })?;
                v["code"].as_i64().unwrap_or(-1) as i32
            }
            Some((exe, args)) => self.hands.install(&exe, &args, Duration::from_secs(3600), &enough)?.code,
            None if saved.kind == InstallerKind::Msix => {
                self.hands.open(&file.display().to_string())?;
                self.wait_until(&enough, Duration::from_secs(900))?;
                0
            }
            // No known quiet mode: it opens as if the person had started it.
            None => self.hands.install(file, &[], Duration::from_secs(3600), &enough)?.code,
        };
        log.push_str(&format!("{} ended with code {code}\n", saved.file));
        self.arrived(run, r, i, folder, install::setup_answer(code))
    }
    fn wait_until(&self, f: &dyn Fn() -> bool, limit: Duration) -> Result<bool> {
        let t = Instant::now();
        loop {
            if f() {
                return Ok(true);
            }
            if t.elapsed() >= limit {
                return Ok(false);
            }
            self.wait(self.pause.min(Duration::from_secs(1)).max(Duration::from_millis(20)))?;
        }
    }

    fn packages(&self, run: &str, r: &mut Row, i: &Item, tool: &str, list: &[Pack]) -> Result<End> {
        let m = self.hands.machine();
        let exe = if tool.starts_with("core.") { PathBuf::new() } else { install::present(&m, self.hands, i, i.policy).map(|p| p.exe).unwrap_or_default() };
        if !tool.starts_with("core.") && exe.as_os_str().is_empty() {
            return Err(Error::new(Code::DependencyFailed, format!("{} is not on this PC, so nothing can be added to it", i.name)));
        }
        let have = self.have(&m, i, tool);
        let missing: Vec<Pack> = list.iter().filter(|p| !have.iter().any(|h| packages::same(tool, h, p) && (p.version.is_empty() || h.version == p.version))).cloned().collect();
        // Only what was not here before in any version is ours to remove again.
        let fresh: Vec<Pack> = missing.iter().filter(|p| !have.iter().any(|h| packages::same(tool, h, p))).cloned().collect();
        let known = if let Back::Packages { list, .. } = &r.back { list.clone() } else { vec![] };
        r.back = Back::Packages { tool: tool.into(), exe: exe.clone(), list: known.into_iter().chain(fresh).collect::<Vec<_>>() };
        self.phase(run, r, Running)?;
        let total = missing.len() as u64;
        let a = packages::run(self.hands, tool, &exe, &missing, None, &|| self.ctl.check(), &|n, name| self.say(run, r, n as u64, total, name))?;
        if let Back::Packages { list, .. } = &mut r.back {
            list.retain(|p| !a.failed.iter().any(|f| f.0 == *p));
            let mut seen = HashSet::new();
            list.retain(|p| seen.insert(p.clone()));
        }
        let word = if tool.starts_with("core.") { ("extension", "extensions") } else { ("package", "packages") };
        let ok = (list.len() - a.failed.len()) as u64;
        let result = json!({ "failed": a.failed.iter().map(|(p, w)| json!({ "name": p.label(), "why": w })).collect::<Vec<_>>() });
        Ok(match a.failed.first() {
            None => End::new(Done, format!("{} in place.", count(ok, word.0, word.1))).with(result),
            Some((p, why)) if ok == 0 => End::new(Failed, format!("None could be installed. {}: {}", p.name, sentence(why))).code(cause(why)).with(result),
            Some((p, why)) => End::new(Partly, format!("{} in place, {} missing. {}: {}", count(ok, word.0, word.1), a.failed.len(), p.name, sentence(why))).code(cause(why)).with(result),
        })
    }
    fn have(&self, m: &Machine, i: &Item, tool: &str) -> Vec<Pack> {
        if tool.starts_with("core.") {
            return packages::wanted(&Item { facts: json!({ "extensions": tools::extensions(m, tool) }), ..Default::default() });
        }
        let Some(t) = tools::tool(tool) else { return vec![] };
        let line = tools::line_of(t, &i.version);
        tools::find_one(m, t).into_iter().filter(|x| i.version.is_empty() || t.line == 0 || tools::line_of(t, &x.version) == line).flat_map(|x| packages::wanted(&x)).collect()
    }

    fn environment(&self, run: &str, r: &mut Row, at: &Path, python: &str, list: &[Pack]) -> Result<End> {
        let m = self.hands.machine();
        let exe = at.join(r"Scripts\python.exe");
        if !at.join("pyvenv.cfg").is_file() || !exe.is_file() {
            if at.exists() && std::fs::read_dir(at).is_ok_and(|mut d| d.next().is_some()) && r.back == Back::Nothing {
                return Err(Error::new(Code::PreexistingItem, format!("{} already exists and is no Python environment", at.display())));
            }
            let t = tools::tool("python").expect("in the catalogue");
            let base = tools::find_one(&m, t).into_iter().find(|x| x.version.starts_with(python) && !x.fact("exe").is_empty()).ok_or_else(|| Error::new(Code::DependencyFailed, format!("Python {python} is not on this PC")))?;
            r.back = Back::Folder { at: at.into(), repository: false };
            self.phase(run, r, Running)?;
            let x = self.hands.run(base.fact("exe"), &words(&["-m", "venv", &at.display().to_string()]), None, Duration::from_secs(600))?;
            if !x.ok() || !exe.is_file() {
                return Err(Error::new(Code::VerifyFailed, format!("Python could not make the environment. {}", crate::admin::tail(&x.both()).lines().last().unwrap_or(""))));
            }
        }
        self.phase(run, r, Running)?;
        let total = list.len() as u64;
        let a = packages::run(self.hands, "venv", &exe, list, None, &|| self.ctl.check(), &|n, name| self.say(run, r, n as u64, total, name))?;
        let result = json!({ "failed": a.failed.iter().map(|(p, w)| json!({ "name": p.label(), "why": w })).collect::<Vec<_>>() });
        Ok(match a.failed.first() {
            None => End::new(Done, format!("Made again with {}.", count(total, "package", "packages"))).with(result),
            Some((p, why)) => End::new(Partly, format!("{} of {total} packages are missing. {}: {}", a.failed.len(), p.name, sentence(why))).code(cause(why)).with(result),
        })
    }

    // ---- files and settings --------------------------------------------------------------

    fn files(&self, moves: &Moves, run: &str, r: &mut Row, location: &str, path: &str, to: &Path, choices: &files::Choices) -> Result<End> {
        let m = self.hands.machine();
        if to.ancestors().last().is_some_and(|d| !d.exists()) {
            return Err(Error::new(Code::VolumeLocked, format!("the drive of {} is not connected", to.display())));
        }
        let (tree, dest, choices) = files::locate(self.repo, self.root(location)?, path, to, choices)?;
        r.back = Back::Files;
        self.phase(run, r, Running)?;
        let sid = (!self.manifest.sid.is_empty()).then(|| self.manifest.sid.clone());
        let x = files::Restore { repo: self.repo, db: self.db, m: &m, data: self.data, run, step: &r.step.id, ctl: self.ctl, moved: &|p| moves.path(p), old_sid: sid };
        let o = x.folder(&tree, &dest, &choices, &|d, t, n| self.say(run, r, d, t, n))?;
        let result = json!({ "files": o });
        let n = o.created + o.replaced;
        let mut text = if n > 0 { format!("{} restored and checked.", count(n, "file", "files")) } else { "Everything was already here.".into() };
        if o.same > 0 && n > 0 {
            text += &format!(" {} already the same.", count(o.same, "was", "were"));
        }
        if o.kept > 0 {
            text += &format!(" You kept {} as it was.", count(o.kept, "file", "files"));
        }
        Ok(match o.problems.first() {
            Some(p) => End::new(if n + o.same > 0 { Partly } else { Failed }, format!("{text} {} missing. {}: {}", count(o.problems.len() as u64, "file is", "files are"), p.path, sentence(&p.message))).code(p.code),
            None if !o.differences.is_empty() => End::new(Differs, format!("{text} {}", sentence(&o.differences[0]))),
            None => End::new(Done, text),
        }
        .with(result))
    }

    /// Changes old folders inside a settings file. The original stays until the run is forgotten.
    fn paths(&self, moves: &Moves, run: &str, r: &mut Row, file: &Path) -> Result<End> {
        if !file.is_file() {
            return Ok(End::new(Done, "This settings file is not here, so nothing had to change."));
        }
        let old = std::fs::read(file)?;
        let Ok(s) = std::str::from_utf8(&old) else { return Err(Error::new(Code::FormatUnsupported, "the settings file is not plain text, so it was left alone")) };
        let (new, n) = rewrite(s, &|p| moves.path(p));
        if n == 0 {
            return Ok(End::new(Done, "No old folders in it."));
        }
        let keep = self.data.join("undo").join(run).join(tag(&r.step.id));
        std::fs::create_dir_all(keep.parent().expect("just joined"))?;
        std::fs::write(&keep, &old)?;
        r.back = Back::Text { file: file.into(), old: keep, hash: crypto::hex(blake3::hash(new.as_bytes()).as_bytes()) };
        self.phase(run, r, Running)?;
        replace(file, new.as_bytes())?;
        Ok(End::new(Done, format!("{} changed.", count(n as u64, "folder", "folders"))))
    }

    fn variables(&self, run: &str, r: &mut Row, changes: &[Change], out: usize) -> Result<End> {
        let m = self.hands.machine();
        if !matches!(r.back, Back::Variables { .. }) {
            r.back = Back::Variables { list: changes.iter().map(|c| Ok((c.clone(), env::before(&m, c)?))).collect::<Result<_>>()? };
        }
        self.phase(run, r, Running)?;
        let mut bad: Vec<Error> = vec![];
        for c in changes {
            self.ctl.check()?;
            let x = if c.needs_admin() { self.hands.admin(&Op::Variable { change: c.clone() }).map(|_| ()) } else { env::apply(&m, c).map(|_| ()) };
            bad.extend(x.err());
        }
        self.phase(run, r, Verifying)?;
        let wrong = changes.iter().filter(|c| !env::before(&m, c).is_ok_and(|b| b.same)).count() as u64;
        let ok = changes.len() as u64 - wrong;
        match bad.into_iter().next() {
            Some(e) if ok == 0 => Err(e),
            Some(e) => Ok(End::new(Partly, format!("{} made, {wrong} not. {}", count(ok, "change", "changes"), sentence(&e.message))).code(e.code)),
            None if wrong > 0 => Err(Error::new(Code::VerifyFailed, format!("{} did not stay", count(wrong, "change", "changes")))),
            None => {
                let more = if out > 0 { format!(" {} left out, because the folder is not here.", count(out as u64, "was", "were")) } else { String::new() };
                Ok(End::new(Done, format!("{} made. Programs you open from now on see them.{more}", count(ok, "change", "changes"))))
            }
        }
    }

    fn settings(&self, run: &str, r: &mut Row, values: &[prefs::Saved]) -> Result<End> {
        let m = self.hands.machine();
        if !matches!(r.back, Back::Settings { .. }) {
            r.back = Back::Settings { list: values.iter().map(|v| (v.clone(), prefs::was(&m, &v.id))).collect() };
        }
        self.phase(run, r, Running)?;
        let bad: Vec<Error> = values.iter().filter_map(|v| prefs::set(&m, v).err()).collect();
        let ok = (values.len() - bad.len()) as u64;
        match bad.into_iter().next() {
            Some(e) if ok == 0 => Err(e),
            Some(e) => Ok(End::new(Differs, format!("{} set. {}", count(ok, "setting", "settings"), sentence(&e.message))).code(e.code)),
            None => Ok(End::new(Done, format!("{} set. Some show after you sign in again.", count(ok, "setting", "settings")))),
        }
    }

    fn fonts(&self, run: &str, r: &mut Row, folder: &Path) -> Result<End> {
        let m = self.hands.machine();
        let k = m.key_with(Hive::User, FONTS, KEY_READ | KEY_WRITE)?;
        let mut names = vec![];
        for p in std::fs::read_dir(folder)?.flatten().map(|e| e.path()) {
            let kind = match p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
                Some("ttf" | "ttc") => "TrueType",
                Some("otf") => "OpenType",
                _ => continue,
            };
            let name = format!("{} ({kind})", p.file_stem().unwrap_or_default().to_string_lossy());
            let at = p.display().to_string();
            let known = k.enum_values().flatten().any(|(_, v)| v.to_string().trim_matches('"').replace(r"\\", r"\").eq_ignore_ascii_case(&at));
            if !known && k.get_raw_value(&name).is_err() {
                names.push((name, at));
            }
        }
        names.sort();
        let all = if let Back::Fonts { names: old } = &r.back { old.iter().chain(&names).cloned().collect() } else { names.clone() };
        r.back = Back::Fonts { names: all };
        self.phase(run, r, Running)?;
        for (n, at) in &names {
            k.set_value(n, at)?;
        }
        if m.live {
            win::announce_fonts(&names.iter().map(|n| PathBuf::from(&n.1)).collect::<Vec<_>>(), true);
        }
        Ok(End::new(Done, format!("{} ready to use.", count(names.len() as u64, "font", "fonts"))))
    }

    // ---- larger things -------------------------------------------------------------------

    fn clone(&self, run: &str, r: &mut Row, repo: &Repository, to: &Path, log: &mut String) -> Result<End> {
        let url = &repo.remotes.first().ok_or_else(|| Error::new(Code::OriginUnknown, "this project has no address to fetch it from"))?.1;
        if !safe_remote(url) {
            return Err(Error::new(Code::SourceUntrusted, format!("Iterum does not fetch from {url}. Clone it yourself if you know it")));
        }
        let git = |a: &[&str], dir: Option<&Path>| self.hands.run("git", &words(&[&["-c", "protocol.ext.allow=never", "-c", "core.fsmonitor=false"], a].concat()), dir, Duration::from_secs(6 * 3600));
        let here = to.join(".git").exists();
        if here && !projects::inspect(to).remotes.iter().any(|x| x.1 == *url) || !here && std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_some()) {
            return Err(Error::new(Code::PreexistingItem, format!("{} already holds something else", to.display())));
        }
        if here && r.back == Back::Nothing {
            return Ok(End::new(Done, "This project is already here."));
        }
        if !here || !git(&["rev-parse", "--verify", "HEAD"], Some(to))?.ok() {
            r.back = Back::Folder { at: to.into(), repository: true };
            self.phase(run, r, Running)?;
            if here {
                // An unfinished download of ours.
                self.quarantine(&self.hands.machine()).take(to, "an unfinished download", Some(run))?;
            }
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d)?;
            }
            let x = git(&["clone", "--origin", &repo.remotes[0].0, "--", url, &to.display().to_string()], None).map_err(|e| if e.code == Code::NeverSeen { Error::new(Code::DependencyFailed, "Git is not on this PC") } else { e })?;
            log.push_str(&crate::admin::tail(&x.both()));
            if !x.ok() {
                let e = x.err.to_lowercase();
                let code = if e.contains("could not resolve") || e.contains("timed out") || e.contains("unable to connect") { Code::NetworkUnavailable } else if e.contains("not found") || e.contains("does not exist") { Code::SourceRemoved } else if e.contains("authentication") || e.contains("permission denied") || e.contains("could not read username") { Code::AuthRequired } else { Code::Unknown };
                return Err(Error::new(code, x.err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("Git gave no reason")));
            }
        }
        self.phase(run, r, Verifying)?;
        for (n, u) in repo.remotes.iter().skip(1).filter(|x| safe_remote(&x.1) && !x.0.starts_with('-')) {
            let _ = git(&["remote", "add", "--", n, u], Some(to));
        }
        let mut notes = vec![];
        if !repo.branch.is_empty() && !repo.branch.starts_with('-') && !git(&["checkout", &repo.branch, "--"], Some(to))?.ok() {
            notes.push(format!("the branch {} is no longer there", repo.branch));
        }
        if !repo.submodules.is_empty() && !git(&["submodule", "update", "--init", "--recursive"], Some(to))?.ok() {
            notes.push("some projects inside it could not be fetched".into());
        }
        let commit = !repo.commit.is_empty() && repo.commit.chars().all(|c| c.is_ascii_hexdigit());
        if commit && !git(&["cat-file", "-e", &format!("{}^{{commit}}", repo.commit)], Some(to))?.ok() {
            notes.push(format!("the version you had ({}) is no longer online", &repo.commit[..repo.commit.len().min(7)]));
        }
        Ok(match notes.is_empty() {
            true => End::new(Done, "Fetched, with your last version in it."),
            false => End::new(Differs, format!("Fetched, but {}.", notes.join(", and "))).code(Code::VersionUnavailable),
        })
    }

    fn driver(&self, run: &str, r: &mut Row, location: &str, name: &str, ids: &[String]) -> Result<End> {
        self.phase(run, r, Preparing)?;
        let (_keep, d) = self.unpack(run, r, location)?;
        hardware::check_inf(name)?;
        let inf = d.join(name);
        self.phase(run, r, Running)?;
        let a = self.hands.admin(&Op::DriverAdd { inf })?;
        let published = a["published"].as_str().unwrap_or("").to_string();
        if !published.is_empty() {
            r.back = Back::Driver { published: published.clone() };
        }
        self.phase(run, r, Verifying)?;
        let m = self.hands.machine();
        let again = a["restart"] == true;
        let result = json!({ "restart": again });
        if m.live && !again {
            let h = hardware::here(&m);
            let mine: Vec<_> = h.devices.iter().filter(|x| x.ids.iter().any(|i| ids.iter().any(|j| i.eq_ignore_ascii_case(j)))).collect();
            if let Some(x) = mine.iter().find(|x| x.status == "Problem") {
                return Ok(End::new(Partly, format!("Windows has the driver, but {} reports a problem.", x.name)).code(Code::DeviceProblem).with(result));
            }
        }
        Ok(End::new(Done, if published.is_empty() { "Windows had it already." } else if again { "Added. It works after the next restart." } else { "Added to Windows." }).with(result))
    }

    fn distributions(&self) -> Result<Vec<String>> {
        let x = self.hands.run("wsl.exe", &words(&["--list", "--quiet"]), None, Duration::from_secs(60)).map_err(|_| Error::new(Code::DependencyFailed, "the Windows Subsystem for Linux is not on this PC"))?;
        Ok(x.out.lines().map(|l| l.trim().trim_matches('\0').to_string()).filter(|l| !l.is_empty()).collect())
    }
    fn volumes(&self) -> Result<Vec<String>> {
        let x = self.hands.run("docker", &words(&["volume", "ls", "-q"]), None, Duration::from_secs(60)).map_err(|_| Error::new(Code::DependencyFailed, "Docker is not on this PC"))?;
        if !x.ok() {
            return Err(Error::new(Code::DependencyFailed, "Docker is not running. Open it, then try again"));
        }
        Ok(x.out.lines().map(|l| l.trim().to_string()).collect())
    }
    fn wsl(&self, run: &str, r: &mut Row, location: &str, name: &str, to: &Path) -> Result<End> {
        if name.is_empty() || name.starts_with('-') {
            return Err(Error::new(Code::FormatUnsupported, "this distribution has no usable name"));
        }
        let has = self.distributions()?.iter().any(|d| d == name);
        if has && r.back == Back::Nothing {
            return Err(Error::new(Code::PreexistingItem, format!("there is already a distribution called {name}. It was left as it is")));
        }
        if !has {
            r.back = Back::Wsl { name: name.into() };
            self.phase(run, r, Preparing)?;
            let (_keep, file) = self.unpack(run, r, location)?;
            std::fs::create_dir_all(to)?;
            self.phase(run, r, Running)?;
            let x = self.hands.run("wsl.exe", &words(&["--import", name, &to.display().to_string(), &file.display().to_string()]), None, Duration::from_secs(6 * 3600))?;
            if !x.ok() {
                let t = crate::admin::tail(&x.both());
                return Err(Error::new(if t.contains("0x80370102") { Code::HardwareFeatureOff } else { Code::Unknown }, format!("Windows could not import it. {}", t.lines().last().unwrap_or(""))));
            }
        }
        self.phase(run, r, Verifying)?;
        if !self.distributions()?.iter().any(|d| d == name) {
            return Err(Error::new(Code::VerifyFailed, "Windows does not list it after the import"));
        }
        Ok(End::new(Differs, format!("Back in {}. It opens as root until you set your user again.", to.display())))
    }

    // ---- looking again -------------------------------------------------------------------

    /// After the person did something: look, and say what is really there.
    pub fn check_again(&self, run: &str, step: &str) -> Result<Row> {
        let mut r = one(self.db, run, step)?;
        let id = format!("{run}:{step}");
        if r.state == UndoStuck {
            self.undo_one(run, &mut r, &HashSet::new())?;
            put(self.db, run, &r)?;
            if r.state == Undone {
                let _ = tasks::set(self.db, &format!("{id}:undo"), "done", None);
            }
            return Ok(r);
        }
        let i = self.item(&r)?;
        let looks = match &r.step.action {
            Action::Install { .. } | Action::Setup { .. } | Action::Release { .. } => true,
            Action::Person { kind, .. } => kind == "install",
            _ => false,
        };
        if looks {
            let Some(p) = install::present(&self.hands.machine(), self.hands, i, Policy::Latest) else {
                r.message = "It is not on this PC yet.".into();
                put(self.db, run, &r)?;
                return Ok(r);
            };
            r.state = if install::good_enough(i, i.policy, &p) { Done } else { Differs };
            (r.code, r.message) = (None, if p.version.is_empty() { "It is here.".into() } else { format!("Version {} is here.", p.version) });
        } else if r.state == NeedsYou {
            (r.state, r.message) = (Done, "Done by you.".into());
        }
        let _ = tasks::set(self.db, &id, "done", None);
        put(self.db, run, &r)?;
        self.say(run, &r, 0, 0, "");
        Ok(r)
    }

    // ---- taking back ---------------------------------------------------------------------

    fn quarantine<'b>(&'b self, m: &'b Machine) -> Quarantine<'b> {
        Quarantine { db: self.db, m, data: self.data }
    }
    /// Takes back the chosen steps, or all of them, last one first. `also` names files that may go
    /// although they were changed since.
    pub fn undo(&self, run: &str, only: Option<&HashSet<String>>, also: &HashSet<PathBuf>) -> Result<Summary> {
        let _awake = win::Awake::new();
        set_run(self.db, run, "undoing", "")?;
        let mut all = rows(self.db, run)?;
        all.retain(|r| only.is_none_or(|o| o.contains(&r.step.id)));
        for r in all.iter_mut().rev() {
            if self.ctl.check().is_err() {
                set_run(self.db, run, "stopped", "The undo was stopped. What was taken back stays taken back.")?;
                return summary(self.db, run);
            }
            if r.back == Back::Nothing {
                if matches!(r.state, NeedsYou | Pending | WaitingItem | WaitingRestart) {
                    let _ = tasks::set(self.db, &format!("{run}:{}", r.step.id), "skipped", None);
                    (r.state, r.message) = (Undone, "Nothing had been changed.".into());
                    put(self.db, run, r)?;
                }
                continue;
            }
            if r.state == Undone {
                continue;
            }
            (self.tell)(&Event { run: run.into(), step: r.step.id.clone(), state: Running, message: "undo".into(), ..Default::default() });
            if let Err(e) = self.undo_one(run, r, also) {
                if self.ctl.is_stopped() {
                    continue;
                }
                (r.state, r.code, r.message) = (UndoStuck, Some(e.code), sentence(&e.message));
            }
            sql(self.db.lock().execute("insert into attempts values (?1, ?2, ?3, ?4, ?5, ?6, 'undo')", params![run, r.step.id, now(), r.state.word(), r.code.map(|c| serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_string))), r.message]))?;
            put(self.db, run, r)?;
            self.say(run, r, 0, 0, "");
        }
        let all = rows(self.db, run)?;
        let stuck = all.iter().any(|r| r.state == UndoStuck || r.result["left"].as_array().is_some_and(|l| !l.is_empty()));
        let whole = all.iter().all(|r| r.back == Back::Nothing || r.state == Undone);
        set_run(self.db, run, if whole && !stuck { "undone" } else if only.is_some() && !stuck { "ended" } else { "undo_left" }, "")?;
        summary(self.db, run)
    }

    fn undo_one(&self, run: &str, r: &mut Row, also: &HashSet<PathBuf>) -> Result<()> {
        let m = self.hands.machine();
        let mut left: Vec<Value> = vec![];
        let mut text = "Taken back.".to_string();
        match r.back.clone() {
            Back::Nothing => {}
            Back::Files => {
                let u = files::Restore { repo: self.repo, db: self.db, m: &m, data: self.data, run, step: &r.step.id, ctl: self.ctl, moved: &|_| None, old_sid: None }.undo(also)?;
                text = format!("{} taken back. The restored copies are in quarantine.", count(u.reversed, "change", "changes"));
                if !u.left.is_empty() {
                    r.result["undo"] = json!(u.left);
                    // A folder that holds something new is no failure. A changed file is a question.
                    let files: Vec<_> = u.left.iter().filter(|p| !p.message.contains("did not put there")).collect();
                    if let Some(f) = files.first() {
                        (r.state, r.code, r.message) = (UndoStuck, Some(f.code), format!("{} changed after the restore, so Iterum left {}. {}", count(files.len() as u64, "file was", "files were"), if files.len() == 1 { "it" } else { "them" }, f.path));
                        return Ok(());
                    }
                    text += " Folders with new things in them stay.";
                }
            }
            Back::Text { file, old, hash } => {
                let now = std::fs::read(&file).map(|b| crypto::hex(blake3::hash(&b).as_bytes())).unwrap_or_default();
                if now == hash {
                    replace(&file, &std::fs::read(&old)?)?;
                } else if file.is_file() && std::fs::read(&old).ok() != std::fs::read(&file).ok() {
                    return Err(Error::new(Code::ModifiedSince, format!("{} was changed after the restore", file.display())));
                }
            }
            Back::Registry { before } => {
                let l = regs::put_back(&m, &before)?;
                if !l.is_empty() {
                    text = format!("Taken back, except {} that changed since.", count(l.len() as u64, "setting", "settings"));
                    r.result["kept"] = json!(l);
                }
            }
            Back::Variables { list } => {
                let mut bad: Vec<Error> = vec![];
                for (c, b) in list.iter().rev() {
                    bad.extend(if c.needs_admin() && !b.same { self.hands.admin(&Op::VariableBack { change: c.clone(), before: b.clone() }).err() } else { env::revert(&m, c, b).err() });
                }
                if let Some(e) = bad.into_iter().next() {
                    return Err(e);
                }
            }
            Back::Settings { list } => {
                let bad: Vec<Error> = list.iter().rev().filter_map(|(s, w)| prefs::put_back(&m, s, w).err()).collect();
                if let Some(e) = bad.into_iter().next() {
                    return Err(e);
                }
            }
            Back::Folder { at, repository } => {
                if repository && at.join(".git").exists() {
                    let now = projects::inspect(&at);
                    if !now.is_elsewhere() && !also.contains(&at) {
                        return Err(Error::new(Code::ModifiedSince, format!("{} has work that is not online. It was left alone", at.display())));
                    }
                }
                if at.exists() {
                    self.quarantine(&m).take(&at, "restored by Iterum, then undone", Some(run))?;
                }
                text = "Moved to quarantine.".into();
            }
            Back::Driver { published } => {
                self.hands.admin(&Op::DriverRemove { published })?;
                text = "Removed. Windows chooses another driver for the device.".into();
            }
            Back::Feature { name } => {
                let a = self.hands.admin(&Op::Feature { name, on: false })?;
                text = if a["restart"] == true { "Off after the next restart.".into() } else { "Turned off again.".into() };
            }
            Back::Fonts { names } => {
                let k = m.key_with(Hive::User, FONTS, KEY_READ | KEY_WRITE)?;
                for (n, at) in &names {
                    if k.get_value::<String, _>(n).is_ok_and(|v| v == *at) {
                        k.delete_value(n)?;
                    }
                }
                if m.live {
                    win::announce_fonts(&names.iter().map(|n| PathBuf::from(&n.1)).collect::<Vec<_>>(), false);
                }
            }
            Back::Packages { tool, exe, list } => {
                let mut stay = vec![];
                for p in list.iter().rev() {
                    self.ctl.check()?;
                    match packages::remove(&tool, &exe, p)? {
                        Some((x, a)) if self.hands.run(&x.to_string_lossy(), &a, None, Duration::from_secs(900)).is_ok_and(|x| x.ok()) => {}
                        _ if p.what == "default" => {}
                        _ => stay.push(p.label()),
                    }
                }
                if !stay.is_empty() {
                    r.result["kept"] = json!(stay);
                    return Err(Error::new(Code::UninstallerFailed, format!("{} could not be removed: {}", count(stay.len() as u64, "package", "packages"), stay.join(", "))));
                }
            }
            Back::Wsl { name } => {
                if self.distributions()?.contains(&name) {
                    // Work done inside since then would be lost with it, so a copy is kept.
                    let h = self.held(&m, &format!("{name} (WSL).tar"), run)?;
                    let x = self.hands.run("wsl.exe", &words(&["--export", &name, &h.stored.display().to_string()]), None, Duration::from_secs(6 * 3600))?;
                    if !x.ok() || !h.stored.is_file() {
                        return Err(Error::new(Code::ExportUnavailable, "Windows could not make a copy first, so the distribution stays"));
                    }
                    self.quarantine(&m).record(&Held { size: crate::quarantine::size_of(&h.stored), ..h })?;
                    if !self.hands.run("wsl.exe", &words(&["--unregister", &name]), None, Duration::from_secs(600))?.ok() {
                        return Err(Error::new(Code::UninstallerFailed, "Windows could not remove the distribution"));
                    }
                }
                text = "Removed. A copy as it was today is in quarantine.".into();
            }
            Back::Volume { name } => {
                if self.volumes()?.contains(&name) {
                    let h = self.held(&m, &format!("{name} (Docker volume)"), run)?;
                    save::volume_out(self.hands, &name, &h.stored)?;
                    self.quarantine(&m).record(&Held { kind: "folder".into(), size: crate::quarantine::size_of(&h.stored), ..h })?;
                    if !self.hands.run("docker", &words(&["volume", "rm", &name]), None, Duration::from_secs(120))?.ok() {
                        return Err(Error::new(Code::FileInUse, "a container still uses this volume. Remove the container first"));
                    }
                }
                text = "Removed. A copy as it was today is in quarantine.".into();
            }
            Back::Installed { before, package, entry, traces, arrived, .. } => match before {
                Some(b) => {
                    if !arrived {
                        text = "Nothing had been changed.".into();
                    } else {
                        text = self.back_to(r, &b, package.as_ref())?;
                    }
                }
                None => {
                    if !self.uninstall(run, r, package.as_ref(), entry.as_ref(), arrived)? {
                        return Ok(());
                    }
                    let l = traces::remaining(&m, &traces);
                    text = if l.is_empty() { "Uninstalled, and nothing is left of it.".into() } else { format!("Uninstalled. {} left to look at.", count(l.len() as u64, "thing is", "things are")) };
                    left = l.iter().filter_map(|t| serde_json::to_value(t).ok()).collect();
                }
            },
        }
        if !r.result.is_object() {
            r.result = json!({});
        }
        r.result["left"] = json!(left);
        (r.state, r.code, r.message) = (Undone, None, text);
        Ok(())
    }
    fn held(&self, m: &Machine, name: &str, run: &str) -> Result<Held> {
        let id = crypto::hex(&crypto::random::<8>());
        let original = m.folder("documents").map(Into::into).unwrap_or_else(|| m.profile()).join(iterum_format::safe::safe_name(name));
        let stored = crate::quarantine::store_for(m, self.data, &original)?.join(&id).join(original.file_name().unwrap_or_default());
        std::fs::create_dir_all(stored.parent().expect("just joined"))?;
        Ok(Held { id, original, stored, kind: "file".into(), size: 0, time: now(), reason: "a copy made before it was removed".into(), run: Some(run.into()), extra: Value::Null })
    }

    /// An older version was here before: go back to it, never simply uninstall.
    fn back_to(&self, r: &Row, b: &Present, package: Option<&Package>) -> Result<String> {
        let i = self.item(r)?;
        let now = install::present(&self.hands.machine(), self.hands, i, Policy::Latest);
        if now.as_ref().is_some_and(|n| n.version == b.version) {
            return Ok(format!("Version {} is here, as before.", b.version));
        }
        let stay = |why: String| Error::new(Code::PreexistingItem, format!("you had version {} before the restore. {why}. The app stays, so you don’t lose it", b.version));
        let p = package.filter(|p| p.by == "winget" && !b.version.is_empty()).ok_or_else(|| stay("Iterum knows no source for that version".into()))?;
        let old = Package { version: Some(b.version.clone()), again: true, ..p.clone() };
        old.check().map_err(|_| stay("That version has no usable name".into()))?;
        let code = if old.machine { self.hands.admin(&Op::Package { package: old })?["code"].as_i64().unwrap_or(-1) as i32 } else { self.hands.run("winget", &old.install_args(), None, Duration::from_secs(3600))?.code };
        let now = install::present(&self.hands.machine(), self.hands, i, Policy::Latest);
        if now.is_some_and(|n| n.version == b.version) { Ok(format!("Version {} is back.", b.version)) } else { Err(stay(format!("It could not be installed again: {}", install::winget_answer(code).text.trim_end_matches('.').to_lowercase()))) }
    }

    /// Goes down the ladder until the app is really gone. `false` means that the person has to help.
    fn uninstall(&self, run: &str, r: &mut Row, package: Option<&Package>, entry: Option<&Entry>, arrived: bool) -> Result<bool> {
        let i = self.item(r)?.clone();
        let there = || {
            let m = self.hands.machine();
            let listed = entry.is_some_and(|e| crate::apps::entries(&m).iter().any(|x| x.key == e.key && x.hive == e.hive));
            listed || (entry.is_none() && install::present(&m, self.hands, &i, Policy::Latest).is_some())
        };
        // Some uninstallers copy themselves away and answer before they are done.
        let gone = |wait: Duration| self.wait_until(&|| !there(), wait);
        if gone(Duration::ZERO)? {
            return Ok(true);
        }
        if !arrived && entry.is_none() {
            return Ok(true); // It never got here; whatever is there now is somebody else's.
        }
        let long = self.pause.max(Duration::from_millis(50)) * 4;
        let mut why = String::new();
        if i.fact("tool") == "rust" && package.is_some() {
            let exe = i.fact("exe").to_string();
            let _ = self.hands.run(if exe.is_empty() || !Path::new(&exe).is_file() { "rustup" } else { &exe }, &words(&["self", "uninstall", "-y"]), None, Duration::from_secs(900));
        } else if let Some(p) = package {
            let code = if p.machine && matches!(p.by.as_str(), "winget" | "choco") {
                self.hands.admin(&Op::PackageRemove { package: p.clone() }).map(|v| v["code"].as_i64().unwrap_or(-1) as i32)
            } else {
                self.hands.run(p.program(), &p.remove_args(), None, Duration::from_secs(3600)).map(|x| x.code)
            };
            match code {
                Err(e) => why = e.message,
                Ok(0) => {}
                Ok(c) => why = install::winget_answer(c).text,
            }
        }
        if gone(long)? {
            return Ok(true);
        }
        if let Some(e) = entry {
            match install::quiet_uninstall(&self.hands.machine(), e) {
                Ok((exe, args)) => {
                    let code = if e.hive == "user" { self.hands.install(&exe, &args, Duration::from_secs(1800), &|| !there()).map(|x| x.code) } else { self.hands.admin(&Op::Uninstall { hive: e.hive.clone(), key: e.key.clone() }).map(|v| v["code"].as_i64().unwrap_or(-1) as i32) };
                    match code {
                        Err(e) => why = e.message,
                        Ok(c) if c != 0 => why = format!("its uninstaller ended with code {c}"),
                        Ok(_) => {}
                    }
                    if gone(long * 4)? {
                        return Ok(true);
                    }
                }
                Err(e) => why = e.message,
            }
        }
        let why = if why.is_empty() { "The uninstaller finished, but the app is still there.".to_string() } else { sentence(&why) };
        let e = entry.cloned().unwrap_or_default();
        let facts = json!({ "why": why, "shown": if e.name.is_empty() { &i.name } else { &e.name }, "publisher": e.publisher, "version": e.version, "location": e.location, "hive": e.hive, "key": e.key });
        tasks::put(self.db, &tasks::Task { id: format!("{run}:{}:undo", r.step.id), run: run.into(), step: r.step.id.clone(), item: i.id.clone(), ..tasks::describe("uninstall", &i.name, &facts) })?;
        (r.state, r.code, r.message) = (UndoStuck, Some(Code::UninstallerFailed), format!("{why} There is a task for you."));
        Ok(false)
    }

    /// Moves reviewed leftovers to quarantine. Only things that were listed as leftovers of this
    /// step are taken, and each is checked again now.
    pub fn clear(&self, run: &str, step: &str, paths: &[PathBuf]) -> Result<Vec<(PathBuf, Option<Error>)>> {
        let mut r = one(self.db, run, step)?;
        let m = self.hands.machine();
        let listed: Vec<Trace> = serde_json::from_value(r.result["left"].clone()).unwrap_or_default();
        let q = self.quarantine(&m);
        let mut out = vec![];
        for p in paths {
            let Some(t) = listed.iter().find(|t| t.path == *p) else {
                out.push((p.clone(), Some(Error::new(Code::PolicyBlocked, "it is not on the list you looked at"))));
                continue;
            };
            let x = match t.kind.as_str() {
                "startup" => q.take_startup(&p.to_string_lossy(), run),
                "path" => match p.to_string_lossy().split_once(':') {
                    Some((scope, path)) => {
                        let c = Change::RemovePath { scope: scope.into(), path: path.into() };
                        env::before(&m, &c).and_then(|b| {
                            if c.needs_admin() {
                                self.hands.admin(&Op::Variable { change: c.clone() })?;
                            } else {
                                env::apply(&m, &c)?;
                            }
                            q.record(&Held { id: crypto::hex(&crypto::random::<8>()), original: path.into(), stored: PathBuf::new(), kind: "path".into(), size: 0, time: now(), reason: format!("left over from {}", r.step.name), run: Some(run.into()), extra: json!({ "change": c, "before": b }) })
                        })
                    }
                    None => Ok(()),
                },
                "entry" => Err(Error::new(Code::PolicyBlocked, "Windows keeps this line itself")),
                _ => guard::may_remove(&m, p).and_then(|()| {
                    let why = format!("left over from {}", r.step.name);
                    match q.take(p, &why, Some(run)) {
                        Err(e) if e.code == Code::AccessDenied => {
                            let id = crypto::hex(&crypto::random::<8>());
                            let stored = crate::quarantine::store_for(&m, self.data, p)?.join(&id).join(p.file_name().unwrap_or_default());
                            let h = Held { id, original: p.clone(), stored: stored.clone(), kind: t.kind.clone(), size: t.bytes, time: now(), reason: why, run: Some(run.into()), extra: json!({ "admin": true }) };
                            q.record(&h)?;
                            self.hands.admin(&Op::Take { path: p.clone(), to: stored }).map(|_| ()).inspect_err(|_| {
                                let _ = q.forget(&h.id);
                            })
                        }
                        x => x.map(|_| ()),
                    }
                }),
            };
            out.push((p.clone(), x.err()));
        }
        let still: Vec<Trace> = listed.into_iter().filter(|t| !out.iter().any(|(p, e)| *p == t.path && e.is_none())).collect();
        r.result["left"] = json!(still);
        put(self.db, run, &r)?;
        Ok(out)
    }
}

/// What an undo would do, before it does it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UndoRow {
    pub step: String,
    pub name: String,
    pub category: Kind,
    pub level: crate::plan::Undo,
    pub text: String,
    pub admin: bool,
    /// Things that need this one and are not taken back with it.
    pub used_by: Vec<String>,
}
pub fn undo_preview(db: &Db, run: &str, only: Option<&HashSet<String>>) -> Result<Vec<UndoRow>> {
    let all = rows(db, run)?;
    let takes = |r: &Row| only.is_none_or(|o| o.contains(&r.step.id)) && r.state != Undone && r.back != Back::Nothing;
    Ok(all
        .iter()
        .rev()
        .filter(|r| takes(r))
        .map(|r| {
            use crate::plan::Undo;
            let (level, text) = match &r.back {
                Back::Installed { before: Some(b), .. } => (Undo::C, format!("Goes back to version {}, if it is still offered", b.version)),
                Back::Installed { entry: Some(e), package: None, .. } if e.quiet.is_empty() && !e.msi => (Undo::C, "You may have to help its uninstaller".into()),
                Back::Installed { .. } => (Undo::B, "Uninstalls it, then shows what is left".into()),
                Back::Files => (Undo::A, "Files you had come back, restored ones go to quarantine. Files you changed since stay".into()),
                Back::Folder { at, .. } => (Undo::A, format!("Moves {} to quarantine", at.display())),
                Back::Driver { .. } => (Undo::B, "Removes the driver from Windows".into()),
                Back::Feature { .. } => (Undo::B, "Turns it off again. Windows may ask for a restart".into()),
                Back::Packages { list, .. } => (Undo::B, format!("Removes {} that Iterum added", count(list.len() as u64, "package", "packages"))),
                Back::Wsl { .. } | Back::Volume { .. } => (Undo::B, "Makes a copy, then removes it".into()),
                _ => (Undo::A, "Puts the earlier values back".into()),
            };
            UndoRow { step: r.step.id.clone(), name: r.step.name.clone(), category: r.step.category, level, text, admin: r.step.admin, used_by: all.iter().filter(|o| o.state.worked() && !takes(o) && o.step.needs.contains(&r.step.id)).map(|o| o.step.name.clone()).collect() }
        })
        .collect())
}

pub const FONTS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";

/// Replaces a file in one move, so nobody ever sees half of it.
pub fn replace(p: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let d = p.parent().ok_or_else(|| Error::new(Code::AccessDenied, "that is no file"))?;
    let mut t = tempfile::NamedTempFile::new_in(d)?;
    t.write_all(bytes)?;
    t.as_file().sync_all()?;
    t.persist(p).map_err(|e| Error::from(e.error).at(p.display()))?;
    Ok(())
}
/// Addresses Git may fetch from. Others can start programs.
fn safe_remote(u: &str) -> bool {
    let plain = !u.starts_with('-') && !u.contains("::") && !u.contains(['\n', '\0']);
    let ssh = regex::Regex::new(r"^[A-Za-z0-9._-]+@[A-Za-z0-9.-]+:[A-Za-z0-9._~/-]+$").expect("valid");
    let local = cfg!(debug_assertions) && std::env::var_os("ITERUM_TEST_REMOTES").is_some() && Path::new(u).is_absolute();
    plain && (url::Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "https" | "http" | "ssh") && u.has_host()) || ssh.is_match(u) || local)
}
fn sentence(s: &str) -> String {
    let s = s.trim();
    let mut c = s.chars();
    let up: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    if up.is_empty() || up.ends_with(['.', '!', '?']) { up } else { up + "." }
}
/// The likeliest reason behind a tool's own words.
fn cause(why: &str) -> Code {
    let w = why.to_lowercase();
    let has = |a: &[&str]| a.iter().any(|x| w.contains(x));
    if has(&["resolve host", "connection", "timed out", "network", "getaddrinfo", "enotfound", "proxy", "temporary failure"]) {
        Code::NetworkUnavailable
    } else if has(&["no matching", "not found", "404", "no such package", "could not find"]) {
        Code::VersionUnavailable
    } else if has(&["no space", "enospc", "disk full"]) {
        Code::InsufficientSpace
    } else if has(&["link.exe", "build tools", "compiler", "visual c++"]) {
        Code::DependencyFailed
    } else {
        Code::Unknown
    }
}

/// Replaces old folders in the text values of a JSON file and leaves everything else, comments
/// included, exactly as it is.
pub fn rewrite(s: &str, moved: &dyn Fn(&str) -> Option<PathBuf>) -> (String, usize) {
    let (b, mut out, mut n, mut i, mut from) = (s.as_bytes(), String::with_capacity(s.len()), 0, 0, 0);
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => i += s[i..].find('\n').unwrap_or(s.len() - i),
            b'/' if b.get(i + 1) == Some(&b'*') => i += s[i..].find("*/").map_or(s.len() - i, |e| e + 2),
            b'"' => {
                let mut e = i + 1;
                while e < b.len() && b[e] != b'"' {
                    e += if b[e] == b'\\' { 2 } else { 1 };
                }
                let end = (e + 1).min(b.len());
                if let Some(old) = s.get(i..end).and_then(|t| serde_json::from_str::<String>(t).ok()) {
                    let full = old.as_bytes().get(1..3).is_some_and(|x| x[0] == b':' && matches!(x[1], b'\\' | b'/')) && old.as_bytes()[0].is_ascii_alphabetic();
                    if let Some(new) = full.then(|| moved(&old.replace('/', "\\"))).flatten() {
                        let mut t = new.display().to_string();
                        if old.contains('/') && !old.contains('\\') {
                            t = t.replace('\\', "/");
                        }
                        if !same_path(Path::new(&t), Path::new(&old)) {
                            out.push_str(&s[from..i]);
                            out.push_str(&serde_json::to_string(&t).expect("text"));
                            (from, n) = (end, n + 1);
                        }
                    }
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    out.push_str(&s[from..]);
    (out, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_files_keep_their_comments() {
        let s = "{\n  // \"C:\\\\Old\\\\not me\"\n  \"python.path\": \"C:\\\\Old\\\\py\\\\python.exe\", /* \"C:/Old\" */\n  \"dir\": \"C:/Old/x\", \"other\": \"C:\\\\Older\", \"u\": \"ünï\"\n}";
        let (t, n) = rewrite(s, &|p| p.strip_prefix(r"C:\Old").filter(|r| r.is_empty() || r.starts_with('\\')).map(|r| PathBuf::from(format!(r"D:\New{r}"))));
        assert_eq!(n, 2);
        assert_eq!(t, "{\n  // \"C:\\\\Old\\\\not me\"\n  \"python.path\": \"D:\\\\New\\\\py\\\\python.exe\", /* \"C:/Old\" */\n  \"dir\": \"D:/New/x\", \"other\": \"C:\\\\Older\", \"u\": \"ünï\"\n}");
        assert_eq!(rewrite("{\"a\": \"C:\\", &|_| None).0, "{\"a\": \"C:\\");
    }

    #[test]
    fn git_only_fetches_from_places_that_cannot_run_something() {
        for ok in ["https://github.com/a/b.git", "git@github.com:a/b.git", "ssh://git@example.com/x"] {
            assert!(safe_remote(ok), "{ok}");
        }
        for bad in ["ext::sh -c x", "--upload-pack=x", "file:///c:/x", "-oProxyCommand=x@h:a", r"C:\x", ""] {
            assert!(!safe_remote(bad), "{bad}");
        }
    }
}
