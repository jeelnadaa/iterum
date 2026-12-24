//! Downloads. Only encrypted addresses, and nothing about this PC or its person is sent along.

use crate::hands::Hands;
use iterum_format::{Code, Error, Result, crypto};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| ureq::Agent::config_builder().https_only(true).user_agent("Iterum").timeout_connect(Some(Duration::from_secs(20))).timeout_recv_response(Some(Duration::from_secs(30))).http_status_as_error(false).build().into());

fn ask(url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    if !url.starts_with("https://") {
        return Err(Error::new(Code::SourceUntrusted, "Iterum only downloads from encrypted addresses"));
    }
    let r = AGENT.get(url).header("Accept", "application/vnd.github+json, */*").call().map_err(|e| Error::new(Code::NetworkUnavailable, format!("there is no connection to {}: {e}", host(url))))?;
    match r.status().as_u16() {
        200..=299 => Ok(r),
        404 | 410 => Err(Error::new(Code::SourceRemoved, format!("{} does not have it any more, or it is private", host(url)))),
        401 => Err(Error::new(Code::AuthRequired, format!("{} asks for a sign-in", host(url)))),
        403 | 429 => Err(Error::new(Code::NetworkUnavailable, format!("{} takes no more requests for the moment", host(url)))),
        n => Err(Error::new(Code::NetworkUnavailable, format!("{} answered with {n}", host(url)))),
    }
}
fn host(u: &str) -> String {
    url::Url::parse(u).ok().and_then(|u| u.host_str().map(Into::into)).unwrap_or_default()
}
pub fn text(url: &str) -> Result<String> {
    ask(url)?.body_mut().with_config().limit(16 << 20).read_to_string().map_err(|e| Error::new(Code::NetworkUnavailable, e.to_string()))
}
/// Writes a download to a file. `tell` gets the bytes so far and may stop it.
pub fn save(url: &str, to: &Path, tell: &dyn Fn(u64) -> Result<()>) -> Result<()> {
    let mut r = ask(url)?;
    let mut body = r.body_mut().as_reader();
    let mut f = std::fs::File::create(to)?;
    let (mut buf, mut n) = (vec![0; 256 << 10], 0);
    loop {
        let k = body.read(&mut buf).map_err(|e| Error::new(Code::NetworkUnavailable, format!("the download broke off: {e}")))?;
        if k == 0 {
            break;
        }
        f.write_all(&buf[..k])?;
        n += k as u64;
        tell(n)?;
    }
    Ok(f.sync_all()?)
}
pub fn sha256(p: &Path) -> Result<String> {
    let mut h = Sha256::new();
    let (mut f, mut b) = (std::fs::File::open(p)?, vec![0; 256 << 10]);
    loop {
        match f.read(&mut b)? {
            0 => break,
            n => h.update(&b[..n]),
        }
    }
    Ok(crypto::hex(&h.finalize()))
}

// ---- GitHub ----------------------------------------------------------------------------

/// A file of a release. An empty release means the newest one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub repo: String,
    pub release: String,
    pub file: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// `sha256:…`. Older releases have none.
    pub digest: String,
    pub release: String,
}

