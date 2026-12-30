# How Iterum is built

```mermaid
flowchart LR
  W[Window: React in WebView2] -- typed commands --> E[Engine: iterum-core]
  C[iterum-cli] --> E
  E -- named pipe, fixed list of operations --> H[iterum-helper, as administrator]
  E --> F[iterum-format]
  R[iterum-recover] --> F
  F --> S[(Folder, drive, network, S3 or WebDAV)]
```

| Part | Task |
| --- | --- |
| [`crates/format`](../crates/format) | The encrypted format, the vault and the archive. Runs on Linux too. See [FORMAT.md](FORMAT.md). |
| [`crates/core`](../crates/core) | Everything else: looking at the PC, backing up, planning, restoring, undoing. `engine/` is the one door that the window and the command line use. |
| [`crates/helper`](../crates/helper) | The few things that need an administrator. It starts when needed and ends with the job. |
| [`crates/recover`](../crates/recover) | Opens a backup with nothing else installed, and only reads. |
| [`crates/cli`](../crates/cli) | Iterum without a window. |
| [`app`](../app) | The window, tray and updater, with Tauri. When the browser part of Windows dies, `revive.rs` opens the window again; the engine is not in there and works on. The look comes from [`design`](../design/DESIGN.md). |

## Rules the code follows

- **A restore is a plan first.** `plan.rs` only computes. `exec.rs` runs exactly the plan whose hash was approved, and writes down every step before and after it, so it can continue after a power cut and be undone.
- **Everything that reaches out goes through `hands.rs`.** Starting programs, the internet, the helper. Tests put a made-up PC in its place.
- **`Machine` describes the PC.** Folders, drives and the registry are read through it, so a test PC can live in a temporary folder.
- **Exit codes are hints.** An app counts as installed when Windows lists it.
- **Nothing is deleted during undo.** Things go to quarantine first.

## Adding support for something

Most apps need only a [recipe](RECIPES.md). Something that needs code, such as a new package manager, has to answer five questions, and each has a place:

| Question | Where |
| --- | --- |
| What is here? It only reads. | `apps.rs`, `tools.rs`, `extras.rs` give `Item`s |
| What goes into the backup? | `Item::parts`, or an export step in `save.rs` |
| What would a restore do, and can it be undone? | a `Step` with an `Undo` in `plan.rs` |
| How is it done, and did it work? | an arm in `exec.rs`, with a check afterwards |
| How is it taken back? | a `Back` in `exec.rs`, written down before the change |

If it can only do part of this, its `Support` and `limits` have to say so, because the window shows them.

## Decisions

| Decision | Why |
| --- | --- |
| A format of our own, on known parts | It has to carry records about apps and PCs beside files, open with one small program, and need no second tool installed. |
| AES-256-GCM with one key per object | Fast on every PC. Fresh keys rule out repeated nonces. |
| One recovery key for the vault and every place | People keep one sheet of paper, not five. The cost: whoever finds it opens everything. |
| All notes are in the encrypted vault | A second store for “ordinary” notes invites putting secrets in the wrong one. |
| Browser passwords go through the browser's own export | Anything else would mean breaking the browser's protection, as malware does. |
| The helper is tied to the build by its hash | There is no paid certificate that could vouch for it. |
| Versions count up in GitHub, not in the repository | A release then never needs a commit of its own. |
