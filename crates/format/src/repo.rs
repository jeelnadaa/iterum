//! A repository: packs of sealed chunks, indexes that say where each chunk is, and snapshots.

use crate::crypto::{self, HEADER, Key, Kdf, Kind, TAG, header, object_key, seal_object};
use crate::keys::{Lock, RecoveryKey};
use crate::store::Storage;
use crate::tree::{Change, ChunkId, Difference, Node, NodeKind, Tree};
use crate::{Code, Error, Result, now};
use rayon::prelude::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub const CHUNK_MIN: usize = 256 * 1024;
pub const CHUNK_AVG: usize = 1024 * 1024;
pub const CHUNK_MAX: usize = 4 * 1024 * 1024;
const PACK_TARGET: usize = 32 * 1024 * 1024;
/// Finished packs are listed this often, so an interrupted run loses little work.
const PACKS_PER_INDEX: usize = 8;
const FOOTER: u64 = 1 << 63;
const LOCK_STALE: i64 = 10 * 60;

/// Something stored as chunks outside the folder trees.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Blob {
    pub size: u64,
    pub content: Vec<ChunkId>,
}

/// One folder the user chose, and what it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Root {
    /// `loc:documents`. Items refer to this, never to the old path.
    pub location: String,
    pub name: String,
    pub original: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_folder: Option<String>,
    /// Which drive it was on, for recognising that drive again.
    #[serde(default)]
    pub volume: serde_json::Value,
    pub tree: ChunkId,
    /// The choice was a single file. It is the only thing in `tree`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single: bool,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    pub new_files: u64,
    pub changed_files: u64,
    /// What this snapshot added to the storage, after compression.
    pub added: u64,
    pub problems: u64,
    pub seconds: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub schema: u32,
    #[serde(with = "crypto::hex32")]
    pub id: [u8; 32],
    pub time: i64,
    #[serde(default)]
    pub parent: Option<ChunkId>,
    #[serde(default)]
    pub name: String,
    pub computer: String,
    pub user: String,
    pub made_with: String,
    pub roots: Vec<Root>,
    pub stats: Stats,
    /// Larger records by name: `manifest`, `coverage`, `problems`, `settings`, `vault`.
    #[serde(default)]
    pub records: BTreeMap<String, Blob>,
    /// Fields from a newer version travel along untouched.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

