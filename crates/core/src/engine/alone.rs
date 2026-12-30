//! What Iterum does by itself between whole backups: it follows changes, practises restores and
//! tells somebody's phone when something is wrong.

use super::*;
use crate::alerts::{self, Channel, Hidden};
use crate::backup::{self, Touched};
use crate::drill::{self, Drill};
use crate::live::Live;
use crate::storage::Place;
use crate::watch::{self, Moment, Schedule};
use iterum_format::Snapshot;

const DAY: i64 = 86_400;

/// The watcher, and what each place has not got yet.
#[derive(Default)]
pub(super) struct Alone {
    live: Option<Live>,
    pending: HashMap<String, Touched>,
    tried: HashMap<String, Instant>,
}

/// Other versions of a file on this PC, from every place that is open.
#[derive(Serialize)]
struct OfFile {
    place: String,
    place_name: String,
    location: String,
    path: String,
    versions: Vec<look::Earlier>,
}

impl Engine {
    pub(super) fn alone(self: &Arc<Self>, cmd: &str, a: &Args) -> Option<Result<Value>> {
        Some((|| match cmd {
            // ---- practising a restore
            "drill" => self.drill(&a.s("place")?, false),
            "drills" => {
                let all = self.drills()?;
                out(match a.opt::<String>("place")? {
                    Some(p) => json!(all.get(&p).cloned().unwrap_or_default()),
                    None => json!(all),
                })
            }
            // ---- earlier versions of one file
            "versions_of" => self.versions_of(&a.get::<PathBuf>("path")?),
            // ---- phone
            "alerts" => out(alerts::list(&self.db)?),
            "alert_save" => {
                let c: Channel = a.get("channel")?;
                out(alerts::save(&self.db, c, a.opt::<Hidden>("hidden")?)?)
            }
            "alert_remove" => {
                alerts::remove(&self.db, &a.s("id")?)?;
                NOTHING
            }
            "alert_topic" => out(alerts::new_topic()),
            "alert_chats" => out(alerts::chats(&a.or::<String>("server")?, &a.s("token")?)?.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>()),
            // The topic is needed on the phone as well, so it can be shown again. Tokens and passwords never are.
            "alert_topic_of" => {
                let c = self.channel(&a.s("id")?)?;
                if c.kind != "ntfy" {
                    return Err(Error::new(Code::PolicyBlocked, "only a topic is shown again"));
                }
                out(alerts::hidden(&self.db, &c.id)?.main)
            }
            "alert_test" => {
                let mut c = self.channel(&a.s("id")?)?;
                let pc = own::get(&self.db)?.alerts.pc;
                let m = alerts::Message { title: format!("{}: this is a test", if pc.trim().is_empty() { "Your PC" } else { pc.trim() }), text: "Iterum can reach you here.".into(), urgent: false };
                let r = alerts::hidden(&self.db, &c.id).and_then(|h| alerts::send(&c, &h, &m));
                self.sent(&mut c, &r)?;
                r.map(|()| Value::Null)
            }
            _ => Err(Error::new(Code::NeverSeen, NOT_HERE)),
        })())
        .filter(|r| r.as_ref().err().is_none_or(|e| e.message != NOT_HERE))
    }

    // ---- practising a restore --------------------------------------------------------

