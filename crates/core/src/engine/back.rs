//! Bringing things back: looking at a backup against this PC, the plan, running it, trying again,
//! taking it back, and rescuing an old Windows.

use super::*;
use crate::exec::{Event, Other, Pick, Runner};
use crate::health::{Doctor, Fix};
use crate::items::count;
use crate::plan::{self, Plan, Request};
use crate::quarantine::Quarantine;
use crate::save::Manifest;
use crate::{admin, apps, env, files, hardware, health, install, rescue, share, tools};
use iterum_format::Snapshot;
use iterum_format::store::LocalDir;

/// A backup next to this PC: everything a plan is made from.
pub(super) struct Ready {
    place: String,
    repo: Arc<Repo>,
    snapshot: Snapshot,
    manifest: Manifest,
    hardware: Hardware,
    present: HashMap<String, install::Present>,
    versions: HashMap<String, Vec<String>>,
    has: HashSet<String>,
    plan: Mutex<Option<Plan>>,
}

impl Engine {
    pub(super) fn back(self: &Arc<Self>, cmd: &str, a: &Args) -> Option<Result<Value>> {
        let r = (|| match cmd {
            "restore_look" => {
                let (place, s) = (a.s("place")?, self.snap_of(a)?);
                self.start("look", "Comparing the backup with this PC", &place.clone(), move |e, r| e.look_at(&place, s, r))
            }
            "restore_about" => self.about(),
            "plan" => self.plan(a.get("request")?),
            "restore_start" => {
                let ready = self.ready()?;
                let p = ready.plan.lock().unwrap().clone().ok_or_else(|| Error::new(Code::NeverSeen, "make a plan first"))?;
                if self.is_busy() {
                    return Err(Error::new(Code::WaitingOnItem, "wait until the work that is running is over"));
                }
                let run = exec::start(&self.db, &p, &a.s("hash")?)?;
                self.go(&run)
            }
            "restore_go" => self.go(&a.s("run")?),
            "restore_rows" => {
                let run = a.s("run")?;
                out(json!({ "summary": exec::summary(&self.db, &run)?, "rows": exec::rows(&self.db, &run)?, "tasks": tasks::list(&self.db)?.into_iter().filter(|t| t.run == run).collect::<Vec<_>>() }))
            }
            "restore_plan" => out(exec::plan_of(&self.db, &a.s("run")?)?),
            "attempts" => out(exec::attempts(&self.db, &a.s("run")?, &a.s("step")?)?),
            "retry_count" => out(exec::retry_count(&self.db, &a.s("run")?, &a.or::<Pick>("pick")?)?),
            "retry" => {
                let run = a.s("run")?;
                self.idle()?;
                let n = exec::retry(&self.db, &run, &a.or::<Pick>("pick")?)?;
                if n == 0 {
                    return Err(Error::new(Code::NeverSeen, "there is nothing to try again"));
                }
                self.go(&run)
            }
            "skip" => {
                exec::skip(&self.db, &a.s("run")?, &a.s("step")?)?;
                NOTHING
            }
            "accept_step" => {
                exec::accept(&self.db, &a.s("run")?, &a.s("step")?)?;
                NOTHING
            }
            "change_step" => {
                self.idle()?;
                let run = a.s("run")?;
                exec::change(&self.db, &run, &a.s("step")?, &a.get::<Other>("to")?)?;
                if a.or("go")? { self.go(&run) } else { NOTHING }
            }
            // The person did something by hand. Is it there now?
            "check_again" => {
                self.idle()?;
                let (run, step) = (a.s("run")?, a.s("step")?);
                out(self.with_runner(&run, &Control::default(), &|_| {}, |x| x.check_again(&run, &step))?)
            }
            "undo_preview" => out(exec::undo_preview(&self.db, &a.s("run")?, a.opt::<HashSet<String>>("only")?.as_ref())?),
            "undo" => {
                let (run, only, also) = (a.s("run")?, a.opt::<HashSet<String>>("only")?, a.or::<HashSet<PathBuf>>("also")?);
                self.start("undo", "Taking it back", &run.clone(), move |e, r| {
                    let tell = |x: &Event| e.event(r, x);
                    out(e.with_runner(&run, &r.ctl, &tell, |x| x.undo(&run, only.as_ref(), &also))?)
                })
            }
            "clear_left" => {
                self.idle()?;
                let (run, step, paths) = (a.s("run")?, a.s("step")?, a.get::<Vec<PathBuf>>("paths")?);
                out(self.with_runner(&run, &Control::default(), &|_| {}, |x| x.clear(&run, &step, &paths))?)
            }
            // ---- what a backup carries besides things
            "backup_settings" => out(own::offer(&self.db, &self.record(a, "settings")?)?),
            "backup_settings_take" => {
                let o = own::bring_in(&self.db, &self.record(a, "settings")?, &a.get::<Vec<String>>("groups")?)?;
                self.take_settings()?;
                out(o)
            }
            "backup_vault" => {
                let s = self.snap_of(a)?;
                let r = self.repo_of(&a.s("place")?)?;
                let b = s.records.get("vault").ok_or_else(|| Error::new(Code::NeverSeen, "this backup holds no vault"))?;
                let pass = a.s("password")?;
                let both = self.vault.bring_in(&self.db, &r.read_blob(b)?, &pass)?;
                if let Ok(rk) = RecoveryKey::parse(&pass)
                    && self.vault.check_recovery(&rk).is_ok()
                {
                    self.keep_recovery(&rk)?;
                }
                self.say("vault", &json!({ "open": true }));
                out(json!({ "both": both }))
            }
            // ---- somebody else's setup
            "share_open" => self.share_open(a),
            // ---- an old Windows on a drive
            "rescue_find" => {
                if win::is_admin() {
                    rescue::read_everything()?;
                }
                let m = self.look_again();
                let sick = self.sick.lock().unwrap().1.clone();
                let mut all = rescue::find(&m, &sick);
                if let Some(p) = a.opt::<PathBuf>("path")? {
                    all.extend(rescue::at(&m, &p, &sick));
                    if all.is_empty() {
                        return Err(Error::new(Code::NeverSeen, "there is no Windows in that folder. Pick the folder that holds “Windows” and “Users”"));
                    }
                }
                out(json!({ "found": all, "admin": win::is_admin() }))
            }
            "rescue_open" => self.rescue_open(a),
            // ---- how it is now
            "runs" => self.runs(a.or::<u32>("limit")?),
            "run_report" => self.run_report(&a.s("run")?).map(Value::String),
            "health" => out(self.db.get::<health::Report>("health")?),
            "health_check" => self.health(a),
            "health_ignore" => {
                health::ignore(&self.db, &a.s("id")?, a.get("on")?)?;
                NOTHING
            }
            "health_report" => out(self.db.get::<health::Report>("health")?.unwrap_or_default().to_share(&self.m())),
            "health_fix" => self.health_fix(a),
            _ => Err(Error::new(Code::Unknown, "\0")),
        })();
        Some(r).filter(|r| !r.as_ref().is_err_and(|e| e.message == "\0"))
    }

