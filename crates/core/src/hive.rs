//! Reads a registry file of a Windows that is not running. Windows itself only opens such files
//! for administrators, and would write to them. This reads a copy in memory and nothing else.
//! Every offset comes from the file, so every one is checked.

use iterum_format::{Code, Error, Result};
use std::path::Path;

const BINS: usize = 0x1000;

pub struct Hive {
    data: Vec<u8>,
    /// It was not closed properly, and the newest changes could not all be read.
    pub behind: bool,
}
#[derive(Clone, Copy)]
pub struct Key<'a> {
    hive: &'a Hive,
    at: usize,
}
pub struct Value {
    pub name: String,
    pub kind: u32,
    pub data: Vec<u8>,
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
fn name_of(b: &[u8], narrow: bool) -> String {
    if narrow { b.iter().map(|c| *c as char).collect() } else { String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) }
}

impl Hive {
    /// Reads the file, and the changes Windows had noted beside it but not yet written into it.
    pub fn open(p: &Path) -> Result<Self> {
        let data = std::fs::read(p).map_err(|e| Error::from(e).at(p.display()))?;
        let logs: Vec<Vec<u8>> = ["LOG1", "LOG2"].iter().filter_map(|x| std::fs::read(p.with_file_name(format!("{}.{x}", p.file_name()?.to_string_lossy()))).ok()).collect();
        Self::parse(data, &logs).map_err(|e| e.at(p.display()))
    }
    pub fn parse(mut data: Vec<u8>, logs: &[Vec<u8>]) -> Result<Self> {
        let bad = || Error::new(Code::FormatUnsupported, "this is not a registry file");
        if data.len() < BINS || &data[..4] != b"regf" {
            return Err(bad());
        }
        let (a, b) = (u32_at(&data, 4).ok_or_else(bad)?, u32_at(&data, 8).ok_or_else(bad)?);
        let mut behind = false;
        if a != b {
            behind = !replay(&mut data, b, logs);
        }
        let h = Self { data, behind };
        h.root().ok_or_else(bad)?;
        Ok(h)
    }
    pub fn root(&self) -> Option<Key<'_>> {
        self.key(u32_at(&self.data, 0x24)?)
    }
    /// What a cell holds, without its length.
    fn cell(&self, at: u32) -> Option<&[u8]> {
        let p = BINS.checked_add(at as usize)?;
        let n = i32::from_le_bytes(self.data.get(p..p + 4)?.try_into().ok()?);
        // A positive length marks a free cell.
        let n = usize::try_from(n.checked_neg()?).ok()?;
        self.data.get(p + 4..p.checked_add(n)?)
    }
    fn key(&self, at: u32) -> Option<Key<'_>> {
        (self.cell(at)?.get(..2)? == b"nk").then_some(Key { hive: self, at: at as usize })
    }
}

/// Newer Windows notes changes in two log files, in numbered blocks of pages.
fn replay(data: &mut Vec<u8>, from: u32, logs: &[Vec<u8>]) -> bool {
    let mut blocks: Vec<(u32, &[u8])> = vec![];
    for l in logs {
        let mut at = 512;
        while l.get(at..at + 4).is_some_and(|s| s == b"HvLE") {
            let (Some(n), Some(seq)) = (u32_at(l, at + 4), u32_at(l, at + 12)) else { break };
            let Some(b) = l.get(at..at + n as usize).filter(|b| b.len() >= 40) else { break };
            blocks.push((seq, b));
            at += n as usize;
        }
    }
    blocks.sort_by_key(|b| b.0);
    let mut next = from;
    let mut last = 0;
    for (seq, b) in blocks {
        if seq != next {
            if seq < next {
                continue;
            }
            break;
        }
        let (Some(size), Some(pages)) = (u32_at(b, 16), u32_at(b, 20)) else { break };
        let mut from = 40 + pages as usize * 8;
        let mut writes = vec![];
        for p in 0..pages as usize {
            let (Some(at), Some(n)) = (u32_at(b, 40 + p * 8), u32_at(b, 44 + p * 8)) else { return false };
            let (Some(page), true) = (b.get(from..from + n as usize), at as u64 + n as u64 <= size as u64) else { return false };
            writes.push((BINS + at as usize, page));
            from += n as usize;
        }
        if size > 1 << 30 {
            return false;
        }
        data.resize(data.len().max(BINS + size as usize), 0);
        for (at, page) in writes {
            data[at..at + page.len()].copy_from_slice(page);
        }
        last = seq;
        next = seq.wrapping_add(1);
    }
    last != 0
}