impl Snapshot {
    /// Made between two whole backups, soon after something changed. It is complete, but everything
    /// besides the changed files is as old as the backup before.
    pub fn is_quick(&self) -> bool {
        self.other.get("quick").is_some_and(|q| q == true)
    }
    pub fn hex(&self) -> String {
        crypto::hex(&self.id)
    }
    /// Nothing failed. Only then may it be called complete.
    pub fn is_complete(&self) -> bool {
        self.stats.problems == 0
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mark", rename_all = "snake_case")]
enum Mark {
    Pin { snapshot: ChunkId },
    Trash { snapshot: ChunkId, time: i64 },
}

#[derive(Clone, Copy, Debug)]
struct Place {
    pack: u32,
    offset: u32,
    len: u32,
    raw: u32,
}

#[derive(Default)]
struct Index {
    packs: Vec<([u8; 32], u64)>,
    chunks: HashMap<ChunkId, Place>,
}

pub struct Repo {
    store: Arc<dyn Storage>,
    lock: RwLock<Lock>,
    key: Key,
    chunk_key: Key,
    index: RwLock<Index>,
    /// Recently read stretches of packs, for remote storage.
    window: Mutex<VecDeque<Window>>,
    pub bytes_read: AtomicU64,
}
type Window = (u32, u64, Arc<Vec<u8>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "depth")]
pub enum Depth {
    /// Structure: every pack is there, every folder opens, every chunk is listed.
    Quick,
    /// Reads and authenticates everything.
    Full,
    /// Quick, and one of `of` equal shares of the data.
    Part { n: u32, of: u32 },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Verdict {
    pub packs: u64,
    pub bytes: u64,
    pub damaged_chunks: Vec<ChunkId>,
    /// `(snapshot, path)` of everything that can no longer be brought back whole.
    pub affected: Vec<(String, String)>,
    pub unreadable_snapshots: Vec<String>,
}
impl Verdict {
    pub fn is_good(&self) -> bool {
        self.damaged_chunks.is_empty() && self.affected.is_empty() && self.unreadable_snapshots.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keep {
    pub last: usize,
    pub daily: usize,
    pub weekly: usize,
    pub monthly: usize,
}
impl Default for Keep {
    fn default() -> Self {
        Self { last: 3, daily: 7, weekly: 4, monthly: 12 }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cleanup {
    pub snapshots: usize,
    pub packs: usize,
    pub bytes: u64,
}

fn pack_name(id: &[u8; 32]) -> String {
    let h = crypto::hex(id);
    format!("packs/{}/{h}", &h[..2])
}

impl Repo {
    pub fn exists(store: &dyn Storage) -> Result<bool> {
        Ok(store.list("")?.iter().any(|(n, _)| n == "config"))
    }

    pub fn init(store: Arc<dyn Storage>, passphrase: &str, kdf: Kdf) -> Result<(Self, RecoveryKey)> {
        let rk = RecoveryKey::random();
        Ok((Self::init_with(store, passphrase, kdf, &rk)?, rk))
    }
    pub fn init_with(store: Arc<dyn Storage>, passphrase: &str, kdf: Kdf, rk: &RecoveryKey) -> Result<Self> {
        let (lock, key) = Lock::create_with(passphrase, kdf, rk)?;
        if !store.put_new("config", &serde_json::to_vec_pretty(&lock)?)? {
            return Err(Error::new(Code::PreexistingItem, "there is already a backup in this place"));
        }
        Ok(Self::with(store, lock, key, Index::default()))
    }

    pub fn read_lock(store: &dyn Storage) -> Result<Lock> {
        let lock: Lock = serde_json::from_slice(&store.get("config").map_err(|e| match e.code {
            Code::NeverSeen => Error::new(Code::NeverSeen, "there is no backup in this place"),
            _ => e,
        })?)?;
        crypto::check_version(lock.format)?;
        Ok(lock)
    }

    pub fn open(store: Arc<dyn Storage>, passphrase: &str) -> Result<Self> {
        let lock = Self::read_lock(&*store)?;
        let key = lock.open(passphrase)?;
        Self::open_with_key(store, key)
    }
    pub fn open_with_recovery(store: Arc<dyn Storage>, rk: &RecoveryKey) -> Result<Self> {
        let lock = Self::read_lock(&*store)?;
        let key = lock.open_with_recovery(rk)?;
        Self::open_with_key(store, key)
    }
    /// For a key kept by Windows for scheduled backups.
    pub fn open_with_key(store: Arc<dyn Storage>, key: Key) -> Result<Self> {
        let lock = Self::read_lock(&*store)?;
        let r = Self::with(store, lock, key, Index::default());
        r.load_index()?;
        Ok(r)
    }

    fn with(store: Arc<dyn Storage>, lock: Lock, key: Key, index: Index) -> Self {
        let chunk_key = key.derive("pcbk 1 chunk names", &[]);
        Self { store, lock: RwLock::new(lock), key, chunk_key, index: RwLock::new(index), window: Mutex::default(), bytes_read: AtomicU64::new(0) }
    }

    pub fn id(&self) -> String {
        crypto::hex(&self.lock.read().unwrap().id)
    }
    pub fn key(&self) -> &Key {
        &self.key
    }
    pub fn storage(&self) -> &Arc<dyn Storage> {
        &self.store
    }
    pub fn has_recovery_key(&self) -> bool {
        self.lock.read().unwrap().by_recovery_key.is_some()
    }
    /// Proves the person still knows it, without opening anything again.
    pub fn check_passphrase(&self, passphrase: &str) -> Result<()> {
        self.lock.read().unwrap().open(passphrase).map(|_| ())
    }
    pub fn check_recovery(&self, rk: &RecoveryKey) -> Result<()> {
        self.lock.read().unwrap().open_with_recovery(rk).map(|_| ())
    }
    pub fn change_passphrase(&self, new: &str, kdf: Kdf) -> Result<()> {
        let mut l = self.lock.read().unwrap().clone();
        l.set_passphrase(&self.key, new, kdf)?;
        self.save_lock(l)
    }
    pub fn set_recovery(&self, rk: &RecoveryKey) -> Result<()> {
        let mut l = self.lock.read().unwrap().clone();
        l.set_recovery(&self.key, rk);
        self.save_lock(l)
    }
    fn save_lock(&self, l: Lock) -> Result<()> {
        self.store.put("config", &serde_json::to_vec_pretty(&l)?)?;
        *self.lock.write().unwrap() = l;
        Ok(())
    }

    // ---- index -----------------------------------------------------------------------

    pub fn load_index(&self) -> Result<()> {
        let names = self.store.list("index/")?;
        let parts: Vec<Result<Vec<u8>>> = names
            .par_iter()
            .map(|(n, _)| {
                let id = crypto::unhex(n.trim_start_matches("index/"))?;
                crypto::open_object(&self.key, Kind::Index, &id, &self.store.get(n)?).map_err(|e| e.at("index"))
            })
            .collect();
        let mut ix = Index::default();
        let mut broken = false;
        for p in parts {
            broken |= p.and_then(|p| read_index(&p, &mut ix)).is_err();
        }
        *self.index.write().unwrap() = ix;
        // Packs describe themselves, so a lost or damaged index costs time and nothing else.
        if broken {
            self.rebuild_index()?;
        }
        Ok(())
    }

    /// Reads the list at the end of every pack again.
    pub fn rebuild_index(&self) -> Result<()> {
        let packs = self.store.list("packs/")?;
        let found: Vec<_> = packs
            .par_iter()
            .filter_map(|(n, size)| {
                let id = crypto::unhex(n.rsplit('/').next()?).ok()?;
                Some((id, *size, self.read_footer(&id, *size).ok()?))
            })
            .collect();
        let mut ix = Index::default();
        for (id, size, chunks) in found {
            ix.add(id, size, &chunks);
        }
        *self.index.write().unwrap() = ix;
        Ok(())
    }

    fn read_footer(&self, id: &[u8; 32], size: u64) -> Result<Vec<(ChunkId, u32, u32, u32)>> {
        let name = pack_name(id);
        let short = || Error::corrupt("a pack is cut short");
        let len = self.store.get_range(&name, size.checked_sub(4).ok_or_else(short)?, 4)?;
        let len = u32::from_le_bytes(len.try_into().expect("4 bytes")) as u64;
        let at = size.checked_sub(4 + len).filter(|a| *a >= HEADER as u64).ok_or_else(short)?;
        let sealed = self.store.get_range(&name, at, len as usize)?;
        let plain = object_key(&self.key, Kind::Pack, id).open(FOOTER, &header(Kind::Pack, id), &sealed)?;
        read_entries(&plain)
    }

    fn write_index(&self, packs: &[Packed]) -> Result<()> {
        if packs.is_empty() {
            return Ok(());
        }
        let mut b = Vec::new();
        for p in packs {
            b.extend(p.id);
            b.extend(p.size.to_le_bytes());
            b.extend((p.chunks.len() as u32).to_le_bytes());
            b.extend(write_entries(&p.chunks));
        }
        let id = crypto::random();
        self.store.put(&format!("index/{}", crypto::hex(&id)), &seal_object(&self.key, Kind::Index, &id, &b))
    }

    /// Replaces every index with one that lists exactly what is in memory now.
    fn consolidate_index(&self) -> Result<()> {
        let old = self.store.list("index/")?;
        let packs = {
            let ix = self.index.read().unwrap();
            let mut by: Vec<Packed> = ix.packs.iter().map(|(id, size)| Packed { id: *id, size: *size, chunks: vec![] }).collect();
            for (c, p) in &ix.chunks {
                by[p.pack as usize].chunks.push((*c, p.offset, p.len, p.raw));
            }
            by.retain(|p| !p.chunks.is_empty());
            by
        };
        for part in packs.chunks(4096) {
            self.write_index(part)?;
        }
        for (n, _) in old {
            self.store.delete(&n)?;
        }
        Ok(())
    }

    pub fn has(&self, c: &ChunkId) -> bool {
        self.index.read().unwrap().chunks.contains_key(c)
    }
    pub fn has_all(&self, c: &[ChunkId]) -> bool {
        let ix = self.index.read().unwrap();
        c.iter().all(|c| ix.chunks.contains_key(c))
    }
    /// What the storage holds, in bytes.
    pub fn stored(&self) -> u64 {
        self.index.read().unwrap().packs.iter().map(|p| p.1).sum()
    }
    pub fn name_of(&self, data: &[u8]) -> ChunkId {
        ChunkId(self.chunk_key.hash(data))
    }

    // ---- reading ---------------------------------------------------------------------

    pub fn chunk(&self, c: &ChunkId) -> Result<Vec<u8>> {
        let (p, id) = {
            let ix = self.index.read().unwrap();
            let p = *ix.chunks.get(c).ok_or_else(|| Error::corrupt("a piece of the backup is missing"))?;
            (p, ix.packs[p.pack as usize].0)
        };
        let sealed = self.pack_bytes(&p, &id)?;
        self.bytes_read.fetch_add(p.len as u64, Ordering::Relaxed);
        self.open_chunk(&id, p.offset, &sealed, c)
    }

    fn pack_bytes(&self, p: &Place, id: &[u8; 32]) -> Result<Vec<u8>> {
        let (from, len) = (p.offset as u64, p.len as usize);
        if !self.store.is_remote() {
            return self.store.get_range(&pack_name(id), from, len);
        }
        let cut = |start: u64, w: &[u8]| w[(from - start) as usize..][..len].to_vec();
        if let Some((_, s, w)) = self.window.lock().unwrap().iter().find(|(n, s, w)| *n == p.pack && *s <= from && from + len as u64 <= s + w.len() as u64) {
            return Ok(cut(*s, w));
        }
        let size = self.index.read().unwrap().packs[p.pack as usize].1;
        let want = (len as u64).max(8 << 20).min(size.saturating_sub(from)) as usize;
        let w = Arc::new(self.store.get_range(&pack_name(id), from, want.max(len))?);
        let mut q = self.window.lock().unwrap();
        q.push_back((p.pack, from, w.clone()));
        if q.len() > 8 {
            q.pop_front();
        }
        Ok(cut(from, &w))
    }

    /// The position in the pack is the counter, so a moved chunk does not open either.
    fn open_chunk(&self, pack: &[u8; 32], offset: u32, sealed: &[u8], name: &ChunkId) -> Result<Vec<u8>> {
        let plain = crypto::unsqueeze(&object_key(&self.key, Kind::Pack, pack).open(offset as u64, &header(Kind::Pack, pack), sealed)?)?;
        if self.name_of(&plain) != *name {
            return Err(Error::corrupt("a piece of the backup does not match its name"));
        }
        Ok(plain)
    }

    pub fn read_blob(&self, b: &Blob) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(b.size.min(64 << 20) as usize);
        for c in &b.content {
            out.extend(self.chunk(c)?);
            if out.len() > crypto::MAX_RECORD {
                return Err(Error::corrupt("a record is larger than allowed"));
            }
        }
        Ok(out)
    }
    /// A named record of a snapshot, or the default when that snapshot has none.
    pub fn record<T: DeserializeOwned + Default>(&self, s: &Snapshot, name: &str) -> Result<T> {
        match s.records.get(name) {
            Some(b) => Ok(serde_json::from_slice(&self.read_blob(b)?).map_err(|e| Error::from(e).at(name))?),
            None => Ok(T::default()),
        }
    }

    pub fn tree(&self, id: &ChunkId) -> Result<Tree> {
        let mut t: Tree = serde_json::from_slice(&self.chunk(id)?)?;
        // A long folder list is itself split up: the first record then only points to the rest.
        if let [Node { name, kind: NodeKind::File, content, size, .. }] = t.nodes.as_slice()
            && name.is_empty()
        {
            t = serde_json::from_slice(&self.read_blob(&Blob { size: *size, content: content.clone() })?)?;
        }
        Ok(t)
    }

    /// Finds one entry by its path inside a root, `/` between names, ignoring case as Windows does.
    pub fn find(&self, root: &ChunkId, path: &str) -> Result<Option<Node>> {
        let mut at = Node { kind: NodeKind::Dir, tree: Some(*root), ..Default::default() };
        for part in path.split('/').filter(|p| !p.is_empty()) {
            let Some(t) = at.tree else { return Ok(None) };
            let t = self.tree(&t)?;
            let low = part.to_lowercase();
            let i = t.nodes.iter().position(|n| n.name == part).or_else(|| t.nodes.iter().position(|n| n.name.to_lowercase() == low));
            match i {
                Some(i) => at = t.nodes[i].clone(),
                None => return Ok(None),
            }
        }
        Ok(Some(at))
    }

    /// Visits everything below `root`, folders before their contents. Return `false` to stay out of a folder.
    pub fn walk(&self, root: &ChunkId, see: &mut dyn FnMut(&str, &Node) -> Result<bool>) -> Result<()> {
        self.walk_from(root, "", 0, see)
    }
    fn walk_from(&self, id: &ChunkId, at: &str, depth: usize, see: &mut dyn FnMut(&str, &Node) -> Result<bool>) -> Result<()> {
        if depth > 512 {
            return Err(Error::corrupt("the folders are nested too deeply"));
        }
        for n in self.tree(id).map_err(|e| e.at(at))?.nodes {
            let p = if at.is_empty() { n.name.clone() } else { format!("{at}/{}", n.name) };
            if see(&p, &n)?
                && let Some(t) = &n.tree
            {
                self.walk_from(t, &p, depth + 1, see)?;
            }
        }
        Ok(())
    }

    /// Writes a file's content and proves it is the file that was backed up.
    pub fn read_file(&self, n: &Node, out: &mut dyn Write) -> Result<()> {
        if !n.is_saved() {
            return Err(Error::new(n.problem.unwrap_or(Code::NeverSeen), "this file’s content was not saved"));
        }
        let mut h = blake3::Hasher::new();
        // Reading and unsealing side by side, writing in order.
        for group in n.content.chunks(8) {
            for part in group.par_iter().map(|c| self.chunk(c)).collect::<Vec<_>>() {
                let part = part?;
                h.update(&part);
                out.write_all(&part)?;
            }
        }
        match n.hash {
            Some(want) if want.0 != *h.finalize().as_bytes() => Err(Error::corrupt("the file does not match its fingerprint")),
            _ => Ok(()),
        }
    }

    /// The start of a file, for a preview.
    pub fn peek(&self, n: &Node, limit: usize) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for c in &n.content {
            out.extend(self.chunk(c)?);
            if out.len() >= limit {
                out.truncate(limit);
                break;
            }
        }
        Ok(out)
    }

    // ---- snapshots -------------------------------------------------------------------

    fn marks(&self) -> Result<Vec<(String, Mark)>> {
        self.store.list("marks/")?.into_iter().map(|(n, _)| {
            let id = crypto::unhex(n.trim_start_matches("marks/"))?;
            let m = serde_json::from_slice(&crypto::open_object(&self.key, Kind::Mark, &id, &self.store.get(&n)?)?)?;
            Ok((n, m))
        }).collect()
    }
    fn mark(&self, m: &Mark) -> Result<()> {
        let id = crypto::random();
        self.store.put(&format!("marks/{}", crypto::hex(&id)), &seal_object(&self.key, Kind::Mark, &id, &serde_json::to_vec(m)?))
    }

    /// Every snapshot that opens, oldest first, and the names of those that do not.
    pub fn all_snapshots(&self) -> Result<(Vec<Snapshot>, Vec<String>)> {
        let names = self.store.list("snapshots/")?;
        let read: Vec<_> = names.par_iter().map(|(n, _)| (n, self.snapshot(n.trim_start_matches("snapshots/")))).collect();
        let (mut good, mut bad) = (vec![], vec![]);
        for (n, r) in read {
            match r {
                Ok(s) => good.push(s),
                Err(e) if e.code == Code::DataCorrupt => bad.push(n.trim_start_matches("snapshots/").to_string()),
                Err(e) => return Err(e),
            }
        }
        good.sort_by_key(|s| (s.time, s.id));
        Ok((good, bad))
    }
    /// The same without those waiting to be cleaned up.
    pub fn snapshots(&self) -> Result<Vec<Snapshot>> {
        let gone = self.trashed()?;
        Ok(self.all_snapshots()?.0.into_iter().filter(|s| !gone.iter().any(|(t, _)| t.0 == s.id)).collect())
    }
    pub fn snapshot(&self, hex: &str) -> Result<Snapshot> {
        let id = crypto::unhex(hex)?;
        let s: Snapshot = serde_json::from_slice(&crypto::open_object(&self.key, Kind::Snapshot, &id, &self.store.get(&format!("snapshots/{hex}"))?)?)?;
        if s.id != id {
            return Err(Error::corrupt("a snapshot carries another one’s name"));
        }
        Ok(s)
    }
    pub fn pinned(&self) -> Result<HashSet<String>> {
        Ok(self.marks()?.into_iter().filter_map(|(_, m)| if let Mark::Pin { snapshot } = m { Some(crypto::hex(&snapshot.0)) } else { None }).collect())
    }
    pub fn trashed(&self) -> Result<Vec<(ChunkId, i64)>> {
        Ok(self.marks()?.into_iter().filter_map(|(_, m)| if let Mark::Trash { snapshot, time } = m { Some((snapshot, time)) } else { None }).collect())
    }
    pub fn pin(&self, hex: &str, on: bool) -> Result<()> {
        let id = ChunkId(crypto::unhex(hex)?);
        for (n, m) in self.marks()? {
            if m == (Mark::Pin { snapshot: id }) {
                self.store.delete(&n)?;
            }
        }
        if on { self.mark(&Mark::Pin { snapshot: id }) } else { Ok(()) }
    }

    /// What the rules would let go. Pinned snapshots always stay.
    pub fn beyond(&self, keep: &Keep) -> Result<Vec<Snapshot>> {
        let pinned = self.pinned()?;
        // A backup of only the vault holds no files. It must never push out a whole one.
        let (whole, small): (Vec<_>, Vec<_>) = self.snapshots()?.into_iter().filter(|s| !s.is_quick()).partition(|s| s.stats.files > 0);
        let mut out = retention(&whole, &pinned, keep);
        out.extend(retention(&small, &pinned, keep));
        out.sort_by_key(|s| s.time);
        Ok(out)
    }
    /// The quick backups that others stand in for: all of the last day stay, then one a day for a month.
    pub fn quick_beyond(&self, ahead: i64) -> Result<Vec<Snapshot>> {
        let pinned = self.pinned()?;
        let mut all = self.snapshots()?;
        all.sort_by_key(|s| std::cmp::Reverse(s.time));
        let (day, mut days) = (86_400, HashSet::new());
        Ok(all
            .into_iter()
            .filter(|s| {
                let age = now() - s.time;
                let first = age > day && days.insert((s.computer.clone(), s.user.clone(), (s.time + ahead).div_euclid(day)));
                s.is_quick() && age > day && !pinned.contains(&s.hex()) && (!first || age > 30 * day)
            })
            .collect())
    }
    /// First step: out of sight, but recoverable until the cleanup after the grace period.
    pub fn trash(&self, hex: &str) -> Result<()> {
        if self.pinned()?.contains(hex) {
            return Err(Error::new(Code::PolicyBlocked, "this backup is pinned. Unpin it first"));
        }
        self.mark(&Mark::Trash { snapshot: ChunkId(crypto::unhex(hex)?), time: now() })
    }
    pub fn untrash(&self, hex: &str) -> Result<()> {
        let id = crypto::unhex(hex)?;
        for (n, m) in self.marks()? {
            if matches!(m, Mark::Trash { snapshot, .. } if snapshot.0 == id) {
                self.store.delete(&n)?;
            }
        }
        Ok(())
    }

    /// Second step: forgets what was trashed longer ago than `grace` seconds and frees the space.
    pub fn cleanup(&self, _guard: &Writing, grace: i64) -> Result<Cleanup> {
        let mut out = Cleanup::default();
        for (n, m) in self.marks()? {
            if let Mark::Trash { snapshot, time } = m
                && now() - time >= grace
            {
                self.store.delete(&format!("snapshots/{}", crypto::hex(&snapshot.0)))?;
                self.store.delete(&n)?;
                out.snapshots += 1;
            }
        }
        let (snaps, unreadable) = self.all_snapshots()?;
        if !unreadable.is_empty() {
            return Err(Error::corrupt("a snapshot is damaged, so nothing was removed. Verify the backup first"));
        }
        let used = self.used(&snaps)?;
        let (mut dead, mut thin) = (vec![], vec![]);
        {
            let ix = self.index.read().unwrap();
            let mut live = vec![0u64; ix.packs.len()];
            for (c, p) in &ix.chunks {
                if used.contains(c) {
                    live[p.pack as usize] += p.len as u64;
                }
            }
            for (i, (id, size)) in ix.packs.iter().enumerate() {
                if live[i] == 0 {
                    dead.push((*id, *size));
                } else if live[i] * 2 < *size {
                    thin.push((i as u32, *id, *size));
                }
            }
        }
        // Rescue what is still needed out of mostly empty packs, then let the packs go.
        if !thin.is_empty() {
            let w = Writer::new(self);
            let which: HashSet<u32> = thin.iter().map(|t| t.0).collect();
            let keep: Vec<ChunkId> = self.index.read().unwrap().chunks.iter().filter(|(c, p)| which.contains(&p.pack) && used.contains(c)).map(|(c, _)| *c).collect();
            for c in keep {
                w.store_chunk(c, &self.chunk(&c)?)?;
            }
            w.flush()?;
        }
        dead.extend(thin.into_iter().map(|(_, id, size)| (id, size)));
        if !dead.is_empty() {
            let gone: HashSet<[u8; 32]> = dead.iter().map(|d| d.0).collect();
            {
                let mut ix = self.index.write().unwrap();
                let out_of: Vec<bool> = ix.packs.iter().map(|p| gone.contains(&p.0)).collect();
                ix.chunks.retain(|_, p| !out_of[p.pack as usize]);
            }
            // The list changes before the packs go, so a crash in between leaves waste, never loss.
            self.consolidate_index()?;
            for (id, size) in &dead {
                self.store.delete(&pack_name(id))?;
                out.packs += 1;
                out.bytes += size;
            }
            self.load_index()?;
        }
        // Packs no index mentions come from runs that were cut off before writing one.
        let known: HashSet<String> = self.index.read().unwrap().packs.iter().map(|p| pack_name(&p.0)).collect();
        for (n, size) in self.store.list("packs/")? {
            if !known.contains(&n) {
                self.store.delete(&n)?;
                out.packs += 1;
                out.bytes += size;
            }
        }
        Ok(out)
    }

    fn used(&self, snaps: &[Snapshot]) -> Result<HashSet<ChunkId>> {
        let mut used = HashSet::new();
        for s in snaps {
            for b in s.records.values() {
                used.extend(&b.content);
            }
            for r in &s.roots {
                self.mark_used(&r.tree, &mut used)?;
            }
        }
        Ok(used)
    }
    fn mark_used(&self, t: &ChunkId, used: &mut HashSet<ChunkId>) -> Result<()> {
        if !used.insert(*t) {
            return Ok(()); // This very folder was counted already.
        }
        let first: Tree = serde_json::from_slice(&self.chunk(t)?)?;
        if let [n] = first.nodes.as_slice()
            && n.name.is_empty()
        {
            used.extend(&n.content);
        }
        for n in self.tree(t)?.nodes {
            used.extend(&n.content);
            used.extend(n.streams.iter().flat_map(|s| &s.content));
            if let Some(t) = &n.tree {
                self.mark_used(t, used)?;
            }
        }
        Ok(())
    }

    // ---- checking --------------------------------------------------------------------

    pub fn verify(&self, depth: Depth, stop: &AtomicBool, progress: &(dyn Fn(u64, u64) + Sync)) -> Result<Verdict> {
        self.verify_some(stop, progress, &|i, _| match depth {
            Depth::Quick => false,
            Depth::Full => true,
            Depth::Part { n, of } => i as u32 % of.max(1) == n % of.max(1),
        })
    }
    /// The files that hold the data now.
    pub fn packs(&self) -> HashSet<String> {
        self.index.read().unwrap().packs.iter().map(|p| pack_name(&p.0)).collect()
    }
    /// Checks the structure and reads back just these files, such as the ones a backup just wrote.
    pub fn verify_packs(&self, these: &HashSet<String>, stop: &AtomicBool, progress: &(dyn Fn(u64, u64) + Sync)) -> Result<Verdict> {
        self.verify_some(stop, progress, &|_, name| these.contains(name))
    }
    fn verify_some(&self, stop: &AtomicBool, progress: &(dyn Fn(u64, u64) + Sync), which: &(dyn Fn(usize, &str) -> bool + Sync)) -> Result<Verdict> {
        let packs: Vec<_> = {
            let ix = self.index.read().unwrap();
            let mut by: Vec<_> = ix.packs.iter().map(|(id, size)| (*id, *size, vec![])).collect();
            for (c, p) in &ix.chunks {
                by[p.pack as usize].2.push((*c, *p));
            }
            by
        };
        let there: HashMap<String, u64> = self.store.list("packs/")?.into_iter().collect();
        let chosen: Vec<bool> = packs.iter().enumerate().map(|(i, p)| which(i, &pack_name(&p.0))).collect();
        let read = |i: usize| chosen[i];
        let total: u64 = packs.iter().enumerate().filter(|(i, _)| read(*i)).map(|(_, p)| p.1).sum();
        let done = AtomicU64::new(0);
        let bad: Vec<ChunkId> = packs
            .par_iter()
            .enumerate()
            .flat_map_iter(|(i, (id, size, chunks))| {
                let all = || chunks.iter().map(|c| c.0).collect::<Vec<_>>();
                if stop.load(Ordering::Relaxed) {
                    return vec![];
                }
                if there.get(&pack_name(id)) != Some(size) && !read(i) {
                    return all();
                }
                if !read(i) {
                    return vec![];
                }
                let bad = match self.store.get_fresh(&pack_name(id)) {
                    Err(_) => all(),
                    Ok(data) => {
                        let head = crypto::check_header(&data, Kind::Pack, id).is_ok();
                        chunks
                            .iter()
                            .filter(|(c, p)| !head || data.get(p.offset as usize..(p.offset + p.len) as usize).is_none_or(|b| self.open_chunk(id, p.offset, b, c).is_err()))
                            .map(|(c, _)| *c)
                            .collect()
                    }
                };
                progress(done.fetch_add(*size, Ordering::Relaxed) + size, total);
                bad
            })
            .collect();
        if stop.load(Ordering::Relaxed) {
            return Err(Error::new(Code::ExcludedByUser, "the check was stopped"));
        }
        let mut v = Verdict { packs: packs.len() as u64, bytes: total, ..Default::default() };
        let damaged: HashSet<ChunkId> = bad.into_iter().collect();
        let (snaps, unreadable) = self.all_snapshots()?;
        v.unreadable_snapshots = unreadable;
        let mut clean = HashSet::new();
        for s in &snaps {
            for (n, b) in &s.records {
                if !self.whole(&b.content, &damaged) {
                    v.affected.push((s.hex(), format!("({n})")));
                }
            }
            for r in &s.roots {
                self.trace(&r.tree, &r.name, &s.hex(), &damaged, &mut clean, &mut v);
            }
        }
        v.damaged_chunks = damaged.into_iter().collect();
        v.damaged_chunks.sort();
        Ok(v)
    }
    fn whole(&self, c: &[ChunkId], damaged: &HashSet<ChunkId>) -> bool {
        self.has_all(c) && !c.iter().any(|c| damaged.contains(c))
    }
    /// Turns damaged pieces into the names a person would recognise. Returns whether all below is fine.
    fn trace(&self, t: &ChunkId, at: &str, snap: &str, damaged: &HashSet<ChunkId>, clean: &mut HashSet<ChunkId>, v: &mut Verdict) -> bool {
        if clean.contains(t) {
            return true;
        }
        let tree = if damaged.contains(t) { None } else { self.tree(t).ok() };
        let Some(tree) = tree else {
            v.affected.push((snap.into(), format!("{at}/*")));
            return false;
        };
        let mut fine = true;
        for n in &tree.nodes {
            let p = format!("{at}/{}", n.name);
            if !self.whole(&n.content, damaged) || !n.streams.iter().all(|s| self.whole(&s.content, damaged)) {
                v.affected.push((snap.into(), p.clone()));
                fine = false;
            }
            if let Some(t) = &n.tree {
                fine &= self.trace(t, &p, snap, damaged, clean, v);
            }
        }
        if fine {
            clean.insert(*t);
        }
        fine
    }

    /// Forgets damaged chunks, so the next backup stores them again if the file still exists.
    pub fn drop_damaged(&self, _guard: &Writing, v: &Verdict) -> Result<()> {
        {
            let mut ix = self.index.write().unwrap();
            for c in &v.damaged_chunks {
                ix.chunks.remove(c);
            }
        }
        self.consolidate_index()?;
        self.load_index()
    }

    // ---- comparing -------------------------------------------------------------------

    /// What changed from one folder to another. Equal folders are skipped without being read.
    pub fn compare(&self, a: Option<&ChunkId>, b: Option<&ChunkId>) -> Result<Vec<Difference>> {
        let mut out = Vec::new();
        self.compare_at(a, b, "", &mut out)?;
        // The same content gone from one place and new in another was moved.
        let mut gone: HashMap<ChunkId, usize> = out.iter().enumerate().filter(|(_, (d, _))| d.change == Change::Removed && !d.dir && d.before > 0).filter_map(|(i, (_, h))| h.map(|h| (h, i))).collect();
        let mut drop = HashSet::new();
        for i in 0..out.len() {
            if out[i].0.change == Change::Added
                && let Some(h) = out[i].1
                && let Some(j) = gone.remove(&h)
            {
                let (from, before) = (out[j].0.path.clone(), out[j].0.before);
                let d = &mut out[i].0;
                (d.change, d.from, d.before) = (Change::Moved, Some(from), before);
                drop.insert(j);
            }
        }
        Ok(out.into_iter().enumerate().filter(|(i, _)| !drop.contains(i)).map(|(_, (d, _))| d).collect())
    }
    fn compare_at(&self, a: Option<&ChunkId>, b: Option<&ChunkId>, at: &str, out: &mut Vec<(Difference, Option<ChunkId>)>) -> Result<()> {
        if a == b {
            return Ok(());
        }
        let nodes = |t: Option<&ChunkId>| -> Result<BTreeMap<String, Node>> {
            Ok(t.map(|t| self.tree(t)).transpose()?.unwrap_or_default().nodes.into_iter().map(|n| (n.name.clone(), n)).collect())
        };
        let (a, mut b) = (nodes(a)?, nodes(b)?);
        let join = |n: &str| if at.is_empty() { n.to_string() } else { format!("{at}/{n}") };
        for (name, x) in &a {
            let y = b.remove(name);
            let path = join(name);
            match &y {
                Some(y) if x.is_dir() && y.is_dir() => self.compare_at(x.tree.as_ref(), y.tree.as_ref(), &path, out)?,
                Some(y) if x.kind == y.kind && x.hash == y.hash && x.size == y.size && x.target == y.target => {}
                Some(y) => out.push((Difference { path, change: Change::Changed, before: x.size, after: y.size, dir: false, from: None }, y.hash)),
                None => {
                    out.push((Difference { path: path.clone(), change: Change::Removed, before: x.size, after: 0, dir: x.is_dir(), from: None }, x.hash));
                    self.compare_at(x.tree.as_ref(), None, &path, out)?;
                }
            }
        }
        for (name, y) in b {
            let path = join(&name);
            out.push((Difference { path: path.clone(), change: Change::Added, before: 0, after: y.size, dir: y.is_dir(), from: None }, y.hash));
            self.compare_at(None, y.tree.as_ref(), &path, out)?;
        }
        Ok(())
    }

    // ---- writing ---------------------------------------------------------------------

    /// Claims the right to change this repository. Others wait until it is dropped or goes stale.
    pub fn write_lock(self: &Arc<Self>, who: &str) -> Result<Writing> {
        let me = LockNote { who: who.into(), pid: std::process::id(), token: crypto::hex(&crypto::random::<8>()), time: now() };
        for attempt in 0..2 {
            if self.store.put_new("lock", &self.seal_note(&me)?)? {
                return Ok(Writing::start(self.clone(), me));
            }
            let other = self.read_note();
            let stale = match &other {
                Ok(o) => now() - o.time > LOCK_STALE,
                Err(e) => e.code == Code::DataCorrupt, // cut off while it was being written
            };
            if !stale || attempt == 1 {
                let who = other.map(|o| o.who).unwrap_or_else(|_| "another program".into());
                return Err(Error::new(Code::FileInUse, format!("{who} is using this backup right now")));
            }
            self.store.delete("lock")?;
        }
        unreachable!("the second attempt always returns")
    }
    fn seal_note(&self, n: &LockNote) -> Result<Vec<u8>> {
        let id = crypto::random();
        let mut out = id.to_vec();
        out.extend(seal_object(&self.key, Kind::Mark, &id, &serde_json::to_vec(n)?));
        Ok(out)
    }
    fn read_note(&self) -> Result<LockNote> {
        let b = self.store.get("lock")?;
        let id = b.get(..32).and_then(|i| i.try_into().ok()).ok_or_else(|| Error::corrupt("the lock is cut short"))?;
        Ok(serde_json::from_slice(&crypto::open_object(&self.key, Kind::Mark, &id, &b[32..])?)?)
    }

    /// Makes a snapshot visible. Everything it needs must be stored first.
    pub fn commit(&self, guard: &Writing, w: &Writer, mut s: Snapshot) -> Result<Snapshot> {
        w.flush()?;
        guard.still_mine()?;
        s.schema = 1;
        s.id = crypto::random();
        // The newest one is found by its time, so two never share a second.
        let taken: HashSet<i64> = self.all_snapshots()?.0.iter().filter(|o| o.computer == s.computer).map(|o| o.time).collect();
        while taken.contains(&s.time) {
            s.time += 1;
        }
        s.stats.added = w.added();
        for r in &s.roots {
            if !self.has(&r.tree) {
                return Err(Error::corrupt("the backup is missing a folder it should contain"));
            }
        }
        self.store.put(&format!("snapshots/{}", s.hex()), &seal_object(&self.key, Kind::Snapshot, &s.id, &serde_json::to_vec(&s)?))?;
        Ok(s)
    }

    /// Copies snapshots and just what they need into another repository, sealed for that one.
    pub fn copy_to(&self, to: &Arc<Repo>, snaps: &[Snapshot], who: &str, progress: &dyn Fn(u64) -> Result<()>) -> Result<()> {
        let g = to.write_lock(who)?;
        let w = Writer::new(to);
        for s in snaps {
            let mut s = s.clone();
            for r in &mut s.roots {
                r.tree = self.copy_tree(&w, &r.tree, progress)?;
            }
            for b in s.records.values_mut() {
                b.content = self.copy_chunks(&w, &b.content, progress)?;
            }
            to.commit(&g, &w, s)?;
        }
        Ok(())
    }
    fn copy_tree(&self, w: &Writer, t: &ChunkId, progress: &dyn Fn(u64) -> Result<()>) -> Result<ChunkId> {
        let mut tree = self.tree(t)?;
        for n in &mut tree.nodes {
            n.content = self.copy_chunks(w, &n.content, progress)?;
            for s in &mut n.streams {
                s.content = self.copy_chunks(w, &s.content, progress)?;
            }
            if let Some(t) = &n.tree {
                n.tree = Some(self.copy_tree(w, t, progress)?);
            }
        }
        w.tree(&tree)
    }
    fn copy_chunks(&self, w: &Writer, c: &[ChunkId], progress: &dyn Fn(u64) -> Result<()>) -> Result<Vec<ChunkId>> {
        c.iter().map(|c| {
            let data = self.chunk(c)?;
            progress(data.len() as u64)?;
            w.chunk(&data)
        }).collect()
    }

    /// The packs a set of snapshots needs, with an index that lists only those.
    pub(crate) fn parts_for(&self, snaps: &[Snapshot]) -> Result<(Vec<(String, u64)>, String, Vec<u8>)> {
        let used = self.used(snaps)?;
        let ix = self.index.read().unwrap();
        let mut by: BTreeMap<u32, Vec<_>> = BTreeMap::new();
        for c in &used {
            let p = ix.chunks.get(c).ok_or_else(|| Error::corrupt("a piece of the backup is missing"))?;
            by.entry(p.pack).or_default();
        }
        for (c, p) in &ix.chunks {
            if let Some(v) = by.get_mut(&p.pack) {
                v.push((*c, p.offset, p.len, p.raw));
            }
        }
        let mut b = Vec::new();
        let mut names = Vec::new();
        for (n, chunks) in by {
            let (id, size) = ix.packs[n as usize];
            names.push((pack_name(&id), size));
            b.extend(id);
            b.extend(size.to_le_bytes());
            b.extend((chunks.len() as u32).to_le_bytes());
            b.extend(write_entries(&chunks));
        }
        let id = crypto::random();
        Ok((names, format!("index/{}", crypto::hex(&id)), seal_object(&self.key, Kind::Index, &id, &b)))
    }
}

/// Which snapshots the rules no longer need. The newest of each period is the one kept.
pub fn retention(snaps: &[Snapshot], pinned: &HashSet<String>, keep: &Keep) -> Vec<Snapshot> {
    let mut stay: HashSet<[u8; 32]> = snaps.iter().rev().take(keep.last.max(1)).map(|s| s.id).collect();
    let date = |s: &Snapshot| time::OffsetDateTime::from_unix_timestamp(s.time).unwrap_or(time::OffsetDateTime::UNIX_EPOCH).date();
    type Period<'a> = (usize, &'a dyn Fn(&Snapshot) -> i64);
    let periods: [Period; 3] = [
        (keep.daily, &|s| date(s).to_julian_day() as i64),
        (keep.weekly, &|s| date(s).to_julian_day() as i64 / 7),
        (keep.monthly, &|s| date(s).year() as i64 * 12 + date(s).month() as i64),
    ];
    for (n, period) in periods {
        let mut seen = HashSet::new();
        for s in snaps.iter().rev() {
            if seen.len() >= n {
                break;
            }
            if seen.insert(period(s)) {
                stay.insert(s.id);
            }
        }
    }
    snaps.iter().filter(|s| !stay.contains(&s.id) && !pinned.contains(&s.hex())).cloned().collect()
}

impl Index {
    fn add(&mut self, id: [u8; 32], size: u64, chunks: &[(ChunkId, u32, u32, u32)]) {
        let n = self.packs.len() as u32;
        self.packs.push((id, size));
        for &(c, offset, len, raw) in chunks {
            self.chunks.entry(c).or_insert(Place { pack: n, offset, len, raw });
        }
    }
}

const ENTRY: usize = 32 + 12;
fn write_entries(chunks: &[(ChunkId, u32, u32, u32)]) -> Vec<u8> {
    let mut b = Vec::with_capacity(chunks.len() * ENTRY);
    for (c, offset, len, raw) in chunks {
        b.extend(c.0);
        b.extend(offset.to_le_bytes());
        b.extend(len.to_le_bytes());
        b.extend(raw.to_le_bytes());
    }
    b
}
fn read_entries(b: &[u8]) -> Result<Vec<(ChunkId, u32, u32, u32)>> {
    if !b.len().is_multiple_of(ENTRY) {
        return Err(Error::corrupt("a list of pieces has the wrong length"));
    }
    let n = |e: &[u8], at: usize| u32::from_le_bytes(e[at..at + 4].try_into().expect("4 bytes"));
    b.as_chunks::<ENTRY>().0.iter()
        .map(|e| {
            let (offset, len) = (n(e, 32), n(e, 36));
            if (offset as usize) < HEADER || (len as usize) < TAG || offset.checked_add(len).is_none() {
                return Err(Error::corrupt("a list of pieces points outside its pack"));
            }
            Ok((ChunkId(e[..32].try_into().expect("32 bytes")), offset, len, n(e, 40)))
        })
        .collect()
}
fn read_index(mut b: &[u8], ix: &mut Index) -> Result<()> {
    while !b.is_empty() {
        let (h, rest) = b.split_at_checked(44).ok_or_else(|| Error::corrupt("an index is cut short"))?;
        let count = u32::from_le_bytes(h[40..].try_into().expect("4 bytes")) as usize;
        let (e, rest) = count.checked_mul(ENTRY).and_then(|n| rest.split_at_checked(n)).ok_or_else(|| Error::corrupt("an index is cut short"))?;
        ix.add(h[..32].try_into().expect("32 bytes"), u64::from_le_bytes(h[32..40].try_into().expect("8 bytes")), &read_entries(e)?);
        b = rest;
    }
    Ok(())
}

struct Packed {
    id: [u8; 32],
    size: u64,
    chunks: Vec<(ChunkId, u32, u32, u32)>,
}

struct Open {
    id: [u8; 32],
    key: Key,
    head: [u8; HEADER],
    buf: Vec<u8>,
    chunks: Vec<(ChunkId, u32, u32, u32)>,
}
impl Open {
    fn new(root: &Key) -> Self {
        let id = crypto::random();
        let head = header(Kind::Pack, &id);
        Self { key: object_key(root, Kind::Pack, &id), id, buf: head.to_vec(), head, chunks: vec![] }
    }
}

/// Adds chunks. Safe to use from many threads at once.
pub struct Writer<'a> {
    repo: &'a Repo,
    open: Mutex<Open>,
    claimed: Mutex<HashSet<ChunkId>>,
    done: Mutex<Vec<Packed>>,
    added: AtomicU64,
}

impl<'a> Writer<'a> {
    pub fn new(repo: &'a Repo) -> Self {
        Self { repo, open: Mutex::new(Open::new(&repo.key)), claimed: Mutex::default(), done: Mutex::default(), added: AtomicU64::new(0) }
    }
    pub fn repo(&self) -> &'a Repo {
        self.repo
    }
    pub fn added(&self) -> u64 {
        self.added.load(Ordering::Relaxed)
    }