    pub(super) fn idle(&self) -> Result<()> {
        if self.is_busy() { Err(Error::new(Code::WaitingOnItem, "wait until the work that is running is over, or stop it")) } else { Ok(()) }
    }

    // ---- shared setups live in a small backup of their own ---------------------------

    fn repo_of(&self, place: &str) -> Result<Arc<Repo>> {
        let Some(id) = place.strip_prefix("setup:").filter(|i| i.bytes().all(|b| b.is_ascii_hexdigit())) else { return self.repo(place) };
        if let Some(r) = self.repos.lock().unwrap().get(place) {
            return Ok(r.clone());
        }
        let key = storage::kept_key(&self.db, place)?.ok_or_else(|| Error::new(Code::NeverSeen, "open the setup file again"))?;
        let r = Arc::new(Repo::open_with_key(Arc::new(LocalDir::new(self.data.join("shared").join(id))), key)?);
        self.repos.lock().unwrap().insert(place.into(), r.clone());
        Ok(r)
    }
    fn snap_of(&self, a: &Args) -> Result<Snapshot> {
        let place = a.s("place")?;
        if !place.starts_with("setup:") {
            return self.snap(a);
        }
        self.repo_of(&place)?.snapshots()?.pop().ok_or_else(|| Error::new(Code::NeverSeen, "open the setup file again"))
    }
    fn share_open(&self, a: &Args) -> Result<Value> {
        let text = match a.opt::<PathBuf>("path")? {
            Some(p) if std::fs::metadata(&p)?.len() > 4 << 20 => return Err(Error::new(Code::FormatUnsupported, "this file is too large for a setup file")),
            Some(p) => std::fs::read_to_string(p)?,
            None => a.s("text")?,
        };
        let s = share::parse(&text)?;
        let man = share::to_manifest(&s);
        let id = storage::new_id();
        let place = format!("setup:{id}");
        // Only public names are in it, so its key simply stays in Windows.
        let pass = crypto::hex(&crypto::random::<16>());
        let (r, _) = Repo::init(Arc::new(LocalDir::new(self.data.join("shared").join(&id))), &pass, Kdf::with_cost(Kdf::MIN_MEMORY_KIB, 1))?;
        storage::keep_key(&self.db, &place, r.key())?;
        let r = Arc::new(r);
        let mut job = crate::backup::Job { name: if s.name.is_empty() { "A shared setup".into() } else { s.name.clone() }, ..Default::default() };
        job.records.insert("manifest".into(), serde_json::to_vec(&man)?);
        let (snap, _) = crate::backup::run(&r, &Machine { computer: job.name.clone(), ..Default::default() }, &job, &Control::default(), &|_| {})?;
        self.repos.lock().unwrap().insert(place.clone(), r);
        out(json!({ "place": place, "snapshot": snap.hex(), "name": job.name, "apps": s.apps.len() + s.tools.len() }))
    }
    fn record(&self, a: &Args, name: &str) -> Result<Value> {
        let s = self.snap_of(a)?;
        let b = s.records.get(name).ok_or_else(|| Error::new(Code::NeverSeen, "this backup holds no settings of Iterum"))?;
        Ok(serde_json::from_slice(&self.repo_of(&a.s("place")?)?.read_blob(b)?)?)
    }

