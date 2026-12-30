//! Backups that start by themselves, and warnings when protection gets weaker. Nothing here looks
//! at the clock or the PC: the caller says what is true now, so every case can be tested.

use crate::items::{count, human};
use crate::own::Warn;
use crate::storage::{Place, Where};
use crate::tasks::Button;
use crate::win;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

const DAY: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    pub id: String,
    pub place: String,
    pub on: bool,
    /// `daily`, `weekly`, `connected`, or `change`: a whole one every day, and what changes soon after it did.
    pub when: String,
    pub hour: u32,
    pub minute: u32,
    /// 0 is Monday. Only for `weekly`.
    pub day: u32,
    /// Wait until nobody has touched the PC for this long.
    pub idle_minutes: u64,
    /// Only for `change`: how long it has to be quiet first.
    pub after_minutes: u64,
    pub mains_only: bool,
    pub unmetered_only: bool,
    /// Why it does not run although it is on.
    pub paused: String,
    pub last_try: i64,
    pub last_good: i64,
    pub last_error: String,
}

/// What is true at this moment.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Moment {
    pub time: i64,
    /// Seconds that local time is ahead of UTC.
    pub ahead: i64,
    pub idle: u64,
    pub on_battery: bool,
    pub metered: bool,
    /// Places that can be reached.
    pub reachable: HashSet<String>,
}
impl Moment {
    pub fn now() -> Self {
        let p = win::power();
        Self { time: iterum_format::now(), ahead: win::ahead_of_utc(), idle: win::idle_seconds(), on_battery: p.on_battery, metered: win::is_metered(), reachable: HashSet::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "due", rename_all = "snake_case")]
pub enum Due {
    No,
    Yes,
    /// It is time, but something is missing.
    Waits { why: String },
}

/// The last moment, at or before `time`, at which it should have started.
fn last_slot(s: &Schedule, n: &Moment) -> i64 {
    let local = n.time + n.ahead;
    let mut at = local.div_euclid(DAY) * DAY + (s.hour.min(23) * 3600 + s.minute.min(59) * 60) as i64;
    if at > local {
        at -= DAY;
    }
    if s.when == "weekly" {
        // 1 January 1970 was a Thursday.
        while (at.div_euclid(DAY) + 3).rem_euclid(7) != s.day.min(6) as i64 {
            at -= DAY;
        }
    }
    at - n.ahead
}
pub fn next(s: &Schedule, n: &Moment) -> Option<i64> {
    (s.on && s.paused.is_empty() && s.when != "connected").then(|| last_slot(s, n) + if s.when == "weekly" { 7 * DAY } else { DAY })
}

pub fn due(s: &Schedule, n: &Moment) -> Due {
    if !s.on || !s.paused.is_empty() {
        return Due::No;
    }
    let time = match s.when.as_str() {
        // Once a day at most, however often a drive is plugged in.
        "connected" => n.reachable.contains(&s.place) && n.time - s.last_good >= DAY && n.time - s.last_try >= 3600,
        // After a failure it tries again every hour.
        _ => {
            let slot = last_slot(s, n);
            s.last_try < slot || (s.last_good < slot && n.time - s.last_try >= 3600)
        }
    };
    if !time {
        return Due::No;
    }
    let idle = (s.idle_minutes > 0 && n.idle < s.idle_minutes * 60).then_some("It waits until nobody uses the PC.");
    hindered(s, n).or(idle).map_or(Due::Yes, |w| Due::Waits { why: w.into() })
}
/// What keeps anything from being saved there right now.
pub fn hindered(s: &Schedule, n: &Moment) -> Option<&'static str> {
    if !n.reachable.contains(&s.place) {
        Some("Its place is not connected.")
    } else if s.mains_only && n.on_battery {
        Some("It waits until the PC is plugged in.")
    } else if s.unmetered_only && n.metered {
        Some("It waits for a connection without a data limit.")
    } else {
        None
    }
}

