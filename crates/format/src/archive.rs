//! One file to carry: the same sealed objects behind each other, with a list at the end.
//! It can be split for drives that cannot hold large files.

use crate::repo::{Repo, Snapshot};
use crate::store::{Storage, read_only, valid_name};
use crate::{Error, Result};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const START: &[u8; 8] = b"PCBKAR01";
const END: &[u8; 8] = b"PCBKEND1";
const FOOT: usize = 8 + 4 + 32 + 8;

/// The first part keeps the name it was given; the next ones add `.002`, `.003` and so on.
pub fn volume(path: &Path, n: usize) -> PathBuf {
    if n == 0 {
        return path.into();
    }
    let mut s = path.as_os_str().to_owned();
    s.push(format!(".{:03}", n + 1));
    s.into()
}

struct Split {
    path: PathBuf,
    limit: u64,
    files: Vec<PathBuf>,
    at: Option<BufWriter<File>>,
    in_part: u64,
    total: u64,
}
impl Split {
    fn close(&mut self) -> std::io::Result<()> {
        if let Some(mut f) = self.at.take() {
            f.flush()?;
            f.get_ref().sync_all()?;
        }
        Ok(())
    }
    fn write(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            if self.at.is_none() || self.in_part >= self.limit {
                self.close()?;
                let p = volume(&self.path, self.files.len());
                self.at = Some(BufWriter::with_capacity(1 << 20, File::create_new(&p).map_err(|e| Error::from(e).at(p.display()))?));
                self.files.push(p);
                self.in_part = 0;
            }
            let n = data.len().min((self.limit - self.in_part).min(usize::MAX as u64) as usize);
            self.at.as_mut().expect("opened above").write_all(&data[..n])?;
            self.in_part += n as u64;
            self.total += n as u64;
            data = &data[n..];
        }
        Ok(())
    }
}

/// Packs the snapshots into `path`. Nothing is unsealed or sealed again. Existing files are never replaced.
pub fn export(repo: &Repo, snaps: &[Snapshot], path: &Path, limit: Option<u64>, progress: &dyn Fn(u64, u64)) -> Result<Vec<PathBuf>> {
    let mut out = Split { path: path.into(), limit: limit.unwrap_or(u64::MAX).max(1 << 20), files: vec![], at: None, in_part: 0, total: 0 };
    let r = write_all(repo, snaps, &mut out, progress);
    match r {
        Ok(()) => Ok(out.files),
        Err(e) => {
            out.at = None;
            for f in &out.files {
                let _ = std::fs::remove_file(f); // Only parts this call created.
            }
            Err(e)
        }
    }
}

fn write_all(repo: &Repo, snaps: &[Snapshot], out: &mut Split, progress: &dyn Fn(u64, u64)) -> Result<()> {
    let store = repo.storage();
    let (packs, index_name, index) = repo.parts_for(snaps)?;
    let total: u64 = packs.iter().map(|p| p.1).sum();
    let mut toc: Vec<u8> = Vec::new();
    let mut count = 0u32;
    out.write(START)?;
    let mut add = |out: &mut Split, name: &str, data: &[u8]| -> Result<()> {
        let n = (name.len() as u16).to_le_bytes();
        out.write(&[b"E".as_slice(), &n, &(data.len() as u64).to_le_bytes(), name.as_bytes()].concat())?;
        toc.extend(n);
        toc.extend(name.as_bytes());
        toc.extend(out.total.to_le_bytes());
        toc.extend((data.len() as u64).to_le_bytes());
        toc.extend(blake3::hash(data).as_bytes());
        count += 1;
        out.write(data)
    };
    add(out, "config", &store.get("config")?)?;
    for s in snaps {
        let n = format!("snapshots/{}", s.hex());
        add(out, &n, &store.get(&n)?)?;
    }
    add(out, &index_name, &index)?;
    let mut done = 0;
    for (n, size) in &packs {
        add(out, n, &store.get(n)?)?;
        done += size;
        progress(done, total);
    }
    let list = [count.to_le_bytes().as_slice(), &toc].concat();
    let at = out.total;
    out.write(&list)?;
    out.write(&at.to_le_bytes())?;
    out.write(&(list.len() as u32).to_le_bytes())?;
    out.write(blake3::hash(&list).as_bytes())?;
    out.write(END)?;
    out.close()?;
    Ok(())
}

struct Parts {
    files: Vec<(File, u64)>,
    total: u64,
}
impl Parts {
    fn read(&mut self, mut at: u64, len: usize) -> Result<Vec<u8>> {
        if at.checked_add(len as u64).is_none_or(|e| e > self.total) {
            return Err(Error::corrupt("the backup file is cut short"));
        }
        let mut out = vec![0; len];
        let mut done = 0;
        for (f, size) in &mut self.files {
            if done == len {
                break;
            }
            if at >= *size {
                at -= *size;
                continue;
            }
            let n = (len - done).min((*size - at) as usize);
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut out[done..done + n])?;
            done += n;
            at = 0;
        }
        Ok(out)
    }
}