    pub fn chunk(&self, data: &[u8]) -> Result<ChunkId> {
        let c = self.repo.name_of(data);
        if !self.repo.has(&c) {
            self.store_chunk(c, data)?;
        }
        Ok(c)
    }

    fn store_chunk(&self, c: ChunkId, data: &[u8]) -> Result<()> {
        if !self.claimed.lock().unwrap().insert(c) {
            return Ok(());
        }
        let plain = crypto::squeeze(data);
        let full = {
            let mut o = self.open.lock().unwrap();
            let offset = o.buf.len() as u32;
            // Each position is used once and each pack has its own key, so nonces never repeat.
            let sealed = o.key.seal(offset as u64, &o.head, &plain);
            o.buf.extend(&sealed);
            o.chunks.push((c, offset, sealed.len() as u32, data.len() as u32));
            (o.buf.len() >= PACK_TARGET).then(|| std::mem::replace(&mut *o, Open::new(&self.repo.key)))
        };
        full.map_or(Ok(()), |o| self.finish_pack(o))
    }

    fn finish_pack(&self, mut o: Open) -> Result<()> {
        if o.chunks.is_empty() {
            return Ok(());
        }
        let foot = o.key.seal(FOOTER, &o.head, &write_entries(&o.chunks));
        o.buf.extend(&foot);
        o.buf.extend((foot.len() as u32).to_le_bytes());
        self.repo.store.put(&pack_name(&o.id), &o.buf)?;
        self.added.fetch_add(o.buf.len() as u64, Ordering::Relaxed);
        let mut done = self.done.lock().unwrap();
        done.push(Packed { id: o.id, size: o.buf.len() as u64, chunks: o.chunks });
        if done.len() >= PACKS_PER_INDEX {
            let list = std::mem::take(&mut *done);
            drop(done);
            self.publish(list)?;
        }
        Ok(())
    }
    fn publish(&self, list: Vec<Packed>) -> Result<()> {
        self.repo.write_index(&list)?;
        let mut ix = self.repo.index.write().unwrap();
        for p in list {
            // A chunk rescued from a thin pack must point to its new place.
            for c in &p.chunks {
                ix.chunks.remove(&c.0);
            }
            ix.add(p.id, p.size, &p.chunks);
        }
        Ok(())
    }

