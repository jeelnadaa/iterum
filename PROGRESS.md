# Progress

What exists, and how far each part has been checked. The full description of every feature is in [SPEC.md](SPEC.md).

| State | Meaning |
| --- | --- |
| Planned | Not started. |
| In progress | Partly written. |
| Implemented | Written, and tested on made-up PCs in temporary folders. |
| **Verified** | Implemented, and also seen working on real Windows, or against the real other side. |

There has been no independent security review. Treat everything as experimental, and keep a second copy of anything that matters.

## Phase 1: Files and vault

| Feature | State | Notes |
| --- | --- | --- |
| Backup format: encryption, chunks, packs, archives | Implemented | Damage, wrong passphrases, power cuts and hostile paths are tested. |
| Recovery key, and shares for trusted people | Implemented | One key opens the vault and every place made on this PC. |
| Unlocking the vault with Windows Hello | Implemented | Nobody has tried it yet: it needs a finger, a face or a PIN. |
| Backup of files, with open and cloud-only files reported | Implemented | Shadow copies need an administrator and are not tested on real Windows yet. |
| File restore with conflicts, and exact undo | Implemented | Cut off at every step in tests, then continued. |
| Quarantine | Implemented | |
| Vault: notes, keys, passwords, CSV import | Implemented | All notes live in the encrypted vault. There is no second place for ordinary ones, as the spec describes. |
| Folder, drive and network places | Implemented | |
| S3 places | **Verified** | Against a real S3 server, not against every provider. |
| Places that only add and never delete | Implemented | For storage that keeps every version. Not tried with a provider that enforces it. |
| Standalone recovery tool | Implemented | `iterum-recover.exe` lists, checks and copies out, and opens the vault. It needs nothing else. |
| App window, Full and Minimal | Implemented | A test drives the real program: first run, backup, wipe check, vault, places, restore on a second PC and undo. It also checks every page for errors, contrast, names and overflow, by day and night, in five sizes. |
| English only | In progress | Other languages are planned; the texts are not yet in separate files. |
| Installer and automatic updates | In progress | Both installers build and are signed. GitHub Actions tests every push and then releases by itself; the first run is under way. |

## Phase 2: Apps and developer tools

| Feature | State | Notes |
| --- | --- | --- |
| Finding apps and matching them to a source | **Verified** | Ran on a real PC, read only. |
| Finding developer tools, projects and environments | **Verified** | Ran on a real PC, read only. |
| Restore plan with places, conflicts and space | Implemented | |
| Installing through WinGet, then checking the result | Implemented | Tests play WinGet. Real installs are not tested yet. |
| Packages, extensions and Python environments | Implemented | Same limit. |
| Environment variables and PATH | Implemented | Tested below a test key in the registry. |
| Undo of a whole restore, with leftovers listed | Implemented | Same limit as installs. |
| Retry, pause and continuing after a power cut | Implemented | |
| Action Center | Implemented | |
| Recipes, and an editor to write them | Implemented | |
| Watch mode: finds where an unknown app keeps its settings | Implemented | |

## Phase 3: The whole PC

| Feature | State | Notes |
| --- | --- | --- |
| Hardware and drivers | In progress | Reading is done. Adding a driver is not tested on real Windows. |
| Browsers, game saves, notes, Windows settings | Implemented | |
| Password transfer for Chromium browsers | Implemented | Tested with a planted file. Not tried with a real browser yet. |
| WSL and Docker volumes | In progress | Not tested on real Windows. |
| Health check, ready-to-wipe check, Reset USB | Implemented | |
| Installers from GitHub releases | Implemented | Downloads are checked against GitHub’s own hashes, on real releases too. |
| Rescue mode | Implemented | Tested with real registry files on a made-up old disk. |

## Phase 4: Polishing

| Feature | State | Notes |
| --- | --- | --- |
| Schedules and backup warnings | Implemented | They run while Iterum is open. |
| Command line | Implemented | `iterum-cli.exe`. |
| Compare backups, look inside, find a file | Implemented | |
| Share my setup, templates | Implemented | |
| Iterum's own settings in a backup | Implemented | |
