//! Variables and PATH, tasks, quarantine, Iterum's own settings, recipes and sharing a setup.

use super::*;
use crate::env::{self, Before, Change};
use crate::quarantine::Quarantine;
use crate::recipes::{self, Recipe};
use crate::save::Manifest;
use crate::{admin, habits, places, share};

/// A change to a variable that can be taken back.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Changed {
    id: String,
    time: i64,
    change: Change,
    before: Before,
    #[serde(default)]
    undone: bool,
}

impl Engine {
    pub(super) fn around(self: &Arc<Self>, cmd: &str, a: &Args) -> Option<Result<Value>> {
        let r = (|| match cmd {
            // ---- variables
            "environment" => {
                let m = self.look_again();
                let seen = self.seen.read().unwrap().clone();
                let e = env::read(&m, seen.as_ref().map(|s| s.scan.items.as_slice()).unwrap_or(&[]));
                out(json!({ "environment": e, "changes": self.changes()? }))
            }
            "environment_change" => {
                self.change_env(a.get::<Vec<Change>>("changes")?)?;
                NOTHING
            }
            "environment_undo" => {
                let id = a.s("id")?;
                let m = self.look_again();
                let mut all = self.changes()?;
                let c = all.iter_mut().find(|c| c.id == id && !c.undone).ok_or_else(|| Error::new(Code::NeverSeen, "that change is taken back already"))?;
                if c.change.needs_admin() {
                    let r = self.hands.admin(&admin::Op::VariableBack { change: c.change.clone(), before: c.before.clone() });
                    self.hands.let_go();
                    r?;
                } else {
                    env::revert(&m, &c.change, &c.before)?;
                }
                c.undone = true;
                self.db.set("env_changes", &all)?;
                NOTHING
            }
            "what_runs" => {
                let name = a.s("name")?;
                out(env::resolve(&self.m(), name.trim()))
            }
            // ---- tasks
            "tasks" => out(tasks::list(&self.db)?),
            "task_set" => out(tasks::set(&self.db, &a.s("id")?, &a.s("state")?, a.opt("later")?)?),
            "task_add" => {
                let t = tasks::Task { created: now(), ..tasks::own(&format!("own:{}", storage::new_id()), &a.s("title")?, "You wrote this down yourself.", &[], "Nothing happens by itself.") };
                tasks::put(&self.db, &t)?;
                out(t)
            }
            "task_do" => self.task_do(a),
            // ---- quarantine
            "quarantine" => {
                let m = self.m();
                out(self.held(&m).list()?)
            }
            "quarantine_back" => {
                self.idle()?;
                let m = self.look_again();
                out(self.held(&m).put_back(&a.s("id")?)?)
            }
            "quarantine_delete" => {
                self.idle()?;
                let m = self.look_again();
                out(self.held(&m).delete_for_good(&a.get::<Vec<String>>("ids")?)?)
            }
            // ---- Iterum's own settings
            "own_export" => {
                let p: PathBuf = a.get("to")?;
                exec::replace(&p, &serde_json::to_vec_pretty(&own::export(&self.db)?)?)?;
                NOTHING
            }
            "own_offer" => out(own::offer(&self.db, &file(a)?)?),
            "own_take" => {
                let o = own::bring_in(&self.db, &file(a)?, &a.get::<Vec<String>>("groups")?)?;
                self.take_settings()?;
                out(o)
            }
            "own_undo" => {
                own::undo(&self.db)?;
                self.repos.lock().unwrap().clear();
                self.take_settings()?;
                NOTHING
            }
            "own_can_undo" => out(self.db.get::<Value>("settings-before")?.is_some()),
            // ---- recipes
            "recipes" => {
                let text = |r: &Recipe| Ok(json!({ "recipe": r, "yaml": recipes::to_yaml(r)? }));
                let own_: Vec<Value> = own::own_recipes(&self.db)?.iter().map(text).collect::<Result<_>>()?;
                let wait: Vec<Value> = self.db.get::<Vec<Recipe>>("recipes-waiting")?.unwrap_or_default().iter().filter_map(|r| text(r).ok()).collect();
                out(json!({ "own": own_, "waiting": wait, "built_in": recipes::BUILT_IN.len() }))
            }
            // Says whether it is allowed and what it would take along here, without keeping it.
            "recipe_try" => {
                let all = recipes::parse(&a.s("yaml")?)?;
                let m = self.m();
                let r = all.first().ok_or_else(|| Error::new(Code::FormatUnsupported, "write a recipe first"))?;
                let parts = recipes::parts(&m, r);
                out(json!({ "recipe": r, "parts": parts.iter().map(|p| { let s = scan::some(&p.path, &p.include, &p.exclude); json!({ "path": p.path, "files": s.files, "bytes": s.bytes }) }).collect::<Vec<_>>() }))
            }
            "recipe_read" => {
                let p: PathBuf = a.get("path")?;
                if std::fs::metadata(&p)?.len() > 256 << 10 {
                    return Err(Error::new(Code::FormatUnsupported, "that file is too large to be a recipe"));
                }
                out(String::from_utf8(std::fs::read(&p)?).map_err(|_| Error::new(Code::FormatUnsupported, "that file is no text"))?)
            }
            "recipe_keep" => out(own::keep_recipe(&self.db, &a.s("yaml")?)?),
            "recipe_remove" => {
                let id = a.s("id")?;
                for k in ["recipes", "recipes-waiting"] {
                    let l: Vec<Recipe> = self.db.get::<Vec<Recipe>>(k)?.unwrap_or_default().into_iter().filter(|r| r.id != id).collect();
                    self.db.set(k, &l)?;
                }
                NOTHING
            }
            // ---- where does this app keep its settings?
            "habits" => out(json!({ "on": self.db.get::<habits::Start>("habits")?.map(|s| json!({ "name": s.name, "since": s.since / 1000 })), "found": self.db.get::<Value>("habits-found")? })),
            "habits_begin" => {
                let name = a.s("name")?;
                self.start("habits_begin", "Noting what changes all the time", &name.clone(), move |e, r| {
                    let s = habits::begin(&e.look_again(), &e.data, &name, &r.ctl)?;
                    e.db.unset("habits-found")?;
                    e.db.set("habits", &s)?;
                    NOTHING
                })
            }
            "habits_end" => {
                let s: habits::Start = self.db.get("habits")?.ok_or_else(|| Error::new(Code::NeverSeen, "Iterum is not watching anything"))?;
                self.start("habits_end", "Looking at what changed", &s.name.clone(), move |e, r| {
                    let l = habits::end(&e.look_again(), &e.data, &s, &r.ctl)?;
                    e.db.set("habits-found", &json!({ "name": s.name, "changes": l }))?;
                    e.db.unset("habits")?;
                    out(json!({ "changes": l.len() }))
                })
            }
            "habits_stop" => {
                self.db.unset("habits")?;
                self.db.unset("habits-found")?;
                NOTHING
            }
            "habits_keep" => {
                let r = habits::recipe(&a.s("name")?, &a.get::<Vec<habits::Change>>("changes")?)?;
                own::keep_recipe(&self.db, &recipes::to_yaml(&r)?)?;
                self.db.unset("habits-found")?;
                out(r)
            }
            // ---- where things go
            "folders" => {
                let m = self.look_again();
                out(json!({ "folders": m.folders, "volumes": m.volumes }))
            }
            // What a path with a role in it, such as `{largest data drive}\Projects`, means here.
            "fill" => {
                let p = places::fill(&self.m(), &a.s("path")?)?;
                out(json!({ "path": p, "exists": p.exists() }))
            }
            // ---- a setup for somebody else
            "share_draft" => {
                let man = self.setup_source(a)?;
                let s = own::get(&self.db)?;
                let urls: Vec<String> = share::draft(&man, &[], &every_repository(&man)).repositories;
                let public = if s.looking.online == Some(false) { HashSet::new() } else { self.public(&urls) };
                let mut d = share::draft(&man, &s.templates, &public);
                if let Some(without) = a.opt::<HashSet<String>>("without")? {
                    d.apps.retain(|x| !without.contains(&x.id));
                    d.tools.retain(|x| !without.contains(&x.id));
                }
                if let Some(n) = a.opt::<String>("name")? {
                    d.name = n;
                }
                let text = share::to_text(&d)?;
                out(json!({ "setup": d, "text": text, "findings": share::findings(&self.m(), &man, &text), "private": urls.iter().filter(|u| !public.contains(*u)).count() }))
            }
            "share_look" => {
                let text = a.s("text")?;
                share::parse(&text)?;
                out(share::findings(&self.m(), &self.setup_source(a)?, &text))
            }
            "share_save" => {
                let (text, to) = (a.s("text")?, a.get::<PathBuf>("to")?);
                let t = share::finish(&self.m(), &self.setup_source(a)?, &text, &a.or::<HashSet<String>>("allowed")?)?;
                let t = if a.or("winget")? { share::winget_configuration(&share::parse(&t)?) } else { t };
                exec::replace(&to, t.as_bytes())?;
                NOTHING
            }
            _ => Err(Error::new(Code::Unknown, "\0")),
        })();
        Some(r).filter(|r| !r.as_ref().is_err_and(|e| e.message == "\0"))
    }

