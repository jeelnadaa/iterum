//! Iterum's own settings: kept on this PC, saved with every backup, and taken over from an old one
//! group by group. Passphrases, keys and storage passwords are never part of them.

use crate::backup::Exclude;
use crate::db::Db;
use crate::items::DriveChoice;
use crate::places::Template;
use crate::plan::Request;
use crate::recipes::{self, Recipe};
use crate::storage::{self, Place, Where};
use crate::watch::Schedule;
use iterum_format::repo::Keep;
use iterum_format::{Code, Error, Result, now};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

pub const SCHEMA: u32 = 1;

macro_rules! group {
    ($n:ident { $($(#[$d:meta])* $f:ident : $t:ty = $v:expr),* $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $n { $($(#[$d])* pub $f: $t),* }
        impl Default for $n { fn default() -> Self { Self { $($f: $v),* } } }
    };
}
group!(Look {
    /// `auto`, `full` or `minimal`.
    mode: String = "auto".into(),
    /// `auto`, `day` or `night`.
    theme: String = "auto".into(),
    calm: bool = false,
    sound: bool = true,
    detailed: bool = false,
    tips: bool = true,
    text: u32 = 100,
    welcomed: bool = false,
});
group!(Backup {
    names: Vec<String> = vec![],
    folders: Vec<PathBuf> = vec![],
    rebuildable: bool = true,
    larger_than: u64 = 0,
    download_cloud: bool = false,
    /// Items whose installer comes along: `none`, `hard` (not easy to get again) or `all`.
    installers: String = "hard".into(),
    with_settings: bool = true,
    /// How often a restore is practised by itself. 0 is never.
    drill_days: i64 = 30,
    /// Kinds that join the next backup without asking.
    include_new: Vec<String> = vec![],
    keep: Keep2 = Keep2::default(),
});
group!(Keep2 { last: usize = 3, daily: usize = 7, weekly: usize = 4, monthly: usize = 12 });
impl From<Keep2> for Keep {
    fn from(k: Keep2) -> Self {
        Keep { last: k.last, daily: k.daily, weekly: k.weekly, monthly: k.monthly }
    }
}
group!(Looking {
    use_history: bool = true,
    /// Unset until the person was asked once.
    online: Option<bool> = None,
    private: Vec<PathBuf> = vec![],
});
group!(VaultRules { lock_minutes: u64 = 5, clear_seconds: u64 = 30 });
group!(Updates {
    /// `auto`, `ask`, `tell` or `off`.
    mode: String = "auto".into(),
    /// `stable` or `preview`.
    channel: String = "stable".into(),
    metered: bool = false,
    skip: String = String::new(),
});
group!(Warn {
    /// 0 is never.
    limit_days: i64 = 30,
    notify: bool = true,
    off: Vec<String> = vec![],
});

group!(Alerts {
    /// Tell a phone when nothing was backed up for so long. 0 is never.
    quiet_days: i64 = 3,
    /// A word every week that all is well, so that silence means something.
    weekly: bool = false,
    /// What this PC is called in the messages.
    pc: String = String::new(),
});

/// What to restore, without where a backup is.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub request: Request,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    pub look: Look,
    pub backup: Backup,
    pub looking: Looking,
    pub drives: Vec<DriveChoice>,
    pub vault: VaultRules,
    pub updates: Updates,
    pub warnings: Warn,
    pub alerts: Alerts,
    pub schedules: Vec<Schedule>,
    pub templates: Vec<Template>,
    pub profiles: Vec<Profile>,
    /// Item → kept or left out.
    pub choices: HashMap<String, bool>,
    /// Things a newer Iterum wrote. They stay as they are.
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}
impl Settings {
    pub fn exclude(&self) -> Exclude {
        Exclude { names: self.backup.names.clone(), paths: self.backup.folders.clone(), rebuildable: self.backup.rebuildable, larger_than: self.backup.larger_than }
    }
}

pub fn get(db: &Db) -> Result<Settings> {
    Ok(db.get("settings")?.unwrap_or(Settings { schema: SCHEMA, ..Default::default() }))
}
pub fn put(db: &Db, s: &Settings) -> Result<()> {
    db.set("settings", &Settings { schema: SCHEMA, ..s.clone() })
}
/// Changes single values: `{"look": {"sound": false}}`.
pub fn change(db: &Db, with: &Value) -> Result<Settings> {
    fn into(a: &mut Value, b: &Value) {
        match (a, b) {
            (Value::Object(a), Value::Object(b)) => {
                for (k, v) in b {
                    into(a.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
            (a, b) => *a = b.clone(),
        }
    }
    let mut v = serde_json::to_value(get(db)?)?;
    into(&mut v, with);
    let s: Settings = serde_json::from_value(v).map_err(|e| Error::new(Code::FormatUnsupported, format!("that setting does not take this value: {e}")))?;
    check(&s)?;
    put(db, &s)?;
    Ok(s)
}
fn check(s: &Settings) -> Result<()> {
    let one_of = |v: &str, a: &[&str]| a.contains(&v);
    let ok = one_of(&s.look.mode, &["auto", "full", "minimal"])
        && one_of(&s.look.theme, &["auto", "day", "night"])
        && one_of(&s.updates.mode, &["auto", "ask", "tell", "off"])
        && one_of(&s.updates.channel, &["stable", "preview"])
        && one_of(&s.backup.installers, &["none", "hard", "all"])
        && (0..=3650).contains(&s.warnings.limit_days)
        && s.vault.lock_minutes <= 240
        && (5..=600).contains(&s.vault.clear_seconds)
        && (80..=200).contains(&s.look.text)
        && s.backup.keep.last > 0
        && (0..=365).contains(&s.backup.drill_days)
        && (0..=365).contains(&s.alerts.quiet_days)
        && s.alerts.pc.chars().count() <= 60;
    if ok { Ok(()) } else { Err(Error::new(Code::FormatUnsupported, "that value is outside of what this setting can be")) }
}

pub fn own_recipes(db: &Db) -> Result<Vec<Recipe>> {
    Ok(db.get("recipes")?.unwrap_or_default())
}

// ---- taking settings along -------------------------------------------------------------

const GROUPS: [(&str, &str); 13] = [
    ("alerts", "When your phone is told"),
    ("look", "Look and sound"),
    ("backup", "What backups leave out and keep"),
    ("looking", "How Iterum looks around"),
    ("drives", "Drive choices"),
    ("vault", "Vault locking"),
    ("updates", "Updates"),
    ("warnings", "Warnings"),
    ("schedules", "Schedules"),
    ("templates", "Places for restores"),
    ("profiles", "Restore profiles"),
    ("places", "Backup places"),
    ("recipes", "Your recipes"),
];

/// Everything that may travel, as one readable file.
pub fn export(db: &Db) -> Result<Value> {
    let mut o = serde_json::to_value(get(db)?)?;
    let v = o.as_object_mut().expect("settings are an object");
    v.remove("choices"); // Names of things on this PC belong to its scan, not to its settings.
    let places: Vec<Place> = storage::list(db)?
        .into_iter()
        .map(|mut p| {
            if let Where::S3(b) = &mut p.at {
                b.key_id.clear();
                b.endpoint = crate::projects::clean_url(&b.endpoint);
            }
            if let Where::Dav(f) = &mut p.at {
                f.user.clear();
                f.url = crate::projects::clean_url(&f.url);
            }
            Place { remembered: false, imported: true, seen: vec![], last_backup: 0, last_verified: 0, last_good: false, ..p }
        })
        .collect();
    v.insert("places".into(), serde_json::to_value(places)?);
    v.insert("recipes".into(), serde_json::to_value(own_recipes(db)?)?);
    Ok(json!({ "iterum_settings": SCHEMA, "made_with": env!("CARGO_PKG_VERSION"), "time": now(), "settings": o }))
}

/// One group of settings: how it is here, and how it was.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub title: String,
    pub same: bool,
    pub here: Value,
    pub theirs: Value,
    /// What happens to it besides being copied.
    pub note: String,
    /// It cannot be read, and is left alone.
    pub broken: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub groups: Vec<Group>,
    /// Written by a newer Iterum. Kept for export, never guessed at.
    pub unknown: Vec<String>,
    pub made_with: String,
}

fn body(file: &Value) -> Result<&Map<String, Value>> {
    let schema = file["iterum_settings"].as_u64().ok_or_else(|| Error::new(Code::FormatUnsupported, "this file holds no Iterum settings"))?;
    if schema > SCHEMA as u64 + 100 {
        return Err(Error::new(Code::FormatUnsupported, "these settings were written by a much newer Iterum. Update first"));
    }
    file["settings"].as_object().ok_or_else(|| Error::new(Code::FormatUnsupported, "this file holds no Iterum settings"))
}
/// Reads a group the way Iterum would use it, so broken ones are noticed before anything changes.
fn read(id: &str, v: &Value) -> Result<Value> {
    if id == "places" {
        let p: Vec<Place> = serde_json::from_value(v.clone())?;
        let safe = p.into_iter().map(|p| Place { imported: true, remembered: false, ..p }).collect::<Vec<_>>();
        return Ok(serde_json::to_value(safe)?);
    }
    if id == "recipes" {
        let r: Vec<Recipe> = serde_json::from_value(v.clone())?;
        for x in &r {
            x.check()?;
        }
        return Ok(serde_json::to_value(r)?);
    }
    let mut one = Map::new();
    one.insert(id.into(), v.clone());
    let mut s: Settings = serde_json::from_value(Value::Object(one))?;
    check(&s)?;
    for x in &mut s.schedules {
        x.paused = "It came from other settings. Turn it on when this PC is ready.".into();
    }
    Ok(serde_json::to_value(&s)?[id].clone())
}

/// Compares settings from a file or backup with the ones here. Changes nothing.
pub fn offer(db: &Db, file: &Value) -> Result<Offer> {
    let theirs = body(file)?;
    let mine = export(db)?;
    let mut o = Offer { made_with: file["made_with"].as_str().unwrap_or("").into(), ..Default::default() };
    for (id, title) in GROUPS {
        let Some(v) = theirs.get(id) else { continue };
        let here = mine["settings"][id].clone();
        let mut g = Group { id: id.into(), title: title.into(), here: here.clone(), ..Default::default() };
        match read(id, v) {
            Ok(v) => {
                g.same = v == here;
                g.theirs = v;
                let any = g.theirs.as_array().is_some_and(|a| !a.is_empty());
                g.note = match id {
                    "schedules" if any => "They stay paused until you turn them on.",
                    "places" if any => "You type the passphrase or keys again.",
                    "recipes" if any => "You look at them again before they are used.",
                    "drives" if any => "They only count for drives Iterum recognises.",
                    _ => "",
                }
                .into();
            }
            Err(e) => (g.broken, g.note) = (true, format!("It can’t be read: {}", e.message)),
        }
        o.groups.push(g);
    }
    let known = |k: &str| GROUPS.iter().any(|g| g.0 == k) || matches!(k, "schema" | "choices");
    o.unknown = theirs.keys().filter(|k| !known(k)).cloned().collect();
    Ok(o)
}

/// Takes over the chosen groups. The settings from before can be put back.
pub fn bring_in(db: &Db, file: &Value, groups: &[String]) -> Result<Offer> {
    let o = offer(db, file)?;
    let before = json!({ "settings": get(db)?, "places": storage::list(db)?, "recipes": own_recipes(db)?, "waiting": db.get::<Vec<Recipe>>("recipes-waiting")? });
    db.set("settings-before", &before)?;
    let mut all = serde_json::to_value(get(db)?)?;
    for g in o.groups.iter().filter(|g| !g.broken && groups.contains(&g.id)) {
        match g.id.as_str() {
            "places" => {
                for p in serde_json::from_value::<Vec<Place>>(g.theirs.clone())? {
                    if !storage::list(db)?.iter().any(|x| x.id == p.id || (!p.repo.is_empty() && x.repo == p.repo)) {
                        storage::put(db, &p)?;
                    }
                }
            }
            "recipes" => db.set("recipes-waiting", &g.theirs)?,
            id => all[id] = g.theirs.clone(),
        }
    }
    let theirs = body(file)?;
    for k in &o.unknown {
        all[k] = theirs[k].clone();
    }
    put(db, &serde_json::from_value(all)?)?;
    db.note("settings", &format!("took over: {}", groups.join(", ")), false);
    Ok(o)
}
pub fn undo(db: &Db) -> Result<()> {
    let b: Value = db.get("settings-before")?.ok_or_else(|| Error::new(Code::NeverSeen, "there is nothing to put back"))?;
    db.set("settings", &b["settings"])?;
    db.set("places", &b["places"])?;
    db.set("recipes", &b["recipes"])?;
    db.set("recipes-waiting", &b["waiting"])?;
    db.unset("settings-before")
}

// ---- recipes ---------------------------------------------------------------------------

/// Saves a recipe the person wrote or approved. One with the same name is replaced.
pub fn keep_recipe(db: &Db, yaml: &str) -> Result<Recipe> {
    let r = match recipes::parse(yaml)?.as_slice() {
        [one] => one.clone(),
        _ => return Err(Error::new(Code::FormatUnsupported, "write one recipe at a time")),
    };
    if recipes::BUILT_IN.iter().any(|b| b.id == r.id) {
        return Err(Error::new(Code::PreexistingItem, format!("Iterum already has a recipe named {}. Give yours another id", r.id)));
    }
    let mut all: Vec<Recipe> = own_recipes(db)?.into_iter().filter(|x| x.id != r.id).collect();
    all.push(r.clone());
    db.set("recipes", &all)?;
    let wait: Vec<Recipe> = db.get::<Vec<Recipe>>("recipes-waiting")?.unwrap_or_default().into_iter().filter(|x| x.id != r.id).collect();
    db.set("recipes-waiting", &wait)?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Bucket;

    fn db() -> (tempfile::TempDir, Db) {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("x.db")).unwrap();
        (d, db)
    }

    #[test]
    fn values_change_one_by_one_and_are_checked() {
        let (_d, db) = db();
        assert_eq!(change(&db, &json!({ "look": { "sound": false } })).unwrap().look, Look { sound: false, ..Default::default() });
        assert!(change(&db, &json!({ "look": { "mode": "loud" } })).is_err() && change(&db, &json!({ "warnings": { "limit_days": -1 } })).is_err());
        assert!(!get(&db).unwrap().look.sound, "the earlier change is still there");
    }

    #[test]
    fn settings_travel_without_secrets_and_arrive_carefully() {
        let (_a, old) = db();
        change(&old, &json!({ "look": { "theme": "night" }, "from_the_future": { "x": 1 }, "schedules": [{ "id": "s", "place": "p", "on": true }], "choices": { "app:secret-thing": true } })).unwrap();
        let p = Place { id: "p".into(), name: "Cloud".into(), at: Where::S3(Bucket { endpoint: "https://me:hunter2@s3.example.com".into(), bucket: "b".into(), key_id: "AKIDPLANTED".into(), ..Default::default() }), repo: "aa".into(), volume: String::new(), cloud: String::new(), last_backup: 5, last_verified: 0, last_good: true, seen: vec!["x".into()], remembered: true, imported: false, add_only: false };
        storage::put(&old, &p).unwrap();
        storage::keep_secret(&old, "p", "Planted-Secret").unwrap();
        let file = export(&old).unwrap();
        let text = file.to_string();
        for s in ["AKIDPLANTED", "hunter2", "Planted-Secret", "secret-thing"] {
            assert!(!text.contains(s), "{s}");
        }

        let (_b, new) = db();
        change(&new, &json!({ "warnings": { "limit_days": 9 } })).unwrap();
        let o = offer(&new, &file).unwrap();
        assert_eq!(o.unknown, ["from_the_future"]);
        assert!(o.groups.iter().any(|g| g.id == "look" && !g.same) && o.groups.iter().any(|g| g.id == "vault" && g.same));
        bring_in(&new, &file, &["look".into(), "schedules".into(), "places".into()]).unwrap();
        let s = get(&new).unwrap();
        assert_eq!((s.look.theme.as_str(), s.warnings.limit_days), ("night", 9), "only the chosen groups");
        assert!(!s.schedules[0].paused.is_empty() && s.other["from_the_future"]["x"] == 1);
        let q = storage::get(&new, "p").unwrap();
        assert!(q.imported && !q.remembered && storage::open_store(&new, &Default::default(), &q).is_err());
        undo(&new).unwrap();
        assert!(get(&new).unwrap().look.theme == "auto" && storage::list(&new).unwrap().is_empty());

        assert!(offer(&new, &json!({ "x": 1 })).is_err());
        let broken = json!({ "iterum_settings": 1, "settings": { "look": { "mode": 7 }, "vault": { "lock_minutes": 9 } } });
        let o = offer(&new, &broken).unwrap();
        assert!(o.groups[0].broken && !o.groups[1].broken);
        bring_in(&new, &broken, &["look".into(), "vault".into()]).unwrap();
        assert_eq!((get(&new).unwrap().look.mode.as_str(), get(&new).unwrap().vault.lock_minutes), ("auto", 9));
    }
}
