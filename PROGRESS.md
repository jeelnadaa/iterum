# Progress

What exists, and how far each part has been checked. The full description of every feature is in [SPEC.md](SPEC.md).

| State | Meaning |
| --- | --- |
| Planned | Not started. |
| In progress | Partly written. |
| Implemented | Written, and tested on made-up PCs in temporary folders. |
| **Verified** | Implemented, and also seen working on real Windows, or against the real other side. GitHub repeats most of this for every push, on a Windows that is deleted afterwards. |

There has been no independent security review. Treat everything as experimental, and keep a second copy of anything that matters.

## Phase 1: Files and vault

| Feature | State | Notes |
| --- | --- | --- |
| Backup format: encryption, chunks, packs, archives | Implemented | Damage, wrong passphrases, power cuts and hostile paths are tested. |
| Recovery key, and shares for trusted people | Implemented | One key opens the vault and every place made on this PC. |
| Unlocking the vault with Windows Hello | Implemented | Nobody has tried it yet: it needs a finger, a face or a PIN. |
| Backup of files, also of open ones | **Verified** | A file held shut by another program was saved through a real shadow copy. |
| Files that are only online | **Verified** | A test plays a small OneDrive. Its file is downloaded only after a yes, and a cloud program that isn't running is named. |
| Private keys: finding, saving, putting back | **Verified** | Certificates, a file that Windows encrypted, an OpenSSH key and a GPG key were taken away from a real Windows, came back and did their work again. |
| Alarm when files get encrypted | Implemented | Tested with files that are ruined, renamed or joined by a ransom note, and with ordinary work that must stay silent. Never tried against real ransomware. |
| File restore with conflicts, and exact undo | Implemented | Cut off at every step in tests, then continued. |
| Quarantine | Implemented | |
| Vault: notes, passwords, CSV import | Implemented | All notes live in the encrypted vault. There is no second place for ordinary ones, as the spec describes. |
| Folder, drive and network places | Implemented | |
| S3 places | **Verified** | Against a real S3 server, not against every provider. |
| WebDAV places | **Verified** | Against a real WebDAV server (dufs). Not tried with Nextcloud itself yet. |
| Places that only add and never delete | **Verified** | On a MinIO server with an object lock, not even the owner of the key could destroy a backup. |
| Standalone recovery tool | Implemented | `iterum-recover.exe` lists, checks and copies out, and opens the vault. It needs nothing else. |
| App window, Full and Minimal | Implemented | A test drives the real program: first run, backup, wipe check, vault, places, restore on a second PC and undo. It also checks every page for errors, contrast, names and overflow, by day and night, in five sizes. |
| Window comes back when WebView2 dies | Implemented | A test ends the browser part during a backup. The window opens again and the backup finishes. |
| English only | In progress | Other languages are planned; the texts are not yet in separate files. |
| Installers and releases | **Verified** | GitHub installs, clicks through and removes both installers on a clean Windows before it publishes them. |
| Automatic updates | **Verified** | 0.1.0 updated itself to 0.1.1 on a clean Windows and refused a changed installer. Every release has to pass this before it is published. Copies built by hand (version 0.0.0) never update themselves. |

## Phase 2: Apps and developer tools

| Feature | State | Notes |
| --- | --- | --- |
| Finding apps and matching them to a source | **Verified** | Ran on a real PC, read only. |
| Finding developer tools, projects and environments | **Verified** | Ran on a real PC, read only. |
| Elevated helper | **Verified** | Changes a variable of the PC, a Windows feature, a driver and a shadow copy, and refuses what is not on its list. |
| Restore plan with places, conflicts and space | Implemented | |
| Installing through WinGet, then checking the result | **Verified** | Notepad++ and zoxide were removed and came back with their settings. |
| Installing through Chocolatey and Scoop | **Verified** | hexyl and hyperfine left and came back. A missing Chocolatey is installed first. Scoop itself stays a step for the person, because its installer is an unsigned script. |
| Packages, extensions and Python environments | Implemented | Tested with stand-ins for the package managers. |
| Environment variables and PATH | Implemented | Tested below a test key in the registry. |
| Undo of a whole restore, with leftovers listed | **Verified** | Real apps, their settings and a Linux were taken away again. |
| Retry, pause and continuing after a power cut | Implemented | |
| Action Center | Implemented | |
| Recipes, and an editor to write them | Implemented | |
| Watch mode: finds where an unknown app keeps its settings | Implemented | |

## Phase 3: The whole PC

| Feature | State | Notes |
| --- | --- | --- |
| Hardware and drivers | **Verified** | A real driver was exported, removed and added again. Finding a replacement for other hardware is only tested on made-up PCs. |
| Browsers, game saves, notes, Windows settings | Implemented | |
| Password transfer for Chromium browsers | Implemented | Tested with a planted file. Not tried with a real browser: Windows asks for a password or a finger there, which no test can give. |
| WSL | **Verified** | A small Linux of WSL version 2 left and came back with its files. |
| Docker volumes | **Verified** | A volume came back with its owners, permissions and links. A container that was running is named, because it may have been writing. |
| Health check, ready-to-wipe check, Reset USB | Implemented | |
| Installers from GitHub releases | Implemented | Downloads are checked against GitHub’s own hashes, on real releases too. |
| Rescue mode | **Verified** | A second drive with the registry of a real Windows was read, and files saved from it. |
| Windows restore point | **Verified** | On Windows 11. Windows makes only one a day, and Iterum says when it skipped one. |

## Phase 4: Polishing

| Feature | State | Notes |
| --- | --- | --- |
| Schedules and backup warnings | Implemented | They run while Iterum is open or waits next to the clock. It can start with Windows for that. |
| Backup soon after a change | Implemented | Uses Windows' own change messages, on real folders. A test proves that a small backup holds exactly what a whole one would. |
| Earlier versions of a file, also from Explorer | Implemented | |
| Practising a restore | Implemented | Finds damage that was planted, and leaves nothing behind. Runs by itself once a month. |
| Alerts to a phone | Implemented | ntfy, Telegram, email and a watchdog, tested against small servers that play them. Not tried with the real services yet. |
| Command line | Implemented | `iterum-cli.exe`, also for keys, practising a restore and earlier versions. |
| Compare backups, look inside, find a file | Implemented | |
| Share my setup, templates | Implemented | |
| Iterum's own settings in a backup | Implemented | |

## Not there yet

- **Other languages.** Everything is in English, and the texts are not yet in separate files.
- **SFTP** as a place for backups. A network folder, S3 and WebDAV work.
- **Seen by a person:** Windows Hello, the icon next to the clock, the entry in Explorer's menu and printing are built, but no test can look at them.
- **An independent security review.**