// ---- warnings --------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warning {
    /// Also the name under which it is put off or turned off.
    pub id: String,
    pub title: String,
    /// May name places and drives. Shown only inside Iterum.
    pub text: String,
    /// For Windows notifications, without private names.
    pub brief: String,
    pub button: Button,
    pub bad: bool,
}
#[derive(Default)]
pub struct Facts<'a> {
    pub now: i64,
    pub places: &'a [Place],
    pub schedules: &'a [Schedule],
    /// Place → the disk it is on, for places on this PC.
    pub disks: HashMap<String, Vec<u32>>,
    /// Place → free and total bytes.
    pub room: HashMap<String, (u64, u64)>,
    /// Place → it was connected at some time in the last days.
    pub seen: HashMap<String, i64>,
    pub windows_disks: Vec<u32>,
    /// Things found since the last backup.
    pub newer: u64,
    pub vault_unsaved: bool,
    /// Private keys that matter and are nowhere else.
    pub lone_keys: u64,
    /// Place → how many files did not come back when a restore was practised last.
    pub drills: HashMap<String, u64>,
    /// Drives that report a problem, by name.
    pub sick: Vec<String>,
}

pub fn warnings(f: &Facts, w: &Warn, later: &BTreeMap<String, i64>) -> Vec<Warning> {
    let mut out: Vec<Warning> = vec![];
    let go = |label: &str, page: &str| Button { label: label.into(), does: "page".into(), with: page.into() };
    let mut add = |id: &str, bad: bool, title: String, text: String, brief: &str, button: Button| {
        if !w.off.iter().any(|o| o == id) && later.get(id).is_none_or(|t| *t <= f.now) {
            out.push(Warning { id: id.into(), title, text, brief: brief.into(), button, bad });
        }
    };
    let last = f.places.iter().map(|p| p.last_backup).max().unwrap_or(0);
    let days = (f.now - last) / DAY;
    if last == 0 {
        add("none", true, "Nothing is backed up yet".into(), "If this PC broke today, everything on it would be gone.".into(), "This PC has no backup yet.", go("Make a backup", "backups/create"));
        return out;
    }
    if w.limit_days > 0 && days >= w.limit_days {
        add("old", true, format!("Your last backup is {} old", count(days as u64, "day", "days")), format!("You asked to be told after {}.", count(w.limit_days as u64, "day", "days")), "Your last backup is getting old.", go("Back up now", "backups/create"));
    }
    let failed: Vec<&Schedule> = f.schedules.iter().filter(|s| s.on && !s.last_error.is_empty()).collect();
    if let Some(s) = failed.first() {
        let n = f.places.iter().find(|p| p.id == s.place).map_or("its place", |p| &p.name);
        add("schedule", true, "A scheduled backup did not work".into(), format!("To {n}: {}", s.last_error), "A scheduled backup did not work.", go("See schedules", "backups/schedules"));
    }
    let away: Vec<&Place> = f.places.iter().filter(|p| f.schedules.iter().any(|s| s.on && s.place == p.id) && f.seen.get(&p.id).is_some_and(|t| f.now - t > 7 * DAY)).collect();
    if let Some(p) = away.first() {
        add("away", false, format!("{} has not been connected for a while", p.name), "Backups to it wait until you plug it in.".into(), "A backup drive has not been connected for a while.", go("See places", "settings/storage"));
    }
    let used: Vec<&Place> = f.places.iter().filter(|p| p.last_backup > 0).collect();
    let on_windows = |p: &Place| f.disks.get(&p.id).is_some_and(|d| d.iter().any(|x| f.windows_disks.contains(x)));
    if used.iter().all(|p| on_windows(p)) {
        add("same_disk", true, "Your only backup is on the disk with Windows".into(), "If this disk breaks or is erased, the backup goes with it.".into(), "Your backup is on the same disk as Windows.", go("Add a second place", "settings/storage"));
    } else if used.len() == 1 {
        add("one_copy", false, "There is only one copy of your backup".into(), format!("If {} breaks, nothing is left. Keep a second copy somewhere else.", used[0].name), "There is only one copy of your backup.", go("Add a second place", "settings/storage"));
    } else if used.iter().all(|p| f.disks.get(&p.id).is_some_and(|d| !d.is_empty() && Some(d) == f.disks.get(&used[0].id))) {
        add("one_disk", false, "All your copies are on one disk".into(), "Keep one of them somewhere else.".into(), "All copies of your backup are on one disk.", go("Add a second place", "settings/storage"));
    }
    if f.newer > 0 {
        add("newer", false, format!("{} not in your backup", count(f.newer, "new thing is", "new things are")), "Iterum found them after your last backup.".into(), "Some new things are not in your backup.", go("Look at them", "pc/new"));
    }
    if f.lone_keys > 0 {
        add("keys", false, format!("{} only on this PC", count(f.lone_keys, "key exists", "keys exist")), "They sign, open or log in to something, and nobody can make the same ones again. Your vault can hold them.".into(), "Some of your keys exist only on this PC.", go("See your keys", "vault/keys"));
    }
    if f.vault_unsaved {
        add("vault", false, "Your vault changed after the last backup".into(), "The changes exist only on this PC.".into(), "Your vault changed after the last backup.", go("Back up now", "backups/create"));
    }
    if let Some(p) = used.iter().find(|p| f.now - p.last_verified.max(0) > 90 * DAY && f.now - p.last_backup < 400 * DAY && (p.last_verified > 0 || f.seen.contains_key(&p.id))) {
        add("verify", false, format!("{} was not fully checked for a long time", p.name), "A full check reads everything back, so you know that it can be restored.".into(), "A backup was not checked for a long time.", go("Check it", "backups"));
    }
    if let Some((p, n)) = used.iter().find_map(|p| f.drills.get(&p.id).filter(|n| **n > 0).map(|n| (p, n))) {
        add("drill", true, format!("Practising a restore from {} went wrong", p.name), format!("{} did not come back as it should. Check the whole place, and make a new backup to another one.", count(*n, "file", "files")), "A test restore from your backup went wrong.", go("See what happened", "settings/storage"));
    }
    if !f.sick.is_empty() {
        add("disk", true, format!("{} reports a problem", f.sick.join(" and ")), "Copy what matters from it soon. Windows got this from the drive itself.".into(), "A drive reports a problem.", go("Back up now", "backups/create"));
    }
    if let Some((p, (free, _))) = used.iter().find_map(|p| f.room.get(&p.id).filter(|(free, total)| *total > 0 && *free < total / 20).map(|r| (p, r))) {
        add("full", false, format!("{} is almost full", p.name), format!("Only {} are free. Older backups can be cleaned up.", human(*free)), "A backup drive is almost full.", go("Clean up", "backups/storage"));
    }
    if let Some(p) = used.iter().find(|p| !p.last_good && p.last_verified > 0 && !matches!(p.at, Where::File { .. })) {
        add("damaged", true, format!("{} has damaged parts", p.name), "The last check found them. A new backup can replace what is still on this PC.".into(), "A backup has damaged parts.", go("See it", "backups"));
    }
    out.sort_by_key(|w| !w.bad);
    out
}

