//! Online folders that speak WebDAV: Nextcloud, ownCloud, many home servers and storage companies.

use crate::storage::is_near;
use iterum_format::store::{Storage, valid_name};
use iterum_format::{Code, Error, Result, crypto};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;
use ureq::http::{Request, Response};
use zeroize::Zeroizing;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    /// The folder that holds the backup, or will.
    pub url: String,
    pub user: String,
}

pub struct Dav {
    a: ureq::Agent,
    /// Ends with a slash.
    base: url::Url,
    who: Zeroizing<String>,
    /// Folders that are known to exist.
    made: Mutex<HashSet<String>>,
}
/// A list of files is a few hundred bytes for each. This is room for a million.
const MOST: u64 = 512 << 20;

impl Dav {
    pub fn new(f: &Folder, password: &str) -> Result<Self> {
        let mut base = url::Url::parse(f.url.trim()).map_err(|_| Error::new(Code::FormatUnsupported, "that is not a web address. It starts with https://"))?;
        if base.scheme() != "https" && !(base.scheme() == "http" && is_near(&base)) {
            return Err(Error::new(Code::PolicyBlocked, "this address has no encryption. Use one that starts with https://"));
        }
        if !base.username().is_empty() || base.password().is_some() || base.query().is_some() || base.fragment().is_some() {
            return Err(Error::new(Code::FormatUnsupported, "leave the name, the password and everything after a “?” out of the address"));
        }
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        let who = Zeroizing::new(format!("Basic {}", data_encoding::BASE64.encode(format!("{}:{password}", f.user).as_bytes())));
        let a = ureq::Agent::config_builder()
            .user_agent("Iterum")
            .https_only(base.scheme() == "https")
            // Another address must not get the password.
            .max_redirects(0)
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(Duration::from_secs(1800)))
            .build()
            .into();
        Ok(Self { a, base, who, made: Mutex::default() })
    }
    fn at(&self, name: &str) -> String {
        self.base.join(name).expect("names have no special signs").to_string()
    }
    /// Sends it, and again when the line or the server fails for a moment.
    fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<(u16, Response<ureq::Body>)> {
        let mut turn = 0;
        loop {
            let mut r = Request::builder().method(method).uri(url).header("Authorization", self.who.as_str());
            for (k, v) in headers {
                r = r.header(*k, *v);
            }
            let r = r.body(body).map_err(|_| Error::new(Code::FormatUnsupported, "the address of this storage can’t be used"))?;
            let x = self.a.run(r);
            let again = match &x {
                Ok(r) => matches!(r.status().as_u16(), 429 | 500 | 502 | 503 | 504),
                Err(_) => true,
            };
            turn += 1;
            if again && turn < 5 {
                std::thread::sleep(Duration::from_millis(250 << turn));
                continue;
            }
            let r = x.map_err(|_| Error::new(Code::NetworkUnavailable, "the storage could not be reached"))?;
            return Ok((r.status().as_u16(), r));
        }
    }
    fn simple(&self, method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<u16> {
        self.send(method, url, headers, body).map(|x| x.0)
    }
    /// Makes the folder of a file, and those above it, below the address and up to it.
    fn folders(&self, name: &str) -> Result<()> {
        let up: Vec<&str> = name.rsplit_once('/').map(|x| x.0.split('/').collect()).unwrap_or_default();
        for n in 0..=up.len() {
            let dir = up[..n].iter().map(|p| format!("{p}/")).collect::<String>();
            if self.made.lock().unwrap().contains(&dir) {
                continue;
            }
            // 405 says that it is there. The address itself may lie in a folder that nobody may write to.
            match self.simple("MKCOL", &self.at(&dir), &[], b"")? {
                200..=299 | 405 | 301 | 409 if n == 0 => {}
                200..=299 | 405 | 301 => {}
                403 if n == 0 => {}
                s => return Err(refused(s).at(name)),
            }
            self.made.lock().unwrap().insert(dir);
        }
        Ok(())
    }
    fn upload(&self, name: &str, data: &[u8]) -> Result<()> {
        let url = self.at(name);
        let mut s = self.simple("PUT", &url, &[("Content-Type", "application/octet-stream")], data)?;
        if matches!(s, 404 | 409 | 403) {
            self.made.lock().unwrap().clear();
            self.folders(name)?;
            s = self.simple("PUT", &url, &[("Content-Type", "application/octet-stream")], data)?;
        }
        if (200..300).contains(&s) { Ok(()) } else { Err(refused(s).at(name)) }
    }
    /// Uploads under another name first, so nobody ever sees half of it. `false`: the name was taken.
    fn place(&self, name: &str, data: &[u8], over: bool) -> Result<bool> {
        let part = format!("{name}.part-{}", crypto::hex(&crypto::random::<6>()));
        self.upload(&part, data)?;
        let r = (|| {
            if self.size(&part)? != Some(data.len() as u64) {
                return Err(Error::corrupt(format!("{name} arrived incomplete")));
            }
            match self.simple("MOVE", &self.at(&part), &[("Destination", &self.at(name)), ("Overwrite", if over { "T" } else { "F" })], b"")? {
                200..=299 => Ok(true),
                412 if !over => Ok(false),
                s => Err(refused(s).at(name)),
            }
        })();
        if !matches!(r, Ok(true)) {
            let _ = self.simple("DELETE", &self.at(&part), &[], b"");
        }
        r
    }
    fn size(&self, name: &str) -> Result<Option<u64>> {
        let (s, l) = self.look(&self.at(name), "0")?;
        match s {
            404 => Ok(None),
            207 => Ok(l.into_iter().find(|e| !e.dir).map(|e| e.size)),
            s => Err(refused(s).at(name)),
        }
    }
    fn look(&self, url: &str, depth: &str) -> Result<(u16, Vec<Entry>)> {
        const ASK: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><resourcetype/><getcontentlength/><quota-available-bytes/></prop></propfind>"#;
        let (s, mut r) = self.send("PROPFIND", url, &[("Depth", depth), ("Content-Type", "application/xml; charset=utf-8")], ASK)?;
        if s != 207 {
            return Ok((s, vec![]));
        }
        let t = r.body_mut().with_config().limit(MOST).read_to_string().map_err(|_| Error::new(Code::NetworkUnavailable, "the list of files did not arrive"))?;
        Ok((s, self.read(&t)?))
    }
    fn read(&self, xml: &str) -> Result<Vec<Entry>> {
        let x = roxmltree::Document::parse(xml).map_err(|_| Error::new(Code::FormatUnsupported, "this address does not answer like an online folder (WebDAV)"))?;
        let is = |n: &roxmltree::Node, t: &str| n.has_tag_name(("DAV:", t));
        let mut out = vec![];
        for r in x.descendants().filter(|n| is(n, "response")) {
            let Some(at) = r.children().find(|n| is(n, "href")).and_then(|h| self.base.join(h.text()?.trim()).ok()) else { continue };
            // Answers from outside the folder are not about it.
            let Some(name) = at.path().strip_prefix(self.base.path()).filter(|_| at.origin() == self.base.origin()) else { continue };
            let get = |t: &str| r.descendants().find(|n| is(n, t)).and_then(|n| n.text()).and_then(|t| t.trim().parse::<i64>().ok());
            out.push(Entry { name: name.trim_end_matches('/').to_string(), dir: r.descendants().any(|n| is(&n, "collection")), size: get("getcontentlength").unwrap_or(0).max(0) as u64, room: get("quota-available-bytes").filter(|n| *n >= 0).map(|n| n as u64) });
        }
        Ok(out)
    }
}
struct Entry {
    name: String,
    dir: bool,
    size: u64,
    room: Option<u64>,
}
fn refused(s: u16) -> Error {
    match s {
        401 => Error::new(Code::AuthRequired, "the storage refused the name or the password. Many services want an app password here"),
        403 => Error::new(Code::AccessDenied, "this account may not do that in this folder"),
        404 => Error::new(Code::NeverSeen, "it is not there"),
        423 => Error::new(Code::FileInUse, "the storage has locked it. Try again in a few minutes"),
        507 | 413 => Error::new(Code::InsufficientSpace, "the storage is full, or takes no files of this size"),
        300..=399 => Error::new(Code::FormatUnsupported, "this address leads to another one. Use the final address"),
        405 | 501 => Error::new(Code::FormatUnsupported, "this address is not an online folder (WebDAV)"),
        429 | 500..=599 => Error::new(Code::NetworkUnavailable, format!("the storage has a problem of its own ({s})")),
        _ => Error::new(Code::Unknown, format!("the storage answered with {s}")),
    }
}
impl Storage for Dav {
    fn put(&self, name: &str, data: &[u8]) -> Result<()> {
        self.place(name, data, true).map(|_| ())
    }
    fn put_new(&self, name: &str, data: &[u8]) -> Result<bool> {
        self.place(name, data, false)
    }
    fn get(&self, name: &str) -> Result<Vec<u8>> {
        let (s, mut r) = self.send("GET", &self.at(name), &[], b"")?;
        if s != 200 {
            return Err(refused(s).at(name));
        }
        r.body_mut().with_config().limit(MOST).read_to_vec().map_err(|_| Error::new(Code::NetworkUnavailable, "the connection broke").at(name))
    }
    fn get_range(&self, name: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        if len == 0 {
            return Ok(vec![]);
        }
        let (s, mut r) = self.send("GET", &self.at(name), &[("Range", &format!("bytes={offset}-{}", offset + len as u64 - 1))], b"")?;
        if !matches!(s, 200 | 206) {
            return Err(if s == 416 { Error::corrupt("it is cut short") } else { refused(s) }.at(name));
        }
        let mut b = r.body_mut().with_config().limit(MOST).read_to_vec().map_err(|_| Error::new(Code::NetworkUnavailable, "the connection broke").at(name))?;
        if s == 200 {
            // This server only knows whole files.
            b = b.get(offset as usize..offset as usize + len).map(<[u8]>::to_vec).unwrap_or_default();
        }
        if b.len() == len { Ok(b) } else { Err(Error::corrupt(format!("{name} is cut short"))) }
    }
    fn list(&self, prefix: &str) -> Result<Vec<(String, u64)>> {
        let start = prefix.trim_end_matches('/');
        let mut out = BTreeMap::new();
        let mut dirs = vec![start.to_string()];
        // Everything at once is quicker, but many servers don't allow that.
        let mut depth = "infinity";
        while !dirs.is_empty() {
            use rayon::prelude::*;
            let ask = |d: &String| self.look(&self.at(&if d.is_empty() { String::new() } else { format!("{d}/") }), depth).map(|r| (d.clone(), r));
            let got: Vec<_> = dirs.par_iter().map(ask).collect::<Result<_>>()?;
            if depth == "infinity" && got.iter().any(|(_, (s, l))| !matches!(s, 207 | 404 | 401) || l.iter().any(|e| e.dir && e.name != start) && !l.iter().any(|e| e.name.trim_start_matches(start).trim_start_matches('/').contains('/'))) {
                depth = "1";
                continue;
            }
            dirs.clear();
            for (d, (s, l)) in got {
                match s {
                    207 => {}
                    404 => continue,
                    s => return Err(refused(s)),
                }
                for e in l {
                    if e.dir {
                        if depth == "1" && e.name != d && e.name.starts_with(&d) {
                            dirs.push(e.name);
                        }
                    } else if valid_name(&e.name) && !e.name.contains(".part-") {
                        out.insert(e.name, e.size);
                    }
                }
            }
        }
        Ok(out.into_iter().collect())
    }
    fn delete(&self, name: &str) -> Result<()> {
        match self.simple("DELETE", &self.at(name), &[], b"")? {
            200..=299 | 404 => Ok(()),
            s => Err(refused(s).at(name)),
        }
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn free_space(&self) -> Option<u64> {
        self.look(self.base.as_str(), "0").ok()?.1.first()?.room
    }
    fn describe(&self) -> String {
        self.base.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_answers() {
        let f = |u: &str| Dav::new(&Folder { url: u.into(), user: "sam".into() }, "p");
        for bad in ["cloud.example.com", "http://cloud.example.com/dav", "https://sam:p@cloud.example.com/", "https://cloud.example.com/?x=1", "ftp://cloud.example.com/"] {
            assert!(f(bad).is_err(), "{bad}");
        }
        let d = f("https://cloud.example.com/remote.php/dav/files/sam/My%20Backup").unwrap();
        assert_eq!(d.at("packs/aa/x"), "https://cloud.example.com/remote.php/dav/files/sam/My%20Backup/packs/aa/x");
        let l = d.read(r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/remote.php/dav/files/sam/My%20Backup/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:quota-available-bytes>5000</d:quota-available-bytes></d:prop></d:propstat></d:response>
            <d:response><d:href>https://cloud.example.com/remote.php/dav/files/sam/My%20Backup/packs/aa/bb</d:href><d:propstat><d:prop><d:getcontentlength>12</d:getcontentlength></d:prop></d:propstat></d:response>
            <d:response><d:href>/remote.php/dav/files/robin/x</d:href></d:response><d:response><d:href>https://evil.example/remote.php/dav/files/sam/My%20Backup/y</d:href></d:response></d:multistatus>"#).unwrap();
        assert_eq!(l.iter().map(|e| (e.name.as_str(), e.dir, e.size, e.room)).collect::<Vec<_>>(), [("", true, 0, Some(5000)), ("packs/aa/bb", false, 12, None)]);
        assert!(d.read("<html><p>Sign in</html>").is_err());
    }
}