    fn held<'a>(&'a self, m: &'a Machine) -> Quarantine<'a> {
        Quarantine { db: &self.db, m, data: &self.data }
    }
    fn changes(&self) -> Result<Vec<Changed>> {
        Ok(self.db.get("env_changes")?.unwrap_or_default())
    }
    pub(super) fn change_env(&self, list: Vec<Change>) -> Result<()> {
        let m = self.look_again();
        let mut all = self.changes()?;
        let r = list.into_iter().try_for_each(|c| {
            // Written down first. A change that then fails is one more that can be taken back.
            all.push(Changed { id: storage::new_id(), time: now(), before: env::before(&m, &c)?, change: c.clone(), undone: false });
            self.db.set("env_changes", &all)?;
            if c.needs_admin() { self.hands.admin(&admin::Op::Variable { change: c }).map(|_| ()) } else { env::apply(&m, &c).map(|_| ()) }
        });
        self.hands.let_go();
        r
    }

    fn setup_source(&self, a: &Args) -> Result<Manifest> {
        let s = self.seen(a)?;
        let m = &s.machine;
        Ok(Manifest { computer: m.computer.clone(), user: m.user.clone(), items: s.scan.items.clone(), ..Default::default() })
    }
    /// Repositories that open without a sign-in. Only their own host is asked.
    fn public(&self, urls: &[String]) -> HashSet<String> {
        use rayon::prelude::*;
        urls.par_iter().filter(|u| self.hands.get(u).is_ok()).cloned().collect()
    }
}
fn every_repository(m: &Manifest) -> HashSet<String> {
    let all: Vec<&str> = m.items.iter().filter_map(|i| i.facts["repository"]["remotes"][0][1].as_str()).collect();
    all.iter().filter_map(|u| share::public_repository(u)).collect()
}
fn file(a: &Args) -> Result<Value> {
    let p: PathBuf = a.get("path")?;
    if std::fs::metadata(&p)?.len() > 16 << 20 {
        return Err(Error::new(Code::FormatUnsupported, "this is not a settings file of Iterum"));
    }
    serde_json::from_slice(&std::fs::read(&p)?).map_err(|_| Error::new(Code::FormatUnsupported, "this is not a settings file of Iterum"))
}