/// Drives that say themselves that something is wrong. An empty answer proves nothing.
pub fn sick_drives() -> Vec<String> {
    let script = "@(Get-PhysicalDisk | Where-Object { $_.HealthStatus -notin 'Healthy','Unknown' } | ForEach-Object { $_.FriendlyName }) | ConvertTo-Json";
    let exe = win::system_folder().join(r"WindowsPowerShell\v1.0\powershell.exe");
    let Ok(r) = win::run(exe, &["-NoProfile", "-NonInteractive", "-Command", script], Duration::from_secs(60)) else { return vec![] };
    match serde_json::from_str(r.out.trim()) {
        Ok(serde_json::Value::String(s)) => vec![s],
        Ok(serde_json::Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(Into::into)).collect(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(id: &str, last: i64) -> Place {
        serde_json::from_value(serde_json::json!({ "id": id, "name": format!("Stick {id}"), "at": { "kind": "folder", "path": "F:\\B" }, "last_backup": last, "last_verified": last, "last_good": true })).unwrap()
    }
    // Monday, 21 December 2026, 20:00 in a place that is two hours ahead.
    const MONDAY: i64 = 1_797_876_000;

    #[test]
    fn schedules_start_once_catch_up_and_wait() {
        let mut s = Schedule { place: "p".into(), on: true, when: "daily".into(), hour: 19, ..Default::default() };
        let n = Moment { time: MONDAY, ahead: 7200, reachable: ["p".to_string()].into(), ..Default::default() };
        assert_eq!(due(&s, &n), Due::Yes);
        (s.last_try, s.last_good) = (n.time, n.time);
        assert_eq!(due(&s, &n), Due::No);
        assert_eq!(due(&s, &Moment { time: MONDAY + 22 * 3600, ..n.clone() }), Due::No, "18:00 the next day");
        assert_eq!(due(&s, &Moment { time: MONDAY + 23 * 3600, ..n.clone() }), Due::Yes, "19:00 the next day");
        assert_eq!(due(&s, &Moment { time: MONDAY + 40 * DAY, ..n.clone() }), Due::Yes, "the PC was off for weeks");
        assert_eq!(next(&s, &n), Some(MONDAY + 23 * 3600));
        // It failed: again after an hour, not at once.
        (s.last_try, s.last_good) = (MONDAY, 0);
        assert_eq!(due(&s, &Moment { time: MONDAY + 600, ..n.clone() }), Due::No);
        assert_eq!(due(&s, &Moment { time: MONDAY + 3600, ..n.clone() }), Due::Yes);
        s.last_try = 0;
        (s.mains_only, s.idle_minutes) = (true, 5);
        assert!(matches!(due(&s, &Moment { on_battery: true, idle: 999, ..n.clone() }), Due::Waits { .. }));
        assert!(matches!(due(&s, &Moment { idle: 10, ..n.clone() }), Due::Waits { .. }));
        assert!(matches!(due(&s, &Moment { reachable: HashSet::new(), idle: 999, ..n.clone() }), Due::Waits { .. }));
        s.paused = "imported".into();
        assert_eq!(due(&s, &Moment { idle: 999, ..n.clone() }), Due::No);
    }

    #[test]
    fn weekly_means_its_day() {
        let mut s = Schedule { place: "p".into(), on: true, when: "weekly".into(), hour: 19, day: 0, last_try: MONDAY, last_good: MONDAY, ..Default::default() };
        let n = |d: i64| Moment { time: MONDAY + d * DAY, ahead: 7200, reachable: ["p".to_string()].into(), ..Default::default() };
        assert_eq!((due(&s, &n(6)), due(&s, &n(7))), (Due::No, Due::Yes));
        s.day = 2;
        assert_eq!((due(&s, &n(1)), due(&s, &n(2))), (Due::No, Due::Yes));
        s.when = "connected".into();
        assert_eq!((due(&s, &n(0)), due(&s, &n(1))), (Due::No, Due::Yes));
    }

    #[test]
    fn warnings_name_the_problem_and_can_be_silenced() {
        let ids = |f: &Facts, w: &Warn, l: &BTreeMap<String, i64>| warnings(f, w, l).into_iter().map(|w| w.id).collect::<Vec<_>>();
        let (w, l) = (Warn::default(), BTreeMap::new());
        assert_eq!(ids(&Facts { now: MONDAY, ..Default::default() }, &w, &l), ["none"]);
        let two = [place("a", MONDAY - 2 * DAY), place("b", MONDAY - 2 * DAY)];
        let disks = HashMap::from([("a".to_string(), vec![1]), ("b".to_string(), vec![2])]);
        let f = |p: &'static [Place]| Facts { now: MONDAY, places: p, disks: disks.clone(), windows_disks: vec![0], ..Default::default() };
        let two: &'static [Place] = Box::leak(Box::new(two));
        assert!(ids(&f(two), &w, &l).is_empty(), "all is well");
        assert_eq!(ids(&f(&two[..1]), &w, &l), ["one_copy"]);
        assert_eq!(ids(&Facts { windows_disks: vec![1], ..f(&two[..1]) }, &w, &l), ["same_disk"]);
        assert_eq!(ids(&Facts { disks: HashMap::from([("a".to_string(), vec![1]), ("b".to_string(), vec![1])]), ..f(two) }, &w, &l), ["one_disk"]);
        assert_eq!(ids(&Facts { now: MONDAY + 40 * DAY, ..f(two) }, &w, &l), ["old"]);
        assert_eq!(ids(&Facts { now: MONDAY + 40 * DAY, ..f(two) }, &Warn { off: vec!["old".into()], ..Default::default() }, &l), [""; 0]);
        assert_eq!(ids(&Facts { now: MONDAY + 40 * DAY, ..f(two) }, &w, &[("old".to_string(), MONDAY + 41 * DAY)].into()), [""; 0]);
        let s = [Schedule { place: "a".into(), on: true, last_error: "The drive was full.".into(), ..Default::default() }];
        let x = warnings(&Facts { schedules: &s, room: [("b".to_string(), (1, 1000))].into(), sick: vec!["Old Disk".into()], vault_unsaved: true, lone_keys: 2, newer: 3, ..f(two) }, &w, &l);
        assert_eq!(x.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["schedule", "disk", "newer", "keys", "vault", "full"]);
        assert!(x.iter().all(|w| !w.brief.contains("Stick") && !w.brief.contains("Old Disk")), "notifications name nothing private");
    }
}
