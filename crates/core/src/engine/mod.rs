//! One door to everything Iterum can do. The window, the command line and the tests all come through
//! `call`, with a name and some values, so none of them can do what the others can't.

mod alone;
mod back;
mod keep;
mod pc;
mod safe;
pub use keep::date;

use crate::backup::Control;
use crate::db::{Db, sql};
use crate::env::Environment;
use crate::hands::Hands;
use crate::hardware::Hardware;
use crate::items::*;
use crate::machine::Machine;
use crate::vault::Service;
use crate::{exec, look, own, passwords, scan, storage, tasks, win};
use iterum_format::crypto::{self, Kdf};
use iterum_format::keys::RecoveryKey;
use iterum_format::{Code, Error, Repo, Result, now};
use rusqlite::params;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// The values of a call.
struct Args(Value);
impl Args {
    fn get<T: DeserializeOwned>(&self, k: &str) -> Result<T> {
        self.opt(k)?.ok_or_else(|| Error::new(Code::Unknown, format!("“{k}” is missing")))
    }
    fn opt<T: DeserializeOwned>(&self, k: &str) -> Result<Option<T>> {
        match self.0.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => T::deserialize(v).map(Some).map_err(|e| Error::new(Code::Unknown, format!("“{k}” is not usable: {e}"))),
        }
    }
    fn or<T: DeserializeOwned + Default>(&self, k: &str) -> Result<T> {
        Ok(self.opt(k)?.unwrap_or_default())
    }
    fn s(&self, k: &str) -> Result<String> {
        self.get(k)
    }
}
fn out<T: Serialize>(v: T) -> Result<Value> {
    Ok(serde_json::to_value(v)?)
}
const NOTHING: Result<Value> = Ok(Value::Null);

/// What a look at a PC found: this one, or an old Windows on a connected drive.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub machine: Machine,
    pub hardware: Hardware,
    pub environment: Environment,
    pub scan: Scan,
}

/// Something that takes a while. Only one runs at a time, so two of them never meet in the same files.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub name: String,
    /// The place, backup or run it is about.
    pub about: String,
    /// `running`, `paused`, `done`, `failed`, `stopped`.
    pub state: String,
    pub progress: Value,
    pub result: Value,
    pub error: Option<Error>,
    pub started: i64,
    pub ended: i64,
    /// Iterum does it by itself and nobody waits for it. Anything a person starts goes first.
    pub quiet: bool,
}
pub struct Running {
    job: Mutex<Job>,
    pub ctl: Control,
    said: Mutex<Instant>,
}

pub type Tell = Box<dyn Fn(&str, &Value) + Send + Sync>;

pub struct Engine {
    data: PathBuf,
    db: Db,
    hands: Arc<dyn Hands>,
    vault: Service,
    tell: Tell,
    pc: Mutex<Option<(Instant, Arc<Machine>)>>,
    repos: Mutex<HashMap<String, Arc<Repo>>>,
    seen: RwLock<Option<Arc<Seen>>>,
    old: RwLock<Option<Arc<Seen>>>,
    job: Mutex<Option<Arc<Running>>>,
    ready: Mutex<Option<Arc<back::Ready>>>,
    /// Drives that report a problem, and when they were asked.
    sick: Mutex<(i64, Vec<String>)>,
    closing: AtomicBool,
    follow: Mutex<alone::Alone>,
    /// Held while this Iterum uses the folder, so a second one can't work on the same records.
    alone: Mutex<Option<std::fs::File>>,
    /// Weak on purpose in tests, where nothing is worth guarding.
    pub kdf: Mutex<Option<Kdf>>,
    /// The installer that works without the internet, for a Reset USB.
    pub setup: Mutex<Option<PathBuf>>,
}

