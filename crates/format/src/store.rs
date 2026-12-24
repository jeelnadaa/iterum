//! Where encrypted objects live. A provider sees names, sizes and sealed bytes, never a key.

use crate::{Code, Error, Result, crypto};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub trait Storage: Send + Sync {
    /// All or nothing: a reader never sees half an object.
    fn put(&self, name: &str, data: &[u8]) -> Result<()>;
    /// Only if nothing has that name yet. `false` means something has.
    fn put_new(&self, name: &str, data: &[u8]) -> Result<bool>;
    fn get(&self, name: &str) -> Result<Vec<u8>>;
    fn get_range(&self, name: &str, offset: u64, len: usize) -> Result<Vec<u8>>;
    /// From the drive itself, not from the copy Windows keeps in memory. For checks.
    fn get_fresh(&self, name: &str) -> Result<Vec<u8>> {
        self.get(name)
    }
    /// Names and sizes of everything under a folder such as `packs/`.
    fn list(&self, prefix: &str) -> Result<Vec<(String, u64)>>;
    fn delete(&self, name: &str) -> Result<()>;
    /// Every read is a round trip, so read ahead.
    fn is_remote(&self) -> bool {
        false
    }
    /// Room left, when it can be known.
    fn free_space(&self) -> Option<u64> {
        None
    }
    fn describe(&self) -> String;
}

/// Names are made by this crate, but a listing comes from outside.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() < 200 && name.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.'))
}

#[cfg(not(windows))]
fn uncached(p: &Path) -> std::io::Result<Vec<u8>> {
    fs::read(p)
}
/// Reads around the memory cache, which needs blocks and buffers of whole sectors.
#[cfg(windows)]
fn uncached(p: &Path) -> std::io::Result<Vec<u8>> {
    use std::os::windows::fs::{FileExt, OpenOptionsExt};
    const SECTOR: usize = 4096;
    const BLOCK: usize = 4 << 20;
    const NO_BUFFERING: u32 = 0x2000_0000;
    let f = OpenOptions::new().read(true).custom_flags(NO_BUFFERING).open(p)?;
    let mut raw = vec![0u8; BLOCK + SECTOR];
    let skip = raw.as_ptr().align_offset(SECTOR);
    let buf = &mut raw[skip..skip + BLOCK];
    let mut out = Vec::with_capacity(f.metadata()?.len() as usize);
    loop {
        let n = f.seek_read(buf, out.len() as u64)?;
        out.extend_from_slice(&buf[..n]);
        if n < BLOCK {
            return Ok(out);
        }
    }
}

/// A folder on a drive, a USB stick or a network share.
pub struct LocalDir {
    root: PathBuf,
}

impl LocalDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    fn path(&self, name: &str) -> Result<PathBuf> {
        if !valid_name(name) {
            return Err(Error::corrupt(format!("“{name}” is not a valid object name")));
        }
        Ok(self.root.join(name))
    }
    fn write_temp(&self, target: &Path, data: &[u8]) -> Result<PathBuf> {
        fs::create_dir_all(target.parent().expect("every object is inside the folder"))?;
        let tmp = target.with_file_name(format!("{}.part", crypto::hex(&crypto::random::<8>())));
        let written = File::create(&tmp).and_then(|mut f| f.write_all(data).and_then(|()| f.sync_all()));
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(tmp)
    }
}

