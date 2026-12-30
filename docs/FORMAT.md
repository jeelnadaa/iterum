# The backup format

Version 1. It is written and read by [`crates/format`](../crates/format/src), which knows nothing about Windows or apps. This page is enough to write another reader. If it and the code disagree, that is a bug.

Numbers are little-endian unless noted. “Hash” means BLAKE3. `derive(key, purpose, data)` means BLAKE3 in key-derivation mode with `purpose` as context, over `key ‖ data`.

## A place

A place is a folder on a drive, a prefix in S3 storage, or a folder on a WebDAV server:

| Name | What it is |
| --- | --- |
| `config` | How to get the key. JSON, readable by anyone. |
| `packs/ab/abcd…` | Encrypted pieces of files and folders. |
| `index/…` | Which piece is in which pack. |
| `snapshots/…` | One backup each. |
| `marks/…` | Pins and trash. |
| `lock` | Who is writing right now. |

Names are 64 hex digits. Except for `config` and `lock`, everything is encrypted, but whoever holds the storage still sees how many objects there are, how large they are and when they were written.

## Getting the key

`config` is JSON with `format`, `id` (32 bytes, hex), `kdf`, `by_passphrase` and `by_recovery_key` (Base64). All data is encrypted under one random 32-byte **root key**, and each `by_…` record is that key wrapped for one way in. So a new passphrase never rewrites the backup, and a stolen older copy still opens with the older passphrase.

| Way in | Wrapping key |
| --- | --- |
| Passphrase | Argon2id 1.3 with `memory_kib`, `passes`, `lanes` and `salt` from `kdf`, over the UTF-8 bytes as typed |
| Recovery key | `derive(recovery key, "pcbk 1 recovery key", "")` |

A wrapped record is `salt (32) ‖ sealed root key`. The key that seals it is the *object key* (below) of the wrapping key, kind 6 and `salt`; the counter is 0. The extra authenticated data is the header with kind 6 and the `id` of `config`, then one byte: 1 for the passphrase, 2 for the recovery key.

Readers refuse less than 19 MiB or more than 1 GiB of memory, and more than 16 passes or lanes.

**The recovery key** is 32 random bytes and a 3-byte check (the start of `derive("pcbk 1 recovery key check")` over the key), written in Crockford's Base32: 56 letters and digits in groups of four. `O` reads as 0, `I` and `L` as 1. It can be split into parts with Shamir's scheme.

Iterum gives every new place the same recovery key as the vault, so there is one sheet of paper. To be able to, it keeps the recovery key inside the opened vault, sealed under `derive(vault key, "pcbk 1 kept recovery key", "")`.

## Encryption

Everything is AES-256-GCM. Each object has a random 32-byte id, which is its name, and its own key:

```
object key = derive(root key, "pcbk 1 object key", kind (1) ‖ id (32))
header     = "PCBK" ‖ version (u16) ‖ kind (u8) ‖ id (32)
nonce      = 4 zero bytes ‖ counter (u64, big-endian)
```

Kinds: 1 pack, 2 index, 3 snapshot, 4 mark, 5 vault, 6 wrapped key. The header is authenticated with every record, so a renamed, swapped or relabelled object does not open. A key is used for one object only and counters in it never repeat.

Before sealing, a record gets one byte in front: 0 means stored as it is, 1 means Zstandard. Nothing may unpack to more than 256 MiB.

Indexes, snapshots and marks are `header ‖ one sealed record` with counter 0.

## Pieces and packs

Files are cut with FastCDC (2020) into pieces of 256 KiB to 4 MiB, 1 MiB on average. A piece's name is the keyed BLAKE3 hash of its content, under `derive(root key, "pcbk 1 chunk names", "")`. Equal pieces are stored once, and nobody without the key can test whether a known file is in the backup.

A pack is about 32 MiB:

```
header ‖ sealed pieces ‖ sealed list ‖ length of the sealed list (u32)
```

The counter of a piece is its offset in the pack; the counter of the list is 2⁶³. The list has 44 bytes per piece: name (32), offset (u32), sealed length (u32) and original length (u32).

An index holds, for each pack: id (32), size (u64), number of pieces (u32), and the same 44-byte entries. **Indexes are only a shortcut.** If one is lost or damaged, the lists in the packs are read instead.

## Folders and files

A folder is a piece holding JSON: `{"nodes": […]}`, sorted by name. See [`tree.rs`](../crates/format/src/tree.rs) for every field.

- `kind`: `file`, `dir`, `link`, `junction` or `cloud_only`. Links are recorded and never followed.
- `size`, `modified`, `created` (100-nanosecond steps since 1601), `attributes`
- `content`: the pieces of a file, in order. `hash`: BLAKE3 of the whole file.
- `tree`: the piece with a folder's content
- `streams`, `security` (SDDL), `hard_link`, `raw_name` for names that are not valid Unicode
- `problem`: why the content is missing or incomplete. Never present on a healthy file.

If the JSON of a folder is larger than 4 MiB, it is cut into pieces itself. The folder is then one node without a name, whose `content` lists them.

## Snapshots

JSON with `schema` (1), `id`, `time` (Unix seconds), `parent`, `name`, `computer`, `user`, `made_with`, `roots`, `stats` and `records`. Unknown fields are kept. `quick: true` marks a backup made soon after a change: it is complete, but its `manifest` and everything besides the changed files come from its `parent`.

Each root is one chosen folder: `location` (such as `loc:documents`; other records refer to this and not to the old path), `name`, `original`, `known_folder`, `volume`, `tree`, `files` and `bytes`. With `single: true` the choice was one file, which is the only node in `tree`.

`records` maps names to larger JSON documents stored as pieces (`size`, `content`): `manifest` (what the PC had), `coverage`, `problems`, `settings`, and `vault` (the sealed vault file, unopened).

Two snapshots of one PC never have the same time. Snapshots are written last, so an interrupted backup is never listed.

Marks are JSON: `{"mark":"pin","snapshot":…}` or `{"mark":"trash","snapshot":…,"time":…}`. Trash is removed for good after seven days.

## One file: `.iterum`

```
"PCBKAR01"
per object: "E" ‖ name length (u16) ‖ data length (u64) ‖ name ‖ data
list: count (u32), then per object: name length (u16) ‖ name ‖ offset (u64) ‖ length (u64) ‖ BLAKE3 (32)
offset of the list (u64) ‖ its length (u32) ‖ its BLAKE3 (32) ‖ "PCBKEND1"
```

The objects are the same sealed bytes as in a place. A split file continues in `name.iterum.002`, `.003` and so on; the parts are read as one.

## The vault

```
"PCBKVLT1" ‖ length (u32) ‖ config as JSON, as above ‖ id (32) ‖ header, kind 5 ‖ sealed JSON
```

It has its own root key, passphrase and wrapped recovery key. Every save uses a new id and therefore a new key.

## Rules for readers

- Refuse a higher version, and change nothing.
- Treat names as hostile: no separators, `..`, device names or trailing dots. See [`safe.rs`](../crates/format/src/safe.rs).
- Check that each piece matches its name, and each file matches `hash`.
- Report what is damaged and go on with the rest.