    /// Everything added so far becomes findable, also by a later run if this one stops here.
    pub fn flush(&self) -> Result<()> {
        let o = std::mem::replace(&mut *self.open.lock().unwrap(), Open::new(&self.repo.key));
        self.finish_pack(o)?;
        let list = std::mem::take(&mut *self.done.lock().unwrap());
        self.publish(list)
    }

    pub fn blob(&self, data: &[u8]) -> Result<Blob> {
        let mut content = Vec::new();
        self.stream(data, &mut |_, c| {
            content.extend(c);
            Ok(())
        })?;
        Ok(Blob { size: data.len() as u64, content })
    }
    pub fn record<T: Serialize>(&self, value: &T) -> Result<Blob> {
        self.blob(&serde_json::to_vec(value)?)
    }

    pub fn tree(&self, t: &Tree) -> Result<ChunkId> {
        let mut t = t.clone();
        t.nodes.sort_by(|a, b| a.name.cmp(&b.name));
        let data = serde_json::to_vec(&t)?;
        if data.len() <= CHUNK_MAX {
            return self.chunk(&data);
        }
        let b = self.blob(&data)?;
        self.chunk(&serde_json::to_vec(&Tree { nodes: vec![Node { size: b.size, content: b.content, ..Default::default() }] })?)
    }

