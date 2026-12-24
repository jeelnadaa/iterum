//! Everything that reaches out of Iterum during a restore goes through here: starting programs,
//! and asking the elevated helper. Tests put a made-up PC in its place.

use crate::admin::{Channel, Op, perform};
use crate::machine::Machine;
use crate::web;
use crate::win::{self, Ran};
use iterum_format::{Code, Error, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub trait Hands: Send + Sync {
    /// Runs a program as this user, without a window, and returns when it ends.
    fn run(&self, exe: &str, args: &[String], dir: Option<&Path>, limit: Duration) -> Result<Ran>;
    /// Runs an installer in view and waits for everything it starts. `enough` can end the wait once
    /// the first process is gone, because some installers open their app at the end.
    fn install(&self, exe: &Path, args: &[String], limit: Duration, enough: &dyn Fn() -> bool) -> Result<Ran>;
    /// One typed operation that needs an administrator.
    fn admin(&self, op: &Op) -> Result<Value>;
    fn find(&self, program: &str) -> Option<PathBuf>;
    /// This PC as it is now.
    fn machine(&self) -> Machine;
    /// Opens a page, folder or settings screen for the person.
    fn open(&self, what: &str) -> Result<()>;
    /// Reads a page of text from the internet.
    fn get(&self, _url: &str) -> Result<String> {
        Err(Error::new(Code::NetworkUnavailable, "there is no internet here"))
    }
    /// Downloads a file.
    fn fetch(&self, _url: &str, _to: &Path, _tell: &dyn Fn(u64) -> Result<()>) -> Result<()> {
        Err(Error::new(Code::NetworkUnavailable, "there is no internet here"))
    }
    /// Names of running programs, in small letters.
    fn running(&self) -> Vec<String> {
        vec![]
    }
    /// The work is over: a helper with administrator rights ends here.
    fn let_go(&self) {}
}

pub fn text(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// The real PC.
#[derive(Default)]
pub struct Here {
    helper: Mutex<Option<Channel>>,
    /// Where the helper is. Without it, operations that need it say so.
    pub helper_at: Option<PathBuf>,
    /// A made-up PC, for trying things out. Nothing on the real one is changed then.
    pub instead: Option<Machine>,
}
impl Here {
    /// This PC, or the made-up one that `ITERUM_MACHINE` describes.
    pub fn new() -> Result<Self> {
        let at = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("iterum-helper.exe"))).filter(|p| p.is_file());
        let instead = std::env::var_os("ITERUM_MACHINE").map(|_| Machine::from_env()).transpose()?;
        Ok(Self { helper: Mutex::new(None), helper_at: at, instead })
    }
    fn is_real(&self) -> Result<()> {
        if self.instead.is_none() { Ok(()) } else { Err(Error::new(Code::PolicyBlocked, "this is a made-up PC, so nothing is started on the real one")) }
    }
}
impl Hands for Here {
    fn run(&self, exe: &str, args: &[String], dir: Option<&Path>, limit: Duration) -> Result<Ran> {
        self.is_real()?;
        win::run_plain(exe, args, dir, limit)
    }
    fn install(&self, exe: &Path, args: &[String], limit: Duration, enough: &dyn Fn() -> bool) -> Result<Ran> {
        self.is_real()?;
        win::run_tree(exe, args, limit, enough)
    }
    fn admin(&self, op: &Op) -> Result<Value> {
        self.is_real()?;
        let mut h = self.helper.lock().unwrap_or_else(|e| e.into_inner());
        if h.is_none() {
            // Already an administrator: nothing to ask Windows for.
            if win::is_admin() && std::env::var_os("ITERUM_USE_HELPER").is_none() {
                return perform(&Machine::here(), op);
            }
            let at = self.helper_at.as_ref().ok_or_else(|| Error::new(Code::AdminRequired, "Iterum’s helper for administrator work is missing. Install Iterum again"))?;
            *h = Some(Channel::open(at)?);
        }
        let r = h.as_mut().expect("just opened").ask(op);
        if r.as_ref().is_err_and(|e| e.message.starts_with("helper: ")) {
            *h = None;
        }
        r
    }
    fn find(&self, program: &str) -> Option<PathBuf> {
        win::find_program(program.as_ref())
    }
    fn machine(&self) -> Machine {
        self.instead.clone().unwrap_or_else(Machine::here)
    }
    fn let_go(&self) {
        *self.helper.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    fn open(&self, what: &str) -> Result<()> {
        win::open(what)
    }
    fn get(&self, url: &str) -> Result<String> {
        web::text(url)
    }
    fn fetch(&self, url: &str, to: &Path, tell: &dyn Fn(u64) -> Result<()>) -> Result<()> {
        web::save(url, to, tell)
    }
    fn running(&self) -> Vec<String> {
        win::running()
    }
}
