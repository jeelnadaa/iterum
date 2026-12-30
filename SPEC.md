# Iterum: Product Specification

*Iterum is Latin for "again". Your PC, again.*

| | |
|---|---|
| Product | Iterum: Windows environment backup and reconstruction |
| Version | 2.9 |
| Date | 2026-12-24 |
| Status | Being built. [PROGRESS.md](PROGRESS.md) says what exists and how well it was tested |
| Project type | Free, public showcase project. Nothing is sold and there is no commercial launch |
| Backup file extension | `.iterum` (replaces the earlier `.envault`) |

**Contents**

1. [Vision and promise](#1-vision-and-promise)
2. [Principles](#2-principles)
3. [The assistance ladder](#3-the-assistance-ladder)
4. [Finding everything](#4-finding-everything)
5. [What gets backed up](#5-what-gets-backed-up)
6. [Passwords, browsers and accounts](#6-passwords-browsers-and-accounts)
7. [Ready-to-wipe check](#7-ready-to-wipe-check)
8. [Backup format and engine](#8-backup-format-and-engine)
9. [Locations and path resolution](#9-locations-and-path-resolution)
10. [Destination policies and templates](#10-destination-policies-and-templates)
11. [Restore planning](#11-restore-planning)
12. [Restore execution](#12-restore-execution)
13. [Undo engine](#13-undo-engine)
14. [Adapters and recipes](#14-adapters-and-recipes)
15. [Environment variables and PATH](#15-environment-variables-and-path)
16. [Health check and repair](#16-health-check-and-repair)
17. [Iterum's own settings](#17-iterums-own-settings)
18. [Storage](#18-storage)
19. [Security](#19-security)
20. [Architecture](#20-architecture)
21. [Installer and updates](#21-installer-and-updates)
22. [User experience](#22-user-experience)
23. [Testing and release gates](#23-testing-and-release-gates)
24. [Delivery phases](#24-delivery-phases)
25. [Out of scope](#25-out-of-scope)
26. [Open decisions and spikes](#26-open-decisions-and-spikes)

Appendices: [A. Reason codes](#appendix-a-reason-codes) · [B. Changes from the original brief](#appendix-b-changes-from-the-original-brief) · [C. Coverage of the original brief](#appendix-c-coverage-of-the-original-brief) · [D. Sources](#appendix-d-sources)

---

## 1. Vision and promise

A user backs up their PC, resets or replaces it, installs Iterum, opens their backup, and gets a working environment back with as little manual work as Windows allows.

Iterum serves two kinds of user with the same engine:

- **Everyday users**, who want files, apps, browsers and settings back without learning anything technical.
- **Developers and power users**, who want exact toolchain versions, WSL, repositories, PATH and custom destinations.

### The promise

Iterum promises four things:

1. **Nothing is dropped silently.** Every item found is backed up, handed to the user as a clear task, or reported as not possible with a reason.
2. **Nothing is called restored until it has been checked.**
3. **When Iterum cannot do something, it says why and gives the best available next step.**
4. **The user does not need to remember what they had.** Iterum finds it, shows it and explains what will happen to it.

It does not promise that every login session, licence or installer change can be moved or reversed. Windows and app vendors prevent some of that on purpose.

### Project type

Iterum is a personal project, published so people can see the work. It has no paid version, accounts, advertising or hosted service. This removes business features from the plan. It does **not** lower the safety standard, because anyone who downloads it may trust it with real files and passwords.

The public repository must:

- State clearly what works, what is experimental and what is only planned.
- Say that the software has not been independently reviewed, until that is no longer true.
- Contain only made-up test data. Real backups, vaults, account details, scan results and personal paths are never committed, including in screenshots.
- Offer a way to report security problems privately.

### Supported scenarios

- Reset or clean install on the same PC.
- Move to a new PC with different hardware.
- Replaced, reformatted or re-lettered drives.
- A different Windows username.
- Partial restore onto a PC that is already in use.

### Supported systems

- Windows 11 x64: full support.
- Windows 11 ARM64: not scheduled, because it needs test hardware. Backups record architecture from the first version so this needs no format change.
- Windows 10 x64: supported as a **source** to back up from. Restore to Windows 10 is best effort.

---

## 2. Principles

1. **No account required.** Everything local works offline without registration.
2. **The user owns the data.** Backups can be opened without the vendor (see [8.7](#87-recovery-without-iterum)).
3. **Portable by design.** Old absolute paths are history, never identity.
4. **Automatic first, assisted second, manual last.** See the assistance ladder.
5. **Ask once, ask early.** Questions are collected before the restore starts.
6. **Preview before change.** Every install, write, variable change and deletion appears in a plan.
7. **Least privilege.** The interface never runs as administrator.
8. **Honest status.** Partial success is shown as partial success.
9. **Move, don't delete.** Undo uses quarantine by default.
10. **Do not defeat security controls.** Iterum uses export features that vendors provide. It never extracts protected browser secrets, injects into other processes or impersonates another app.
11. **Extensible.** New app support is added as adapters, not engine changes.
12. **Show, then ask.** Never ask an open question when Iterum can show a list to confirm.
13. **No unexplained gaps.** Unknown items are shown as unknown, not left out.

---

## 3. The assistance ladder

This is the central rule of the product. Every backup, restore and undo action has a current level. Iterum starts at the highest level available and steps down only when that level fails or does not exist.

| Level | Name | What happens | Example |
|---|---|---|---|
| **1** | Automatic | Iterum does it and verifies it. | Restore files, install Git |
| **2** | Assisted | Iterum opens the right screen and prepares everything. The user approves, signs in or clicks. Iterum detects completion and continues. | Browser password export |
| **3** | Guided | Iterum gives exact steps, names and locations. The user does the work or supplies a file. Iterum validates the result. | Upload a licence file or an old installer |
| **4** | Not possible | Iterum states the reason and offers alternatives. | Moving a passkey stored in the PC's security chip |

### Rules

- Each adapter declares its level for each capability: capture, install, configure, verify and undo.
- Stepping down is always recorded and visible.
- A step down never blocks unrelated work.
- Level 4 needs a specific reason code and at least one suggestion, or the explicit statement "No known workaround". Messages such as "Something went wrong" are not acceptable as a final state.

### 3.1 Action Center

All level 2 and 3 work appears in one list, not in scattered pop-ups. Each task contains:

- What is needed, in one sentence.
- Why Iterum cannot do it alone.
- Exact steps, with buttons that open the correct app, settings page or folder.
- Exact names and full paths, each with a copy button.
- An "Attach file" area when a file is needed.
- "Check again", "Skip" and "Remind me later".
- What happens if the user skips it.

Tasks survive restarts. Iterum rechecks automatically where it can detect completion.

### 3.2 Attached files

Users can attach files that Iterum cannot collect alone, including:

- Password CSV files exported from a browser or password manager.
- Installers that can no longer be downloaded.
- Licence files and activation details.
- Settings files exported from inside an app.
- Any other file, linked to an app or category with a note.

For every attachment Iterum:

1. Identifies the type from its contents, not only its extension.
2. Validates it, for example required CSV columns and row count.
3. Shows what it recognised before accepting it.
4. Classifies it as ordinary or secret. Secret files go to the vault.
5. Encrypts it into the backup.
6. Offers to remove the original if it is a plaintext secret.

Attached installers are hashed and their signature is checked. They are never run without the approval described in [19.4](#194-software-trust).

---

## 4. Finding everything

**The user should never have to remember what is on their PC.** Iterum looks first and shows what it found. The user confirms, removes or adds.

The question changes from *"What do you want to back up?"* to *"Here is what we found. Does this look right?"*

### 4.1 The flow

1. **What is happening?** Reset this PC, move to a new PC, replace a drive, or just keep a regular backup.
2. **Which drives are affected?** See [4.2](#42-drives-and-partitions).
3. **Scan.** Results appear while the scan runs. The user can keep working.
4. **Review.** Recommended items are already selected.
5. **Did we miss anything?** One optional screen of reminders based on what was found.
6. **See what will not be saved**, before starting.
7. **Back up.**

A user who trusts the recommendations can press **Back up everything recommended** after step 3. Questions about secrets, very large items and anything Iterum cannot save are still shown.

### 4.2 Drives and partitions

A drive that will not be erased may not need a backup. Iterum shows every drive and partition, grouped by **physical disk**, and asks what will happen to each.

| Answer | Default behaviour |
|---|---|
| **Will be erased or left behind** | Scan and recommend normally |
| **Staying** | Do not copy its files. Remember what is there so it can be reconnected |
| **Not sure** | Treat as if it will be erased |

Each drive also has a setting the user can change at any time:

- **Back up:** normal behaviour.
- **Remember only:** save a list of apps, projects and folder locations, but not the files. Default for drives that are staying.
- **Ignore completely:** do not scan or record anything.

Folders, file types, apps and size limits can be excluded the same way. Exclusions are saved by drive identity, not letter, and also apply to scheduled backups. If a drive cannot be recognised reliably, Iterum asks.

**Defaults by situation**

- *Reset this PC:* the Windows drive will be erased, and others are "Not sure" until confirmed. Windows can erase either one drive or all drives, depending on the option chosen, so Iterum shows which option matches the user's answer.
- *New PC:* every internal drive is treated as left behind unless the user says it is moving.
- *Regular backup:* nothing is assumed to be safe. A drive can still fail, and Iterum says so once when a drive is excluded.

**A drive that stays can still lose things.** Iterum checks and explains these cases:

| Situation | What happens | What Iterum does |
|---|---|---|
| Apps installed on `D:`, Windows on `C:` erased | Files remain, but Windows forgets the app. Its settings were probably on `C:` | Back up the settings and registration details. After the reset, reconnect or repair the app where supported, otherwise reinstall it over the same folder |
| Game library on `D:` | Large files remain | Save the library location and local saves, then point the launcher at the old folder |
| BitLocker-protected `D:` | Automatic unlocking may stop after the reset | Require confirmation that the recovery key is saved elsewhere |
| EFS-encrypted files on `D:` | The key is in the erased Windows profile, so files become unreadable | Block "Ready to wipe" until the key is exported or the files are backed up |
| Documents folder moved to `D:` | The folder remains, but Windows no longer points to it | Restore the folder location |
| `D:` is a partition on the same disk as `C:` | Deleting partitions during a clean install erases it too | Show a clear warning on the disk map |
| Mirrored or pooled drives | Removing one member can affect the whole set | Treat the set as one unit |
| File permissions belong to the old account | Access may be denied after reset | Explain it and offer a reviewed permission repair |

### 4.3 How Iterum finds things

No single source is complete, so several are combined.

| Evidence | Examples | Finds |
|---|---|---|
| Install records | Registry, WinGet, Microsoft Store, Chocolatey, Scoop | Normal applications |
| Standalone programs | Executables in user folders, drive roots and non-Windows drives that no install record explains | Portable and personal apps |
| Download origin | The web address Windows often stores with a downloaded file | Apps from GitHub and vendor websites |
| Recent use | Recent files, jump lists, recent-project lists in editors, program use records, file dates | What matters now |
| Importance signals | Pinned apps, desktop shortcuts, startup items, scheduled tasks, default apps | What the user relies on |
| Developer traces | PATH, tool folders, version managers, shell profiles, project files | Toolchains and projects |
| App knowledge | A maintained catalogue of known data and save locations | Mail, notes, game saves, databases |
| Leftover check | Large, unusual or unexplained folders | Anything the other methods missed |

**Limits, stated on screen:** recent-use history may be turned off or cleared, portable programs may carry no origin information, and some folders need administrator rights to scan. When history is missing, Iterum uses file dates and says that its suggestions are less certain. An optional administrator scan covers protected areas.

### 4.4 Recent does not mean important

A thesis from three years ago is not recent, but losing it would hurt. Suggestions therefore ask first: **"Could you get this back?"**

| Group | Meaning | Default |
|---|---|---|
| **Only copy** | Personal work, unpushed code, local saves, own apps, databases | Selected, even if old |
| **Hard to recreate** | Settings, profiles, licences, custom toolchains | Selected |
| **Can be downloaded again** | Public apps, package caches, large game files | Save the list, not the files |
| **Rebuildable or temporary** | Build output, caches, `node_modules` | Not selected |
| **Not sure** | Not recognised | **Shown for a decision. Never hidden** |

Recent use changes the order and the explanation. It never causes an old item to be hidden.

### 4.5 The review screen

Tabs: **Suggested · Apps · My apps · Developer tools · Files and folders · Not sure · Skipped**

Each row shows:

- Name, icon, version, size and location.
- **Why it is here**, for example "Opened 14 times this month", "Only copy found" or "Used by 3 projects".
- What will be saved: the app, its settings, its data, or only a note.
- What will happen on restore, using the labels in [5.2](#52-application-identity-and-records).
- A warning if any part cannot be saved.

Controls: search, sort by last used or size, filter by drive, select groups, **Add app**, **Add file or folder**, drag and drop, and "Always skip this". A running size total shows whether the destination has enough room.

Related things stay together. Selecting an app shows its settings, data and required tools as one expandable item. Removing a tool that a selected project needs produces a warning.

### 4.6 Apps from GitHub and the user's own apps

These are often missing from every package manager, and some exist nowhere else. They get their own **My apps** tab.

**Cases covered**

| Case | How it is recognised | What is saved |
|---|---|---|
| Installed with a setup file from GitHub Releases | Install record, download origin, publisher links | Repository, release, file name, hash and a copy of the installer if available |
| Portable program or ZIP | Standalone program check, download origin | The whole program folder, plus its source if known |
| Built on this PC | Location inside a repository, project files | Source, unpushed work, build steps and the built program |
| Installed by a developer tool, such as `cargo install --git`, `pip install git+…`, `npm link` or `go install` | That tool's own records | Source address, revision and options. Linked local projects are included |
| Self-signed or developer-mode Store package | Package records | Package, public certificate and source |
| Script or command-line helper | PATH, shell profiles, scheduled tasks, shortcuts | The script and whatever starts it |

**Finding the source.** Iterum checks the download origin, Git remotes, package-tool records and links in the install entry. GitHub provides SHA-256 values for release files, which can confirm that a saved installer matches a release. Older releases may have no value. If the source is still uncertain, Iterum shows its best guess and lets the user paste a repository link.

**Always kept for "My apps", by default:**

1. The installer or program itself, because a personal or private release may disappear.
2. The app's settings and data folders, matched by name, publisher and install records, then confirmed by the user when uncertain.
3. Shortcuts, startup entries, scheduled tasks, services and PATH entries that belong to it.
4. For apps the user develops: source, local-only work, `.env` files and signing keys. Secrets go to the vault.

**Restore order**

1. The same release from GitHub, checked against the saved hash.
2. The saved installer or program folder.
3. Build from source, with approval, after its tools are restored.
4. A task with exact steps.

The user may choose the newest release instead. Private repositories need a GitHub sign-in or the saved copy.

**Unsigned apps.** Personal apps are often unsigned. The user can mark an app as **Trusted by me** during backup. On restore, these apps are listed together for one clear approval, and each file must match its saved hash. See [19.4](#194-software-trust).

**Watch mode (Phase 3).** If Iterum cannot tell where a personal app stores data, the user can run the app once while Iterum notes which folders it changes, and then confirm the result.

### 4.7 Developer tools

Iterum lists **every** developer tool it can find, including tools it cannot restore yet.

**How the list is built**

1. Dedicated adapters look for the tools in [14.4](#144-developer-adapters).
2. Every program reachable through PATH is checked and grouped by the folder or package that owns it.
3. Version managers and package tools are asked what they have installed.
4. Project files are read to see which tools and versions are **required**, even if they are not on PATH.
5. Standard tool folders are checked on every included drive.
6. Anything left over appears as **Unrecognised tool**, with its path. The user can name it, link a source, back up its folder or skip it.

The tool catalogue is signed data that can be updated without updating Iterum, and it also works offline.

**Target catalogue**

| Family | Examples |
|---|---|
| Languages and runtimes | Python, Java, Kotlin, Rust, Go, Node.js, Deno, Bun, .NET, Ruby, PHP, Perl, R, Julia, Lua, Haskell, Erlang, Elixir, Zig, Nim, Dart, Flutter |
| Compilers and toolchains | MSVC, Windows SDK, LLVM/Clang, MinGW, MSYS2, Cygwin, NASM, CUDA, Arm GNU |
| Build tools | CMake, Ninja, Make, Meson, Bazel, Gradle, Maven, Ant, MSBuild |
| Version managers | rustup, uv, pyenv-win, Conda, nvm-windows, fnm, Volta, mise |
| Package tools | pip, pipx, Poetry, npm, pnpm, Yarn, Cargo, NuGet, vcpkg, Conan, Composer |
| Source control | Git, Git LFS, GitHub CLI, Mercurial, Subversion |
| Containers and virtual machines | Docker, Podman, WSL, Hyper-V, VirtualBox, VMware |
| Cloud and infrastructure | AWS, Azure and Google Cloud CLIs, kubectl, Helm, Terraform |
| Databases | PostgreSQL, MySQL, MariaDB, SQL Server, MongoDB, Redis, SQLite tools |
| Mobile, embedded and games | Android SDK, Arduino, PlatformIO, ESP-IDF, Unity, Unreal Engine, Godot |
| Local AI | Ollama, LM Studio, ComfyUI, model folders |
| API and debugging | Postman, Insomnia, Wireshark, WinDbg |

Each tool carries one of three labels:

- **Full support:** captured, reinstalled, configured and tested.
- **Basic support:** reinstalled from a known source, with settings copied where understood.
- **Listed only:** recorded so the user does not forget it, but reinstalled by the user.

**Being listed does not mean it can be restored,** and the label makes that clear. Tools inside WSL or a container are saved with that environment and are not listed as Windows tools.

### 4.8 Several versions of the same program

Every installation is a separate item. The user can keep one, several or all.

```text
Python                                                     2 of 3 selected
├─ [x] 3.12.8  x64  E:\Languages\Python312   Default · used by 4 projects
├─ [x] 3.10.11 x64  C:\Python310             Used by 1 project
└─ [ ] 3.9.13  x86  C:\Python39-32           Not used by any project found
```

Each version shows its source, architecture, location, last use where known, installed packages, whether it is the default, and which projects or environments need it.

- **Default:** select versions that a project or environment needs, the current default, and any recently used version. Others stay visible and unselected, with the reason.
- Leaving out a needed version shows what will stop working, with two choices: keep it or continue anyway.
- Moving an environment to another version is offered but never automatic, because packages may break.
- On restore, versions are installed side by side where the vendor supports it. Iterum restores the chosen **default version** and PATH order.
- If two versions cannot exist together, the plan says so before anything is installed.
- The same version installed twice, for example from python.org and the Microsoft Store, is shown as two installations with their sources.
- Windows' placeholder `python.exe` shortcuts are not counted as an installation.

The same behaviour applies to Java, Node.js, .NET, Go, Visual Studio, JetBrains IDEs, Unity, CUDA and any other program that allows it.

### 4.9 Things people forget

These are checked by default because they are commonly missed.

| Often forgotten | Solution |
|---|---|
| Passwords, codes and setup steps known only from memory, paper or a text file | Offer **Notes and personal vault** with quick entry for many accounts |
| Game saves outside cloud sync | Check known save locations and show which games are found |
| Browser profiles other than the main one | List every profile separately |
| Desktop, Downloads and the Recycle Bin | Include Desktop, review Downloads by type and age, and warn if the Recycle Bin contains recent files |
| Folders at the root of `C:` | Show each unexplained folder |
| Email stored locally | Detect Outlook data files and Thunderbird profiles |
| Notes and unsaved editor tabs | Sticky Notes, Notepad tabs, Obsidian vaults and editor backups. Remind the user to save open work |
| Local databases | Detect servers and use their own export tools instead of copying live files |
| Virtual machines, WSL and Docker volumes | List with size and last use |
| Password manager files | Detect local vault files such as `.kdbx` |
| Private keys of every kind | Recognise them by content, say what each one is for and how bad losing it would be, and offer the vault. See [6.8](#68-other-credentials) |
| `.env` and other files ignored by Git | List per project |
| Creative tools | Presets, plug-ins, brushes, OBS scenes, catalogues and linked media on other drives |
| Custom fonts, sounds and wallpapers | Include in Windows settings |
| Phone backups on the PC | Detect and show size |
| VPN, Wi-Fi, printers and mapped drives | Save supported configurations. List the rest |
| Scheduled tasks and startup scripts | List those not created by Windows, along with the files they run |
| Hosts file and custom firewall rules | Show for review. Never restore silently |
| Taskbar and Start pins | Restore where Windows allows. Otherwise save a visual list |
| Licence keys and device limits | Reminder to save the key and deactivate this PC |
| Other people's accounts on the PC | Warn that their files are not covered, and explain how to include them with their sign-in or an administrator |
| Files that exist only on an attached USB drive or SD card | Show as a separate drive. Never assume they are included |
| Cloud folders that are not fully synced | Warn about pending uploads and online-only files |

**"Did we miss anything?"** shows a short set of prompts such as Photos, School or work, Music and video projects, Game saves, Notes, Licences and **Passwords or details to write down**. Each one displays what Iterum already found, so the user checks a list and does not start from memory. It can be skipped.

### 4.10 Coverage: every item is accounted for

For each included drive, Iterum places everything it can see into one group:

| State | Meaning |
|---|---|
| **Backed up** | Saved and verified |
| **Will be reinstalled** | Details saved and a source is available |
| **Needs you** | An open task |
| **Skipped by you** | A deliberate choice |
| **Cannot be saved** | With the reason and an alternative |
| **Not reviewed** | Found, but no decision yet |
| **Not checked** | Iterum could not read this area |

Windows' own files and caches are summarised as "Provided by Windows" or "Rebuildable".

The main view is **"What you would lose if you wiped now."** The goal is an empty list, or one containing only things the user accepted. Iterum does not show a single "100% protected" score, because a percentage could hide one important file.

### 4.11 Honest about what cannot be saved

Limits appear **before** the backup, in the result, in the Ready-to-wipe check and on the recovery sheet. They are never placed only in a log or help page.

Three phrases are used consistently:

- **Can't be saved:** "You'll need to sign in to Discord again. Its login is locked to this PC."
- **Partly saved:** "We saved your settings and plug-in list, but not the licence."
- **Saved, not tested:** "We copied this app's folder, but we don't know if it will run on another PC."

Rules:

- Each limit names the exact item and says what the user will need to do later.
- "Not supported yet" and "not possible" are different, and are never mixed.
- An unknown app is never described as fully backed up just because its folder was copied.
- Accepting a limit removes it from the blocker list but not from the report.

Known examples include login sessions, passkeys, device-bound licences, protected media, app data encrypted for this PC, locked drives and accounts the user cannot access.

### 4.12 Adding things later

A backup is not a one-time decision.

- **Add anything, any time.** New selections go into the next incremental backup without starting again.
- **New since last backup.** Newly installed apps, versions, projects and large folders appear in a small review list. Users can choose to include new items automatically by category.
- **Right-click "Add to Iterum"** in File Explorer, as an optional feature.
- **Changed since last backup** is checked again just before a wipe.
- **After a wipe, items that were never saved cannot be added.** Iterum states this before the reset, not after.

**"Where is it?" search.** After a restore, the user can search for any app, file or folder. Iterum answers: restored here, still in the backup, skipped on this date, could not be saved because of this reason, or never seen. This works because names of skipped items are kept in the encrypted record, unless the drive was set to "Ignore completely".

### 4.13 Scan privacy and performance

- Scanning happens on the PC. File lists, app lists and history are never uploaded.
- File contents are not read during a scan, except known project and settings files needed for identification.
- Recent-use history is only used for suggestions. It is not stored in the backup, and the user can turn it off.
- Looking up a GitHub release or package source reveals that name to the service. Iterum asks once before online lookups and works without them.
- Folders can be marked private so their names do not appear in suggestions.
- Scans run at low priority, pause on battery saver, and use a cached index for later runs.

### 4.14 Rescue mode: when there is no backup

For a user whose old PC will not start, or who installed Windows before making a backup, Iterum can scan an **old Windows installation** on:

- An old drive connected inside the PC or with a USB adapter.
- Another partition.
- A `Windows.old` folder.

It reads the old folders, app records, settings, projects and tool lists. The results appear on the normal review screen and can be saved as a proper backup or restored directly.

| Usually recoverable | Usually not |
|---|---|
| Personal files, projects and Git data | Chrome and Edge passwords, cookies and logins |
| List of installed apps and versions | Most data encrypted for the old Windows account |
| Many app settings, bookmarks and Firefox profiles | Passkeys and Windows Hello |
| Developer tool lists, PATH and fonts | Files encrypted with EFS, without their key |
| Driver packages | Device-bound licences |

**Safety rules**

- The old drive is treated as **read-only**. Old settings files are copied first and read from the copy.
- BitLocker drives need the user's recovery key. Iterum does not bypass locks or passwords.
- Protected folders may need administrator approval. Permissions on the old drive are not changed.
- If the drive shows signs of failing, Iterum recommends copying the most important files first or asking a recovery specialist. It avoids a long scan.
- Only use it on drives the user owns or has permission to open.

**Honest limits**

- Windows' **Reset this PC does not create a `Windows.old` folder**. If a reset removed everything and there is no old drive or other copy, rescue mode has nothing to read.
- After a Windows upgrade, `Windows.old` is normally removed after about 10 days, and another install or reset can remove it sooner. Iterum shows this and suggests rescuing the files first.
- Iterum does not recover deleted files. If files were erased, it advises the user to stop using that drive and look at dedicated recovery tools or services.

---

## 5. What gets backed up

Every category can be switched on or off, and every item inside it can be selected separately.

### 5.1 Categories

| Category | Captured | Main limits |
|---|---|---|
| My apps and GitHub apps | Program or installer, source, settings, data, startup links | See [4.6](#46-apps-from-github-and-the-users-own-apps) |
| Installed applications | Identity, version, architecture, install method, location, source, supported settings | Program folders are not copied as a restore method |
| Developer environments | Toolchain versions, configuration, global packages, manifests | Virtual environments and caches are rebuilt |
| IDEs and editors | Settings, extensions, keymaps, snippets, workload lists | Accounts and some licences need sign-in |
| Browsers | See [section 6](#6-passwords-browsers-and-accounts) | Sessions generally do not move |
| Drivers | Third-party driver packages, device IDs, versions | Used only on matching hardware |
| Windows settings | An explicit list of supported settings | No whole-registry restore |
| Environment variables | User and system variables, PATH entries with owners | Merged, never replaced wholesale |
| Registry | Keys owned by adapters, plus keys chosen by the user | Hardware and security keys are blocked |
| Repositories | URLs, branches, commits, submodules, local-only work | See 5.4 |
| Notes and personal vault | Anything the user writes down: accounts, passwords, codes, notes and small files | See [6.9](#69-notes-and-personal-vault) |
| Accounts and credentials | Supported vault items and sign-in reminders | Never stored as ordinary settings |
| Personal files | Known folders, chosen folders, projects, media | See 5.5 |
| Custom categories | User-defined paths and rules | Subject to safety rules |
| App settings | Everything in [section 17](#17-iterums-own-settings) | Secrets excluded |

### 5.2 Application identity and records

Section 4 describes how apps are found. One app often appears in several sources, so results are merged using product codes, package IDs, publisher, install path and signature. Uncertain matches are shown to the user, not merged silently. **Different versions, architectures or install folders are never merged into one item.**

Each installation records: name, publisher, version, architecture, scope (user or machine), install method, install path, drive, source and how sure Iterum is about it, silent-install knowledge, uninstall information, dependencies, what uses it, settings and data locations, adapter, and restore level.

Each installation is labelled before backup:

- **Restores automatically**
- **Restores with your help**
- **Reinstall yourself** (link and settings are saved)
- **Saved, not tested** (files copied, but not known to work elsewhere)
- **Not supported yet** (details are still recorded)

### 5.3 Version policy and installer cache

Old versions often disappear from package sources. Each app has a version policy:

1. **Exact version.**
2. **Same compatible line.** Default for runtimes and developer tools. Each adapter defines what "compatible" means: Python 3.12.x stays on 3.12, while Java 21 stays on 21.
3. **Latest version.** Default for browsers and other self-updating apps.

If the requested version is unavailable, the plan shows the substitute before anything runs.

**Installer cache (optional).** The user can include installer files in the backup so an app can be restored offline or after its download disappears. Iterum shows the added size, verifies signatures, and skips installers whose terms or format do not permit it. Users can attach installers manually.

### 5.4 Repositories

GitHub sign-in is optional and is only used to list repositories. It uses the OAuth device flow, so the user signs in on GitHub's website. Local repositories from any host work without it.

For each repository, capture remotes, current branch, commit, submodules, LFS use, local Git configuration, and setup recipe.

**Work that exists only on this PC** is the biggest risk, so it is always checked:

- Uncommitted and untracked files.
- Unpushed commits and local-only branches.
- Stashes.

The default is to back up the full `.git` directory and local-only work whenever any exists. A clean, fully pushed repository can be stored as a reference and cloned later. Ignored files such as `.env` are listed separately and treated as secrets when selected.

Release information and selected release files can also be saved, which is useful for custom apps installed from GitHub releases.

**On restore,** Iterum clones or unpacks each repository into its resolved location, checks out the recorded branch and commit, restores submodules, LFS files and local-only work, and then offers to install the project's dependencies. Repository setup commands are scripts, so they need approval under [14.3](#143-recipe-safety).

### 5.5 Files that need special handling

| Case | Behaviour |
|---|---|
| Files in use | Read from a Volume Shadow Copy snapshot, which needs elevation. Without it, retry and report. |
| Cloud-only files (OneDrive and similar) | Never downloaded silently. The user chooses: record only, or download and include, with the size shown. |
| EFS-encrypted files | Warn. Content is captured only while the user can read it, and is then protected by backup encryption. |
| Links and junctions | Recorded as links. Never followed outside the selected root. |
| Hard links, sparse files, alternate data streams | Preserved where the destination supports them. Otherwise reported. |
| Permissions | Stored. Portable permissions are reapplied by default; entries for old accounts are mapped or left out, and reported. |
| Long paths and case-sensitive folders | Supported throughout. |
| Virtual disks and databases | Captured only through an adapter or a consistent snapshot. |
| Unreadable files | Listed in the backup result with a reason. The backup is marked "Finished: items need attention". |

### 5.6 Drivers

**Backing up**

- Export third-party driver packages using supported Windows tools (`pnputil` or DISM).
- Record each driver's device, hardware IDs, class, provider, version, date and architecture, plus the related vendor utility.
- Save network and storage drivers to a separate folder as well, because a clean Windows install may have no internet access without them.

**Restoring** depends on the hardware check in [11.6](#116-hardware-check). The decision is made **for each device**, not for the whole PC, because a new PC can share some parts with the old one.

| Result for the device | Default | User choices |
|---|---|---|
| **Same device** | Selected: install the saved driver | Use saved, use a newer one from Windows Update or the vendor, or skip |
| **Similar device**, and Windows reports the driver as compatible | Not selected, explained | Install, find the correct driver, or skip |
| **Different device** | Not selected, explained | Find the correct driver, **add the saved driver anyway**, or skip |
| **Device not present** | Not selected, explained | Add it for later, for example for a printer that is not connected, or skip |

**What "add anyway" really does.** Iterum adds the driver package to Windows' driver store. Windows uses it only if a matching device is present. The screen says: *"This driver was made for a different device. Windows will probably not use it."* It is never reported as "installed and working" unless a device is actually using it.

**Always**

- Show the saved and current driver versions side by side. If the current driver is newer, keeping it is the default.
- Let Windows rank drivers. Never bypass that ranking, signature checks or Windows' vulnerable-driver protection.
- Create undo information first, and a restore point where available.
- Install display, storage and network drivers separately, and check each before continuing. Keep the working network driver until the replacement is confirmed.
- Check the device after installation. A device with a reported problem counts as **Failed**, even if the installer reported success.
- Firmware and BIOS updates are out of scope.

### 5.7 Windows settings

Settings are restored from a maintained allowlist, grouped as Appearance, Taskbar and Start, File Explorer, Input, Accessibility, Region, Power, Default apps, Optional features, Fonts, Scheduled tasks and Network shares.

Each setting records the Windows builds it was tested on. Windows protects some choices, including default apps, from being set by other software. Those are level 2 tasks that open the correct Settings page.

---

## 6. Passwords, browsers and accounts

### 6.1 The rule on passwords

> **Iterum never asks for the user's Windows PIN, Windows password, Google password, Microsoft password or browser password in order to do its work.** When identity must be proven, the user types it into the real Windows or browser prompt that Iterum opened for them.
>
> **The user may still choose to save any of these in their own vault** (see [6.9](#69-notes-and-personal-vault)). Iterum only stores, shows and copies what the user saved. It never uses those entries to sign in or approve something by itself.

This keeps the easy flow the product needs without teaching users to type system passwords into a third-party window. It also avoids behaviour that security software treats as password theft.

Iterum itself asks for only:

- The backup passphrase, and a separate vault password if the user sets one.
- Credentials for services the user chooses to connect, such as S3 keys. These go straight to the vault.

### 6.2 Why browser secrets cannot simply be copied

- Chrome's app-bound encryption ties protected data to both the browser and the machine. A copied profile does not carry a usable key.
- Other Chromium browsers use the same or similar protections, and coverage changes between versions.
- Chromium also signs some preferences with machine-specific values, so copied settings and extensions may be reset.
- Firefox differs: its login file and key file can move together as a matched pair.

### 6.3 Password capture for Chromium browsers (level 2)

Applies to Chrome, Edge, Brave, Vivaldi and Opera, for each browser profile separately.

1. Iterum explains what will happen and offers the alternatives in 6.6.
2. It creates a private drop folder. Only the current user can access it, it is excluded from search indexing where possible, and it is never inside a cloud-synced folder.
3. It opens the correct browser and profile at the password settings page. If a direct link is not permitted, it opens the browser and shows an illustrated step guide.
4. The user clicks Export and completes the **Windows Hello or password prompt themselves**.
5. The user saves the file. Iterum shows the drop folder path with a copy button. It also watches the Downloads folder during this task only, and asks before using a file found there.
6. Iterum validates the file and shows a summary such as "312 passwords found". Passwords are never displayed or logged.
7. The contents are encrypted into the vault and read back to confirm.
8. The plaintext file is deleted, bypassing the Recycle Bin.
9. Iterum reports the result.

**Honest limits**

- Deleting a file on an SSD does not guarantee that its old data is unrecoverable. Iterum says so and recommends drive encryption.
- If Iterum closes or crashes mid-task, the next launch checks the drop folder first and finishes or removes any leftover file.
- If the CSV was saved in a cloud-synced folder, Iterum warns that a copy or version may remain online.

**Automation boundary.** Iterum may open pages, watch for the exported file and process it. An optional "click through the menus for me" mode using Windows accessibility automation will be tested in Phase 3, and kept only if it:

- is off by default and clearly labelled;
- stops before the identity prompt;
- is limited to tested browser versions;
- falls back to the guide at once when the screen is unexpected.

**If export is unavailable,** for example blocked by company policy, Iterum explains the reason and offers: browser sync, a password manager export, attaching a CSV manually, or skipping.

### 6.4 Password restore for Chromium browsers (level 2)

1. The user unlocks the vault and chooses the destination browser and profile.
2. Iterum checks the file against that browser's import rules. For Google Password Manager this means `url`, `username` and `password` columns and at most 3,000 entries per file, so larger sets are split.
3. A temporary CSV is written to a private folder only when the user is ready to import.
4. Iterum opens the import page and guides the user to select the file.
5. The user confirms the count shown by the browser.
6. Temporary files are deleted, with the same crash recovery as above.

Notes, passkeys or other fields that the destination cannot import are listed and stay in the vault.

The vault can also show a single entry, behind a fresh unlock, so a failed import never locks the user out of an account.

### 6.5 Firefox (level 1)

- Back up a closed or snapshotted profile, including `logins.json` and `key4.db` together.
- If a Primary Password is set, it stays in force. Iterum reminds the user that they need it and does not ask for it.
- Restore into a new profile by default. Replacing an existing profile needs confirmation, and the current one is kept.
- CSV export is available as a fallback.

### 6.6 Alternatives always offered

- **Browser sync**, usually the easiest choice for people who already use it. Iterum checks what it can and asks the user to confirm that sync is on for each profile.
- **A dedicated password manager.** Iterum detects common ones and reminds the user to confirm vault access and recovery codes.

### 6.7 Browser data matrix

| Data | Firefox | Chromium browsers |
|---|---|---|
| Bookmarks | Automatic | Automatic |
| History | Automatic | Automatic when format versions are compatible |
| Extensions | Automatic | List is captured. Reinstall from the store with user approval |
| Extension data | Automatic, best effort | Best effort for each extension; use the extension's own export where it exists |
| Preferences | Automatic | Portable subset only |
| Open tabs | Automatic | Saved as a URL list that can be reopened |
| Passwords | Automatic | Assisted export and import |
| Autofill addresses | Automatic, best effort | Best effort, or browser sync |
| Payment cards | User re-enters | User re-enters |
| Cookies and logins | Best effort; websites may still sign out | Not possible. User signs in again |
| Passkeys | Not possible from Iterum | Not possible from Iterum. Use the provider's sync or register a new one |

Browser data must be written only while the target browser is closed. Iterum asks to close it and never force-closes it without consent.

**Future path.** The FIDO Credential Exchange Format is a published standard, but its transfer protocol was still a draft in the sources checked, and support in Windows browsers was not confirmed. The vault's internal record should map cleanly to it so a direct, encrypted transfer can replace CSV later.

### 6.8 Other credentials

| Item | Treatment |
|---|---|
| Private keys | Vault, opt-in, as described below. |
| Git credentials and CLI tokens | Not copied by default. Sign in again. Where a tool has a portable file, opt-in vault capture. |
| Windows Credential Manager | Names are listed as a reminder. No bulk extraction. |
| Wi-Fi profiles | Opt-in export through Windows. Passwords go to the vault. |
| Certificates | Exported only when Windows marks the private key exportable. Otherwise level 4. |
| Software licences | The user can save a key or attach a file in the vault. Reminders to deactivate or sign out before wiping. |
| Authenticator apps | Reminder to move or back them up. Recovery codes can be saved in the vault. |

#### Private keys

Some keys can never be made again. If an app's update key is gone, installed copies can't be updated any more. If the key of a backup program is gone, the backup can't be opened. Iterum treats these as what a reset would really destroy.

**Finding.** During a scan, small files that could be keys are opened and recognised by their content, not by their name:

| Kind | Examples |
|---|---|
| Signing | Tauri, minisign, signify, Android keystores, code-signing certificates |
| Encryption and backups | age, KeePass key files, Borg keys, encrypted rclone storage, saved BitLocker recovery keys |
| SSH and GPG | Keys, settings, known servers and the trust between people |
| Certificates | Files, and those Windows keeps for the account, including the one that opens files encrypted by Windows |
| Others | VPN profiles, recovery codes, wallets, sign-ins of developer tools |

**What is noted.** What the key is for (which server, project or program names it), its fingerprint, whether it has a password, copies of it elsewhere, and what losing it would mean. Never any part of the key itself.

**Three weights.** *Can't be made again*, *hard to replace*, and *easy to replace*. The first two block "ready to wipe" until they are safe. The last, such as the sign-in of a command-line tool, is only mentioned.

**Saving.** Nothing goes into the vault without the user's yes. What belongs together, such as a key, its public half and its password file, stays together. A key is called safe only when the vault that holds it is in a checked backup.

**Restoring.** Each key goes back to its old folder below the new account, readable only for its owner, so OpenSSH accepts it. A different key with the same name is never overwritten without asking: the user leaves it, replaces it (the old one goes to the quarantine) or keeps both. Lists of known servers are joined. GPG keys join an existing key ring. Certificates go back into Windows.

**What can't move** is said early: keys in a security chip, on a card, or marked as not exportable need a second way in before the reset. Iterum does not read BitLocker recovery keys out of Windows.

### 6.9 Notes and personal vault

Some of the most important things on a PC exist only in the user's head, on paper or in an unprotected text file. Iterum gives them one safe place that travels with the backup.

**The user can write down anything.** No entry has to fit a fixed form.

#### What can be saved

| Type | Typical fields |
|---|---|
| **Login** | Name, email or username, password, website, recovery email, recovery phone, sign-in method, notes |
| **Account group** | Many accounts of one kind in a table, such as all Gmail accounts |
| **Recovery codes** | Service, codes, and which ones are used |
| **Secret or code** | PIN, lock combination, alarm code, router login, SIM or device PIN |
| **Wi-Fi** | Network, password, router details |
| **Licence** | Product, key, account, purchase date, number of devices, receipt |
| **Card, bank or ID details** | Only what the user chooses to enter |
| **Contact or important information** | People, support numbers, addresses, medical or insurance details |
| **Secure file** | Any small document, image, certificate or key file |
| **Setup note** | "How I set this up", linked to an app, project or drive |
| **Checklist** | Things to do before or after the reset |
| **Free note** | Plain or formatted text |
| **Custom** | Any combination of the user's own fields |

**Custom fields** can be added to every type: text, hidden text, number, date, web link, email, phone, yes/no, list or file. A combination can be saved as a personal template and reused. Entries support folders, tags, favourites, colours and search.

#### Entering many accounts quickly

Example: a user with many Gmail accounts.

1. Choose **Add several accounts**, then "Gmail".
2. Type into a simple table, or paste existing text such as `name@gmail.com password`, one per line.
3. Iterum separates the columns on the PC and shows a preview. Unclear lines are highlighted, not guessed.
4. Correct anything needed, then save.

```text
Gmail accounts                                              4 entries
Email                    Password     Used for      Recovery email    2-step
personal@example.com     ••••••••     Main          backup@…          Phone
work@example.com         ••••••••     Job           personal@…        App
channel@example.com      ••••••••     YouTube       personal@…        Key
old@example.com          ••••••••     Old games     none              Off
```

Entries can also come from a CSV file, a text file, a password manager export, or the browser export in [6.3](#63-password-capture-for-chromium-browsers-level-2). Duplicates are shown for review. After importing a plaintext file, Iterum offers to delete it and explains the SSD and cloud-copy limits.

#### Two levels of protection

| Kind | Protection | Good for |
|---|---|---|
| **Vault entry** (default) | Encrypted, and needs a separate unlock to view | Passwords, codes, cards, private details |
| **Ordinary note** | Encrypted with the rest of the backup, visible once the backup is open | Setup notes and checklists |

If an ordinary note appears to contain a password, Iterum suggests moving it to the vault. Logins, codes, cards and recovery codes can only be saved in the vault.

#### Using the vault

- Passwords are hidden by default, with **Show** and **Copy** for each field.
- The vault locks after inactivity, on sleep, and when Windows locks. Windows Hello can be enabled as a quick unlock on that PC only. The vault password still works everywhere.
- By default the vault opens with the backup passphrase, entered again. The user can set a different vault password with its own recovery key.
- Older versions of an entry are kept, so an accidental change can be reversed.
- A password generator and a printable view of selected entries are included.
- Screen capture of open secrets is blocked where Windows supports it. This is a best effort, not a guarantee.
- Nothing is looked up online. A check for leaked passwords could be added later only as an opt-in feature.

#### Saved with every backup

- The vault works on its own, before the first backup, and is encrypted on this PC from the first entry.
- New and changed entries go into the next backup. The vault screen shows **"Saved on this PC, not in a backup yet"** until then.
- Backing up only the vault takes one click, for example to a USB drive.
- When two versions exist, such as on two PCs, Iterum merges entries that do not conflict and **keeps both** versions of those that do.
- Deleting an entry removes it from now on, but older backups still contain it until they are deleted. Iterum says so and offers to clean them up.

#### Used at the right moment

- During a restore, a sign-in task shows **"You have a saved entry for this account"** with a copy button after unlocking.
- A setup note appears beside the app or project it belongs to.
- An "after the reset" checklist opens when the restore finishes.
- Iterum does not type passwords into websites or other apps.

#### Avoiding a lockout

The user may need a password **before** Iterum is installed, for example to sign in to Microsoft during Windows setup or to download a backup from Google Drive. The Ready-to-wipe check therefore looks for these traps:

| Trap | What Iterum does |
|---|---|
| The backup is in a cloud account whose password exists only inside that backup | Blocks "Ready to wipe" until the user confirms another way in |
| The backup passphrase or recovery key is saved only in the vault | Warns that it cannot open itself |
| The email used for Windows setup is saved only in the vault | Suggests writing it down or keeping it on a phone |
| 2-step verification depends on this PC | Asks the user to add another method first |
| The vault changed after the last backup | Requires a new vault backup |

**A saved password may not be enough.** Google and other services can still ask for a phone, a recovery email or a second step on a new PC. Iterum suggests saving recovery codes and checking recovery details for important accounts before the reset. Keeping the password and the recovery codes in the same vault is convenient but means one unlock exposes both, so the user is told this and can keep the codes elsewhere.

#### Limits, stated plainly

- If both the vault password and its recovery key are lost, nobody can open the vault, including the makers of Iterum.
- Malware on the PC may capture secrets while the vault is open.
- The vault is not a full password manager. It has no browser autofill, sharing or live sync between devices. It can import from those tools and export to them. A plaintext export needs a fresh unlock and shows a clear warning.

### 6.10 Emergency access

If the user forgets the passphrase or is unavailable, trusted people can help open the backup. This is optional and off by default.

- The recovery key is split into parts, for example **any 2 of 3**. One part alone reveals nothing useful.
- Each part is a printable sheet or file with simple instructions. It does not include a password or say what is in the backup.
- The user chooses whether the parts open the backup only, or the vault as well.
- Iterum asks the user to test the parts once before relying on them.
- An established, reviewed method (Shamir's secret sharing) and library is used.

**Limits, shown during setup:** Iterum works offline, so it cannot enforce a waiting period or alert the user when parts are used. Anyone holding enough parts **and** a copy of the backup can open it. Replacing the parts protects future backups, but old copies of a backup can still be opened with old parts.

---

## 7. Ready-to-wipe check

Most losses happen because something was forgotten **before** the reset. This check is a main feature and answers one question: "Is it safe to reset this PC now?"

### 7.1 Checks

**Must pass**

- The backup finished and its data was verified by reading it back from the destination.
- The backup is **not only** on a drive that will be erased.
- The user has reconfirmed which drives will be erased and which are staying.
- Nothing on an erased drive is still "Not reviewed" or "Not checked", unless the user accepts it.
- For each drive that is staying: its BitLocker recovery key is saved elsewhere, and any EFS key is exported.
- The user has re-entered the backup passphrase successfully, or confirmed the recovery key is saved elsewhere.
- Selected password exports are complete, or explicitly skipped.
- Every vault entry is in a verified backup, and no lockout trap from [6.9](#69-notes-and-personal-vault) remains.
- No unpushed or uncommitted repository work is outside the backup.
- No plaintext password file remains in a location Iterum controls or watched.

**Should review**

- Files changed, or apps and projects added, since the backup.
- Everything Iterum could not save, shown as "What you would lose if you wiped now".
- Files skipped, unreadable or cloud-only.
- Folders with significant data that were not selected.
- WSL distributions, Docker volumes, virtual machines and local databases not included.
- Licences to deactivate and apps to sign out of.
- Passkeys and authenticator apps that exist only on this PC.
- The BitLocker recovery key for the Windows drive. Iterum reminds the user to save keys and does not collect them.
- Network drivers for the clean install.
- A second copy of the backup.

### 7.2 Result

- **Ready to wipe**
- **Ready, with accepted risks** (each one listed and individually accepted)
- **Not ready** (the exact blockers, with buttons to fix them)

Iterum then offers a printable **recovery sheet**: where the backup is, how to get Iterum, the restore steps, and open tasks. It never contains the passphrase. The recovery key is printed separately and only on request. The user can also choose vault entries to print on a separate sheet, after a warning that anyone holding the paper can read them.

Iterum never starts a Windows reset itself.

### 7.3 Test restore

The user can run a test restore of selected files to a temporary folder. When Windows Sandbox or Hyper-V is available, advanced users can test a larger plan there. Results state what a virtual machine cannot prove, such as drivers and licences.

### 7.4 Reset USB

Iterum can prepare one USB drive with everything needed after a reset:

- The Iterum offline installer and the standalone recovery tool.
- A `.iterum` backup, or a smaller essentials backup if space is limited.
- Network and storage drivers for this PC.
- The recovery sheet, without any passwords or keys.
- A short "Start here" guide.

Iterum checks the available space, copies the files, reads them back and tells the user when it is safe to remove the drive. It **adds** a folder and never formats the drive or deletes existing files. It warns if this would be the only copy of the backup.

The USB drive does not install Windows. Iterum links to Microsoft's official tool for that and warns that creating Windows installation media **erases the USB drive**, so a second drive should be used.

---

## 8. Backup format and engine

### 8.1 Two forms, one format

- **Repository:** a folder or bucket of many encrypted objects. Used for repeated, incremental and cloud backups.
- **`.iterum` archive:** the same objects packed in one file for carrying and sharing between PCs. It can be split into volumes, for example for FAT32 drives with a 4 GB file limit.

Converting between them does not re-encrypt or change content. One large file is not used as the live format because every change would make cloud sync and crash recovery harder.

### 8.2 Properties

Versioned, portable, encrypted, compressed, incremental, deduplicated, verifiable, selectively restorable and self-describing. **All of these are in the format from Phase 1.** Adding deduplication later would require a new format.

### 8.3 Data pipeline

1. Read a consistent source.
2. Split into content-defined chunks (FastCDC; starting target about 1 MiB, to be tuned by benchmark).
3. Identify each chunk with a **keyed** hash (BLAKE3), so identifiers do not reveal known files.
4. Skip chunks already stored.
5. Compress with Zstandard, or store if compression does not help.
6. Group into pack files.
7. Encrypt and authenticate.
8. Write packs, then indexes, then the snapshot record. A snapshot becomes visible only when everything it needs is stored.

### 8.4 Encryption

- A random 256-bit repository key protects all content.
- That key is wrapped separately by the **passphrase** (Argon2id) and by a random **recovery key**. Changing the passphrase does not re-encrypt data.
- Content uses AES-256-GCM. Each pack uses its own derived key and a strictly non-repeating nonce scheme.
- Object type, ID and format version are authenticated so objects cannot be swapped.
- The Argon2id cost is calibrated on the source PC, has a safe minimum, stays usable on low-memory PCs, and is stored in the header.
- Only audited libraries are used. No custom cryptographic algorithms.
- Vault items have a second key and need a separate unlock, so browsing files does not expose passwords. Entry titles, usernames and tags are encrypted too, not only the passwords.
- The vault key exists in the format from Phase 1, so adding notes later does not change it.

**Visible without the passphrase:** format version, repository ID, key-derivation settings, wrapped keys, and approximate sizes. File names, app lists and PC details are encrypted.

**Lost passphrase and lost recovery key means the data cannot be recovered.** Iterum states this at setup and makes the user confirm the recovery key was saved.

### 8.5 Manifest

Each snapshot contains an encrypted manifest: backup metadata, source Windows and hardware summary, categories, items, logical locations, original paths, dependencies, adapter names and versions, version policies, content references, checksums, attachments, exceptions, and pending user actions.

Example item:

```json
{
  "id": "install:python:3.12.8:x64:user:7f3a",
  "kind": "toolchain",
  "display_name": "Python 3.12",
  "adapter": { "id": "core.python", "version": "1.0.0" },
  "observed": {
    "version": "3.12.8",
    "arch": "x64",
    "scope": "user",
    "install_method": "winget",
    "volume": "vol:data-1",
    "is_default": true,
    "used_by": ["project:shop-api", "project:notes"],
    "roles": {
      "install": { "location": "loc:python-312", "original": "E:\\Languages\\Python312" },
      "config": { "location": "loc:pip-config" }
    }
  },
  "version_policy": "same_compatible_line",
  "depends_on": [],
  "levels": { "capture": 1, "install": 1, "configure": 1, "verify": 1, "undo": 1 },
  "coverage": "will_be_reinstalled",
  "exceptions": []
}
```

The ID describes one installation, not one product, so two copies of Python never collide.

```text
Coverage values: backed_up, will_be_reinstalled, needs_user, skipped_by_user,
                 cannot_be_saved, not_reviewed, not_checked
```

### 8.6 Integrity, retention and compatibility

- **Quick verify** checks structure and indexes. **Full verify** reads and authenticates every byte. A rotating partial check suits large repositories.
- Corruption is reported by affected file and item. Undamaged items stay restorable.
- If the source file still exists, a new backup can replace damaged chunks. Optional recovery data for archives is a later feature.
- Retention rules keep daily, weekly, monthly and pinned snapshots. Deletion is previewed and uses a two-step cleanup with a grace period.
- New versions always read old formats. Old versions refuse newer formats with a clear message and never modify them. Migrations are tested against stored sample backups from every released version.

### 8.7 Recovery without Iterum

The format specification will be published, along with a small standalone command-line tool that can list, verify and extract a backup, and open the vault after its own unlock. It is versioned with the format and can be placed next to a backup. This protects users if the project stops being maintained.

### 8.8 Backup run behaviour

- Pause, resume and cancel. Interrupted runs reuse uploaded data.
- Change detection uses size, times and file ID, with periodic full rereads. The NTFS change journal is an optional speed-up, not the only evidence.
- A size preview comes first, with suggested exclusions such as caches, `node_modules`, build output and temporary files. Exclusions are visible and editable.
- Results and retry choices follow [12.6](#126-failures-and-retry). A backup with unread or failed items is never shown as Complete.

### 8.9 Look inside a backup

The user can open any backup and browse it like a normal folder, without running a restore.

- Browse by folder, by category or by date, and search by name.
- Preview common text, image and PDF files safely inside Iterum. Active content such as scripts and macros never runs.
- Copy out one file, several files or a folder to any place.
- See earlier versions of a file and restore one beside the current copy.
- Vault entries stay locked and need their own unlock.
- Browsing is read-only and cannot change the backup.

Only the needed parts are read, so opening one file from a large online backup does not download everything. Showing a backup as a drive in File Explorer is a possible later feature.

### 8.10 Compare two backups

Choose two dates, or a backup and the PC as it is now, to see what changed:

- Apps and versions added, removed or updated.
- PATH and environment variables.
- Supported Windows and app settings.
- Drivers, startup items, services and scheduled tasks.
- Files and folders added, changed, moved or removed, with sizes.

Filters answer practical questions, such as "What changed since it last worked?" From the result, the user can restore one older setting, version or file as a normal previewed plan.

**Limits:** only recorded information can be compared, so a difference is a clue and not proof of a cause. Changes in the vault show only that an entry changed, and only after unlocking.

---

## 9. Locations and path resolution

### 9.1 Logical Location Registry

Every captured location stores: logical ID, friendly name, category, original absolute path, known-folder link, path relative to its root, volume hints (label, serial, file system, size, bus type), history, and restore needs such as free space or file-system features.

Items refer to locations by ID. Example: `loc:projects` was `D:\Projects` and may now be `C:\Users\Sam\Projects`.

### 9.2 Resolution order

1. An explicit choice in the current plan.
2. A saved mapping or active template.
3. The Windows known folder for this user.
4. The exact original path, **if** its volume is credibly the same one.
5. Volume hints combined with folder fingerprints.
6. Automatic placement suggestions.
7. Ask the user.

The original brief tried the exact old path first. This order checks the user's choices first, because `D:\` on a new PC may be a completely different drive.

Every result has a confidence level and a short reason. **Two plausible destinations always produce a question,** in every interaction mode.

### 9.3 Path rewriting

Old paths also appear inside settings files. Adapters may rewrite paths only in formats and fields they understand. A blind search-and-replace is not allowed. User-selected text files can be rewritten after a line-by-line preview.

For apps with fixed old paths, Iterum can offer a junction from the old path to the new one, clearly explained and recorded for undo.

---

## 10. Destination policies and templates

### 10.1 Levels and inheritance

Policies can be set on the whole restore, a category, an item or a component. The nearest explicit setting wins. The interface always shows whether a value is inherited, from where, and how to reset it. Each installed version of a program is its own item, so Python 3.10 and 3.12 can go to different folders.

```text
Programming          D:\Development
├─ Python            inherits   → D:\Development\Python
├─ Rust              override   → E:\Rust
│  ├─ CARGO_HOME     inherits   → E:\Rust\cargo
│  └─ RUSTUP_HOME    override   → C:\Tools\rustup
├─ Java              inherits   → D:\Development\Java
└─ C++               ask
```

### 10.2 Policies

| Policy | Behaviour |
|---|---|
| Original location | Use the previous location if valid, otherwise the chosen fallback |
| Category destination | Put items under a shared root with sensible subfolders |
| Individual destination | A specific path for one item |
| Custom rule | Conditions such as "projects larger than 20 GB go to E:" |
| Automatic placement | Recommend from drive type, free space, existing installs, preferences and app limits |
| Ask | Always ask for this item |

### 10.3 Destination capability

Not every installer accepts a custom folder. Each adapter reports one of: **any folder**, **parent folder only**, **fixed location**, or **unknown**. The interface disables or explains choices that the installer will ignore. WinGet's location option, for example, works only when the package supports it.

### 10.4 Templates and restore profiles

- A **destination template** saves where things go, such as "Developer PC" or "Laptop".
- A **restore profile** saves what to restore, version policies, the interaction mode and an optional template.

Both can be exported and imported. Templates use drive roles such as "largest data drive" as well as letters, and are always resolved and previewed on the current PC.

### 10.5 Share my setup

The user can export a **setup file** that describes a PC without personal content, for a friend, a second PC or a public repository.

- **Can include:** public apps and versions, developer tools, extension lists, selected settings, templates and public repository links.
- **Never includes:** the vault, passwords, tokens, personal files, browser data, account names or licence keys.
- Names, email addresses, computer names, network names, private repositories and personal paths are removed or replaced with general locations.
- A full preview shows every line before export. Text that looks like a secret or personal detail is highlighted, and the user must decide on each one. Automatic detection can miss things, and the screen says so.
- The file is readable text. Where possible, it can also be exported as a WinGet configuration.

Importing someone else's setup file creates a normal plan that must be reviewed. Its scripts and recipes are untrusted, and "Trusted by me" marks are never exported.

---

## 11. Restore planning

### 11.1 Interaction modes

| Mode | Behaviour |
|---|---|
| Fully automatic | Uses mappings, templates and compatible defaults. Asks only when it cannot continue safely. |
| **Smart prompts** (default) | Handles known decisions and asks about unclear ones. |
| Manual | Asks about every destination and important setting. |

No mode skips approval for permanent deletion, untrusted software, custom scripts, overwriting newer files or ambiguous destinations.

### 11.2 Wizard

The engine runs twelve stages. The interface groups them into five screens so that it stays manageable.

| Screen | Engine stages |
|---|---|
| **1. Choose** | Open and verify backup; choose categories and items; separate settings-import prompt |
| **2. Place** | Set destination policies; resolve locations |
| **3. Check** | Hardware comparison and Windows compatibility; requirements; dependencies; disk space; essentials-first order |
| **4. Review** | Preview all operations, variable changes and undo levels; confirm |
| **5. Restore** | Execute; verify and report |

### 11.3 The plan

The plan is saved, editable and can be exported. It shows:

- Software to install, versions, substitutions, sources and sizes.
- Requested destinations and whether installers will honour them.
- Files to create, skip or replace, and every conflict.
- PATH and variable changes as a before-and-after view.
- Missing dependencies and incompatible items.
- Which steps need administrator rights, sign-in, user action or a restart.
- Peak temporary space as well as final space, for each drive.
- **How each step can be undone**, using the levels in [section 13](#13-undo-engine).

Approval is tied to the exact plan contents. If the plan changes in a meaningful way, approval is needed again.

### 11.4 File conflicts

Options: keep existing, replace, keep both, or decide individually. The default is to skip identical files and **ask about different ones**. Replaced files are first saved for undo.

### 11.5 Dependency resolver

- A typed graph covers runtimes, SDKs, compilers, package managers, shared libraries, Windows features and services.
- Requirements can be met by software already on the PC when its version is suitable.
- Cycles and conflicts are found during planning, not during execution.
- If a prerequisite fails, only its dependants pause. Independent work continues.

### 11.6 Hardware check

Iterum compares the old PC with this one **before** building the restore plan, and shows the result in plain words.

```text
Your PC compared with the backup                       2 same · 2 different · 1 missing

✓ Same       Network     Intel Wi-Fi 6E AX211       Saved driver can be used
✓ Same       Audio       Realtek ALC897             Saved driver can be used
! Different  Graphics    NVIDIA RTX 3060 → AMD RX 7800 XT
             May not work: CUDA 12.4, 2 projects that use CUDA
! Different  Processor   Intel i7 → AMD Ryzen 7
             May not work: Intel tuning utility
– Missing    Fingerprint reader
             Set up Windows Hello another way
```

**What is compared:** processor and architecture, graphics, motherboard, memory, storage, network, Bluetooth, audio, camera, biometric devices, displays, printers and other connected devices, virtualisation support, and the security chip.

**How the match is made.** Hardware IDs decide it, not product names. Overall results are:

- **Same PC:** the main devices match. Saved drivers are offered normally.
- **Same PC, with changes:** each changed device is listed.
- **Different PC:** only matching devices keep a selected driver.
- **Not certain:** a device could not be identified. Iterum says so and asks.

**It affects more than drivers.** For every difference, Iterum lists the selected items that depend on that part:

| Difference | What may not work |
|---|---|
| Graphics maker or model | CUDA and other GPU toolkits, graphics profiles, some AI, game and video settings |
| Processor type (x64 or ARM64) | Drivers, some apps, compilers and virtual machines |
| Missing processor feature or virtualisation off | WSL, Docker, Hyper-V, emulators and programs that require that feature |
| Motherboard or laptop maker | Fan, lighting, battery, hotkey and control utilities |
| Less memory or storage | Virtual machines, containers, local AI models and large restores |
| Security chip or biometric device | Windows Hello, passkeys and device-bound licences |
| Different displays | Window layouts, scaling and colour profiles |

Each affected item offers **Install anyway**, **Use the right version for this PC** where one exists, or **Skip**, with the likely result of each choice. Unknown effects are described as unknown.

"Install anyway" cannot override Windows, an installer's own refusal or the rules in [19.4](#194-software-trust). Overclocking, voltage, fan-curve and similar hardware tuning is **never** restored automatically, even on the same PC.

### 11.7 Get me working first

The restore can run in two parts, so the user does not have to wait for everything.

1. **Essentials:** network, notes and vault, main browser, pinned and most-used apps, current projects with the tools they need, and recent documents.
2. **Everything else:** large files, games, media and rarely used apps, continued in the background.

Iterum suggests the essentials and the user can reorder them by dragging. Dependencies always come first. When part 1 has been verified, Iterum says **"You can start working. 38 items are still being restored."** It never says the whole restore is complete at that point.

Background work slows down while the PC is busy, on battery or on a metered connection, and can be paused. If the user opens or changes a file before its turn, the conflict rules in [11.4](#114-file-conflicts) apply.

### 11.8 Fresh-start suggestions

A reset is a good time to leave clutter behind. Iterum can point out:

- Apps with no sign of use in the last year.
- Old versions that no project needs.
- Several apps that do the same job.
- Startup items the user may not want back.

These are suggestions only. Items stay in the backup, so skipping them loses nothing. Because Windows' use records can be incomplete, the wording is "We found no recent use", not "You never use this".

---

## 12. Restore execution

### 12.1 Step lifecycle

`Pending → Checking → Preparing → Running → Verifying → Done`

Other states: `Waiting for you`, `Waiting for another item`, `Waiting for restart`, `Paused`, `Failed`, `Skipped` and `Undone`.

Each step has a precondition check, saved undo data, an action, a verification and a recorded result. Steps are safe to check and repeat after interruption.

### 12.2 Journal and resume

- Intent is saved **before** a change and the result after it.
- After a crash, power loss or restart, Iterum inspects the real system state. It does not assume an unfinished step failed or succeeded.
- Checkpoints follow components, for example: Prerequisites, Python, Rust, Java, Environment variables. A failed Rust install never undoes a good Python install.
- Restarts are grouped. Iterum offers to continue after sign-in.

### 12.3 Safe file writing

Write to a temporary file on the destination volume, verify, then swap into place. Check free space continuously. Never write through an unexpected link. Block path traversal, device names, and names that become unsafe on Windows.

### 12.4 Installers

- Use the source's supported silent method. **Never guess silent switches for an unknown installer.** Open it normally for the user and detect the outcome.
- Run one Windows Installer operation at a time.
- Track the full process tree, because many installers hand over to another process and exit early.
- Treat exit codes as hints. Detect the real version, location and executable afterwards.
- Retry automatically only when a failure is likely to be temporary, with limits. All other retries are the user's choice, as described in [12.6](#126-failures-and-retry).

### 12.5 Final item status

| Status | Meaning |
|---|---|
| Restored and verified | Checks passed |
| Restored with differences | Works, but the version, path or a setting differs |
| Partly restored | Some components succeeded |
| Needs you | A task is in the Action Center |
| Failed | Reason and next steps shown |
| Not possible | Reason and alternatives shown |
| Waiting | Another item must succeed first |
| Skipped | Chosen by the user or caused by a skipped dependency |

### 12.6 Failures and retry

**One failure never stops everything, and a failure is never called complete.** When an item fails, Iterum records why, marks it clearly and moves on to the next item that can safely run.

**Overall result.** This applies to backups, restores and undo, and to every category inside them.

| Result | Shown when |
|---|---|
| **Complete** | Every selected item passed its check. Items the user skipped, and limits accepted beforehand, are still listed |
| **Finished: 4 items need attention** | Anything failed, is only partly done, or is waiting for the user or another item |
| **Paused** or **Stopped** | The run did not reach the end |

There is no green tick, "Complete" label or 100% message while a selected item has failed. A category shows its own count, such as "Developer tools: 11 of 13 done, 2 failed".

**Items that depend on a failed item** are shown as **Waiting for Python 3.12**, not as failures of their own. They continue when that item succeeds.

**The whole run pauses** only for problems that would affect everything, such as a full or disconnected drive, a damaged backup, or a system change that would be unsafe to continue after.

#### Retry choices

| Button | What it retries |
|---|---|
| **Retry** (beside the item) | That item, and then anything waiting for it |
| **Retry selected** | Any mix of items chosen with checkboxes, from any categories |
| **Retry category** | Failed items in one or more chosen categories |
| **Retry by reason** | Items with the same cause, such as every item that failed because there was no internet |
| **Retry all failed** | Every failed item |

Filters can be combined, for example "Developer tools + Apps, failed because of the network". Each button shows how many items it includes before it is pressed.

**Retry with a change.** If trying again in the same way is unlikely to work, the item also offers:

- A different download source or version.
- A different folder or drive.
- The saved or attached installer.
- Showing the installer window.
- Repairing or removing the partly installed copy first.
- Finishing it manually, then **Check again**.

**Rules**

- Completed items are not installed again.
- Before each retry, Iterum checks the current state, because an installer that reported failure may have partly worked.
- Every attempt is kept with its time, reason and log. The latest result does not hide earlier ones.
- A retry that changes the approved plan, such as a new source or version, needs approval.
- Items that are waiting for the user or not possible are not counted in "Retry all failed". The screen says why and links to their tasks.
- After repeated identical failures, Iterum recommends another method and does not encourage endless retries.
- Failed items can be retried later from **Activity**, including after a restart, while the backup is available.
- **Skip this item** and **Accept without it** are always available. The final report still records them.

---

## 13. Undo engine

A perfect rollback of every installer is not possible. Installers can change shared components, run their own code and leave files behind. Iterum instead uses the best method available, checks the result and gets help from the user where needed.

### 13.1 Undo ladder

| Level | Method | Used for |
|---|---|---|
| **A. Exact reversal** | Restore saved originals and remove what Iterum itself created | Files, variables, PATH entries, supported registry values |
| **B. Automated uninstall** | Run the product's supported uninstaller, then verify | Most WinGet, MSI, MSIX, Scoop and Chocolatey installs |
| **C. Assisted uninstall** | Open the uninstaller or the Installed apps page. The user completes it. Iterum detects the result | Uninstallers without a reliable silent mode |
| **D. Reviewed removal** | Show exact leftover files, folders and entries. With approval, Iterum moves them to quarantine or the user removes them | Leftovers, or a broken or missing uninstaller |
| **E. Not reversible** | Explain why and offer solutions | Firmware, some drivers, shared components, account-side changes |

The engine works down the ladder and stops when verification passes. For example, B may remove the app while D handles its leftovers.

### 13.2 Before each install

Iterum records:

- Whether the software already existed, and its version, location and settings.
- Uninstall entries before and after.
- Files, services, scheduled tasks, startup items, shortcuts, variables and registry keys before and after, within known install areas.
- Settings the adapter knows about, saved in full.
- Optionally, a Windows restore point before system-level work.

Every new item gets an evidence grade:

| Evidence | Meaning | Allowed use |
|---|---|---|
| **Owned** | Iterum created it, or a package record lists it | Can be preselected for removal |
| **Likely** | It appeared during the install inside the product's own folder | Shown for review and not preselected if it contains user data |
| **Uncertain** | It appeared at the same time but could belong to something else | Shown for information. Never selected by default |

### 13.3 Automated uninstall

Order of preference:

1. The adapter's own supported method, such as `rustup self uninstall`.
2. The package manager that installed it.
3. MSIX removal, or MSI removal by product code.
4. The registered quiet uninstall command.
5. A known silent mode for a positively identified installer type.

If none applies, go to assisted uninstall. The registered command is parsed and shown, never passed unchecked to a shell. Its target file, location and signature are checked before elevation.

**After every uninstall, verify:** the entry is gone, the executable is gone, no related process is running, services are gone, and PATH no longer refers to it. An uninstaller that reports success but fails these checks is recorded as incomplete.

### 13.4 Assisted uninstall

The task shows:

- The exact name as it appears in Windows, plus publisher and version.
- The full install location.
- Buttons: **Open uninstaller**, **Open Installed apps**, **Show folder**, **Copy path**.
- Advice for known questions, for example "Choose Keep my data if you want to keep your projects".
- Automatic detection when it finishes, plus **Check again**.

### 13.5 Reviewed removal

If the uninstaller is missing, broken or leaves items behind, the user gets a review list with full paths, sizes, dates, evidence grade and the reason each item is listed. The user chooses:

1. **Let Iterum move them to quarantine** (recommended).
2. **I'll do it myself.** Exact locations and steps are shown, and Iterum rechecks afterwards.
3. **Leave them.** The leftovers are recorded.

**Quarantine** moves items to a protected folder on the same drive where possible, with their original path and permissions, so they can be put back. Registry entries, services and scheduled tasks cannot be moved like files, so their full definitions are exported before removal. The user chooses how long it is kept (default 30 days). When that time is up, Iterum asks before deleting anything permanently.

**Permanent deletion** is a separate action. It lists what will go, states that it cannot be undone and needs its own confirmation. Automatic mode never does this alone.

### 13.6 Hard safety rules

Iterum must refuse, even with user approval, to remove:

- Drive roots, the Windows folder, `Program Files`, `ProgramData`, `Users` or a user profile **as a whole**.
- Anything reached by following a link or junction out of the reviewed folder.
- Shared runtimes still used by another detected app.
- Items that existed before the restore, unless the action is putting back their saved original.

Also:

- User-created content inside an app folder is separated and kept by default.
- All paths are checked again at the moment of removal, not only at review.
- If a file changed after the restore, Iterum asks before replacing or removing it.
- Undo runs in reverse dependency order.

**Upgrades differ from new installs.** If an older version was already present, undo means returning to that version. Iterum reinstalls it when an installer is available and otherwise explains the options. It never simply uninstalls software that the user already had.

### 13.7 When something blocks removal

Every block must be explained with a solution where one exists. Common cases:

| Reason | What the user sees | Solutions offered |
|---|---|---|
| File in use | The name of the program using it | Close it and retry, or remove at next restart |
| Administrator rights needed | Why they are needed | Approve the Windows prompt, or ask the PC administrator |
| Access denied by ownership | Who owns the item | Use the uninstaller or an administrator. Iterum never takes ownership of protected Windows files |
| Uninstaller missing | Its expected location | Download the same installer to repair and then uninstall, or use reviewed removal |
| Uninstaller failed | Exit code and log | Restart and retry, run it with its window visible, use the vendor's cleanup tool |
| Shared component | Which apps use it | Keep it (recommended), or remove those apps first |
| Driver in use | The affected device | Roll back in Device Manager, or install the earlier package |
| Security software blocked it | Product name if known | Review it in that product. Iterum never disables protection |
| Company policy | That the PC is managed | Contact the administrator |
| Service or driver needs restart | What is waiting | Restart now or later. Undo resumes afterwards |

The complete list is in [Appendix A](#appendix-a-reason-codes).

### 13.8 Windows restore points

A restore point is an optional last resort, not the undo engine.

- System Protection may be switched off.
- Windows makes at most one within 24 hours and says nothing when it skips one. Iterum checks its list and reports what is really there.
- Restore points can expire; Microsoft documents a 60-day limit on Windows 11 24H2.
- Classic System Restore leaves personal files alone but can affect other software installed since.
- The newer Windows point-in-time restore **includes user files**, so using it can remove recent work.

Iterum explains these effects and leaves the final action to the user in Windows.

### 13.9 Undo from the interface

Users can undo a whole run, a category or one item from Activity, during a restore or later. Iterum previews the undo as a plan and finishes with one result per item:

- **Fully reversed**
- **Reversed, leftovers remain** (listed)
- **Needs you**
- **Cannot be reversed** (reason and alternatives)

A run is called "fully reversed" only if every item is.

---

## 14. Adapters and recipes

### 14.1 Contract

The engine knows nothing about specific apps. Each adapter provides:

| Capability | Purpose |
|---|---|
| Identify | Find installations and report confidence |
| Describe | Version, architecture, scope and directory roles |
| Capture | Choose portable data, and list what is excluded and why |
| Requirements | Dependencies and conflicts |
| Plan | Produce typed operations. Adapters do not change the system while planning |
| Discover | Find the **actual** result after installation |
| Configure | Apply and migrate settings |
| Verify | Checks and expected results |
| Undo | Methods and level for each operation |
| Limits | User-readable limitations |

**Directory roles** are always separate: install, runtime, configuration, data, cache, package manager, global packages and executables. The requested install path is never assumed to be the real one.

### 14.2 Adapter types

1. **Built-in:** Rust code reviewed with Iterum.
2. **Declarative recipe:** YAML data using a fixed set of operations. Default for most apps.
3. **Sandboxed plug-in:** a possible later option using WebAssembly with declared permissions.

Example recipe:

```yaml
schema: 1
id: community.example-editor
name: Example Editor
version: 1.2.0
identify:
  winget: Example.Editor
install:
  source: winget
  version_policy: latest
  destination: parent_folder
capture:
  - role: config
    root: known_folder:roaming_app_data
    path: ExampleEditor
    include: ["settings.json", "snippets/**"]
    exclude: ["cache/**", "tokens.json"]
verify:
  - executable: example-editor.exe
    args: ["--version"]
undo:
  method: package_manager
limits:
  - You will need to sign in again.
```

### 14.3 Recipe safety

- Recipes are schema-checked, versioned and limited to declared locations.
- Scripts are not part of ordinary recipes. A script needs its own approval, shows its full contents and required rights, and is approved by content hash. Any change needs new approval.
- Recipes inside an imported backup are **untrusted** until the user approves them.
- A future community catalogue needs signing, review and revocation before it opens.

### 14.4 Developer adapters

These are the first dedicated adapters. The wider catalogue in [4.7](#47-developer-tools) is covered by basic support or listing until an adapter exists. Every adapter must handle several installed versions.

| Tool | Restore method | Known limits |
|---|---|---|
| Git | Install, restore selected configuration, then verify | Sign in again unless credentials were included |
| Python | Install each version, recreate environments from lock files or captured package lists | Environments are not copied. Packages without a compatible wheel may need compilers |
| Java | Install each JDK by vendor and version, then set `JAVA_HOME` | An old vendor build may be unavailable |
| Gradle, Maven | Prefer the project wrapper; restore selected user configuration | Configuration may contain secrets, which are scanned and moved to the vault |
| Rust | Use rustup; restore toolchains, targets, components and the list of installed crates | Crates are rebuilt or downloaded |
| Node.js | Detect the version manager; restore versions and global packages | `node_modules` is rebuilt from lock files |
| pnpm, Yarn | Honour the version pinned by each project | Older Node versions differ |
| Go | Install version, restore `go env` settings and tool list | Module cache is optional |
| .NET | Restore SDKs, workloads and global tools | Older SDKs may be out of support |
| Visual Studio, MSVC | Export and import the workload configuration | Large download, administrator rights, sign-in and licence |
| MinGW, MSYS2 | Restore package lists; portable folders by explicit choice | Several distributions exist and must be identified |
| CMake | Install version; per-project presets travel with projects | Build folders are regenerated |
| Docker Desktop | Settings, plus selected volumes, packed inside Linux so that owners and permissions survive | A running container is named, because it may have been writing. Licence terms apply |
| WSL | Export and import each distribution using WSL tools | Large. Needs virtualisation. Old Windows paths may need fixing |
| Android SDK, NDK | Package list, AVD definitions, selected keystores to the vault | SDK licences must be accepted by the user |
| VS Code | Settings, keybindings, snippets, profiles, extension list | Some extensions need sign-in |
| JetBrains IDEs | Settings, plug-in list and keymaps for each product version | Licence sign-in |
| Windows Terminal | Settings, with profile paths corrected | Custom fonts must be present |
| PowerShell | Profiles and module list | Profiles are executable code and are shown before restore. Execution policy is not changed silently |
| SSH | Configuration as files, keys to the vault | Hardware-backed keys cannot move |

Each adapter ships with a limitations page and a compatibility record. The table is the target list; it is not a claim that these adapters exist.

---

## 15. Environment variables and PATH

- Capture user and system scope separately, including the value type, so `%USERPROFILE%` style entries stay expandable.
- Capture an owner for each PATH entry where known.
- **Never replace PATH with the old one.** Build entries from what was actually installed, then add chosen custom entries.
- Remove exact and equivalent duplicates, keep order meaningful, and warn when a change alters which program runs first.
- Entries pointing to missing folders are flagged. Existing entries on the new PC are kept unless the user agrees.
- Replace the old username and known-folder prefixes with current values.
- When several versions are restored, ask which is the default unless the backup already shows it. PATH order and variables such as `JAVA_HOME` follow that choice.
- Check length limits before writing.
- Tell Windows about the change, and tell the user which open programs need restarting.
- Detect variables containing likely secrets. Move them to the vault and exclude them from logs.
- Supported tool variables include `JAVA_HOME`, `CARGO_HOME`, `RUSTUP_HOME`, `GOPATH`, `ANDROID_HOME`, `GRADLE_USER_HOME` and `MAVEN_HOME`. Python home variables are restored only when the user explicitly chooses, because they can break multiple Python versions.

**Undo:** remove only the entries Iterum added if PATH was edited later. Do not overwrite newer changes with an old copy.

The Environment manager also works outside a restore, with history, search, conflict checks and undo.

---

## 16. Health check and repair

After a restore, and at any time later, Iterum compares the real environment with the plan:

- The executable exists, runs, and is the one PATH selects.
- Version and architecture match the policy.
- Compilers can build and run a tiny test program, in a temporary folder.
- Package managers respond. Network checks are separate, so being offline is not reported as a broken tool.
- Variables point to valid locations.
- Settings files parse and can be read by the programs that own them.
- File counts and hashes match.
- Drivers report no device problem, and each restored driver is actually used by its device.

Checks run in a fresh environment, as the normal user, with time limits. Typical commands are `python --version`, `rustc --version`, `cargo --version`, `java -version`, `gradle --version` and `cmake --version`.

The report groups results by status, shows expected and actual values, and can be exported with personal details removed. Each problem offers **Repair**, **Show steps** or **Ignore**. A repair is a normal plan with preview, journal and undo.

---

## 17. Iterum's own settings

### 17.1 Included

Preferences, backup and restore profiles, templates, location mappings, category selections, drive choices, exclusions, custom rules, recipes, theme and interface choices, schedules, update choices, storage connections without credentials, and app-specific settings.

**Never included as settings:** passphrases, recovery keys, tokens, storage credentials or password data.

Every backup offers this as an option, on by default. Settings can also be exported and imported alone.

### 17.2 Import prompt

When a backup contains app settings, a separate prompt appears, independent of the Windows restore:

> **Import previous Iterum settings?**
> Your backup contains settings from a previous installation of Iterum. Would you like to restore those settings?
>
> **[Yes, import previous settings]**  **[No, use current settings]**

**Yes:** preview; compare with current settings; keep or replace per group; migrate old versions; validate; save the current settings for undo; apply; reload what is needed.

**No:** nothing changes. The option stays available in Settings.

### 17.3 Safety after import

- Imported schedules are **paused** until the user confirms them, so an old schedule cannot back up a half-restored PC over good history.
- Imported storage connections ask for credentials again.
- Imported scripts, recipes and "Trusted by me" marks need approval again.
- Drive exclusions are matched to the current drives and reviewed before the first backup.
- Unknown settings from a newer version are reported and preserved for export. They are not guessed.

---

## 18. Storage

| Type | Notes |
|---|---|
| Local or external drive | Recognised by a repository ID, not a drive letter |
| USB storage | Warn about FAT32 limits and unsafe removal |
| NAS or network share (SMB) | Resume after disconnects. Credentials stay in the vault |
| `.iterum` archive | Single-file or split export |
| S3-compatible storage | First online option |
| WebDAV | Nextcloud, ownCloud, home servers. Encrypted connections only, except in the home network |
| Other providers | Through the same storage interface |

- The same encrypted format is used everywhere. Providers never receive keys.
- Uploads are resumable, verified, rate-limited and can avoid metered connections.
- One writer at a time is enforced safely, with recovery from abandoned locks.
- **Ransomware protection:** support object lock or append-only storage where available. Compare each backup with the one before: photos and documents that no longer start like photos and documents, many files with the same new ending, or the same new letter in many folders raise an alarm. Then the last good backup is kept for good and nothing is cleaned up until the user decides. Never let a scheduled backup delete older snapshots immediately.
- Iterum recommends two copies on different devices, with one kept offline or elsewhere.

**Scheduling:** time, drive connected, idle, on mains power. Automatic runs use a key protected by Windows for that user. If the user has not enabled this, Iterum asks for the passphrase. A missed or failed schedule is shown clearly.

**Soon after a change.** A schedule can follow the user's own folders, projects and saved games. Windows reports which names changed; once it was quiet for a few minutes, only those folders are read again and a small backup is written on top of the last one. It is a complete backup: everything untouched is taken over as it was. A whole one, with apps and settings, still runs every day.

- A file that a program keeps locked keeps its last good version in the backup and is tried again next time.
- Folders on USB sticks and network drives are not followed, because listening to them would keep them from being unplugged.
- Changed files above 1 GB, such as disks of virtual machines, wait for the whole backup.
- All small backups of the last day stay, then one a day for a month. The others go through the trash like every backup.
- The ransomware check looks at each of them, against the one before and against the day before.
- "Is it safe to wipe?" never counts a small backup as the newest one.

**Earlier versions.** For any file, from the app or from Explorer's menu, Iterum lists every version its backups still hold. A version is put beside the current file and never over it.

**Practising a restore.** Reading a backup proves its bytes. Once a month, while nobody uses the PC, Iterum opens the place from scratch, restores up to 200 files (300 MB at most) from all over the newest backup into a folder of its own, compares them with what was saved and with untouched originals, and deletes them. The result is shown as *proven*, with date and number, and called a sample. A failure is a serious warning.

### 18.1 Backup warnings

Iterum warns when protection is getting weaker:

- The last successful backup is older than the user's limit, 30 days by default.
- A scheduled backup failed or its drive has not been connected.
- There is only one copy, or every copy is in the same place.
- Important new items are not covered, or the vault has unsaved changes.
- A backup has not been fully verified for a long time.
- A drive reports health problems. Many USB adapters hide this information, so "No problem reported" is used, never "This drive is healthy".
- Storage is almost full.

Warnings appear on Home and as optional Windows notifications. Each has an action, a **Remind me later** choice and an off switch. Similar warnings are combined, and private file or account names never appear in notifications.

**On a phone.** The user can add ntfy, Telegram, their own mail account, or a *watchdog*: an address that is called after every good backup, on a service that raises the alarm when the calls stop. The first three come from this PC and can't report that it is off; the app says so and offers the watchdog.

- A message is sent when nothing was backed up for a chosen number of days, when a scheduled backup has failed for a day, and at once for signs of ransomware, a failed practice restore, damage or a failing drive. Once, then again after a week. A last one says when it is over.
- Messages name no files, places or accounts, only the problem and a name the user gave the PC.
- A way is kept only after a test message got through. Tokens, passwords and addresses are sealed by Windows for the account and never travel with settings or backups.

---

## 19. Security

### 19.1 Threat model

| Threat | Main protections |
|---|---|
| Backup is stolen | Strong encryption, encrypted names, slow passphrase derivation |
| Backup is modified or malicious | Authenticated objects, strict parsing, size limits, path and link checks, untrusted recipes |
| Old backup is substituted for a newer one | Snapshot history and a warning when a known repository moves backwards |
| Malicious or changed installer | Trusted sources, hashes, signature and publisher checks |
| Another local program abuses elevation | Narrow helper with typed operations and caller checks |
| Someone uses the PC while Iterum is open | Separate vault lock, hidden values, fresh unlock for export and print |
| Ransomware deletes backups | Append-only options, delayed cleanup, offline-copy advice |
| Secrets leak through logs, crash reports or temporary files | Redaction, private folders, crash cleanup, no secret values in telemetry |
| A download server, GitHub account or update is compromised | Updates signed with a key that is not stored on GitHub in readable form, a verification key built into the app, and no downgrades. See [21.2](#212-automatic-updates) |
| Someone else's backup carries "Trusted by me" marks | Marks are shown with their origin and need new approval on every PC |
| User is tricked into a dangerous restore | Clear plan, source labels and separate approvals |

**Not fully preventable:** malware already running as the user or as administrator on the source PC can read what the user can read. Iterum must not claim otherwise.

### 19.2 Elevation

- The interface and engine run as the normal user.
- A small helper starts only when needed, after a Windows prompt, and exits afterwards.
- It accepts a fixed set of typed operations from an approved plan. It has no "run this command" operation.
- It checks the caller, the plan hash and every path again. This check must not depend on a code-signing certificate being available, so the helper and main program are installed in a protected folder and verified by build hash.
- **All per-user work stays in the normal user process:** user registry, user variables, known folders, DPAPI and browser data. With Windows Administrator Protection, elevated code can run under a different, system-managed account, so doing this work while elevated would change the wrong profile.
- A permanent service is **not** installed by default. It is considered only for opt-in scheduled snapshots, as a separate component with minimal functions.

### 19.3 Secrets

- Session keys are kept in memory only while needed and cleared on lock where the platform permits.
- DPAPI may protect local convenience copies of keys. It is never the only protection for portable data, because DPAPI data may not open on another PC.
- Copied secrets clear from the clipboard after a short time where possible and are kept out of clipboard history.
- Vault views require a fresh unlock and lock automatically.
- Unsaved vault text is never written to disk unencrypted, including drafts, search indexes, spell-check data and crash reports.
- Clipboard history and cloud clipboard are avoided using the options Windows provides. Other programs may still read the clipboard while a secret is on it.

### 19.4 Software trust

| Source | Treatment |
|---|---|
| Known package source with matching hash | Allowed by an approved plan |
| Signed vendor download with expected publisher | Allowed by an approved plan |
| Attached, signed installer | Separate approval showing the publisher |
| App marked **Trusted by me** | One combined approval on restore. Every file must match the hash saved in the backup. The mark never applies to a different file or a newer release |
| Unsigned or mismatched installer | Blocked by default. Advanced override for one file, with a clear warning. Never available in automatic mode |

Iterum never disables antivirus, SmartScreen or driver-signature enforcement.

### 19.5 Privacy and logs

- No telemetry by default. Optional diagnostics show the exact contents before sending.
- The update check is a plain download of a public file from GitHub. It sends no account, device ID, scan result or backup information. GitHub still sees the PC's internet address, as with any website, and Settings says so.
- Audit logs record what was changed, when, with which rights and by which adapter.
- Log exports remove usernames, paths, repository names and device identifiers unless the user chooses to keep them.
- Before 1.0, the format, vault and elevated helper get a documented self-review against the threat model, plus automated dependency and code scanning. An outside review is welcome but may not be available, and the README says plainly whether one has happened.

---

## 20. Architecture

### 20.1 Stack

| Part | Choice |
|---|---|
| Core engine | Rust |
| Desktop shell | Tauri 2 |
| Updates | Tauri updater plug-in, reading signed releases from GitHub Releases |
| Interface | React and TypeScript |
| Local metadata | SQLite. It can be rebuilt from backups and is never the only copy of backup data |
| Windows integration | Official `windows` Rust bindings |
| Elevated helper | Separate Rust executable |

### 20.2 Structure

```text
Interface (React)
      │  typed commands and events
Tauri shell ───────────── Command-line tool
      │                         │
      └────────► Core engine ◄──┘
                   ├── Discovery ───────── Drive map, Tool catalogue, Coverage tracker
                   ├── Backup engine ───── Repository format ── Storage providers
                   ├── Restore planner ─── Policy engine
                   │                       Location registry
                   │                       Dependency resolver
                   ├── Executor ────────── Journal, Undo engine
                   ├── Action Center
                   ├── Adapter registry ── Built-in adapters, Recipes
                   ├── Environment manager
                   ├── Vault
                   ├── Updater ─────────── GitHub Releases (signed, read-only)
                   └── Health monitor
                             │
              Windows integration layer (normal user)
                             │  authenticated local channel
                    Elevated helper (on demand)
```

### 20.3 Boundaries

- The core has no dependency on the interface and can be tested from the command line.
- The planner has no side effects: the same inputs create the same plan.
- Only the executor changes the system, and only through journaled operations.
- Adapters return data and operations. They do not write directly.
- Storage providers handle encrypted objects only.
- The web interface gets a narrow command list, a strict content policy and no remote content. Secrets are not sent to it unless the user asks to view one.

### 20.4 Core records

`Snapshot`, `Volume`, `ScanFinding`, `Installation`, `CoverageRecord`, `Item`, `Location`, `Mapping`, `Policy`, `Template`, `Plan`, `Operation`, `Run`, `JournalEntry`, `UndoRecord`, `Evidence`, `UserTask`, `Attachment`, `Note`, `VaultItem`, `VaultTemplate`, `HealthResult`, `HardwareProfile`, `HardwareMatch`, `Attempt`, `UpdateRecord`. All stored records carry a schema version.

---

## 21. Installer and updates

### 21.1 Installing

- Users never need Rust, Node.js, Python or Git to run Iterum.
- **Standard installer:** small, downloads missing parts.
- **Offline installer:** includes everything Iterum itself needs, including the WebView2 runtime.
- Iterum offers to save the offline installer next to a backup, so a freshly reset PC without internet can still open it.
- **Installers** use a Windows code-signing certificate if one is available at reasonable cost. Without it, Windows may show an "unknown publisher" warning. The download page explains this, and publishes SHA-256 hashes and build provenance. Users are never told to turn off protection.
- Uninstalling Iterum keeps backups and asks about local settings and quarantine.
- App requirements are kept separate from tools a restore needs. WinGet, for example, may be missing or outdated on a fresh PC, so its absence is detected, repaired where supported, or handled through direct downloads.

### 21.2 Automatic updates

Iterum keeps itself up to date from the project's public **GitHub Releases** page. This is on by default. The user does not need a GitHub account, and nothing has to be downloaded by hand.

**The flow**

1. **Check.** Shortly after Iterum opens, and then every 24 hours while it runs, it reads one small file, `latest.json`, from the newest release. **Check now** does the same at any time.
2. **Compare.** Only a higher version number counts as an update. Drafts and pre-releases are not offered on the Stable channel.
3. **Download.** The installer downloads in the background at low priority. It waits on metered connections and battery saver.
4. **Verify.** The file's signature is checked against the key built into Iterum. A file that fails is deleted and never opened.
5. **Wait for a safe moment.** See the rules below.
6. **Install.** Iterum closes, installs the new version and opens again on the same screen.
7. **Confirm.** The new version starts, checks its own files and local records, and shows a short **What's new** note.

**When an update may install**

| Situation | What happens |
|---|---|
| Iterum is idle, or the user closes it | The update installs |
| A backup, restore, undo, verification or scan is running or paused | The update waits. It never interrupts a run |
| A restore is waiting for a restart or has unfinished steps | The update waits until the run is finished or stopped by the user |
| The vault is unlocked, or a task contains unsaved text | The update waits until the vault locks and the text is saved |
| A scheduled backup is due soon | The backup goes first |

**Administrator approval.** Iterum is installed in a protected folder (see [19.2](#192-elevation)), so Windows may show its approval prompt when an update installs. Checking, downloading and verifying are fully automatic. Iterum does not add a permanent background service only to avoid that prompt. If the user declines it, the current version keeps working and the update is offered again next time. Decision 20 tests whether most updates can install without a prompt.

**Choices in Settings → Updates**

| Setting | Options |
|---|---|
| Updates | **Install automatically** (default) · Download, then ask · Only tell me · Off |
| Channel | **Stable** (default) · Preview, which includes pre-releases and is clearly marked experimental |
| Metered connections | **Wait** (default) · Allow |

The screen also shows the current version, when it last checked, the release notes, the update history, **Check now** and **Skip this version**. If updates are off, a security fix is still mentioned the next time the user checks.

**If something goes wrong**

- Local records are copied before an update changes their format. **Backups are never rewritten by an update.**
- The previous installer is kept until the new version has started successfully. If the new version cannot start, a small recovery step offers to put the previous one back, together with the copied records.
- An interrupted download resumes or starts again. A failed update never leaves Iterum unable to open.
- Being offline, or GitHub being unavailable, is not shown as an error. Iterum works normally and tries again later.
- Failed updates use the reason codes in [Appendix A](#appendix-a-reason-codes) and appear in Activity.

**Fresh PCs.** Before a restore starts, Iterum checks once for a newer version and offers it first, because the installer on a Reset USB may be old. The user can continue without updating. After an update, Iterum offers to refresh the offline installer saved beside a backup or on a Reset USB.

**Publishing a release**

- Every push to `main` is tested. When all tests pass, a second GitHub Actions workflow counts the version up from the newest release, builds the installers, signs them, creates `latest.json`, and publishes hashes and build provenance. `[minor]` or `[major]` in a commit message counts up more than the last number. Pushes that change only documents make no release.
- Nothing is published before the new installer was installed, clicked through, updated from the previous version and removed on a clean Windows. It is then uploaded as a **draft**, compared with what was built, and only then made public. The release gates in [23.3](#233-release-gates) apply to version 1.0.
- The signing key is kept as an encrypted secret with an offline copy. **If it is lost, installed copies cannot be updated** and users would have to install again by hand. If it may have leaked, releases stop until a planned key change is published.

---

## 22. User experience

### 22.1 Navigation

The original thirteen sections are grouped to keep the sidebar short. Every section still exists.

| Sidebar | Contains |
|---|---|
| **Home** | Overview, protection status, Ready-to-wipe check, Action Center |
| **Backups** | Backup list, Create Backup, Look inside, Compare, Reset USB, schedules |
| **Restore** | Wizard, Restore Profiles, Rescue mode |
| **My PC** | Found on this PC, Applications, My Apps, Development Environments, Files and Folders, Drives, Environment variables |
| **Notes and Vault** | Accounts and passwords, notes, codes, licences, secure files, checklists |
| **Places** | Location Manager, Destination Templates, Share my setup |
| **Activity** | Runs, logs, health reports, Undo, Quarantine |
| **Settings** | Application Settings, Storage, Security, Updates |

### 22.2 Two levels of detail

- **Simple view** (default) uses plain language and recommended choices.
- **Detailed view** shows paths, versions, sources, operations and logs.

It is one interface with expandable detail. Safety information is never hidden in the Simple view.

### 22.3 Making the user feel sure

- The first useful screen appears without a form to fill in.
- The end-of-backup screen states what was saved in plain numbers, such as "41 apps, 3 of your own apps, 12 projects, 2 Python versions, 86 GB of files", with each number opening its list.
- Directly below, it shows **what was not saved** and what the user needs to do.
- "Where is it?" search is available on every main screen.
- Progress, warnings and results use the same item names the user saw during review.
- Reassuring words such as "All safe" are used only when verification supports them.

### 22.4 Restore tree

One table handles both categories and items: selection, status, version, destination, inherited or overridden, and help level. It supports search, filters such as "Needs a decision", multi-select editing, and a reset to inherited values.

### 22.5 Behaviour and quality

- Follow Windows design conventions, light, dark and high-contrast themes, and system accent colours.
- Animation is short and useful, and respects the reduced-motion setting.
- **Two looks with the same pages and features.** **Full** uses 3D and motion. **Minimal** is flat and still, uses no 3D, and does not load the 3D code, so Iterum stays quick on low-end PCs.
- The look is **Automatic**, **Full** or **Minimal**, offered on first run and in Settings. Automatic starts with Minimal when the PC has 4 GB of memory or less, 2 processor cores or fewer, or no graphics card for 3D. If Full runs too slowly, Automatic changes to Minimal, says so and offers **Undo**.
- A look never changes what is backed up, restored or shown. Everything a picture shows is also written as text.
- **Progress is real.** Show measured bytes, files and steps. If an installer gives no progress, say "Installing" with elapsed time. Do not invent a percentage.
- Remaining time appears only when it can be estimated reasonably.
- Fully usable by keyboard and screen reader. Target WCAG 2.2 AA. Status never relies on colour alone.
- Works at 200% text scaling and in small windows.
- All text is ready for translation from the start.

### 22.6 Message standard

Every problem message answers four questions: **What happened? Why? What is affected? What can I do now?**

> **Python 3.11 couldn't be removed automatically**
> Its uninstaller is missing from `E:\Languages\Python311`. Your projects are not affected.
> You can let Iterum move the remaining 2 folders to quarantine, repair Python and try again, or remove it yourself.
> **[Review folders]  [Repair and retry]  [Show me the steps]**

### 22.7 Tooltips and guidance

**Nobody should have to guess what something does.** Every button, icon, status, badge, option, column heading and technical word has a tooltip.

**What a tooltip says:** what it does, what will happen next, and whether it can be undone, in one or two short sentences.

| Item | Tooltip |
|---|---|
| **Retry category** | Tries the 3 failed items in Developer tools again. Items that already work are not touched. |
| **Waiting for Python 3.12** | This needs Python 3.12, which failed. It will start by itself once Python is installed. |
| **Add anyway** (driver) | Adds the old driver to Windows. It was made for a different device, so Windows will probably not use it. You can remove it later. |
| **Same compatible line** | Installs the newest 3.12 release, not 3.13 or later, so your projects keep working. |
| **Quarantine** | Moves the files to a safe folder. You can put them back at any time while they are there. |
| **Not checked** | Iterum couldn't read this folder, so we don't know what is inside. |

**Rules**

- **Tooltips add detail and never hide something essential.** Warnings, failures, costs and permanent effects are always visible on the screen as well.
- Main buttons keep a visible text label. An icon alone is used only for very familiar actions, and still has a tooltip and an accessible name.
- A disabled button explains **why** it is unavailable and how to enable it.
- They work with mouse, keyboard focus, touch and screen readers. They can be dismissed with Escape, stay open while the pointer is on them, and never cover the item they explain.
- Longer explanations open from **Learn more** in a side panel that works offline.
- Technical words are underlined lightly and open a plain-language meaning.
- Counts, names and paths in a tooltip are real values from the current screen.
- Tooltip text is stored with the other interface text, so it can be reviewed and translated.

**Other help against feeling lost**

- Every step shows where the user is, what comes next and what has been decided.
- Empty screens explain what will appear there and offer the first action.
- A short first-run tour can be skipped and replayed.
- **"What should I do now?"** on Home always shows the single most useful next step.
- Experienced users can turn off basic tooltips. Safety explanations and disabled-button reasons stay.

---

## 23. Testing and release gates

### 23.1 Automated tests

- Unit tests for policies, path resolution, graph ordering, PATH merging and undo decisions.
- Property and fuzz tests for the archive reader, manifest, CSV and path parsing.
- Round-trip tests for file types and metadata.
- Fault tests: kill the process or cut storage at every journal boundary, then resume.
- Compatibility tests against backups from every released version.
- Contract tests that every adapter must pass.

### 23.2 End-to-end matrix

Clean virtual machines restored from known images cover:

- Same PC layout; different username; different drive letters; missing data drive; single-drive laptop.
- Destination already containing newer files and other software.
- Two similar drives, to confirm Iterum asks.
- Supported Windows builds; standard and administrator accounts; Administrator Protection on and off.
- No internet, slow internet, disconnected NAS and full disk.
- Wrong passphrase, recovery key, damaged objects and truncated archives.
- Each undo level, a missing uninstaller, a failing uninstaller, a locked file, a shared dependency and a pre-existing older version.
- Leftover plaintext password file after a forced crash.
- Vault: bulk paste with unusual passwords containing spaces, commas, quotes and non-English characters; no value may be changed or cut short.
- Vault: conflicting edits on two PCs, crash while typing, wrong password, lost password with recovery key, and restore on a clean PC.
- Each lockout trap in the Ready-to-wipe check.
- Hardware: same PC, one changed device, a completely different PC, a disconnected device, an unknown device, and a newer driver already installed.
- A driver that installs but leaves the device with a problem. The result must be Failed.
- Failures in several categories at once. Test every retry button and combined filters, and confirm that finished items are not repeated.
- A retry after restart, a retry that changes the source, and an installer that reports failure but actually worked.
- Essentials-first restore interrupted between its two parts.
- Rescue from an old drive, a locked drive, an expired `Windows.old` folder and a drive that reports errors. Confirm the old drive is unchanged.
- Setup export from a PC filled with planted personal details and secrets.
- Emergency access with enough parts, too few parts, damaged parts and replaced parts.
- Updates: a normal update, a wrong signature, a changed file, an older version offered as new, an interrupted download, a declined Windows prompt, no internet, a new version that cannot start, and an update that arrives during a backup, restore and undo.
- **Seeded PC test:** a PC prepared with a known list of ordinary, portable, GitHub, self-built, unsigned and unknown apps, old and recent files, and several versions of each main runtime. Every planted item must appear in some coverage state.
- Recent-use history switched off, cleared and incomplete.
- A drive that stays: launcher libraries, moved Documents folder, BitLocker, EFS files, and a second partition on the Windows disk.
- An excluded drive whose letter changes, and a new drive that takes its old letter.
- A GitHub app whose release was deleted, renamed or made private.
- A "Trusted by me" app whose file was changed after backup.
- Two versions of Python with one selected, both selected, and a different default.

Drivers, Windows Hello, licences and real migrations also need **physical PCs**.

### 23.3 Release gates

1. No known defect that can lose or expose user data.
2. Backups made by the release can be restored on a clean machine and compared by hash.
3. Every must-pass scenario succeeds, including interruption and resume.
4. Undo never removes an item that existed before the restore in any test.
5. A search of logs, temporary folders and reports finds no planted test secret.
6. Every listed adapter has passing verification and a limitations page.
7. The standalone recovery tool can open the release's backups.
8. No planted item in the seeded PC test is missing from the coverage report, and no item is described as saved when it was not.
9. No backup, restore, undo or category is shown as Complete while a selected item is failed, partly done or waiting.
10. Automated checks find no control without a tooltip and an accessible name, and no disabled control without a reason.
11. High and critical findings from the security self-review, and from any outside report, are fixed.
12. The previous public version updates itself to the new release on a clean PC, and keeps its settings, vault and backup list.

---

## 24. Delivery phases

All features are built in **three phases**. The fourth adds no features and is only for polishing.

| Phase | Theme | What a user can do at the end |
|---|---|---|
| **1. Files and vault** | The safe foundation | Back up files, folders and notes, and restore them on another PC |
| **2. Apps and developer tools** | Rebuild the working setup | Get apps, languages, tools and projects back, with checks, retry and undo |
| **3. The whole PC** | Everything else | Restore browsers, drivers and Windows settings, and use rescue and online storage |
| **4. Polishing** | No new features | Use a finished, tested and well-explained app |

**Rules for every phase**

- It starts with small experiments for its own risky questions from [section 26](#26-open-decisions-and-spikes). If one fails, the spec is corrected before building.
- Safety, tests, clear errors, retry, accessibility and tooltips are built **with** each feature. They are not saved for Phase 4.
- It must be usable and pass its exit check before the next phase starts.
- It can be shown publicly, marked experimental until Phase 4 is finished.

### Phase 1: Files and vault

**Experiments first:** decisions 2, 7, 8, 14, 15, 17 and 20. Also write the format specification, adapter contract, threat model and test plan.

| Area | Features |
|---|---|
| Backup format | Encryption, compression, deduplication, incremental snapshots, `.iterum` export, verification, retention, recovery tool |
| Finding files | Drive choices and exclusions, file and folder suggestions, "Only copy" protection, "Did we miss anything?", New since last backup, coverage report |
| Restore | File restore, location mapping, destination choices and inheritance, conflict handling, test restore |
| Reliability | Journal, resume, exact undo for files, honest results, retry by item, selection, category, reason or all |
| Notes and vault | All entry types, many accounts at once, attachments, lockout checks |
| Using backups | Look inside a backup, compare files between two backups |
| Before a reset | Ready-to-wipe check for files, drives and vault, and the recovery sheet |
| App basics | Main interface, Action Center, tooltips, themes, backup-age warnings, Iterum settings export and import |
| Storage | Local drives, USB and network folders |
| Updates | Signed automatic updates from GitHub Releases, with the release workflow, so every public version can replace itself |

**Known limit in this phase:** files locked by another program are retried and then reported, not copied. Phase 2 solves this.

**Exit:** files, vault entries and Iterum settings restore correctly on a clean PC with another username and drive layout, including after a forced interruption.

### Phase 2: Apps and developer tools

**Experiments first:** decisions 5, 6, 9, 11 and 18.

| Area | Features |
|---|---|
| Finding apps | Full app scan and review screen, My apps, GitHub and portable apps, "Trusted by me", several versions of one program, coverage and Ready-to-wipe checks for apps, "Where is it?" search |
| Installing | WinGet, MSI, MSIX, Chocolatey and Scoop, version policy, installer cache, attached installers, elevated helper. The helper also lets Iterum back up files that are in use |
| Planning | Restore wizard, dependency resolver, interaction modes, templates, restore profiles, **hardware check**, Get me working first |
| Developer tools | Tool catalogue, project requirement checks, all adapters in [14.4](#144-developer-adapters), IDEs, repositories, WSL, Docker and Android |
| Environment | PATH and variable manager |
| Checking and fixing | Health check, automated repair, retry with a change for apps |
| Undo | Automated and assisted uninstall, reviewed removal, quarantine |
| Extras | Compare apps and settings between backups, Share my setup, declarative recipes |

**Exit:** a mixed developer PC, including unsigned personal apps and two versions of one language, is rebuilt on a clean machine. Its sample projects build. The seeded PC test finds every planted app. Every failure can be retried, and every undo leftover is reported.

### Phase 3: The whole PC

**Experiments first:** decisions 3, 4, 12, 13 and 19.

| Area | Features |
|---|---|
| Browsers | Chrome, Edge, Firefox, Brave, Vivaldi and Opera, assisted password export and import, import from password managers |
| Hardware | Driver backup and restore, "Add anyway", device checks, drive-health warnings |
| Windows | Supported settings, fonts, scheduled tasks, Wi-Fi, optional features |
| Other app data | Local email, game saves, creative tools and other items in [4.9](#49-things-people-forget) |
| Drives that stayed | Reconnect apps and game libraries |
| Reset help | Reset USB, Fresh-start suggestions, Rescue mode, Emergency access |
| Storage and automation | S3-compatible and other storage providers, scheduling, append-only protection |
| Advanced | Recipe editor, Watch mode for unknown apps, "Add to Iterum" in File Explorer |

**Exit:** the full journey works on real PCs: back up, check, reset, restore and verify. This is tested on the same PC and on one with different hardware. **All planned features now exist, and no more are added before 1.0.**

### Phase 4: Polishing

| Area | Work |
|---|---|
| Look and feel | Consistent spacing, type, icons, light and dark themes, smooth motion, empty and loading screens |
| Clarity | Review every tooltip, label, warning and error with people who have not seen the app. Fix wherever they feel lost |
| First use | First-run tour, sensible defaults, fewer questions and clicks |
| Speed | Faster scan, backup, restore and start-up. Lower memory use. Tests with very large folders |
| Accessibility | Full keyboard, screen reader, high-contrast and 200% text checks |
| Reliability | Full test matrix on virtual machines and real PCs. Fix the bugs found, not only the easy ones |
| Security | Complete the self-review, dependency checks and leftover-secret tests |
| Installing Iterum | Standard and offline installers, update and recovery tests across every released version, hashes, clean uninstall |
| Public showcase | README, screenshots with made-up data, architecture guide, adapter limits, honest list of what works |

**Exit:** decisions 1 and 10 are settled, and all release gates in [23.3](#233-release-gates) pass. **This is version 1.0.**

### Not scheduled

These depend on things outside the project, so no phase promises them:

- A public catalogue of community recipes, and sandboxed plug-ins. They need contributors and ongoing review.
- Windows on ARM64. It needs test hardware.
- Direct password transfer using the Credential Exchange standard. Browsers on Windows must support it first.

### Project records

The repository keeps architecture documentation, decision records, adapter limitations and a feature tracker with four states: planned, in progress, implemented, and **verified**. Existing working modules are audited before being replaced.

---

## 25. Out of scope

- Disk imaging, bare-metal recovery or replacing Windows recovery tools.
- Bypassing browser encryption, Windows credential protection, licences or copy protection.
- Moving login sessions or hardware-bound keys.
- Restoring the full registry or copying `Program Files` between PCs.
- Firmware updates, overclocking and other hardware tuning.
- Recovering deleted files or repairing failing drives.
- A phone app, AI chat, duplicate-file cleaner or antivirus.
- A demo mode with a made-up PC.
- Replacing a full password manager: no browser autofill, sharing or live device sync.
- Resetting Windows on the user's behalf.
- Company-wide device management in 1.0.
- Any paid version, account system or cloud storage run by the project. Users bring their own drive, NAS or S3-compatible storage.

---

## 26. Open decisions and spikes

| # | Question | Current position |
|---|---|---|
| 1 | Name | Decided: Iterum. Not a blocker for a free showcase project. Note: a search found a pending US application by Iterum Labs Inc covering encryption software, so a rename request is possible. Keep the name in one configuration file, and never use the name as part of the backup format's internal identifiers. Check again if the project ever becomes commercial |
| 2 | Own format or an existing one | Own documented format. `rustic_core`, a Rust library for the established restic format, was considered, but its project has described itself as beta and not yet recommended for production. Recheck its status and compare before Phase 1 is locked |
| 3 | Can each browser be opened directly at its password page? | Test each browser. The illustrated guide is the fallback |
| 4 | Is menu automation reliable enough for password export? | Off unless tests show it is stable and not flagged by security software |
| 5 | How accurately can installer changes be tracked? | Start with before-and-after comparison. Test process-level tracing for stronger evidence |
| 6 | Behaviour of installers under Administrator Protection | Test with it on and off before finalising the helper |
| 7 | Which older Windows builds to support | Decide using current Microsoft support dates |
| 8 | Open-source licence | Owner decision before publishing. Without a licence, people can view the code but have no clear right to reuse it. Apache-2.0 suits open reuse; GPL-3.0 suits keeping modified versions open |
| 9 | Redistributing or caching installers | Local caching by the user is planned. Review vendor terms |
| 10 | Is a code-signing certificate worth it? | Optional. Check for free or low-cost options for open-source projects. Hashes and build provenance are the minimum |
| 11 | How often is the download origin available and correct? | Measure on real PCs. Never treat it as proof on its own, because it can be missing or edited |
| 12 | Source of game-save locations | The Ludusavi manifest is a candidate. Check its data licence and terms |
| 13 | Which apps can be reconnected on a drive that stayed? | Test the main game launchers first, then common apps. Reinstall over the folder is the fallback |
| 14 | Which recent-use sources are reliable and supported? | Prefer documented Windows sources. Treat the others as optional hints |
| 15 | What does BitLocker auto-unlock do on data drives after each reset type? | Test. Until then, require the key to be saved |
| 16 | Should the vault generate 2-step codes? | Not in 1.0. It would keep both sign-in factors in one place |
| 17 | Can the user open the vault without installing Iterum? | Planned through the standalone recovery tool. Test that it is simple enough for everyday users |
| 18 | How should hardware "sameness" be decided for each device type? | Start with Windows hardware IDs and test on real PCs, including laptops with switchable graphics |
| 19 | How completely can an old Windows installation be read without changing it? | Test offline app records and settings from several Windows versions |
| 20 | Can most updates install without a Windows approval prompt? | Start with one prompt per update. Test keeping the interface in the user's folder and only the helper in the protected one, without weakening the helper checks in [19.2](#192-elevation) |

---

## Appendix A: Reason codes

Every step that cannot finish uses one of these codes. Text can be translated, and codes stay stable.

| Code | Meaning | Default next step |
|---|---|---|
| `AUTH_REQUIRED` | The user must prove their identity | Open the real sign-in prompt |
| `ADMIN_REQUIRED` | Administrator approval is needed | Explain and request it |
| `POLICY_BLOCKED` | A managed-PC policy prevents it | Contact the administrator |
| `HARDWARE_BOUND` | The key is locked to the old device | Register or sign in again |
| `APP_BOUND` | Another app protects this data | Use its export or sync |
| `SESSION_NOT_PORTABLE` | The login cannot be moved | Sign in again |
| `EXPORT_UNAVAILABLE` | The vendor offers no export | Show alternatives |
| `FORMAT_UNSUPPORTED` | Version or file type is not understood | Keep the data and attach a newer export |
| `VERSION_UNAVAILABLE` | The requested version cannot be found | Choose a substitute or attach an installer |
| `SOURCE_UNTRUSTED` | Signature or hash check failed | Get a trusted copy |
| `LICENSE_REQUIRED` | Activation or acceptance is needed | Open the vendor's page |
| `INCOMPATIBLE_HARDWARE` | No matching device | Find the right driver, add anyway or skip |
| `HARDWARE_CHANGED` | A part this item depends on is different | Show the effect, then install anyway, choose another version or skip |
| `HARDWARE_FEATURE_OFF` | The PC supports a needed feature, but it is turned off | Show how to turn it on, then retry |
| `DEVICE_PROBLEM` | The driver was added, but the device reports a problem | Return to the previous driver or try another |
| `VERIFY_FAILED` | It was installed, but its check did not pass | Repair, then retry |
| `WAITING_ON_ITEM` | Another item must succeed first | Retry the item it needs |
| `REPEATED_FAILURE` | The same attempt failed several times | Try a different source, version or method |
| `INCOMPATIBLE_WINDOWS` | Windows version or edition is not suitable | Update Windows or choose another version |
| `DEPENDENCY_FAILED` | A required component is missing | Repair it and continue |
| `DESTINATION_AMBIGUOUS` | More than one destination is plausible | Ask the user |
| `DESTINATION_UNSUPPORTED` | The installer ignores custom folders | Use the default location |
| `INSUFFICIENT_SPACE` | Not enough room | Show the amount needed and other drives |
| `FILE_IN_USE` | A program has the item open | Close it or wait for restart |
| `ACCESS_DENIED` | Permissions prevent access | Explain the owner and safe options |
| `NETWORK_UNAVAILABLE` | Offline or server unreachable | Resume later or attach the file |
| `SECURITY_BLOCKED` | Security software stopped the action | Review it in that software |
| `REBOOT_REQUIRED` | Windows must restart | Restart and resume |
| `UNINSTALLER_MISSING` | The registered uninstaller is gone | Repair or use reviewed removal |
| `UNINSTALLER_FAILED` | It ran but removal was not verified | Retry visibly or use the vendor's tool |
| `SHARED_COMPONENT` | Other software needs it | Keep it |
| `PREEXISTING_ITEM` | It existed before the restore | Keep it or restore the earlier version |
| `MODIFIED_SINCE` | The user changed it after the restore | Ask which copy to keep |
| `IRREVERSIBLE_CHANGE` | No supported reversal exists | Explain effects and alternatives |
| `DEVICE_ENCRYPTED` | The app encrypted this data for this PC or account only | Use its export or sign in again |
| `ORIGIN_UNKNOWN` | Iterum cannot tell where this program came from | Add a link, attach the installer or copy the folder |
| `SOURCE_REMOVED` | The release or repository no longer exists | Use the saved copy |
| `TOOL_UNRECOGNISED` | Found, but not in the catalogue | Name it, copy its folder or skip it |
| `VOLUME_LOCKED` | The drive is locked or disconnected | Unlock or connect it, then scan again |
| `OTHER_USER_DATA` | It belongs to another Windows account | Sign in as that user or ask an administrator |
| `EXCLUDED_BY_USER` | The user chose to skip it | Add it back while the original still exists |
| `NEVER_SEEN` | It is not in any scan or backup | Check another backup, drive or the original PC |
| `DATA_CORRUPT` | Stored data failed verification | Try another snapshot or copy |
| `UPDATE_UNVERIFIED` | A downloaded update did not match the project's signature | Delete it, keep the current version and download again later |
| `UPDATE_FAILED` | The new version could not be installed or started | Keep or return to the previous version, then retry |
| `UNKNOWN` | The cause could not be determined | Show the raw error, save a report and offer retry. Treated as a defect to classify |

---

## Appendix B: Changes from the original brief

| Original | Now | Reason |
|---|---|---|
| Passwords "where securely exportable" | A complete assisted export and import flow, with file attachment as fallback | Your request. The user signs in through the real Windows or browser prompt |
| Drivers installed only on matching hardware | A device-by-device comparison, clear effects, and an informed choice to add anyway | Your request |
| Failed operations are "diagnosable" | Never shown as Complete, with retry by item, selection, category, reason or everything | Your request |
| Not present | Tooltips on every control, with rules for keyboard, touch and screen readers | Your request |
| Not present | Rescue mode, essentials first, looking inside and comparing backups, Fresh-start suggestions, Share my setup, Reset USB, warnings and Emergency access | Ideas you approved |
| Notes as ordinary files | A personal vault for accounts, passwords, codes, notes, files and custom entries, with bulk entry and lockout checks | Your request |
| Not present | Automatic updates from GitHub Releases, signed and never installed during a run | Your request |
| User picks what to back up | Iterum scans, explains and recommends. The user confirms | Your request: nothing to remember |
| GitHub repositories only | Also apps installed from GitHub, portable apps and self-built apps, with a saved copy and trust mark | Your request |
| A fixed list of developer tools | Every tool found is listed, with an honest support label | Your request |
| "Multiple versions" for Java and Python | Separate choice for every installed version of any program | Your request |
| Not present | Drive-by-drive choices and warnings about drives that stay | Your request |
| Limits documented per adapter | "What you would lose if you wiped now", shown before backup and before wiping | Your request |
| Not present | Old but unique files are protected even if not recent | Recent use alone would miss them |
| Not present | "New since last backup" and "Where is it?" search | Adding later and finding things later |
| Rollback "where possible" | Five-level undo with automated uninstall, assisted uninstall, exact locations, reviewed removal and explained blocks | Your request |
| Fallbacks described per feature | One assistance ladder and an Action Center | Same behaviour everywhere |
| Not present | Ready-to-wipe check | Prevents loss before the reset |
| Not present | File attachments and installer cache | Covers what cannot be collected or downloaded later |
| Not present | Quarantine, evidence grades and deletion limits | Makes direct removal safer |
| Not present | Published format and recovery tool | Users are not locked in |
| Five phases | Three feature phases and one for polishing | Your request |
| Deduplication and incremental in the original Phase 5 | Phase 1 | They define the storage format |
| Recovery in the original Phase 4 | Journal and exact undo in Phase 1, full undo in Phase 2 | Undo needs information recorded before each change |
| `.envault` as the only form | Repository plus `.iterum` export | Better incremental and cloud backups |
| Exact old path tried first | User choices and known folders first | Old drive letters can point to the wrong drive |
| Service or elevation | On-demand helper, no permanent service by default | Smaller attack surface |
| Twelve wizard stages shown | Twelve engine stages on five screens | Easier to use |
| Thirteen sidebar entries | Eight groups, all sections kept | Less clutter |
| "Our own optional cloud storage" | Removed. Users connect their own storage | This is a free showcase project, not a service |
| Imported schedules | Paused until confirmed | Protects good backup history |

---

## Appendix C: Coverage of the original brief

| Original section | Here |
|---|---|
| 1. Vision | 1 |
| 2. Principles | 2, 3 |
| 3. Backup system | 4, 5, 6, 14.4 |
| 4. Application settings | 17 |
| 5. Backup format | 8 |
| 6. Location registry | 9 |
| 7. Destination policy | 10 |
| 8. Interaction preferences | 11.1 |
| 9. Installation detection, variables | 12.4, 14.1, 15 |
| 10. Templates | 10.4 |
| 11. Restore wizard | 11.2, 11.3 |
| 12. Dependencies | 11.5 |
| 13. Adapters | 14 |
| 14. Execution and recovery | 12, 13 |
| 15. Health check | 16 |
| 16. Storage | 18 |
| 17. Security | 19 |
| 18. Architecture | 20 |
| 19. App installation | 21 |
| 20. Interface | 22 |
| 21. Development approach | 24, 26 |
| 22. Engineering expectations | 23, 24 |

---

## Appendix D: Sources

Checked on 2026-12-24 through search summaries. Platform behaviour changes, so recheck each one in the experiments at the start of the phase that uses it.

- Chrome app-bound encryption: [Google Security Blog](https://security.googleblog.com/2024/07/improving-security-of-chrome-cookies-on.html), [Chromium source](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/os_crypt/app_bound_encryption_win.cc)
- Password export and import: [Microsoft Edge](https://support.microsoft.com/en-us/edge/export-passwords-in-microsoft-edge), [Google Chrome](https://support.google.com/chrome/answer/13068232?hl=en)
- Chromium preference protection (community source): [WinHelpOnline](https://www.winhelponline.com/blog/transfer-chrome-profile-another-computer/)
- Firefox profile files: [Mozilla Support](https://support.mozilla.org/kb/Profile)
- Credential Exchange (secondary source): [TT Lab](https://ttlab.hopto.org/blog/2026-07-16-passkey-credential-exchange-half-shipped?lang=en)
- WinGet: [install](https://learn.microsoft.com/windows/package-manager/winget/install), [import](https://learn.microsoft.com/windows/package-manager/winget/import)
- Uninstall registration: [Microsoft Learn](https://learn.microsoft.com/en-ca/Windows/win32/msi/uninstall-registry-key)
- Drivers: [PnPUtil](https://learn.microsoft.com/windows-hardware/drivers/devtest/pnputil)
- Restore points: [Microsoft Learn](https://learn.microsoft.com/windows/win32/sr/restoring-the-system), [point-in-time restore](https://techcommunity.microsoft.com/blog/windows-itpro-blog/point-in-time-restore-for-windows-11-is-now-generally-available/4508101)
- Administrator Protection: [Microsoft Learn](https://learn.microsoft.com/windows/security/application-security/application-control/administrator-protection/)
- Download origin information: [SANS ISC](https://isc.sans.edu/diary/31732), [Firefox source docs](https://firefox-source-docs.mozilla.org/toolkit/components/downloads/index.html)
- GitHub release hashes: [GitHub changelog](https://github.blog/changelog/2025-06-03-releases-now-expose-digests-for-release-assets/)
- Automatic updates: [Tauri updater](https://v2.tauri.app/plugin/updater/), [linking to GitHub releases](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases), [GitHub releases API](https://docs.github.com/en/rest/releases/releases)
- Reset options for one or all drives: [Microsoft Learn](https://docs.microsoft.com/learn/modules/troubleshoot-windows-startup/6-use-reset-personal-computer-feature)
- `Windows.old` limits: [Microsoft Support](https://support.microsoft.com/en-us/windows/f668ada4-701b-204a-73c3-952bc5ceb1c8)
- BitLocker recovery keys: [Microsoft Support](https://support.microsoft.com/help/4530477)
- Finding Python installations: [PEP 514](https://peps.python.org/pep-0514/), [Python on Windows](https://docs.python.org/3/using/windows.html)
- Turning off recent items: [NinjaOne](https://www.ninjaone.com/blog/enable-or-disable-recent-items-in-start-menu-windows-11/) (secondary source)
- Game save locations: [ludusavi-manifest](https://github.com/mtkennerly/ludusavi-manifest)
- Name check: [Iterum Labs application 99535537](https://gleanmark.com/trademark/uspto-99535537) (third-party copy of USPTO data)
- Repository library considered: [rustic_core](https://github.com/rustic-rs/rustic_core), [rustic 0.9.0 README](https://docs.rs/crate/rustic-rs/0.9.0/source/README.md)
