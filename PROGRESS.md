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
| Recovery key, and shares for trusted people | Implemented | |
| Backup of files, with open and cloud-only files reported | Implemented | Shadow copies need an administrator and are not tested on real Windows yet. |
| File restore with conflicts, and exact undo | Implemented | Cut off at every step in tests, then continued. |
| Quarantine | Implemented | |
| Vault: notes, keys, passwords, CSV import | Implemented | |
| Folder, drive and network places | Implemented | |
| S3 places | **Verified** | Against a real S3 server, not against every provider. |
| Standalone recovery tool | Planned | |
| App window | Planned | The design is approved; see [design/](design/DESIGN.md). |
| Installer and automatic updates | Planned | |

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
| Action Center | Implemented | Engine only. |
| Recipes | Implemented | The editor is planned. |

## Phase 3: The whole PC

| Feature | State | Notes |
| --- | --- | --- |
| Hardware and drivers | In progress | Reading is done. Adding a driver is not tested on real Windows. |
| Browsers, game saves, notes, Windows settings | Implemented | |
| Password capture for Chromium browsers | Planned | |
| WSL and Docker volumes | In progress | Not tested on real Windows. |
| Health check, ready-to-wipe check, Reset USB | Planned | |
| Rescue mode | Planned | |

## Phase 4: Polishing

| Feature | State | Notes |
| --- | --- | --- |
| Schedules and backup warnings | Planned | |
| Command line | Planned | |
| Compare backups, look inside, find a file | Planned | |
| Share my setup, templates | In progress | Templates work in the engine. |
| Iterum's own settings in a backup | Planned | |