    pub(super) fn drills(&self) -> Result<BTreeMap<String, Vec<Drill>>> {
        Ok(self.db.get("drills")?.unwrap_or_default())
    }
    fn mine(&self, s: &Snapshot) -> bool {
        let m = self.m();
        s.computer == m.computer && s.user == m.user && !s.roots.is_empty()
    }
    pub(super) fn drill(self: &Arc<Self>, id: &str, quiet: bool) -> Result<Value> {
        let p = storage::get(&self.db, id)?;
        // Opened anew, so that nothing which is still in memory can help.
        let key = self.repo(id)?.key().clone();
        self.begin("drill", &format!("Practising a restore from {}", p.name), id, quiet, move |e, r| {
            e.recorded("drill", &p.name, r, |_| {
                let _awake = win::Awake::new();
                let m = e.look_again();
                let store = storage::open_store(&e.db, &m, &p)?;
                let keep = |mut d: Drill| {
                    d.place = p.id.clone();
                    let mut all = e.drills()?;
                    let l = all.entry(p.id.clone()).or_default();
                    l.push(d.clone());
                    let n = l.len().saturating_sub(12);
                    l.drain(..n);
                    e.db.set("drills", &all)?;
                    out(d)
                };
                let (repo, mut all) = match Repo::open_with_key(store, key).and_then(|r| { let s = r.snapshots()?; Ok((r, s)) }) {
                    Err(x) if drill::is_damage(&x) => return keep(Drill { time: now(), bad: vec![drill::Bad { path: p.name.clone(), why: x.message }], ..Default::default() }),
                    x => x?,
                };
                all.sort_by_key(|s| s.time);
                let s = all.iter().rfind(|s| e.mine(s)).or_else(|| all.iter().rfind(|s| !s.roots.is_empty())).ok_or_else(|| Error::new(Code::NeverSeen, "there is no backup in this place yet"))?;
                keep(drill::run(&repo, &e.db, &m, &e.data, s, &r.ctl, &|done, total, now| e.progress(r, json!({ "stage": "drill", "done": done, "total": total, "now": now })))?)
            })
        })
    }
    /// One place, when it is its turn and nobody is at work.
    fn run_drills(self: &Arc<Self>, n: &Moment) -> Result<()> {
        let days = own::get(&self.db)?.backup.drill_days;
        if days == 0 || self.is_busy() || n.on_battery || n.idle < 300 {
            return Ok(());
        }
        let (all, mut tried) = (self.drills()?, self.db.get::<BTreeMap<String, i64>>("drill_tried")?.unwrap_or_default());
        for p in storage::list(&self.db)? {
            let last = all.get(&p.id).and_then(|l| l.last()).map_or(0, |d| d.time);
            let turn = p.last_backup > 0 && n.time - last >= days * DAY && n.time - tried.get(&p.id).copied().unwrap_or(0) >= DAY;
            if turn && n.reachable.contains(&p.id) && !(p.at.is_online() && n.metered) && (p.remembered || self.repos.lock().unwrap().contains_key(&p.id)) {
                tried.insert(p.id.clone(), n.time);
                self.db.set("drill_tried", &tried)?;
                return self.drill(&p.id, true).map(|_| ());
            }
        }
        Ok(())
    }

    // ---- soon after a change ---------------------------------------------------------

