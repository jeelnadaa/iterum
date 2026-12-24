//! Folders and files inside a snapshot. Each folder is stored once under the hash of its
//! contents, so an unchanged folder costs nothing in the next snapshot.

use crate::Code;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkId(pub [u8; 32]);

impl std::fmt::Debug for ChunkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::crypto::hex(&self.0[..6]))
    }
}
impl Serialize for ChunkId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        crate::crypto::hex32::serialize(&self.0, s)
    }
}
impl<'de> Deserialize<'de> for ChunkId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        crate::crypto::hex32::deserialize(d).map(Self)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    #[default]
    File,
    Dir,
    /// A symbolic link. Recorded, never followed.
    Link,
    /// A junction or other mount of a folder. Recorded, never followed.
    Junction,
    /// Lives in OneDrive or similar and was not downloaded.
    CloudOnly,
}

fn is<T: Default + PartialEq>(t: &T) -> bool {
    *t == T::default()
}

/// One name in a folder. Times are 100-nanosecond steps since 1601, as Windows keeps them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub name: String,
    /// The exact UTF-16 name, only when it is not valid text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_name: Option<Vec<u16>>,
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "is")]
    pub size: u64,
    #[serde(default, skip_serializing_if = "is")]
    pub modified: u64,
    #[serde(default, skip_serializing_if = "is")]
    pub created: u64,
    #[serde(default, skip_serializing_if = "is")]
    pub attributes: u32,
    /// Identity on its old drive. Only used to notice changes.
    #[serde(default, skip_serializing_if = "is")]
    pub file_id: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<ChunkId>,
    /// BLAKE3 of the whole file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<ChunkId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<ChunkId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub streams: Vec<Stream>,
    /// Who may open it, in Windows' text form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security: Option<String>,
    /// Names with the same number were one file on the disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hard_link: Option<u64>,
    /// Set when the content is missing or incomplete, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<Code>,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        self.kind == NodeKind::Dir
    }
    /// Its content really is in the backup.
    pub fn is_saved(&self) -> bool {
        self.problem.is_none() && self.kind != NodeKind::CloudOnly
    }
}

/// An alternate data stream, such as the note of where a download came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stream {
    pub name: String,
    pub size: u64,
    pub content: Vec<ChunkId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Removed,
    Changed,
    Moved,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Difference {
    pub path: String,
    pub change: Change,
    pub before: u64,
    pub after: u64,
    pub dir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}