/// An archive opened as read-only storage.
pub struct Archive {
    path: PathBuf,
    parts: Mutex<Parts>,
    names: BTreeMap<String, (u64, u64)>,
    /// The list at the end was unreadable, so the file was read from the start instead.
    pub salvaged: bool,
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self> {
        let mut files = Vec::new();
        let mut total = 0;
        while let Ok(f) = File::open(volume(path, files.len())) {
            let n = f.metadata()?.len();
            total += n;
            files.push((f, n));
        }
        if files.is_empty() {
            return Err(Error::from(File::open(path).expect_err("nothing could be opened")).at(path.display()));
        }
        let mut parts = Parts { files, total };
        if parts.read(0, 8).ok().as_deref() != Some(START) {
            return Err(Error::corrupt("this is not a backup file"));
        }
        let (names, salvaged) = match read_list(&mut parts) {
            Ok(n) => (n, false),
            Err(e) => {
                let n = scan(&mut parts);
                if !n.contains_key("config") {
                    return Err(e);
                }
                (n, true)
            }
        };
        Ok(Self { path: path.into(), parts: Mutex::new(parts), names, salvaged })
    }
    fn entry(&self, name: &str) -> Result<(u64, u64)> {
        self.names.get(name).copied().ok_or_else(|| Error::corrupt(format!("{name} is missing from the backup file. A part of it may be missing")))
    }
}

fn read_list(p: &mut Parts) -> Result<BTreeMap<String, (u64, u64)>> {
    let short = || Error::corrupt("the backup file is incomplete. If it was split, put all parts in one folder");
    let end = p.total.checked_sub(FOOT as u64).ok_or_else(short)?;
    let foot = p.read(end, FOOT)?;
    if &foot[44..] != END {
        return Err(short());
    }
    let at = u64::from_le_bytes(foot[..8].try_into().expect("8 bytes"));
    let len = u32::from_le_bytes(foot[8..12].try_into().expect("4 bytes"));
    if at.checked_add(len as u64) != Some(end) {
        return Err(short());
    }
    let list = p.read(at, len as usize)?;
    if blake3::hash(&list).as_bytes() != &foot[12..44] {
        return Err(Error::corrupt("the list inside the backup file is damaged"));
    }
    let mut b = list.get(4..).ok_or_else(short)?;
    let mut names = BTreeMap::new();
    while !b.is_empty() {
        let n = u16::from_le_bytes(b.get(..2).ok_or_else(short)?.try_into().expect("2 bytes")) as usize;
        let e = b.get(2..2 + n + 48).ok_or_else(short)?;
        let name = std::str::from_utf8(&e[..n]).ok().filter(|n| valid_name(n)).ok_or_else(|| Error::corrupt("a name in the backup file is not valid"))?;
        let g = |i: usize| u64::from_le_bytes(e[n + i..n + i + 8].try_into().expect("8 bytes"));
        if g(0).checked_add(g(8)).is_none_or(|e| e > at) {
            return Err(short());
        }
        names.insert(name.to_string(), (g(0), g(8)));
        b = &b[2 + n + 48..];
    }
    Ok(names)
}

/// Walks a cut-off file from the start and keeps whatever is whole.
fn scan(p: &mut Parts) -> BTreeMap<String, (u64, u64)> {
    let mut names = BTreeMap::new();
    let mut at = 8u64;
    while let Ok(h) = p.read(at, 11) {
        let n = u16::from_le_bytes([h[1], h[2]]) as u64;
        let len = u64::from_le_bytes(h[3..].try_into().expect("8 bytes"));
        let data = at + 11 + n;
        let Some(next) = data.checked_add(len) else { break };
        if h[0] != b'E' || next > p.total {
            break;
        }
        match p.read(at + 11, n as usize).ok().and_then(|n| String::from_utf8(n).ok()).filter(|n| valid_name(n)) {
            Some(name) => names.insert(name, (data, len)),
            None => break,
        };
        at = next;
    }
    names
}

impl Storage for Archive {
    fn put(&self, _: &str, _: &[u8]) -> Result<()> {
        read_only()
    }
    fn put_new(&self, _: &str, _: &[u8]) -> Result<bool> {
        read_only()
    }
    fn delete(&self, _: &str) -> Result<()> {
        read_only()
    }
    fn get(&self, name: &str) -> Result<Vec<u8>> {
        let (at, len) = self.entry(name)?;
        self.parts.lock().unwrap().read(at, len as usize)
    }
    fn get_range(&self, name: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        let (at, size) = self.entry(name)?;
        if offset.checked_add(len as u64).is_none_or(|e| e > size) {
            return Err(Error::corrupt(format!("{name} is cut short")));
        }
        self.parts.lock().unwrap().read(at + offset, len)
    }
    fn list(&self, prefix: &str) -> Result<Vec<(String, u64)>> {
        Ok(self.names.iter().filter(|(n, _)| n.starts_with(prefix)).map(|(n, (_, l))| (n.clone(), *l)).collect())
    }
    fn describe(&self) -> String {
        self.path.display().to_string()
    }
}