impl Release {
    pub fn check(&self) -> Result<()> {
        let word = |s: &str| !s.is_empty() && s.len() < 200 && !s.contains("..") && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        let tag = self.release.len() < 200 && !self.release.contains("..") && !self.release.contains(['?', '#', '\\', '%', ' ', '&']);
        let ok = self.repo.split('/').count() == 2 && self.repo.split('/').all(word) && tag;
        if ok { Ok(()) } else { Err(Error::new(Code::SourceUntrusted, format!("“{}” is not a GitHub repository", self.repo))) }
    }
    /// Asks GitHub for the file that fits.
    pub fn find(&self, h: &dyn Hands) -> Result<Asset> {
        self.check()?;
        let at = if self.release.is_empty() { "latest".to_string() } else { format!("tags/{}", self.release) };
        let v: Value = serde_json::from_str(&h.get(&format!("https://api.github.com/repos/{}/releases/{at}", self.repo))?)?;
        let tag = v["tag_name"].as_str().unwrap_or("");
        let all: Vec<Asset> = v["assets"].as_array().into_iter().flatten().filter_map(|a| Some(Asset { name: a["name"].as_str()?.into(), url: a["browser_download_url"].as_str()?.into(), size: a["size"].as_u64()?, digest: a["digest"].as_str().unwrap_or("").into(), release: tag.into() })).collect();
        choose(&all, &self.file).cloned().filter(|a| a.url.starts_with(&format!("https://github.com/{}/", self.repo)) || a.url.to_lowercase().starts_with(&format!("https://github.com/{}/", self.repo.to_lowercase()))).ok_or_else(|| Error::new(Code::VersionUnavailable, format!("{} has no installer for this PC in {}", self.repo, if tag.is_empty() { "its releases" } else { tag })))
    }
}
/// The same file, the same file of another version, or the only installer for a 64-bit PC.
pub fn choose<'a>(all: &'a [Asset], file: &str) -> Option<&'a Asset> {
    let shape = |s: &str| -> String {
        let mut o = String::new();
        for c in s.to_lowercase().chars() {
            // `1.2.3` and `1.10` have the same shape.
            let c = if c.is_ascii_digit() { '#' } else { c };
            if c == '#' && (o.ends_with('#') || o.ends_with("#.")) {
                if o.ends_with('.') {
                    o.pop();
                }
                continue;
            }
            o.push(c);
        }
        o
    };
    if !file.is_empty() {
        return all.iter().find(|a| a.name == file).or_else(|| {
            let mut same = all.iter().filter(|a| shape(&a.name) == shape(file));
            same.next().filter(|_| same.next().is_none())
        });
    }
    let fits: Vec<&Asset> = all.iter().filter(|a| { let n = a.name.to_lowercase(); (n.ends_with(".exe") || n.ends_with(".msi")) && !["arm64", "aarch64", "x86", "i686", "ia32", "win32", "portable", "cli"].iter().any(|w| n.replace("x86_64", "x64").contains(w)) }).collect();
    let better = |w: &str| { let v: Vec<&&Asset> = fits.iter().filter(|a| a.name.to_lowercase().contains(w)).collect(); (v.len() == 1).then(|| *v[0]) };
    if fits.len() == 1 { Some(fits[0]) } else { better("setup").or_else(|| better("installer")).or_else(|| better(".msi")).or_else(|| better("x64")) }
}
/// Downloads it and compares it with the size and hash GitHub gives.
pub fn fetch(h: &dyn Hands, a: &Asset, dir: &Path, tell: &dyn Fn(u64) -> Result<()>) -> Result<std::path::PathBuf> {
    let name: String = a.name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    let to = dir.join(name.trim_start_matches('.'));
    h.fetch(&a.url, &to, tell)?;
    let n = std::fs::metadata(&to)?.len();
    if a.size > 0 && n != a.size {
        return Err(Error::new(Code::NetworkUnavailable, "the download is not complete"));
    }
    if let Some(want) = a.digest.strip_prefix("sha256:")
        && !sha256(&to)?.eq_ignore_ascii_case(want)
    {
        return Err(Error::new(Code::SourceUntrusted, "the download is not the file GitHub describes"));
    }
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_file_of_a_release_is_chosen() {
        let a = |n: &str| Asset { name: n.into(), ..Default::default() };
        let all = ["tool-2.10.0-x64-setup.exe", "tool-2.10.0-arm64-setup.exe", "tool-2.10.0-portable.exe", "tool-2.10.0.tar.gz"].map(a);
        let n = |f: &str| choose(&all, f).map(|a| a.name.as_str());
        assert_eq!(n("tool-1.2.3-x64-setup.exe"), Some("tool-2.10.0-x64-setup.exe"));
        assert_eq!(n(""), Some("tool-2.10.0-x64-setup.exe"));
        assert_eq!(n("other.exe"), None);
        assert_eq!(choose(&["a.exe", "b.exe"].map(a), ""), None, "it never guesses between two");
        for bad in ["a", "a/b/c", "a/..", "a b/c", "a/b?x"] {
            assert!(Release { repo: bad.into(), ..Default::default() }.check().is_err(), "{bad}");
        }
        assert!(ask("http://example.com").is_err());
    }

    #[test]
    #[ignore = "needs the internet"]
    fn a_real_release_is_downloaded_and_checked() {
        let h = crate::hands::Here::new().unwrap();
        let r = Release { repo: "BurntSushi/ripgrep".into(), release: "15.1.0".into(), file: "ripgrep-15.1.0-x86_64-pc-windows-msvc.zip.sha256".into() };
        let a = r.find(&h).unwrap();
        let d = tempfile::tempdir().unwrap();
        let p = fetch(&h, &a, d.path(), &|_| Ok(())).unwrap();
        assert!(a.digest.starts_with("sha256:") && std::fs::metadata(p).unwrap().len() == a.size);
        assert_eq!(Release { release: "no-such-tag".into(), ..r }.find(&h).unwrap_err().code, Code::SourceRemoved);
    }
}
