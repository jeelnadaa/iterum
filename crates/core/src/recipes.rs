//! Declarative recipes: data that says how to recognise an app and which settings to copy.
//! A recipe cannot run anything and cannot name a place outside the folders listed here.

use crate::items::{Item, Limit, Part, Policy, Return, Support, slug};
use crate::machine::{Hive, Machine};
use iterum_format::{Code, Error, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recipe {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub identify: Identify,
    pub install: Install,
    pub capture: Vec<Capture>,
    /// Keys below `HKEY_CURRENT_USER`. Always `Software/…`.
    pub registry: Vec<String>,
    /// Programs that must be closed while their settings are written.
    pub closes: Vec<String>,
    pub verify: Vec<Verify>,
    pub undo: Undo,
    pub signs_in: bool,
    pub licence: bool,
    pub limits: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Identify {
    #[serde(deserialize_with = "one_or_many")]
    pub winget: Vec<String>,
    /// A regular expression for the name in Installed apps. Without it the whole name must match.
    pub name: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Install {
    pub source: String,
    pub version_policy: String,
    /// `any`, `parent_folder`, `fixed` or `unknown`.
    pub destination: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Capture {
    pub role: String,
    pub root: String,
    pub path: String,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    /// Holds passwords or tokens, so it only ever goes to the vault and only when asked for.
    pub secret: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Verify {
    pub executable: String,
    pub args: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Undo {
    pub method: String,
}

fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Either::deserialize(d)? {
        Either::One(s) => vec![s],
        Either::Many(v) => v,
    })
}

/// The only places a recipe may read from or write to.
const ROOTS: [&str; 8] = ["roaming_app_data", "local_app_data", "local_low", "documents", "profile", "saved_games", "program_data", "pictures"];
/// Places inside those that no recipe may touch, because they start programs or guard secrets.
const OFF_LIMITS: [&str; 9] = ["microsoft/windows/start menu", "microsoft/protect", "microsoft/crypto", "microsoft/credentials", "microsoft/vault", "microsoft/systemcertificates", ".ssh", ".gnupg", "microsoft/windows/usrclass.dat"];

impl Recipe {
    pub fn check(&self) -> Result<()> {
        let no = |m: String| Err(Error::new(Code::FormatUnsupported, format!("Recipe {}: {m}", if self.id.is_empty() { "without an id" } else { &self.id })));
        if self.schema != 1 {
            return no(format!("schema {} is not understood", self.schema));
        }
        if self.id.is_empty() || self.name.is_empty() || !self.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-') {
            return no("it needs a name, and an id of small letters, digits, dots and hyphens".into());
        }
        if self.identify.name.as_ref().is_some_and(|n| n.len() > 300 || Regex::new(n).is_err()) {
            return no("the pattern for its name is not valid".into());
        }
        for c in &self.capture {
            let root = c.root.strip_prefix("known_folder:").unwrap_or("");
            if !ROOTS.contains(&root) {
                return no(format!("“{}” is not a place recipes may use", c.root));
            }
            let all = std::iter::once(&c.path).chain(&c.include).chain(&c.exclude);
            for p in all {
                let q = Path::new(p);
                if p.contains(':') || p.starts_with(['/', '\\']) || q.components().any(|x| !matches!(x, Component::Normal(_) | Component::CurDir)) {
                    return no(format!("“{p}” leaves its folder"));
                }
            }
            let at = c.path.replace('\\', "/").to_lowercase();
            // Naming a whole user folder is only fine together with a list of single files.
            if at.is_empty() && (c.include.is_empty() || c.include.iter().any(|i| i.contains('*') || i.contains('/'))) {
                return no("it asks for a whole user folder".into());
            }
            let starts = |p: &str| OFF_LIMITS.iter().any(|o| p == *o || p.starts_with(&format!("{o}/")) || (o.starts_with(p) && !p.is_empty() && o.as_bytes().get(p.len()) == Some(&b'/') && c.include.is_empty()));
            if starts(&at) || c.include.iter().any(|i| starts(&format!("{at}/{i}").trim_start_matches('/').to_lowercase())) {
                return no(format!("“{}” is protected", c.path));
            }
        }
        for k in &self.registry {
            let l = k.replace('\\', "/").to_lowercase();
            if !l.starts_with("software/") || l.split('/').count() < 2 || l.contains("..") || l.starts_with("software/classes") || l.starts_with("software/policies") || l.starts_with("software/microsoft/windows") {
                return no(format!("the registry key “{k}” is not allowed"));
            }
        }
        if self.verify.iter().any(|v| v.executable.contains(['/', '\\', ':', '&', '|']) || v.args.iter().any(|a| !matches!(a.as_str(), "--version" | "-version" | "-V" | "-v" | "version" | "--help"))) {
            return no("a check may only ask a program for its version".into());
        }
        Ok(())
    }
}

/// Reads one recipe or a list of them. Every one has to pass the safety check.
pub fn parse(yaml: &str) -> Result<Vec<Recipe>> {
    if yaml.len() > 2 << 20 {
        return Err(Error::new(Code::FormatUnsupported, "that recipe file is too large"));
    }
    let bad = |e: serde_yaml_ng::Error| Error::new(Code::FormatUnsupported, format!("the recipe could not be read: {e}"));
    let v: Vec<Recipe> = match serde_yaml_ng::from_str::<serde_yaml_ng::Value>(yaml).map_err(bad)? {
        l @ serde_yaml_ng::Value::Sequence(_) => serde_yaml_ng::from_value(l).map_err(bad)?,
        one => vec![serde_yaml_ng::from_value(one).map_err(bad)?],
    };
    v.iter().try_for_each(Recipe::check)?;
    Ok(v)
}
pub fn to_yaml(r: &Recipe) -> Result<String> {
    r.check()?;
    serde_yaml_ng::to_string(r).map_err(|e| Error::new(Code::Unknown, e.to_string()))
}

pub static BUILT_IN: LazyLock<Vec<Recipe>> = LazyLock::new(|| parse(include_str!("../catalogue/apps.yaml")).expect("the built-in recipes are checked by a test"));

/// The recipe for an installed app. The person's own recipes come first.
pub fn find<'a>(own: &'a [Recipe], winget: &str, name: &str) -> Option<&'a Recipe> {
    let all = || own.iter().chain(BUILT_IN.iter());
    let trimmed = strip_version(name);
    all().find(|r| !winget.is_empty() && r.identify.winget.iter().any(|w| w.eq_ignore_ascii_case(winget))).or_else(|| {
        all().find(|r| match &r.identify.name {
            Some(p) => Regex::new(p).is_ok_and(|p| p.is_match(name)),
            None => r.name.eq_ignore_ascii_case(name) || r.name.eq_ignore_ascii_case(&trimmed),
        })
    })
}

/// “Example 3.1.0 (x64 en-US)” → “Example”.
pub fn strip_version(name: &str) -> String {
    static V: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*(\((x64|x86|64-bit|32-bit|user|machine|arm64|[a-z]{2}-[a-z]{2}|x64 [a-z-]+|git [^)]*)\)|\bv?\d+(\.\d+)+([.-]\w+)*\b|\b(x64|x86|64-bit|32-bit)\b|\bversion\b)").expect("valid"));
    V.replace_all(name, "").trim().trim_end_matches(['-', ',']).trim().to_string()
}