    /// The folders whose changes matter: what somebody made. Programs change their own all day long.
    fn followed(&self, m: &Machine, seen: &Seen, c: &crate::save::Choices) -> Vec<backup::JobRoot> {
        let own: HashSet<&str> = seen.scan.items.iter().filter(|i| i.selected && matches!(i.kind, Kind::Folder | Kind::File | Kind::Project | Kind::Saves)).flat_map(|i| &i.parts).map(|p| p.location.as_str()).collect();
        // A folder that is listened to can't be unplugged safely, so drives that leave are left alone.
        let stays = |p: &Path| m.drive_of(p).is_some_and(|d| !matches!(d.volume.kind.as_str(), "removable" | "network" | "optical"));
        crate::save::preview(m, &seen.scan, c).0.into_iter().filter(|r| own.contains(r.location.as_str()) && stays(&r.path)).collect()
    }
    fn run_changes(self: &Arc<Self>, n: &Moment) -> Result<()> {
        let on: Vec<Schedule> = own::get(&self.db)?.schedules.into_iter().filter(|s| s.on && s.paused.is_empty() && s.when == "change").collect();
        let seen = self.seen.read().unwrap().clone();
        let (Some(seen), false) = (seen, on.is_empty()) else {
            *self.follow.lock().unwrap() = Alone::default();
            return Ok(());
        };
        let m = self.m();
        let roots: Vec<PathBuf> = self.followed(&m, &seen, &self.choices(&Args(json!({})), &seen)?).into_iter().map(|r| r.path).collect();
        let start = {
            let mut g = self.follow.lock().unwrap();
            if g.live.as_ref().is_none_or(|l| l.roots != roots) {
                let mut skip = vec![self.data.clone()];
                skip.extend(storage::list(&self.db)?.iter().filter_map(|p| storage::locate(&m, p)));
                g.live = Some(Live::start(roots, skip)?);
                // Nobody listened until now.
                g.pending = on.iter().map(|s| (s.place.clone(), Touched::everything())).collect();
            }
            let pause = |s: &Schedule| Duration::from_secs(s.after_minutes * 60);
            let least = on.iter().map(pause).min().unwrap_or_default();
            if g.live.as_ref().is_some_and(|l| l.is_ready(least)) {
                let t = g.live.as_ref().map(Live::take).unwrap_or_default();
                for s in &on {
                    g.pending.entry(s.place.clone()).or_default().join(t.clone());
                }
            }
            if self.is_busy() {
                return Ok(());
            }
            let s = on.iter().find(|s| g.pending.get(&s.place).is_some_and(|t| !t.is_empty()) && g.tried.get(&s.place).is_none_or(|t| t.elapsed() >= pause(s)) && watch::hindered(s, n).is_none());
            s.map(|s| {
                g.tried.insert(s.place.clone(), Instant::now());
                (s.place.clone(), g.pending.remove(&s.place).unwrap_or_default())
            })
        };
        let Some((id, touched)) = start else { return Ok(()) };
        let name = storage::get(&self.db, &id)?.name;
        let about = id.clone();
        self.begin("quick", &format!("Saving changes to {name}"), &about, true, move |e, r| {
            let x = e.quick(&id, &touched, r);
            let again = match &x {
                Ok((_, later)) => {
                    let mut t = Touched::default();
                    later.iter().for_each(|p| t.add(p, false));
                    t
                }
                Err(_) => touched,
            };
            if !again.is_empty() {
                e.follow.lock().unwrap().pending.entry(id.clone()).or_default().join(again);
            }
            x.map(|x| x.0)
        })
        .map(|_| ())
    }
    fn quick(self: &Arc<Self>, id: &str, touched: &Touched, r: &Running) -> Result<(Value, Vec<PathBuf>)> {
        let nothing = |why: &str| Ok((json!({ "saved": false, "why": why }), vec![]));
        let repo = self.repo(id)?;
        let mut p = storage::get(&self.db, id)?;
        if !self.damaged(id)?.is_empty() {
            return nothing("Part of this place is damaged. A whole backup comes first.");
        }
        self.fresh(&mut p, &repo)?;
        let mut all = repo.snapshots()?;
        all.sort_by_key(|s| s.time);
        let (Some(last), Ok(seen)) = (all.iter().rfind(|s| self.mine(s)), self.seen(&Args(json!({})))) else { return nothing("There is no whole backup yet.") };
        let m = self.m();
        let roots = self.followed(&m, &seen, &self.choices(&Args(json!({})), &seen)?);
        let vault = if self.vault.exists() && !self.vault.is_saved(&self.db) { self.vault.sealed()? } else { None };
        let q = backup::quick(&repo, &m, last, &roots, touched, vault.as_deref(), &r.ctl, &|t| self.progress(r, json!({ "stage": "copy", "now": t.now, "files": t.files })))?;
        let mut done = self.quick_times()?;
        done.insert(id.into(), now());
        self.db.set("quick", &done)?;
        let Some(s) = q.snapshot else { return Ok((json!({ "saved": false, "changed": 0 }), q.later)) };
        if let Some(v) = &vault {
            self.vault.mark_saved(&self.db, v)?;
        }
        self.fresh(&mut p, &repo)?;
        let v = self.check(&mut p, &repo, super::keep::How::New, r)?;
        // Against the one just before, and against yesterday: something slow only shows over a day.
        let slow = all.iter().rfind(|o| self.mine(o) && s.time - o.time >= DAY && o.id != last.id).cloned();
        let alarm = self.watch_over(&repo, &p, &s, None).or_else(|| slow.and_then(|o| self.watch_over(&repo, &p, &s, Some(o))));
        if !p.add_only && alarm.is_none() && self.alarm()?.is_none() {
            self.tidy(&p, &repo)?;
        }
        Ok((json!({ "saved": true, "place": id, "snapshot": s.hex(), "changed": q.changed, "added": s.stats.added, "good": v.is_good(), "much_changed": alarm.is_some() }), q.later))
    }
    /// Quick backups pile up. The ones that others stand in for leave through the trash, like all others.
    fn tidy(&self, p: &Place, repo: &Arc<Repo>) -> Result<()> {
        for s in repo.quick_beyond(win::ahead_of_utc())? {
            repo.trash(&s.hex())?;
        }
        let mut done = self.db.get::<BTreeMap<String, i64>>("tidied")?.unwrap_or_default();
        if now() - *done.entry(p.id.clone()).or_insert_with(now) >= 7 * DAY {
            done.insert(p.id.clone(), now());
            let g = repo.write_lock(&self.who())?;
            repo.cleanup(&g, 7 * DAY)?;
            drop(g);
            let mut p = storage::get(&self.db, &p.id)?;
            p.seen.clear();
            self.fresh(&mut p, repo)?;
        }
        self.db.set("tidied", &done)
    }
    /// Place → when changes were last looked for and, if there were any, saved.
    pub(super) fn quick_times(&self) -> Result<BTreeMap<String, i64>> {
        Ok(self.db.get("quick")?.unwrap_or_default())
    }

    // ---- earlier versions of one file ------------------------------------------------

