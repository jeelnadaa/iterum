//! Listens to Windows for changes in the folders that matter, so a backup can follow soon after.
//! Only names arrive here. What is really different is found out by the backup itself.

use crate::backup::Touched;
use crate::machine::{same_path, starts_with};
use iterum_format::{Code, Error, Result};
use notify::event::{EventKind, ModifyKind};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct News {
    touched: Touched,
    first: Option<Instant>,
    last: Option<Instant>,
}
pub struct Live {
    _w: RecommendedWatcher,
    pub roots: Vec<PathBuf>,
    news: Arc<Mutex<News>>,
}
impl Live {
    /// `skip`: folders Iterum itself writes to, such as a backup inside of OneDrive.
    pub fn start(roots: Vec<PathBuf>, skip: Vec<PathBuf>) -> Result<Self> {
        let news: Arc<Mutex<News>> = Arc::default();
        let (to, mine) = (news.clone(), roots.clone());
        let hear = move |e: notify::Result<Event>| {
            let mut g = to.lock().unwrap();
            let n = &mut *g;
            match e {
                // Too much at once for Windows to list, or the folder went away for a moment.
                Err(_) => n.touched = Touched::everything(),
                Ok(e) if e.need_rescan() => n.touched = Touched::everything(),
                Ok(e) => {
                    let whole = !matches!(e.kind, EventKind::Modify(ModifyKind::Any | ModifyKind::Data(_) | ModifyKind::Metadata(_)));
                    let mut any = false;
                    for p in e.paths.iter().filter(|p| mine.iter().any(|r| starts_with(p, r)) && !skip.iter().any(|s| starts_with(p, s))) {
                        n.touched.add(p, whole);
                        any = true;
                    }
                    if !any {
                        return;
                    }
                }
            }
            n.last = Some(Instant::now());
            n.first.get_or_insert(Instant::now());
        };
        let mut w = notify::recommended_watcher(hear).map_err(|e| Error::new(Code::Unknown, format!("Windows does not tell about changes: {e}")))?;
        let mut alone: Vec<PathBuf> = vec![];
        for r in &roots {
            // A folder that is gone right now comes back with the next whole backup.
            if r.is_dir() {
                let _ = w.watch(r, RecursiveMode::Recursive);
            } else if let Some(p) = r.parent().filter(|p| !alone.iter().any(|a| same_path(a, p)) && !roots.iter().any(|o| o.is_dir() && starts_with(p, o))) {
                alone.push(p.into());
            }
        }
        for p in alone {
            let _ = w.watch(&p, RecursiveMode::NonRecursive);
        }
        Ok(Self { _w: w, roots, news })
    }
    /// It was quiet for `pause`. Somebody who never stops saving gets a backup after three times that.
    pub fn is_ready(&self, pause: Duration) -> bool {
        let g = self.news.lock().unwrap();
        g.last.is_some_and(|t| t.elapsed() >= pause) || g.first.is_some_and(|t| t.elapsed() >= pause * 3)
    }
    pub fn take(&self) -> Touched {
        std::mem::take(&mut *self.news.lock().unwrap()).touched
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn changes_are_heard_where_they_matter() {
        let d = tempfile::tempdir().unwrap();
        let at = |p: &str| d.path().canonicalize().map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))).unwrap().join(p);
        for p in ["docs/a", "docs/backup", "other"] {
            fs::create_dir_all(at(p)).unwrap();
        }
        fs::write(at("note.txt"), "x").unwrap();
        let l = Live::start(vec![at("docs"), at("note.txt")], vec![at("docs/backup")]).unwrap();
        let wait = |yes: bool| {
            let t = Instant::now();
            while l.is_ready(Duration::ZERO) != yes && t.elapsed() < Duration::from_secs(if yes { 10 } else { 1 }) {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_millis(200));
            l.is_ready(Duration::ZERO)
        };
        fs::write(at("docs/backup/pack"), "x").unwrap();
        fs::write(at("other/y"), "x").unwrap();
        fs::write(at("beside.txt"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let _ = l.take(); // Windows also says that `docs` itself was touched.
        assert!(!l.is_ready(Duration::ZERO));
        fs::write(at("docs/a/1.txt"), "x").unwrap();
        assert!(wait(true) && !l.is_ready(Duration::from_secs(60)), "heard, but not quiet for a minute yet");
        assert!(!l.take().is_empty() && !l.is_ready(Duration::ZERO));
        fs::write(at("note.txt"), "changed").unwrap();
        assert!(wait(true));
    }
}