/// Folders of a recipe that exist on this PC, as parts of an item.
pub fn parts(m: &Machine, r: &Recipe) -> Vec<Part> {
    r.capture
        .iter()
        .filter(|c| !c.secret)
        .filter_map(|c| {
            let root = c.root.strip_prefix("known_folder:")?;
            let path = m.folder(root)?.join(c.path.replace('/', "\\"));
            let path: PathBuf = path.components().collect();
            let there = path.exists() && (c.include.is_empty() || c.include.iter().any(|i| i.contains('*') || path.join(i).exists()));
            there.then(|| Part {
                role: c.role.clone(),
                location: format!("loc:{}-{}-{}", r.id.replace('.', "-"), c.role, slug(&format!("{root} {}", c.path))),
                known: Some((root.into(), PathBuf::from(c.path.replace('/', "\\")))),
                path,
                include: c.include.clone(),
                exclude: c.exclude.clone(),
                ..Default::default()
            })
        })
        .collect()
}

/// Only the settings, for an app that comes back in its own way: a copied program, or one from Scoop.
pub fn add_settings(m: &Machine, own: &[Recipe], i: &mut Item) {
    let Some(r) = find(own, "", &i.name) else { return };
    let parts = parts(m, r);
    let keys: Vec<&String> = r.registry.iter().filter(|k| m.key(Hive::User, &k.replace('/', "\\")).is_some()).collect();
    if parts.is_empty() && keys.is_empty() {
        return;
    }
    i.parts.extend(parts);
    i.facts["registry"] = serde_json::json!(keys);
    i.facts["closes"] = serde_json::json!(r.closes);
    i.facts["recipe"] = serde_json::json!(format!("{} {}", r.id, r.version));
    i.support = Support::Full;
    i.limits.extend(r.limits.iter().map(|l| Limit { code: None, text: l.clone() }));
}