    // ---- a backup against this PC ----------------------------------------------------

    fn look_at(&self, place: &str, snapshot: Snapshot, r: &Running) -> Result<Value> {
        use rayon::prelude::*;
        let say = |what: &str, done: usize, total: usize| self.progress(r, json!({ "stage": "look", "what": what, "done": done, "total": total }));
        say("Reading the backup", 0, 0);
        let repo = self.repo_of(place)?;
        let manifest: Manifest = repo.record(&snapshot, "manifest")?;
        if manifest.schema == 0 {
            return Err(Error::corrupt("this backup has no list of what is in it"));
        }
        let m = self.look_again();
        say("Reading the hardware list", 0, 0);
        let hardware = hardware::here(&m);
        r.ctl.check()?;
        let n = std::sync::atomic::AtomicUsize::new(0);
        let items: Vec<&Item> = manifest.items.iter().collect();
        let present = items
            .par_iter()
            .filter(|_| !r.ctl.is_stopped())
            .filter_map(|i| {
                let p = install::present(&m, &*self.hands, i, i.policy);
                say("Looking for what is here already", n.fetch_add(1, Ordering::Relaxed), items.len());
                Some((i.id.clone(), p?))
            })
            .collect();
        r.ctl.check()?;
        let mut versions = HashMap::new();
        if own::get(&self.db)?.looking.online != Some(false) {
            let ids: Vec<&str> = items.iter().filter(|i| i.selected && i.source.kind == "winget" && i.policy != Policy::Latest).map(|i| i.source.id.as_str()).collect::<HashSet<_>>().into_iter().collect();
            let n = std::sync::atomic::AtomicUsize::new(0);
            // WinGet answers slowly, and a few questions at a time are no problem for it.
            let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build().map_err(|e| Error::new(Code::Unknown, e.to_string()))?;
            versions = pool.install(|| {
                ids.par_iter()
                    .filter(|_| !r.ctl.is_stopped())
                    .filter_map(|id| {
                        let v = install::versions(&*self.hands, id).ok();
                        say("Asking which versions are still offered", n.fetch_add(1, Ordering::Relaxed), ids.len());
                        Some((id.to_string(), v?))
                    })
                    .collect()
            });
        }
        r.ctl.check()?;
        let has = tools::find(&m, &[], &mut vec![]).iter().filter(|i| i.kind == Kind::Tool).map(|i| i.fact("tool").to_string()).collect();
        let asked: HashMap<String, Request> = self.db.get("requests")?.unwrap_or_default();
        let asked = asked.get(&snapshot.hex()).cloned();
        *self.ready.lock().unwrap() = Some(Arc::new(Ready { place: place.into(), repo, snapshot, manifest, hardware, present, versions, has, plan: Mutex::default() }));
        out(json!({ "asked": asked }))
    }
    fn ready(&self) -> Result<Arc<Ready>> {
        self.ready.lock().unwrap().clone().ok_or_else(|| Error::new(Code::NeverSeen, "choose a backup first"))
    }
    fn about(&self) -> Result<Value> {
        let r = self.ready()?;
        let x = &r.manifest;
        out(json!({
            "place": r.place, "snapshot": r.snapshot.hex(), "name": r.snapshot.name, "time": r.snapshot.time, "computer": x.computer, "user": x.user, "windows": x.windows, "stats": r.snapshot.stats,
            "items": x.items, "volumes": x.volumes, "locations": r.snapshot.roots.iter().map(|r| json!({ "location": r.location, "name": r.name, "original": r.original, "files": r.files, "bytes": r.bytes, "known": r.known_folder })).collect::<Vec<_>>(),
            "comparison": hardware::compare(&x.hardware, &r.hardware, &x.items), "present": r.present, "installers": x.installers, "recipes": x.recipes,
            "vault": r.snapshot.records.contains_key("vault"), "settings": r.snapshot.records.contains_key("settings"), "same_pc": x.computer == self.m().computer && x.user == self.m().user,
        }))
    }
    fn plan(&self, q: Request) -> Result<Value> {
        let r = self.ready()?;
        let m = self.look_again();
        let preview = |l: &str, p: &str, to: &Path, c: &files::Choices| {
            let root = r.snapshot.roots.iter().find(|r| r.location == l).ok_or_else(|| Error::new(Code::NeverSeen, format!("{l} is not in this backup")))?;
            let (t, d, c) = files::locate(&r.repo, root, p, to, c)?;
            files::preview(&r.repo, &t, &d, &c)
        };
        let p = plan::make(&plan::Input { m: &m, hardware: &r.hardware, snapshot: &r.snapshot, manifest: &r.manifest, place: &r.place, present: &r.present, versions: &r.versions, has: &r.has, preview: &preview }, &q)?;
        // The choices come back when this backup is opened again, also after a restart.
        let mut asked: HashMap<String, Request> = self.db.get("requests")?.unwrap_or_default();
        asked.insert(r.snapshot.hex(), q);
        self.db.set("requests", &asked)?;
        *r.plan.lock().unwrap() = Some(p.clone());
        let mut v = serde_json::to_value(&p)?;
        v["ok"] = json!(p.can_be_approved());
        Ok(v)
    }

