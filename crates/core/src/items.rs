//! What a scan finds and a backup remembers. One item is one installation, one project or one
//! folder, never a product: two copies of Python are two items.

use crate::win::Volume;
use iterum_format::Code;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

macro_rules! words {
    ($(#[$m:meta])* $n:ident { $($(#[$d:meta])* $v:ident),* $(,)? }) => {
        $(#[$m])* #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $n { $($(#[$d])* $v),* }
    };
}

words!(Kind { #[default] App, MyApp, Tool, Project, Folder, File, Browser, Driver, Windows, Wsl, Docker, Fonts, Saves, Mail, Keys, Vault, Settings, Variables, Leftover });
words!(
    /// The answer to “Could you get this back?”
    Group { Only, Hard, Again, Junk, #[default] Unsure }
);
words!(Tab { Apps, Mine, Dev, #[default] Files, Unsure });
words!(
    /// What will happen on restore.
    Return { Auto, Help, Own, Untested, #[default] None }
);
words!(Coverage { BackedUp, WillBeReinstalled, NeedsUser, SkippedByUser, CannotBeSaved, #[default] NotReviewed, NotChecked });
words!(Support { Full, Basic, #[default] Listed });
words!(Policy { Exact, #[default] SameLine, Latest });

/// A folder or file that belongs to an item, and what it is for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    /// `config`, `data`, `program`, `cache`, `installer`, `files`.
    pub role: String,
    pub location: String,
    pub path: PathBuf,
    /// The Windows folder it lies in and the rest of the way, such as `roaming_app_data` and `Code\User`.
    pub known: Option<(String, PathBuf)>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    pub code: Option<Code>,
    pub text: String,
}

/// Where an app can be fetched again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    /// `winget`, `store`, `choco`, `scoop`, `github`, `rustup`, `web`, `saved`, or empty.
    pub kind: String,
    pub id: String,
    pub url: String,
    /// Release and file name, for GitHub.
    pub release: String,
    pub file: String,
    pub hash: String,
    /// 0 to 100.
    pub sure: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub tab: Tab,
    pub name: String,
    pub detail: String,
    pub publisher: String,
    pub version: String,
    pub arch: String,
    /// `user` or `machine`.
    pub scope: String,
    pub location: PathBuf,
    pub drive: String,
    pub bytes: u64,
    pub files: u64,
    pub last_used: Option<i64>,
    /// Why it is here, most telling first.
    pub why: Vec<String>,
    pub group: Group,
    pub selected: bool,
    pub returns: Return,
    pub support: Support,
    pub policy: Policy,
    pub source: Source,
    pub parts: Vec<Part>,
    pub needs: Vec<String>,
    pub used_by: Vec<String>,
    pub limits: Vec<Limit>,
    pub signer: Option<String>,
    /// The person vouches for this very file.
    pub trusted: bool,
    pub adapter: String,
    /// Several versions of one product share this.
    pub family: String,
    pub is_default: bool,
    /// Uninstall entry, repository state and the like; read back by the adapter that wrote it.
    pub facts: Value,
    /// Things people forget. Checked by default.
    pub forgotten: bool,
}

impl Item {
    pub fn why(mut self, w: impl Into<String>) -> Self {
        self.why.push(w.into());
        self
    }
    pub fn limit(&mut self, code: Code, text: impl Into<String>) {
        let text = text.into();
        if !self.limits.iter().any(|l| l.text == text) {
            self.limits.push(Limit { code: Some(code), text });
        }
    }
    pub fn fact<'a>(&'a self, k: &str) -> &'a str {
        self.facts.get(k).and_then(Value::as_str).unwrap_or("")
    }
}

/// One area of a drive and what is known about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Area {
    pub path: PathBuf,
    pub drive: String,
    pub bytes: u64,
    pub files: u64,
    pub newest: i64,
    pub cloud_files: u64,
    pub cloud_bytes: u64,
    /// Folders inside that could not be opened.
    pub closed: u64,
    pub junk_bytes: u64,
    /// `windows` (provided by Windows), `rebuildable`, `programs`, or empty.
    pub known_as: String,
    pub items: Vec<String>,
}

words!(Fate { Erase, Stay, #[default] Unsure });
words!(Care { #[default] Backup, Remember, Ignore });

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DriveChoice {
    pub identity: String,
    pub letter: String,
    pub fate: Fate,
    pub care: Care,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Scan {
    pub time: i64,
    pub seconds: f64,
    pub items: Vec<Item>,
    pub areas: Vec<Area>,
    pub volumes: Vec<Volume>,
    /// Things worth saying before anything is saved.
    pub notes: Vec<Limit>,
    /// Drive → files that only this Windows account can open.
    pub encrypted: std::collections::BTreeMap<String, u64>,
    /// Recent-use history was missing, so suggestions are less certain.
    pub no_history: bool,
}

pub fn slug(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() {
            o.extend(c.to_lowercase());
        } else if !o.is_empty() && !o.ends_with('-') {
            o.push('-');
        }
    }
    o.trim_end_matches('-').chars().take(60).collect()
}
/// Four letters that tell two installations with the same name apart.
pub fn tag(s: &str) -> String {
    iterum_format::crypto::hex(&blake3::hash(s.to_lowercase().as_bytes()).as_bytes()[..3])
}
/// “1 file”, “1,204 files”.
pub fn count(n: u64, one: &str, many: &str) -> String {
    let d = n.to_string();
    let mut s = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            s.push(',');
        }
        s.push(c);
    }
    format!("{s} {}", if n == 1 { one } else { many })
}
pub fn human(bytes: u64) -> String {
    let (mut n, mut u) = (bytes as f64, 0);
    while n >= 1000.0 && u < 4 {
        (n, u) = (n / 1024.0, u + 1);
    }
    let u = ["bytes", "KB", "MB", "GB", "TB"][u];
    if n < 10.0 && u != "bytes" { format!("{n:.1} {u}") } else { format!("{n:.0} {u}") }
}