    /// Splits a stream where its content suggests, so an insertion changes one chunk and not all.
    /// Returns the size and BLAKE3 of the whole. `each` sees the bytes and names of every group.
    pub fn stream(&self, mut from: impl Read, each: &mut dyn FnMut(u64, Vec<ChunkId>) -> Result<()>) -> Result<(u64, ChunkId)> {
        let mut h = blake3::Hasher::new();
        let (mut total, mut buf) = (0u64, Vec::<u8>::new());
        let mut end = false;
        while !end || !buf.is_empty() {
            if !end {
                let want = (CHUNK_MAX * 4 - buf.len()) as u64;
                end = (&mut from).take(want).read_to_end(&mut buf)? < want as usize;
            }
            // Without the end in sight, a cut needs CHUNK_MAX bytes ahead to land where it always would.
            let mut cuts = Vec::new();
            let mut at = 0;
            while at < buf.len() && (end || buf.len() - at >= CHUNK_MAX) {
                let c = fastcdc::v2020::FastCDC::new(&buf[at..], CHUNK_MIN, CHUNK_AVG, CHUNK_MAX).next().expect("there are bytes left");
                cuts.push(at..at + c.length);
                at += c.length;
            }
            h.update(&buf[..at]);
            let ids = cuts.into_par_iter().map(|r| self.chunk(&buf[r])).collect::<Result<Vec<_>>>()?;
            total += at as u64;
            each(at as u64, ids)?;
            buf.drain(..at);
        }
        Ok((total, ChunkId(*h.finalize().as_bytes())))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct LockNote {
    who: String,
    pid: u32,
    token: String,
    time: i64,
}

/// Held while something writes. Renews itself, and lets go when dropped.
pub struct Writing {
    repo: Arc<Repo>,
    me: LockNote,
    stop: Arc<(Mutex<bool>, std::sync::Condvar)>,
    beat: Option<std::thread::JoinHandle<()>>,
}
impl Writing {
    fn start(repo: Arc<Repo>, me: LockNote) -> Self {
        let stop = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let (r, mut m, s) = (repo.clone(), me.clone(), stop.clone());
        let beat = std::thread::spawn(move || {
            let mut quit = s.0.lock().unwrap();
            // Checked before waiting, or a very short hold would miss its signal and sleep a full minute.
            while !*quit {
                let (q, waited) = s.1.wait_timeout(quit, std::time::Duration::from_secs(60)).unwrap();
                quit = q;
                if *quit || !waited.timed_out() {
                    continue;
                }
                m.time = now();
                if r.read_note().is_ok_and(|n| n.token == m.token) {
                    let _ = r.seal_note(&m).and_then(|n| r.store.put("lock", &n));
                }
            }
        });
        Self { repo, me, stop, beat: Some(beat) }
    }
    fn still_mine(&self) -> Result<()> {
        match self.repo.read_note() {
            Ok(n) if n.token == self.me.token => Ok(()),
            _ => Err(Error::new(Code::FileInUse, "another program took over this backup, so nothing was finished here")),
        }
    }
}
impl Drop for Writing {
    fn drop(&mut self) {
        *self.stop.0.lock().unwrap() = true;
        self.stop.1.notify_all();
        if let Some(b) = self.beat.take() {
            let _ = b.join();
        }
        if self.still_mine().is_ok() {
            let _ = self.repo.store.delete("lock");
        }
    }
}