    // ---- running ---------------------------------------------------------------------

    fn event(&self, r: &Running, x: &Event) {
        self.progress(r, x);
        // A step that begins or ends is news even when the last word was a moment ago.
        if x.total == 0 || x.done == x.total {
            self.say("step", x);
        }
    }
    fn with_runner<T>(&self, run: &str, ctl: &Control, tell: &(dyn Fn(&Event) + Sync), f: impl FnOnce(&Runner) -> Result<T>) -> Result<T> {
        let plan = exec::plan_of(&self.db, run)?;
        let repo = self.repo_of(&plan.place)?;
        let snapshot = repo.snapshot(&plan.snapshot)?;
        let manifest: Manifest = repo.record(&snapshot, "manifest")?;
        let r = f(&Runner { repo: &repo, snapshot: &snapshot, manifest: &manifest, db: &self.db, data: &self.data, hands: &*self.hands, ctl, tell, pause: Duration::from_secs(10) });
        self.look_again();
        r
    }
    fn go(self: &Arc<Self>, run: &str) -> Result<Value> {
        let run = run.to_string();
        // Opens the place before anything starts, so a missing drive or passphrase is said at once.
        self.repo_of(&exec::plan_of(&self.db, &run)?.place)?;
        self.start("restore", "Restoring", &run.clone(), move |e, r| {
            let tell = |x: &Event| e.event(r, x);
            let s = e.with_runner(&run, &r.ctl, &tell, |x| x.go(&run))?;
            e.db.note("restore", &format!("{run}: {}", s.message), false);
            out(s)
        })
    }