/// Adds everything a recipe knows to an item.
pub fn apply(m: &Machine, r: &Recipe, i: &mut Item) {
    i.adapter = r.id.clone();
    i.parts.extend(parts(m, r));
    let secrets: Vec<String> = r.capture.iter().filter(|c| c.secret).filter_map(|c| Some(m.folder(c.root.strip_prefix("known_folder:")?)?.join(&c.path).join(c.include.first()?))).filter(|p| p.exists()).map(|p| p.display().to_string()).collect();
    if !secrets.is_empty() {
        i.limits.push(Limit { code: None, text: "Its saved passwords are not in this copy. You can add them to the vault.".into() });
    }
    let keys: Vec<&String> = r.registry.iter().filter(|k| m.key(Hive::User, &k.replace('/', "\\")).is_some()).collect();
    i.facts["registry"] = serde_json::json!(keys);
    i.facts["secret_files"] = serde_json::json!(secrets);
    i.facts["closes"] = serde_json::json!(r.closes);
    i.facts["recipe"] = serde_json::json!(format!("{} {}", r.id, r.version));
    i.facts["destination"] = serde_json::json!(r.install.destination);
    i.policy = match r.install.version_policy.as_str() {
        "exact" => Policy::Exact,
        "latest" => Policy::Latest,
        _ => Policy::SameLine,
    };
    i.support = if r.capture.is_empty() && r.registry.is_empty() { Support::Basic } else { Support::Full };
    if r.signs_in {
        i.limit(Code::SessionNotPortable, r.limits.iter().find(|l| l.contains("sign in") || l.contains("Link this") || l.contains("password") || l.contains("account")).cloned().unwrap_or_else(|| "You will need to sign in again.".into()));
    }
    if r.licence {
        i.limit(Code::LicenseRequired, "The licence is not saved. Add its key or file to the vault.");
    }
    for l in &r.limits {
        if !i.limits.iter().any(|x| x.text == *l) {
            i.limits.push(Limit { code: None, text: l.clone() });
        }
    }
    if (r.signs_in || r.licence) && i.returns == Return::Auto {
        i.returns = Return::Help;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_recipes_are_valid_and_unique() {
        let mut ids: Vec<_> = BUILT_IN.iter().map(|r| &r.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert!(n > 60 && ids.len() == n);
        for r in BUILT_IN.iter() {
            assert_eq!(parse(&to_yaml(r).unwrap()).unwrap()[0], *r);
        }
    }

    #[test]
    fn a_recipe_cannot_reach_out_or_run_things() {
        let base = |extra: &str| format!("schema: 1\nid: community.x\nname: X\n{extra}");
        assert!(parse(&base("capture: [{role: config, root: 'known_folder:roaming_app_data', path: X}]")).is_ok());
        for bad in [
            "capture: [{role: c, root: 'known_folder:roaming_app_data', path: '../../x'}]",
            "capture: [{role: c, root: 'known_folder:roaming_app_data', path: 'C:/Windows'}]",
            "capture: [{role: c, root: 'known_folder:roaming_app_data', path: X, include: ['../../a']}]",
            "capture: [{role: c, root: 'known_folder:windows', path: X}]",
            "capture: [{role: c, root: 'known_folder:roaming_app_data', path: ''}]",
            "capture: [{role: c, root: 'known_folder:roaming_app_data', path: Microsoft}]",
            "capture: [{role: c, root: 'known_folder:roaming_app_data', path: 'Microsoft/Windows/Start Menu/Programs/Startup'}]",
            "capture: [{role: c, root: 'known_folder:profile', path: '.ssh'}]",
            "capture: [{role: c, root: 'known_folder:profile', path: '', include: ['.ssh/id_rsa']}]",
            "registry: ['Software/Microsoft/Windows/CurrentVersion/Run']",
            "registry: ['System/x']",
            "verify: [{executable: 'cmd.exe', args: ['/c del']}]",
            "script: 'format c:'",
            "schema: 2",
        ] {
            assert!(parse(&base(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn apps_are_recognised_by_package_or_name() {
        let id = |w: &str, n: &str| find(&[], w, n).map(|r| r.id.clone()).unwrap_or_default();
        assert_eq!(id("git.git", "whatever"), "core.git");
        assert_eq!(id("", "Git"), "core.git");
        assert_eq!(id("", "Git Extensions 4"), "");
        assert_eq!(id("", "7-Zip 26.06 (x64)"), "core.7zip");
        assert_eq!(id("", "Obsidian"), "core.obsidian");
        assert_eq!(strip_version("Python 3.12.8 (64-bit)"), "Python");
        assert_eq!(strip_version("Mozilla Firefox (x64 en-US)"), "Mozilla Firefox");
    }
}