impl<'a> Key<'a> {
    fn cell(&self) -> &'a [u8] {
        self.hive.cell(self.at as u32).unwrap_or(&[])
    }
    pub fn name(&self) -> String {
        let c = self.cell();
        let (Some(flags), Some(n)) = (u16_at(c, 2), u16_at(c, 0x48)) else { return String::new() };
        c.get(0x4c..0x4c + n as usize).map(|b| name_of(b, flags & 0x20 != 0)).unwrap_or_default()
    }
    pub fn keys(&self) -> Vec<Key<'a>> {
        let mut out = vec![];
        let c = self.cell();
        if u32_at(c, 0x14).unwrap_or(0) > 0 && let Some(l) = u32_at(c, 0x1c) {
            self.list(l, 0, &mut out);
        }
        out
    }
    fn list(&self, at: u32, depth: u8, out: &mut Vec<Key<'a>>) {
        let Some(c) = self.hive.cell(at) else { return };
        let (Some(kind), Some(n)) = (c.get(..2), u16_at(c, 2)) else { return };
        let step = if matches!(kind, b"lf" | b"lh") { 8 } else { 4 };
        for i in 0..n as usize {
            let Some(o) = u32_at(c, 4 + i * step) else { return };
            match kind {
                b"lf" | b"lh" | b"li" => out.extend(self.hive.key(o)),
                b"ri" if depth == 0 => self.list(o, 1, out),
                _ => return,
            }
        }
    }
    pub fn key(&self, path: &str) -> Option<Key<'a>> {
        path.split('\\').filter(|p| !p.is_empty()).try_fold(*self, |k, p| k.keys().into_iter().find(|x| x.name().eq_ignore_ascii_case(p)))
    }
    pub fn values(&self) -> Vec<Value> {
        let c = self.cell();
        let (Some(n), Some(l)) = (u32_at(c, 0x24), u32_at(c, 0x28)) else { return vec![] };
        let Some(list) = (n > 0).then(|| self.hive.cell(l)).flatten() else { return vec![] };
        list.chunks_exact(4).take(n as usize).filter_map(|o| self.value_at(u32::from_le_bytes(o.try_into().ok()?))).collect()
    }
    fn value_at(&self, at: u32) -> Option<Value> {
        let c = self.hive.cell(at).filter(|c| c.starts_with(b"vk"))?;
        let (n, size, data, kind, flags) = (u16_at(c, 2)? as usize, u32_at(c, 4)?, u32_at(c, 8)?, u32_at(c, 12)?, u16_at(c, 16)?);
        let name = name_of(c.get(20..20 + n)?, flags & 1 != 0);
        let len = (size & 0x7fff_ffff) as usize;
        let data = if size >> 31 == 1 { c.get(8..8 + len.min(4))?.to_vec() } else if len == 0 { vec![] } else { self.data(data, len)? };
        Some(Value { name, kind, data })
    }
    fn data(&self, at: u32, len: usize) -> Option<Vec<u8>> {
        let c = self.hive.cell(at)?;
        if len <= 16344 || !c.starts_with(b"db") {
            return c.get(..len).map(<[u8]>::to_vec);
        }
        let parts = self.hive.cell(u32_at(c, 4)?)?;
        let mut out = vec![];
        for i in 0..u16_at(c, 2)? as usize {
            let p = self.hive.cell(u32_at(parts, i * 4)?)?;
            out.extend_from_slice(p.get(..(len - out.len()).min(16344))?);
        }
        (out.len() == len).then_some(out)
    }
    pub fn raw(&self, name: &str) -> Option<Value> {
        self.values().into_iter().find(|v| v.name.eq_ignore_ascii_case(name))
    }
    pub fn text(&self, name: &str) -> Option<String> {
        self.raw(name).filter(|v| matches!(v.kind, 1 | 2)).map(|v| wide(&v.data))
    }
    pub fn number(&self, name: &str) -> Option<u32> {
        self.raw(name).filter(|v| v.kind == 4).and_then(|v| u32_at(&v.data, 0))
    }
}
/// Text as the registry stores it.
pub fn wide(d: &[u8]) -> String {
    name_of(d, false).trim_end_matches('\0').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::{RegKey, enums::RegType};

    fn made(dir: &Path) -> std::path::PathBuf {
        let f = dir.join("NTUSER.DAT");
        let k = RegKey::load_app_key(&f, true).unwrap();
        let (e, _) = k.create_subkey("Environment").unwrap();
        e.set_value("Path", &r"C:\Mine").unwrap();
        e.set_value("Größe", &7u32).unwrap();
        e.set_raw_value("Big", &winreg::RegValue { bytes: (0..40_000u32).map(|n| n as u8).collect(), vtype: RegType::REG_BINARY }).unwrap();
        for n in 0..1500u32 {
            k.create_subkey(format!(r"Many\k{n:04}")).unwrap().0.set_value("n", &n).unwrap();
        }
        k.create_subkey(r"Many\Übung").unwrap();
        drop((e, k));
        f
    }

    #[test]
    fn a_registry_file_made_by_windows_is_read_completely() {
        let d = tempfile::tempdir().unwrap();
        let h = Hive::open(&made(d.path())).unwrap();
        let r = h.root().unwrap();
        let e = r.key("environment").unwrap();
        assert_eq!((e.text("path").as_deref(), e.number("größe")), (Some(r"C:\Mine"), Some(7)));
        let big = e.raw("Big").unwrap().data;
        assert!(big.len() == 40_000 && big.iter().enumerate().all(|(n, b)| *b == n as u8));
        let many = r.key("Many").unwrap().keys();
        assert_eq!(many.len(), 1501);
        assert!(r.key(r"Many\k1234").unwrap().number("n") == Some(1234) && r.key(r"Many\Übung").is_some() && r.key(r"Many\nope").is_none());
    }

    #[test]
    fn damaged_files_are_refused_or_read_in_part_but_never_crash() {
        let d = tempfile::tempdir().unwrap();
        let good = std::fs::read(made(d.path())).unwrap();
        fn all(k: Key, depth: u32, n: &mut u32) {
            *n += 1;
            k.values();
            if depth < 40 && *n < 20_000 {
                k.keys().into_iter().for_each(|k| all(k, depth + 1, n));
            }
        }
        let mut x = 1u32;
        for _ in 0..300 {
            let mut b = good.clone();
            for _ in 0..20 {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = x as usize % b.len();
                b[at] = (x >> 24) as u8;
            }
            if let Ok(h) = Hive::parse(b, &[]) {
                all(h.root().unwrap(), 0, &mut 0);
            }
        }
        assert!(Hive::parse(good[..BINS + 10].to_vec(), &[]).is_err() && Hive::parse(b"regf".to_vec(), &[]).is_err());
    }

    #[test]
    fn changes_that_only_reached_the_log_are_added() {
        let d = tempfile::tempdir().unwrap();
        let f = made(d.path());
        let old = std::fs::read(&f).unwrap();
        RegKey::load_app_key(&f, true).unwrap().open_subkey_with_flags("Environment", winreg::enums::KEY_ALL_ACCESS).unwrap().set_value("Path", &r"C:\New").unwrap();
        let new = std::fs::read(&f).unwrap();
        // The old file, marked as unfinished, and a log with the pages that are different.
        let mut dirty = old.clone();
        let seq = u32_at(&old, 8).unwrap() + 1;
        dirty[4..8].copy_from_slice(&(seq + 1).to_le_bytes());
        dirty[8..12].copy_from_slice(&seq.to_le_bytes());
        assert!(Hive::parse(dirty.clone(), &[]).unwrap().behind);
        let pages: Vec<usize> = (BINS..new.len()).step_by(4096).filter(|p| old.get(*p..p + 4096) != new.get(*p..p + 4096)).collect();
        let mut e = b"HvLE".to_vec();
        e.extend([0u8; 8]);
        e.extend(seq.to_le_bytes());
        e.extend(((new.len() - BINS) as u32).to_le_bytes());
        e.extend((pages.len() as u32).to_le_bytes());
        e.extend([0u8; 16]);
        pages.iter().for_each(|p| e.extend([((p - BINS) as u32).to_le_bytes(), 4096u32.to_le_bytes()].concat()));
        pages.iter().for_each(|p| e.extend(&new[*p..p + 4096]));
        let n = e.len() as u32;
        e[4..8].copy_from_slice(&n.to_le_bytes());
        let h = Hive::parse(dirty, &[[vec![0; 512], e].concat()]).unwrap();
        assert_eq!((h.behind, h.root().unwrap().key("Environment").unwrap().text("Path").as_deref()), (false, Some(r"C:\New")));
    }
}