    // ---- an old Windows --------------------------------------------------------------

    fn rescue_open(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let (root, who) = (a.get::<PathBuf>("root")?, a.get::<PathBuf>("profile")?);
        self.start("rescue", "Reading the old Windows", "", move |e, r| {
            let _awake = win::Awake::new();
            if win::is_admin() {
                rescue::read_everything()?;
            }
            let here = e.look_again();
            let old = rescue::at(&here, &root, &e.sick.lock().unwrap().1).ok_or_else(|| Error::new(Code::NeverSeen, "that Windows is no longer connected"))?;
            let person = old.people.iter().find(|p| crate::machine::same_path(&p.profile, &who)).ok_or_else(|| Error::new(Code::NeverSeen, "that person is not on it"))?;
            e.progress(r, json!({ "stage": "scan", "what": "Reading its list of apps" }));
            let o = rescue::open(&here, &old, person, &e.data.join("rescue"))?;
            let opts = scan::Options { own_recipes: own::own_recipes(&e.db)?, use_history: true, ..Default::default() };
            let mut found = scan::run(&o.machine, &opts, &r.ctl, &|t| e.progress(r, json!({ "stage": "scan", "what": t.stage, "files": t.files, "now": t.now, "items": t.items })))?;
            found.notes.splice(0..0, o.notes.clone());
            let mut s = Seen { environment: env::read(&o.machine, &found.items), hardware: o.hardware, scan: found, machine: o.machine };
            s.scan.items.extend(crate::save::more_items(&s.machine, &s.hardware, &s.environment));
            e.db.unset("old_choices")?;
            e.apply(&mut s, false);
            let n = s.scan.items.len();
            *e.old.write().unwrap() = Some(Arc::new(s));
            out(json!({ "items": n, "computer": old.computer, "windows": old.windows, "user": person.name, "sick": old.sick }))
        })
    }

    // ---- how it went -----------------------------------------------------------------