impl Storage for LocalDir {
    fn put(&self, name: &str, data: &[u8]) -> Result<()> {
        let to = self.path(name)?;
        let tmp = self.write_temp(&to, data)?;
        fs::rename(&tmp, &to).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.into()
        })
    }
    fn put_new(&self, name: &str, data: &[u8]) -> Result<bool> {
        let to = self.path(name)?;
        fs::create_dir_all(to.parent().expect("inside the folder"))?;
        match OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut f) => {
                f.write_all(data)?;
                f.sync_all()?;
                Ok(true)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
    fn get(&self, name: &str) -> Result<Vec<u8>> {
        fs::read(self.path(name)?).map_err(|e| Error::from(e).at(name))
    }
    fn get_fresh(&self, name: &str) -> Result<Vec<u8>> {
        // Some drives and shares cannot do this. The ordinary way still proves that it opens.
        uncached(&self.path(name)?).or_else(|_| self.get(name))
    }
    fn get_range(&self, name: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        let mut f = File::open(self.path(name)?).map_err(|e| Error::from(e).at(name))?;
        f.seek(SeekFrom::Start(offset))?;
        let mut b = Vec::with_capacity(len.min(64 << 20));
        f.take(len as u64).read_to_end(&mut b)?;
        if b.len() != len {
            return Err(Error::corrupt(format!("{name} is cut short")));
        }
        Ok(b)
    }
    fn list(&self, prefix: &str) -> Result<Vec<(String, u64)>> {
        let mut out = Vec::new();
        let mut todo = vec![prefix.trim_end_matches('/').to_string()];
        while let Some(at) = todo.pop() {
            let dir = if at.is_empty() { self.root.clone() } else { self.path(&at)? };
            let entries = match fs::read_dir(&dir) {
                Ok(e) => e,
                Err(e) if e.kind() == ErrorKind::NotFound && self.root.exists() => continue,
                Err(e) => return Err(Error::from(e).at(dir.display())),
            };
            for e in entries {
                let e = e?;
                let Some(n) = e.file_name().to_str().map(|n| if at.is_empty() { n.to_string() } else { format!("{at}/{n}") }) else { continue };
                let t = e.file_type()?;
                if t.is_dir() && valid_name(&n) {
                    todo.push(n);
                } else if t.is_file() && valid_name(&n) && !n.ends_with(".part") {
                    out.push((n, e.metadata()?.len()));
                }
            }
        }
        out.sort();
        Ok(out)
    }
    fn delete(&self, name: &str) -> Result<()> {
        match fs::remove_file(self.path(name)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
    fn describe(&self) -> String {
        self.root.display().to_string()
    }
}

/// Used while a backup is only being looked at.
pub fn read_only<T>() -> Result<T> {
    Err(Error::new(Code::PolicyBlocked, "this backup is open for reading only"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_around_the_cache_gives_the_same_bytes() {
        let d = tempfile::tempdir().unwrap();
        for n in [0, 1, 4095, 4096, 4097, (4 << 20) - 1, 4 << 20, (4 << 20) + 5, (9 << 20) + 4096] {
            let b: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            let p = d.path().join("x");
            fs::write(&p, &b).unwrap();
            assert!(uncached(&p).unwrap() == b, "{n}");
        }
    }
    #[test]
    fn a_folder_keeps_objects_and_ignores_strangers() {
        let d = tempfile::tempdir().unwrap();
        let s = LocalDir::new(d.path());
        s.put("packs/ab/cd", b"one").unwrap();
        s.put("packs/ab/cd", b"two").unwrap();
        assert!(s.put_new("lock", b"x").unwrap());
        assert!(!s.put_new("lock", b"y").unwrap());
        fs::write(d.path().join("packs").join("Copy of cd (1).txt"), b"cloud sync leftovers").unwrap();
        assert_eq!(s.list("packs/").unwrap(), [("packs/ab/cd".to_string(), 3)]);
        assert_eq!(s.get_range("packs/ab/cd", 1, 2).unwrap(), b"wo");
        assert!(s.get_range("packs/ab/cd", 1, 9).is_err());
        assert!(s.list("snapshots/").unwrap().is_empty());
        s.delete("lock").unwrap();
        s.delete("lock").unwrap();
    }

    #[test]
    fn names_cannot_climb_out() {
        let d = tempfile::tempdir().unwrap();
        let s = LocalDir::new(d.path().join("in"));
        for n in ["../out", "a/../../out", "/abs", "c:\\x", "a//b", "A", "a\\b", ""] {
            assert!(s.put(n, b"x").is_err(), "{n}");
        }
    }
}