    fn versions_of(&self, file: &Path) -> Result<Value> {
        let (mut found, mut closed) = (vec![], vec![]);
        for p in storage::list(&self.db)? {
            let Ok(repo) = self.repo(&p.id) else {
                closed.push(json!({ "id": p.id, "name": p.name }));
                continue;
            };
            let mut all = repo.snapshots()?;
            all.sort_by_key(|s| std::cmp::Reverse(s.time));
            // The newest backup that knows this folder says what it is called in there.
            let at = all.iter().filter(|s| self.mine(s)).find_map(|s| {
                let r = s.roots.iter().filter(|r| crate::machine::starts_with(file, Path::new(&r.original))).max_by_key(|r| r.original.len())?;
                let rel = if r.single { String::new() } else { crate::machine::below(file, Path::new(&r.original)).to_string_lossy().replace('\\', "/") };
                Some((r.location.clone(), rel))
            });
            if let Some((location, path)) = at {
                let versions = look::versions(&repo, &location, &path)?;
                if !versions.is_empty() {
                    found.push(OfFile { place: p.id.clone(), place_name: p.name.clone(), location, path, versions });
                }
            }
        }
        let now_ = std::fs::metadata(win::verbatim(file)).ok().filter(|m| m.is_file()).map(|m| json!({ "size": m.len(), "modified": m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| t.as_secs()) }));
        out(json!({ "path": file, "now": now_, "found": found, "closed": closed }))
    }

    // ---- phone -----------------------------------------------------------------------

    fn channel(&self, id: &str) -> Result<Channel> {
        alerts::list(&self.db)?.into_iter().find(|c| c.id == id).ok_or_else(|| Error::new(Code::NeverSeen, "that is not on the list any more"))
    }
    fn sent(&self, c: &mut Channel, r: &Result<()>) -> Result<()> {
        c.last_try = now();
        match r {
            Ok(()) => (c.last_good, c.last_error) = (now(), String::new()),
            Err(e) => c.last_error = e.message.clone(),
        }
        alerts::save(&self.db, c.clone(), None).map(|_| ())
    }
    pub(super) fn last_good_backup(&self) -> Result<i64> {
        let whole = storage::list(&self.db)?.iter().map(|p| p.last_backup).max().unwrap_or(0);
        Ok(self.quick_times()?.into_values().max().unwrap_or(0).max(whole))
    }
    fn write_to_phones(&self) -> Result<()> {
        let all: Vec<Channel> = alerts::list(&self.db)?.into_iter().filter(|c| c.on).collect();
        if all.is_empty() {
            return Ok(());
        }
        let s = own::get(&self.db)?;
        let last = self.last_good_backup()?;
        let mut wrong: Vec<(String, String)> = self.warnings()?.into_iter().filter(|w| w.bad && matches!(w.id.as_str(), "much" | "damaged" | "drill" | "disk")).map(|w| (w.id, w.brief)).collect();
        // Once can be bad luck. An error that stays for a day is not.
        if s.schedules.iter().any(|x| x.on && !x.last_error.is_empty() && now() - x.last_good >= DAY) {
            wrong.push(("schedule".into(), "A scheduled backup does not work.".into()));
        }
        let st = alerts::State { now: now(), last, quiet_days: s.alerts.quiet_days, weekly: s.alerts.weekly, pc: s.alerts.pc, wrong };
        let mut told: BTreeMap<String, BTreeMap<String, i64>> = self.db.get("alerts_told")?.unwrap_or_default();
        for mut c in all {
            // After a failure it waits ten minutes, so that a line that is down is not asked all day.
            if !c.last_error.is_empty() && now() - c.last_try < 600 {
                continue;
            }
            if c.kind == "ping" {
                if last > c.last_good.max(c.added) {
                    let r = alerts::hidden(&self.db, &c.id).and_then(|h| alerts::send(&c, &h, &Default::default()));
                    self.sent(&mut c, &r)?;
                }
                continue;
            }
            for (m, then) in alerts::due(&st, c.added, told.get(&c.id).unwrap_or(&BTreeMap::new())) {
                if !m.title.is_empty() {
                    let r = alerts::hidden(&self.db, &c.id).and_then(|h| alerts::send(&c, &h, &m));
                    self.sent(&mut c, &r)?;
                    if r.is_err() {
                        break;
                    }
                }
                told.insert(c.id.clone(), then);
                self.db.set("alerts_told", &told)?;
            }
        }
        Ok(())
    }

    /// Each of these is worth a try, whatever became of the others.
    pub fn by_itself(self: &Arc<Self>, n: &Moment) {
        let all: [(&str, Result<()>); 3] = [("changes", self.run_changes(n)), ("drill", self.run_drills(n)), ("alerts", self.write_to_phones())];
        for (what, r) in all {
            if let Err(e) = r
                && !e.code.is_temporary()
            {
                self.db.note(what, &e.message, false);
            }
        }
    }
}
const NOT_HERE: &str = "not one of these";