    fn runs(&self, limit: u32) -> Result<Value> {
        let rows: Vec<Value> = {
            let c = self.db.lock();
            let mut q = sql(c.prepare("select id, kind, name, state, started, ended, summary from runs order by started desc, rowid desc limit ?1"))?;
            let r = sql(q.query_map([if limit == 0 { 200 } else { limit }], |r| {
                Ok(json!({ "id": r.get::<_, String>(0)?, "kind": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?, "state": r.get::<_, String>(3)?, "started": r.get::<_, i64>(4)?, "ended": r.get::<_, Option<i64>>(5)?, "summary": serde_json::from_str::<Value>(&r.get::<_, String>(6)?).unwrap_or_default() }))
            }))?;
            r.map(sql).collect::<Result<_>>()?
        };
        // A restore is summed up from its steps, so what is shown is always what is true.
        out(rows
            .into_iter()
            .map(|mut r| {
                if r["kind"] == "restore" {
                    r["summary"] = serde_json::to_value(exec::summary(&self.db, r["id"].as_str().unwrap_or(""))?)?;
                }
                Ok(r)
            })
            .collect::<Result<Vec<_>>>()?)
    }
    /// A text for somebody who helps, without names and folders of the person.
    fn run_report(&self, run: &str) -> Result<String> {
        let all = self.runs(10_000)?;
        let r = all.as_array().into_iter().flatten().find(|r| r["id"] == run).ok_or_else(|| Error::new(Code::NeverSeen, "that entry is gone"))?;
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let mut t = format!("Iterum {}\n{}: {}\n", env!("CARGO_PKG_VERSION"), s(&r["kind"]), s(&r["state"]));
        if r["kind"] == "restore" {
            t += &format!("{}\n\n", s(&r["summary"]["message"]));
            for x in exec::rows(&self.db, run)? {
                t += &format!("[{:?}] {} {}{}\n", x.state, x.step.name, x.message, x.code.map(|c| format!(" ({c})")).unwrap_or_default());
                if !x.state.worked() {
                    for l in exec::attempts(&self.db, run, &x.step.id)? {
                        t += &format!("    {}\n", format!("{} {}", l.message, admin::tail(&l.log)).trim().replace('\n', "\n    "));
                    }
                }
            }
        } else {
            let mut x = r["summary"].clone();
            if let Some(p) = x["problems"].as_array_mut() {
                t += &format!("{}\n", count(p.len() as u64, "problem", "problems"));
                for p in p.iter_mut() {
                    p["path"] = json!(Path::new(&s(&p["path"])).extension().map(|e| format!("a .{} file", e.to_string_lossy())).unwrap_or("a file".into()));
                }
            }
            t += &serde_json::to_string_pretty(&x)?;
        }
        Ok(share::redact(&self.m(), &t))
    }

    fn doctor_run(&self) -> Option<(String, Manifest)> {
        let run = look::last_restore(&self.db).ok()??.0;
        let plan = exec::plan_of(&self.db, &run).ok()?;
        let repo = self.repo_of(&plan.place).ok()?;
        Some((run, repo.record(&repo.snapshot(&plan.snapshot).ok()?, "manifest").ok()?))
    }
    fn health(self: &Arc<Self>, _: &Args) -> Result<Value> {
        self.start("health", "Checking this PC", "", |e, r| {
            let m = e.look_again();
            let last = e.doctor_run();
            let temp = e.data.join("staging");
            std::fs::create_dir_all(&temp)?;
            let d = Doctor { m: &m, hands: &*e.hands, db: &e.db, temp: &temp, run: last.as_ref().map(|l| (l.0.as_str(), &l.1)), stop: &|| r.ctl.check().is_err(), tell: &|what| e.progress(r, json!({ "stage": "health", "what": what })) };
            let x = d.all()?;
            out(json!({ "good": x.good(), "restore_known": last.is_some() }))
        })
    }
    fn health_fix(self: &Arc<Self>, a: &Args) -> Result<Value> {
        self.idle()?;
        let id = a.s("id")?;
        let rep: health::Report = self.db.get("health")?.unwrap_or_default();
        let c = rep.checks.into_iter().find(|c| c.id == id).ok_or_else(|| Error::new(Code::NeverSeen, "check this PC again first"))?;
        let m = self.look_again();
        let q = Quarantine { db: &self.db, m: &m, data: &self.data };
        match c.fix {
            Some(Fix::Again { run, step }) => {
                exec::reopen(&self.db, &q, &run, &step, None)?;
                self.go(&run)
            }
            Some(Fix::File { run, step, path }) => {
                exec::reopen(&self.db, &q, &run, &step, Some(&path).filter(|p| p.exists()).map(PathBuf::as_path))?;
                self.go(&run)
            }
            Some(Fix::Variable { change }) => {
                self.change_env(vec![change])?;
                NOTHING
            }
            Some(Fix::Steps { open, .. }) if !open.is_empty() => {
                self.hands.open(&open)?;
                NOTHING
            }
            _ => Err(Error::new(Code::ToolUnrecognised, "this one needs your own hands. Follow its steps")),
        }
    }