/// `%LOCALAPPDATA%\Iterum`, or the folder in `ITERUM_DATA`.
pub fn data_folder() -> PathBuf {
    match std::env::var_os("ITERUM_DATA") {
        Some(p) => p.into(),
        None => win::known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData).unwrap_or_else(|| PathBuf::from(r"C:\")).join("Iterum"),
    }
}

impl Engine {
    pub fn open(data: &Path, hands: Arc<dyn Hands>, tell: Tell) -> Result<Arc<Self>> {
        std::fs::create_dir_all(data)?;
        let alone = Self::only_one(&data.join("in-use"))?;
        let db = Db::open(&data.join("iterum.db"))?;
        let e = Self {
            vault: Service::new(data),
            data: data.into(),
            db,
            hands,
            tell,
            pc: Mutex::default(),
            repos: Mutex::default(),
            seen: RwLock::default(),
            old: RwLock::default(),
            job: Mutex::default(),
            ready: Mutex::default(),
            sick: Mutex::default(),
            closing: AtomicBool::new(false),
            follow: Mutex::default(),
            alone: Mutex::new(Some(alone)),
            kdf: Mutex::default(),
            setup: Mutex::default(),
        };
        e.take_settings()?;
        // Left over by a crash or a power cut. None of it is needed again.
        let _ = std::fs::remove_dir_all(data.join("staging"));
        let _ = passwords::tidy(&e.db);
        e.end_cut_off()?;
        *e.seen.write().unwrap() = e.load_seen().map(Arc::new);
        Ok(Arc::new(e))
    }
    /// One that is just closing, for an update or to start again as administrator, gets a moment.
    fn only_one(at: &Path) -> Result<std::fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        let start = Instant::now();
        loop {
            match std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(at) {
                Ok(f) => return Ok(f),
                Err(e) if e.raw_os_error() == Some(32) && start.elapsed() < Duration::from_secs(8) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) if e.raw_os_error() == Some(32) => return Err(Error::new(Code::FileInUse, "Iterum is open already. Close it first")),
                Err(e) => return Err(e.into()),
            }
        }
    }
    pub fn db(&self) -> &Db {
        &self.db
    }
    pub fn vault(&self) -> &Service {
        &self.vault
    }
    pub fn data(&self) -> &Path {
        &self.data
    }

    pub fn call(self: &Arc<Self>, cmd: &str, args: Value) -> Result<Value> {
        let a = Args(args);
        let r = self.general(cmd, &a);
        let r = r.or_else(|| self.keep(cmd, &a)).or_else(|| self.back(cmd, &a)).or_else(|| self.safe(cmd, &a)).or_else(|| self.alone(cmd, &a)).or_else(|| self.around(cmd, &a));
        r.unwrap_or_else(|| Err(Error::new(Code::Unknown, format!("Iterum has no “{cmd}”"))))
    }

    // ---- this PC ---------------------------------------------------------------------

    /// This PC. Drives come and go, so it is looked at again after a few seconds.
    fn m(&self) -> Arc<Machine> {
        let mut g = self.pc.lock().unwrap();
        match &*g {
            Some((t, m)) if t.elapsed() < Duration::from_secs(5) => m.clone(),
            _ => {
                let m = Arc::new(self.hands.machine());
                *g = Some((Instant::now(), m.clone()));
                m
            }
        }
    }
    fn look_again(&self) -> Arc<Machine> {
        *self.pc.lock().unwrap() = None;
        self.m()
    }
    fn cost(&self) -> Kdf {
        self.kdf.lock().unwrap().clone().unwrap_or_else(|| Kdf::calibrated(self.m().memory))
    }

    // ---- what was found --------------------------------------------------------------

    fn load_seen(&self) -> Option<Seen> {
        let b = std::fs::read(self.data.join("scan.dat")).ok()?;
        let mut s: Seen = serde_json::from_slice(&win::unprotect(&b).ok()?).ok()?;
        self.apply(&mut s, true);
        Some(s)
    }
    /// The list names personal files, so it is sealed for this Windows account.
    fn save_seen(&self, s: &Seen) -> Result<()> {
        exec::replace(&self.data.join("scan.dat"), &win::protect(&serde_json::to_vec(s)?)?)
    }
    /// The last look at this PC, or at an old Windows with `from: "old"`.
    fn seen(&self, a: &Args) -> Result<Arc<Seen>> {
        let old = a.or::<String>("from")? == "old";
        let g = if old { self.old.read() } else { self.seen.read() };
        g.unwrap().clone().ok_or_else(|| Error::new(Code::NeverSeen, if old { "open the old Windows first" } else { "scan this PC first" }))
    }
    fn set_seen(&self, a: &Args, s: Arc<Seen>) -> Result<()> {
        let old = a.or::<String>("from")? == "old";
        *if old { self.old.write() } else { self.seen.write() }.unwrap() = Some(s);
        Ok(())
    }

    // ---- one job at a time -----------------------------------------------------------

    pub fn is_busy(&self) -> bool {
        self.job.lock().unwrap().as_ref().is_some_and(|r| matches!(r.job.lock().unwrap().state.as_str(), "running" | "paused"))
    }
    /// Like `is_busy`, but only for work that a person waits for. The rest may end at any moment.
    pub fn is_needed(&self) -> bool {
        self.is_busy() && self.job.lock().unwrap().as_ref().is_some_and(|r| !r.job.lock().unwrap().quiet)
    }
    fn say(&self, what: &str, v: &impl Serialize) {
        if let Ok(v) = serde_json::to_value(v) {
            (self.tell)(what, &v);
        }
    }
    fn progress(&self, r: &Running, p: impl Serialize) {
        let mut j = r.job.lock().unwrap();
        j.progress = serde_json::to_value(p).unwrap_or_default();
        let mut said = r.said.lock().unwrap();
        // More often than this nobody can read it, and the window has better things to do.
        if said.elapsed() > Duration::from_millis(90) {
            *said = Instant::now();
            let j = j.clone();
            drop(said);
            self.say("job", &j);
        }
    }
    fn start(self: &Arc<Self>, kind: &str, name: &str, about: &str, work: impl FnOnce(&Arc<Self>, &Running) -> Result<Value> + Send + 'static) -> Result<Value> {
        self.begin(kind, name, about, false, work)
    }
    fn begin(self: &Arc<Self>, kind: &str, name: &str, about: &str, quiet: bool, work: impl FnOnce(&Arc<Self>, &Running) -> Result<Value> + Send + 'static) -> Result<Value> {
        let old = self.job.lock().unwrap().clone().filter(|r| !quiet && r.job.lock().unwrap().quiet);
        if let Some(r) = old {
            r.ctl.stop();
            let t = Instant::now();
            while r.job.lock().unwrap().ended == 0 && t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let r = {
            let mut g = self.job.lock().unwrap();
            if let Some(j) = g.as_ref().map(|r| r.job.lock().unwrap().clone()).filter(|j| matches!(j.state.as_str(), "running" | "paused")) {
                return Err(Error::new(Code::WaitingOnItem, format!("Iterum is still busy with “{}”. Wait for it or stop it first", j.name)));
            }
            let job = Job { id: crypto::hex(&crypto::random::<6>()), kind: kind.into(), name: name.into(), about: about.into(), state: "running".into(), started: now(), quiet, ..Default::default() };
            let r = Arc::new(Running { job: Mutex::new(job), ctl: Control::default(), said: Mutex::new(Instant::now() - Duration::from_secs(1)) });
            *g = Some(r.clone());
            r
        };
        let first = r.job.lock().unwrap().clone();
        self.say("job", &first);
        let e = self.clone();
        std::thread::Builder::new().name(format!("iterum-{kind}")).stack_size(16 << 20).spawn(move || {
            let done = catch_unwind(AssertUnwindSafe(|| work(&e, &r))).unwrap_or_else(|_| Err(Error::new(Code::Unknown, "Iterum made a mistake and stopped here. Nothing it had finished is lost")));
            // The elevated helper lives only as long as the work it was started for.
            e.hands.let_go();
            let j = {
                let mut j = r.job.lock().unwrap();
                j.ended = now();
                match done {
                    Ok(v) => (j.state, j.result) = ("done".into(), v),
                    Err(x) => {
                        j.state = if r.ctl.is_stopped() { "stopped" } else { "failed" }.into();
                        j.error = Some(x);
                    }
                }
                j.clone()
            };
            if let Some(x) = j.error.as_ref().filter(|_| j.state == "failed") {
                e.db.note(&j.kind, &format!("{}: {x}", j.name), false);
            }
            e.say("job", &j);
        })?;
        out(first)
    }
    /// Lets checks that only know a flag listen to pause and stop.
    fn listen(ctl: &Control, stop: &AtomicBool) {
        if ctl.check().is_err() {
            stop.store(true, Ordering::Relaxed);
        }
    }
    /// Waits for the work that is running. For the command line and for tests.
    pub fn wait(&self) -> Result<Job> {
        loop {
            let j = self.job.lock().unwrap().as_ref().map(|r| r.job.lock().unwrap().clone()).ok_or_else(|| Error::new(Code::NeverSeen, "nothing is running"))?;
            if j.ended > 0 {
                return match j.error.clone() {
                    Some(e) => Err(e),
                    None => Ok(j),
                };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// Asks the running work to end and gives it a moment. A restore can go on later from where it was.
    pub fn close(&self) {
        self.closing.store(true, Ordering::Relaxed);
        self.vault.lock();
        if let Some(r) = self.job.lock().unwrap().clone() {
            r.ctl.stop();
        }
        let start = Instant::now();
        while self.is_busy() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        self.alone.lock().unwrap().take();
    }

    // ---- the list of runs ------------------------------------------------------------

    fn run_begin(&self, kind: &str, name: &str) -> Result<String> {
        let id = crypto::hex(&crypto::random::<8>());
        sql(self.db.lock().execute("insert into runs (id, kind, name, state, started) values (?1, ?2, ?3, 'running', ?4)", params![id, kind, name, now()]))?;
        Ok(id)
    }
    fn run_end(&self, id: &str, r: &Result<Value>, stopped: bool) -> Result<()> {
        let (state, summary) = match r {
            Ok(v) => ("ended", v.clone()),
            Err(e) => (if stopped { "stopped" } else { "failed" }, json!({ "error": e })),
        };
        sql(self.db.lock().execute("update runs set state = ?2, ended = ?3, summary = ?4 where id = ?1", params![id, state, now(), summary.to_string()]))?;
        Ok(())
    }
    /// Does something and writes down how it went, whatever happens.
    fn recorded(&self, kind: &str, name: &str, r: &Running, f: impl FnOnce(&str) -> Result<Value>) -> Result<Value> {
        let id = self.run_begin(kind, name)?;
        let x = catch_unwind(AssertUnwindSafe(|| f(&id))).unwrap_or_else(|_| Err(Error::new(Code::Unknown, "Iterum made a mistake and stopped here")));
        self.run_end(&id, &x, r.ctl.is_stopped())?;
        x
    }
    /// Backups and checks can't go on after Iterum was closed; restores can, and are left alone.
    fn end_cut_off(&self) -> Result<()> {
        let error = json!({ "error": { "code": "UNKNOWN", "message": "Iterum or the PC was closed while this ran" } }).to_string();
        sql(self.db.lock().execute("update runs set state = 'failed', ended = ?1, summary = ?2 where state = 'running' and kind <> 'restore'", params![now(), error]))?;
        Ok(())
    }

    // ---- general ---------------------------------------------------------------------

    fn take_settings(&self) -> Result<own::Settings> {
        let s = own::get(&self.db)?;
        *self.vault.limit.lock().unwrap() = Duration::from_secs(s.vault.lock_minutes * 60);
        Ok(s)
    }
    fn options(&self) -> Result<scan::Options> {
        let s = own::get(&self.db)?;
        Ok(scan::Options { drives: s.drives, private: s.looking.private, use_history: s.looking.use_history, packages: s.looking.online != Some(false), own_recipes: own::own_recipes(&self.db)?, choices: s.choices })
    }

    fn general(self: &Arc<Self>, cmd: &str, a: &Args) -> Option<Result<Value>> {
        Some((|| match cmd {
            "state" => self.state(),
            "settings" => out(own::get(&self.db)?),
            "settings_change" => {
                let with: Value = a.get("with")?;
                self.one_change(|| own::change(&self.db, &with))?;
                out(self.take_settings()?)
            }
            "job" => out(self.job.lock().unwrap().as_ref().map(|r| r.job.lock().unwrap().clone())),
            "job_pause" => self.pause(a.or("off")?),
            "job_stop" => {
                if let Some(r) = self.job.lock().unwrap().clone() {
                    r.ctl.stop();
                }
                NOTHING
            }
            "busy" => out(self.is_busy()),
            "find" => self.find(a),
            // Only what a person could open with a double click, never a command with arguments of its own.
            "open" => {
                let what = a.s("what")?;
                let page = what.starts_with("https://") || what.starts_with("ms-settings:") || what.starts_with("control:") || matches!(what.as_str(), "certmgr.msc" | "devmgmt.msc" | "diskmgmt.msc");
                if !page && !Path::new(&what).is_dir() {
                    return Err(Error::new(Code::PolicyBlocked, "Iterum only opens web pages, settings and folders"));
                }
                self.hands.open(&what)?;
                NOTHING
            }
            "show" => {
                // Without a path: Iterum's own folder.
                let p = a.or::<PathBuf>("path")?;
                win::show_in_folder(if p.as_os_str().is_empty() { &self.data } else { &p })?;
                NOTHING
            }
            "log" => {
                let c = self.db.lock();
                let mut q = sql(c.prepare("select time, area, message, admin from log order by time desc, rowid desc limit 500"))?;
                let rows = sql(q.query_map([], |r| Ok(json!({ "time": r.get::<_, i64>(0)?, "area": r.get::<_, String>(1)?, "message": r.get::<_, String>(2)?, "admin": r.get::<_, bool>(3)? }))))?;
                out(rows.map(sql).collect::<Result<Vec<_>>>()?)
            }
            _ => Err(Error::new(Code::Unknown, "\0")),
        })())
        .filter(|r: &Result<Value>| !r.as_ref().is_err_and(|e| e.message == "\0"))
    }

    fn pause(&self, off: bool) -> Result<Value> {
        let r = self.job.lock().unwrap().clone().ok_or_else(|| Error::new(Code::NeverSeen, "nothing is running"))?;
        let j = {
            let mut j = r.job.lock().unwrap();
            if !matches!(j.state.as_str(), "running" | "paused") {
                return Err(Error::new(Code::NeverSeen, "that is over already"));
            }
            r.ctl.pause(!off);
            j.state = if off { "running" } else { "paused" }.into();
            j.clone()
        };
        self.say("job", &j);
        out(j)
    }

    fn state(self: &Arc<Self>) -> Result<Value> {
        let s = own::get(&self.db)?;
        let m = self.m();
        let seen = self.seen.read().unwrap().clone();
        let places = storage::list(&self.db)?;
        out(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "computer": m.computer, "user": m.user, "windows": m.windows, "build": m.build, "live": m.live,
            "memory": m.memory, "cores": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1), "on_battery": win::power().on_battery,
            "admin": win::is_admin(),
            "settings": s,
            "vault": self.vault_state()?,
            "job": self.job.lock().unwrap().as_ref().map(|r| r.job.lock().unwrap().clone()),
            "tasks": tasks::open(&self.db)?.len(),
            "interrupted": exec::interrupted(&self.db)?,
            "scanned": seen.as_ref().map(|s| s.scan.time),
            "places": places.len(),
            "last_backup": places.iter().map(|p| p.last_backup).max().unwrap_or(0),
            "last_restore": look::last_restore(&self.db)?.map(|r| r.0),
            "exports": passwords::list(&self.db)?.len(),
        }))
    }

    /// “Where is it?” in this PC's list, in what was restored, and in every backup that is open.
    fn find(&self, a: &Args) -> Result<Value> {
        let text = a.s("text")?;
        let seen = self.seen.read().unwrap().clone();
        let mut all = look::in_records(&self.db, seen.as_ref().map(|s| &s.scan), &text)?;
        let (mut looked, mut closed) = (vec![], vec![]);
        for p in storage::list(&self.db)? {
            let Ok(repo) = self.repo(&p.id) else {
                closed.push(p.name);
                continue;
            };
            let mut newest: BTreeMap<String, iterum_format::Snapshot> = BTreeMap::new();
            for s in repo.snapshots()? {
                newest.insert(format!("{}\0{}", s.computer, s.user), s);
            }
            for s in newest.values() {
                all.extend(look::in_backup(&repo, s, &p.id, &text)?);
            }
            looked.push(p.name);
        }
        let mut had = HashSet::new();
        all.retain(|f| had.insert((f.state.clone(), f.path.clone(), f.place.clone(), f.rel.clone(), f.location.clone())));
        out(json!({ "found": all, "looked": looked, "closed": closed }))
    }

    // ---- once a minute ---------------------------------------------------------------

    /// What happens by itself: the vault locks, scheduled backups start, warnings appear.
    pub fn tick(self: &Arc<Self>) -> Result<()> {
        if self.closing.load(Ordering::Relaxed) {
            return Ok(());
        }
        if self.vault.tick() {
            self.say("vault", &json!({ "open": false }));
        }
        let n = self.moment()?;
        self.run_schedules(&n)?;
        self.by_itself(&n);
        self.new_warnings()
    }
}

/// The recovery key of this person, which one sheet of paper holds for everything.
impl Engine {
    fn keep_recovery(&self, rk: &RecoveryKey) -> Result<()> {
        self.db.set("recovery", &rk.keep(&self.vault.key()?).iter().map(|b| format!("{b:02x}")).collect::<String>())
    }
    /// `None` when there is no vault, or it was made before this PC knew the key.
    fn kept_recovery(&self) -> Result<Option<RecoveryKey>> {
        let Some(s) = self.db.get::<String>("recovery")? else { return Ok(None) };
        let b: Vec<u8> = (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
        Ok(RecoveryKey::kept(&b, &self.vault.key()?).ok())
    }
}