    // ---- what only the person can do -------------------------------------------------

    pub(super) fn task_do(self: &Arc<Self>, a: &Args) -> Result<Value> {
        let t = tasks::get(&self.db, &a.s("id")?)?;
        let b = t.buttons.get(a.get::<usize>("button")?).ok_or_else(|| Error::new(Code::NeverSeen, "that button is gone"))?.clone();
        match b.does.as_str() {
            "open" => {
                self.hands.open(&b.with)?;
                NOTHING
            }
            "show" => {
                win::show_in_folder(Path::new(&b.with))?;
                NOTHING
            }
            "copy" => out(json!({ "copy": b.with })),
            "open_browser" => {
                // The browser this task is about, which need not be the default one.
                let exe = passwords::program(&self.m(), t.facts["browser"].as_str().unwrap_or(""))?;
                let _ = self.hands.run(&exe.display().to_string(), std::slice::from_ref(&b.with), None, Duration::from_secs(5));
                NOTHING
            }
            "vault_csv" => out(json!({ "go": "passwords", "browser": t.facts["browser"], "profile": t.facts["profile"] })),
            "save_task" => {
                let to = self.m().folder("downloads").map(Path::to_path_buf).unwrap_or_else(|| self.data.clone());
                let p = to.join(format!("{}.xml", slug(t.facts["task"].as_str().unwrap_or("task"))));
                exec::replace(&p, t.facts["xml"].as_str().unwrap_or("").as_bytes())?;
                win::show_in_folder(&p)?;
                out(json!({ "saved": p }))
            }
            "uninstall" => {
                let (hive, key) = (t.facts["hive"].as_str().unwrap_or(""), t.facts["key"].as_str().unwrap_or(""));
                let e = apps::entries(&self.m()).into_iter().find(|e| e.hive == hive && e.key == key && !key.is_empty()).ok_or_else(|| Error::new(Code::UninstallerMissing, "Windows has no uninstaller for it any more. Press Check again"))?;
                let line = if e.msi { format!("msiexec.exe /x {}", e.key) } else { e.uninstall.clone() };
                let mut words = win::split_args(&line).into_iter();
                let exe = words.next().ok_or_else(|| Error::new(Code::UninstallerMissing, "it has no uninstaller"))?;
                let args: Vec<String> = words.collect();
                let (me, kind, id) = (self.clone(), t.clone(), t.id.clone());
                self.start("uninstall", &t.title, &id, move |_, _| {
                    let r = me.hands.install(Path::new(&exe), &args, Duration::from_secs(3600), &|| false)?;
                    out(json!({ "code": r.code, "run": kind.run, "step": kind.step }))
                })
            }
            // First it only says what the file is. It runs after the person looked at that and said yes.
            "attach" => {
                let file: PathBuf = a.get("path")?;
                let s = install::describe(&file, t.facts["version"].as_str().unwrap_or(""))?;
                if a.opt::<String>("hash")?.as_deref() != Some(&s.hash) {
                    return out(json!({ "file": file, "saved": s }));
                }
                let (run, step) = (t.run.clone(), t.step.clone());
                self.start("install", &t.title, &t.id, move |e, _| {
                    let (exe, args) = install::silent_args(install::InstallerKind::Other, &file, None).unwrap_or((file.clone(), vec![]));
                    let (exe, args) = if s.kind == install::InstallerKind::Msi { (win::system_folder().join("msiexec.exe"), vec!["/i".into(), file.display().to_string()]) } else { (exe, args) };
                    let r = e.hands.install(&exe, &args, Duration::from_secs(3600), &|| false)?;
                    out(json!({ "code": r.code, "run": run, "step": step }))
                })
            }
            x => Err(Error::new(Code::Unknown, format!("Iterum does not know how to “{x}”"))),
        }
    }
}
