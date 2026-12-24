// Everything here is invented. No real person, account, computer or backup.
import type { IconName } from './ui/icons'

export type Mark = 'ok' | 'warn' | 'bad' | 'wait' | 'off'

export interface Task {
  id: string; title: string; why: string; level: 2 | 3; section: string; skip: string; icon: IconName
  state: 'open' | 'done' | 'skipped' | 'later'; steps: string[]; path?: string; cta: string; page?: string
}
export const tasks: Task[] = [
  { id: 'edge', icon: 'key', title: 'Export your Edge passwords', level: 2, section: 'Browsers', state: 'open', cta: 'Start', page: 'home/passwords',
    why: 'Windows only shows them to you, so you confirm with Windows Hello. Iterum does the rest.', skip: '312 saved passwords stay on this PC, and go with it when you wipe.', steps: [] },
  { id: 'licence', icon: 'licence', title: 'Add your photo editor licence', level: 3, section: 'Apps', state: 'open', cta: 'Attach the file',
    why: 'The licence came by email. It isn’t stored anywhere Iterum can read.', skip: 'The app comes back, but it will ask you to buy it or sign in.',
    steps: ['Search your mail for “photo editor licence”.', 'Save the attached .lic file.', 'Drop it here.'] },
  { id: 'bitlocker', icon: 'vault', title: 'Save the BitLocker key for D:', level: 3, section: 'Drives', state: 'open', cta: 'Open BitLocker settings',
    why: 'D: is staying, and after a reset it may not unlock by itself.', skip: 'If D: locks and the key is gone, nobody can open it. Iterum included.',
    steps: ['In BitLocker settings, find D: and choose Back up your recovery key.', 'Save it to a USB drive or print it. Not to C:, and not to D:.', 'Come back and choose Check again.'], path: 'Control Panel\\System and Security\\BitLocker Drive Encryption' },
]

export interface Lost { id: string; icon: IconName; name: string; where: string; fix: string; x: number; y: number; size: number }
export const lostItems: Lost[] = [
  { id: 'notes', icon: 'note', name: '4 unsaved Notepad tabs', where: 'Open on this PC and saved nowhere', fix: 'Save them', x: 0.17, y: 0.3, size: 4 },
  { id: 'shop', icon: 'code', name: '2 unpushed commits in shop-api', where: 'E:\\Projects\\shop-api', fix: 'Add to backup', x: 0.52, y: 0.6, size: 5 },
  { id: 'raw', icon: 'folder', name: 'C:\\RAW, 6.2 GB of photos', where: 'A folder you made in 2023', fix: 'Add to backup', x: 0.8, y: 0.28, size: 6.4 },
]

export const snapshots = [
  { d: '2 Nov', s: 61, n: 38 }, { d: '9 Nov', s: 62, n: 38 }, { d: '16 Nov', s: 66, n: 39 }, { d: '23 Nov', s: 67, n: 39, bad: true }, { d: '30 Nov', s: 71, n: 40 },
  { d: '7 Dec', s: 74, n: 40, pin: true }, { d: '14 Dec', s: 80, n: 41 }, { d: '21 Dec', s: 86, n: 41 },
]

export interface Volume { id: string; letter: string; name: string; used: number; size: number; disk: string; kind: string; stays: 'erase' | 'stay' | 'unsure'; note?: string }
export const volumes: Volume[] = [
  { id: 'c', letter: 'C:', name: 'Windows', used: 412, size: 930, disk: 'Disk 0', kind: 'NVMe, 1 TB, inside', stays: 'erase' },
  { id: 'd', letter: 'D:', name: 'Data', used: 690, size: 1220, disk: 'Disk 1', kind: 'SSD, 2 TB, inside', stays: 'stay', note: 'BitLocker is on. Save its key before the reset.' },
  { id: 'e', letter: 'E:', name: 'Code', used: 210, size: 640, disk: 'Disk 1', kind: 'SSD, 2 TB, inside', stays: 'stay', note: 'Same physical disk as D:. Deleting partitions in Windows setup would erase both.' },
  { id: 'f', letter: 'F:', name: 'BACKUP-2', used: 1100, size: 3700, disk: 'Disk 2', kind: 'USB, 4 TB, plugged in', stays: 'stay', note: 'Your backups live here.' },
]
export const blocks = [
  { id: 'c', x: 0, y: 0, w: 0.46, h: 0.44, v: 0.72 }, { id: 'd', x: 0.5, y: 0, w: 0.5, h: 0.62, v: 0.95 },
  { id: 'e', x: 0.5, y: 0.66, w: 0.5, h: 0.34, v: 0.4 }, { id: 'f', x: 0, y: 0.48, w: 0.46, h: 0.52, v: 0.5 },
]

export type Restore = 'auto' | 'help' | 'self' | 'untested' | 'none'
export const restoreWords: Record<Restore, [string, Mark, string]> = {
  auto: ['Restores automatically', 'ok', 'Iterum installs it, puts the settings back and checks that it runs.'],
  help: ['Restores with your help', 'warn', 'Iterum prepares everything. You sign in or approve one step.'],
  self: ['Reinstall yourself', 'wait', 'The link and your settings are saved. You run the installer.'],
  untested: ['Saved, not tested', 'wait', 'The files are copied, but we don’t know if it will run on another PC.'],
  none: ['Not supported yet', 'off', 'Only its name, version and location are recorded.'],
}
export type Group = 'only' | 'hard' | 'again' | 'junk' | 'unsure'
export type FoundTab = 'apps' | 'mine' | 'dev' | 'files' | 'unsure'
export interface Found { id: string; name: string; sub: string; size: string; why: string; group: Group; tab: FoundTab; restore: Restore; icon: IconName; on: boolean; warn?: string }
export const found: Found[] = [
  { id: 'thesis', name: 'Thesis (final, really)', sub: 'C:\\Users\\sam\\Documents\\Uni', size: '1.9 GB', why: 'Only copy found. Last opened 3 years ago.', group: 'only', tab: 'files', restore: 'auto', icon: 'folder', on: true },
  { id: 'cat', name: 'cat-feeder', sub: 'E:\\Projects\\cat-feeder, built on this PC', size: '48 MB', why: 'You wrote it. It exists nowhere else.', group: 'only', tab: 'mine', restore: 'auto', icon: 'app', on: true },
  { id: 'shopapi', name: 'shop-api', sub: 'E:\\Projects\\shop-api', size: '212 MB', why: 'Opened 14 times this month. 2 commits aren’t pushed.', group: 'only', tab: 'files', restore: 'auto', icon: 'code', on: true },
  { id: 'saves', name: 'Game saves, 6 games', sub: 'C:\\Users\\sam\\Saved Games', size: '340 MB', why: 'These 6 have no cloud sync.', group: 'only', tab: 'files', restore: 'auto', icon: 'star', on: true },
  { id: 'vscode', name: 'Visual Studio Code', sub: '1.108.2, x64, WinGet', size: '96 MB', why: 'Opened every day. 34 extensions.', group: 'hard', tab: 'apps', restore: 'auto', icon: 'app', on: true },
  { id: 'firefox', name: 'Firefox', sub: '2 profiles', size: '610 MB', why: 'Your default browser. Its passwords move with it.', group: 'hard', tab: 'apps', restore: 'auto', icon: 'globe', on: true },
  { id: 'edge', name: 'Microsoft Edge', sub: '1 profile', size: '290 MB', why: '312 passwords saved.', group: 'hard', tab: 'apps', restore: 'help', icon: 'globe', on: true, warn: 'You’ll need to sign in to websites again.' },
  { id: 'discord', name: 'Discord', sub: '1.0.9214, x64', size: 'Name only', why: 'Pinned to your taskbar.', group: 'again', tab: 'apps', restore: 'help', icon: 'app', on: true, warn: 'You’ll need to sign in again. Its login is locked to this PC.' },
  { id: 'photo', name: 'Photo editor', sub: '3.1, x64, from the maker’s website', size: '420 MB', why: 'Opened 5 times this month.', group: 'hard', tab: 'apps', restore: 'help', icon: 'app', on: true, warn: 'We saved your brushes and settings, but not the licence.' },
  { id: 'pixelsnap', name: 'pixel-snap', sub: '0.7.1 from GitHub Releases, unsigned', size: '11 MB', why: 'Starts with Windows. The release is still online.', group: 'only', tab: 'mine', restore: 'auto', icon: 'app', on: true },
  { id: 'label', name: 'label-printer.exe', sub: 'C:\\Tools, no source found', size: '3 MB', why: 'A shortcut on your desktop points to it.', group: 'only', tab: 'mine', restore: 'untested', icon: 'print', on: true, warn: 'We copy the folder, but we don’t know if it will run elsewhere.' },
  { id: 'rust', name: 'Rust', sub: '1.94, stable, through rustup', size: 'List only', why: 'Used by 3 projects.', group: 'hard', tab: 'dev', restore: 'auto', icon: 'tool', on: true },
  { id: 'node', name: 'Node.js', sub: '26.13 and 24.4, through fnm', size: 'List only', why: 'Used by 5 projects.', group: 'hard', tab: 'dev', restore: 'auto', icon: 'tool', on: true },
  { id: 'wsl', name: 'WSL: Ubuntu 26.04', sub: 'Virtual disk', size: '18.4 GB', why: 'Used yesterday.', group: 'only', tab: 'dev', restore: 'auto', icon: 'chip', on: true },
  { id: 'cuda', name: 'CUDA', sub: '13.1', size: 'List only', why: 'Used by 2 projects.', group: 'again', tab: 'dev', restore: 'help', icon: 'chip', on: true },
  { id: 'zz', name: 'Unrecognised tool: zz.exe', sub: 'C:\\bin\\zz.exe, on PATH', size: '6 MB', why: 'Not in the catalogue. Last run in May.', group: 'unsure', tab: 'unsure', restore: 'none', icon: 'help', on: false },
  { id: 'xfer', name: 'C:\\xfer', sub: '1,204 files, no owner', size: '2.8 GB', why: 'A folder at the root of C: that nothing explains.', group: 'unsure', tab: 'unsure', restore: 'auto', icon: 'help', on: false },
  { id: 'games', name: 'Game library', sub: 'D:\\Games, 23 games', size: '512 GB', why: 'D: is staying, so only its location is saved.', group: 'again', tab: 'files', restore: 'auto', icon: 'folder', on: true },
  { id: 'modules', name: 'node_modules, 19 folders', sub: 'E:\\Projects', size: '9.7 GB', why: 'Rebuilt from lock files.', group: 'junk', tab: 'files', restore: 'auto', icon: 'bin', on: false },
]
export const groupWords: Record<Group, string> = { only: 'Only copy', hard: 'Hard to recreate', again: 'Can be downloaded again', junk: 'Rebuildable', unsure: 'Not sure' }

export const pythons = [
  { v: '3.12.8', arch: 'x64', path: 'E:\\Languages\\Python312', why: 'Default. Used by 4 projects.', on: true },
  { v: '3.10.11', arch: 'x64', path: 'C:\\Python310', why: 'Used by 1 project: old-scraper.', on: true },
  { v: '3.9.13', arch: 'x86', path: 'C:\\Python39-32', why: 'Not used by any project found.', on: false },
]

export const env: { k: string; v: string; own: string; s: Mark; note: string }[] = [
  { k: 'JAVA_HOME', v: 'C:\\Program Files\\Java\\jdk-21', own: 'Java 21', s: 'ok', note: '' },
  { k: 'CARGO_HOME', v: 'E:\\Rust\\cargo', own: 'Rust', s: 'ok', note: '' },
  { k: 'ANDROID_HOME', v: 'C:\\Android\\Sdk', own: 'Nothing', s: 'warn', note: 'This folder no longer exists.' },
  { k: 'SHOP_API_TOKEN', v: '••••••••••••', own: 'You', s: 'bad', note: 'Looks like a secret. Any program can read it here.' },
]
export const pathEntries: { p: string; own: string; s: Mark; note?: string }[] = [
  { p: 'E:\\Languages\\Python312\\', own: 'Python 3.12.8', s: 'ok' }, { p: 'E:\\Rust\\cargo\\bin', own: 'Rust', s: 'ok' },
  { p: 'C:\\Program Files\\Git\\cmd', own: 'Git', s: 'ok' }, { p: 'C:\\Python310\\', own: 'Python 3.10.11', s: 'warn', note: 'Also has python.exe. 3.12.8 runs first.' },
  { p: 'C:\\OldTools\\bin', own: 'Unknown', s: 'bad', note: 'The folder is missing.' }, { p: '%USERPROFILE%\\.local\\bin', own: 'You', s: 'ok' },
]

export type EntryType = 'Login' | 'Recovery codes' | 'Wi-Fi' | 'Licence' | 'Setup note' | 'Checklist' | 'Secure file'
export interface Entry { id: string; type: EntryType; icon: IconName; name: string; user?: string; secret?: string; extra: [string, string][]; tag: string; saved: boolean }
export const entries: Entry[] = [
  { id: 'v1', type: 'Login', icon: 'key', name: 'Personal mail', user: 'personal@example.com', secret: 'plum-Quartz-42-kettle', extra: [['Recovery email', 'backup@example.com'], ['2-step', 'Phone'], ['Used for', 'Main']], tag: 'Mail', saved: true },
  { id: 'v2', type: 'Login', icon: 'key', name: 'Channel mail', user: 'channel@example.com', secret: 'Otter!8-lantern-sail', extra: [['Recovery email', 'personal@example.com'], ['2-step', 'Security key'], ['Used for', 'Videos']], tag: 'Mail', saved: true },
  { id: 'v3', type: 'Recovery codes', icon: 'shield', name: 'GitHub recovery codes', secret: '4f1c-99ab  7d20-c3e8  b6a5-10ff  22c9-e7d4', extra: [['Left', '7 of 10'], ['Made', '3 March 2026']], tag: 'Work', saved: false },
  { id: 'v4', type: 'Wi-Fi', icon: 'wifi', name: 'Home Wi-Fi', user: 'Nest of Wires', secret: 'the-cat-sat-on-the-router', extra: [['Router page', '192.168.1.1']], tag: 'Home', saved: true },
  { id: 'v5', type: 'Licence', icon: 'licence', name: 'Audio editor licence', user: 'personal@example.com', secret: 'AEDX-0000-EXAMPLE-0000', extra: [['PCs allowed', '2'], ['In use', '2'], ['Bought', '14 June 2024']], tag: 'Apps', saved: true },
  { id: 'v6', type: 'Setup note', icon: 'note', name: 'How the printer works', extra: [['Note', 'Plug it in AFTER installing the driver. Then turn it off and on. Then apologise to it.']], tag: 'Home', saved: true },
  { id: 'v7', type: 'Checklist', icon: 'check', name: 'After the reset', extra: [['1', 'Sign in to mail'], ['2', 'Turn on BitLocker'], ['3', 'Pair the headphones']], tag: 'Reset', saved: false },
  { id: 'v8', type: 'Secure file', icon: 'file', name: 'passport-scan.pdf', extra: [['Size', '1.2 MB'], ['Added', '12 December 2026']], tag: 'Home', saved: true },
]

export interface Loc { id: string; name: string; was: string; now: string; how: string; sure: 'ok' | 'warn'; from: string; to: string }
export const locations: Loc[] = [
  { id: 'l1', name: 'Projects', was: 'E:\\Projects', now: 'D:\\Development\\Projects', how: 'From your template “Developer PC”', sure: 'ok', from: 'E:', to: 'D:' },
  { id: 'l2', name: 'Documents', was: 'C:\\Users\\sam\\Documents', now: 'C:\\Users\\Sam\\Documents', how: 'Windows knows this folder', sure: 'ok', from: 'C:', to: 'C:' },
  { id: 'l3', name: 'Rust', was: 'E:\\Rust', now: 'E:\\Rust', how: 'Set by you', sure: 'ok', from: 'E:', to: 'E:' },
  { id: 'l4', name: 'Game library', was: 'D:\\Games', now: '', how: 'D: and G: both have a Games folder', sure: 'warn', from: 'D:', to: '?' },
  { id: 'l5', name: 'Photos', was: 'D:\\Photos', now: 'D:\\Photos', how: 'Same drive, recognised by its serial number', sure: 'ok', from: 'D:', to: 'D:' },
]
export interface Pol { name: string; depth: number; mode: 'Inherits' | 'Override' | 'Ask'; path: string }
export const policy: Pol[] = [
  { name: 'Programming', depth: 0, mode: 'Override', path: 'D:\\Development' }, { name: 'Python', depth: 1, mode: 'Inherits', path: 'D:\\Development\\Python' },
  { name: 'Rust', depth: 1, mode: 'Override', path: 'E:\\Rust' }, { name: 'CARGO_HOME', depth: 2, mode: 'Inherits', path: 'E:\\Rust\\cargo' },
  { name: 'RUSTUP_HOME', depth: 2, mode: 'Override', path: 'C:\\Tools\\rustup' }, { name: 'Java', depth: 1, mode: 'Inherits', path: 'D:\\Development\\Java' },
  { name: 'C++', depth: 1, mode: 'Ask', path: 'Asked during the restore' },
]

export const hardware: { s: Mark; w: string; part: string; was: string; now: string; effect: string }[] = [
  { s: 'ok', w: 'Same', part: 'Network', was: 'Intel Wi-Fi 6E AX211', now: '', effect: 'The saved driver can be used.' },
  { s: 'ok', w: 'Same', part: 'Audio', was: 'Realtek ALC897', now: '', effect: 'The saved driver can be used.' },
  { s: 'warn', w: 'Different', part: 'Graphics', was: 'NVIDIA RTX 3060', now: 'AMD RX 7800 XT', effect: 'May not work: CUDA 13.1, and 2 projects that use it.' },
  { s: 'warn', w: 'Different', part: 'Processor', was: 'Intel i7', now: 'AMD Ryzen 7', effect: 'May not work: the Intel tuning utility.' },
  { s: 'off', w: 'Missing', part: 'Fingerprint reader', was: 'Built-in reader', now: '', effect: 'Set up Windows Hello another way.' },
]

export type FailState = 'failed' | 'waiting' | 'retrying' | 'done' | 'accepted'
export interface Failure { id: string; name: string; cat: 'Developer tools' | 'Apps'; reason: 'No internet' | 'Check failed' | 'Waiting'; code: string; text: string; needs?: string; state: FailState; tries: number }
export const failures: Failure[] = [
  { id: 'py', name: 'Python 3.12.8', cat: 'Developer tools', reason: 'No internet', code: 'NETWORK_UNAVAILABLE', text: 'The download stopped at 18 of 26 MB. Nothing was installed.', state: 'failed', tries: 1 },
  { id: 'env', name: 'shop-api environment', cat: 'Developer tools', reason: 'Waiting', code: 'WAITING_ON_ITEM', text: 'It starts by itself once Python is installed.', needs: 'py', state: 'waiting', tries: 0 },
  { id: 'obs', name: 'OBS Studio', cat: 'Apps', reason: 'No internet', code: 'NETWORK_UNAVAILABLE', text: 'The download server didn’t answer. Your scenes are still in the backup.', state: 'failed', tries: 1 },
  { id: 'label', name: 'label-printer.exe', cat: 'Apps', reason: 'Check failed', code: 'VERIFY_FAILED', text: 'It was copied, but it closes as soon as it opens. It may need an older runtime.', state: 'failed', tries: 2 },
]

export const runs: { id: string; icon: IconName; name: string; when: string; took: string; s: Mark; res: string; bar: number; go?: string }[] = [
  { id: 'r1', icon: 'backups', name: 'Backup to BACKUP-2', when: '21 Dec, 20:14', took: '11 min', s: 'ok', res: 'Complete', bar: 0.55 },
  { id: 'r2', icon: 'restore', name: 'Test restore, 214 files', when: '14 Dec, 11:02', took: '2 min', s: 'ok', res: 'Complete', bar: 0.3 },
  { id: 'r3', icon: 'update', name: 'Iterum updated to 0.6.0', when: '12 Dec, 09:30', took: '20 s', s: 'ok', res: 'Complete', bar: 0.18 },
  { id: 'r4', icon: 'undo', name: 'Undo: Docker Desktop', when: '1 Dec, 17:45', took: '4 min', s: 'warn', res: 'Reversed, leftovers remain', bar: 0.8, go: 'activity/undo' },
  { id: 'r5', icon: 'backups', name: 'Backup to BACKUP-2', when: '23 Nov, 20:00', took: '6 min', s: 'bad', res: 'Finished: 2 items need attention', bar: 1 },
]
export const health: { s: Mark; name: string; want: string; got: string; fix?: boolean }[] = [
  { s: 'ok', name: 'Python 3.12.8', want: 'PATH picks 3.12.8', got: '3.12.8 from E:\\Languages\\Python312' },
  { s: 'ok', name: 'Rust compiler', want: 'Builds a tiny program', got: 'Built and ran in 1.4 s' },
  { s: 'warn', name: 'Gradle', want: 'Uses Java 21', got: 'Uses Java 17, because org.gradle.java.home says so', fix: true },
  { s: 'bad', name: 'ANDROID_HOME', want: 'An existing folder', got: 'C:\\Android\\Sdk is missing', fix: true },
  { s: 'ok', name: 'Files in Documents', want: '18,204 files match', got: '18,204 files match' },
]
export const leftovers = [
  { path: 'C:\\ProgramData\\DockerDesktop', size: '1.1 GB', date: '1 Dec', grade: 'Owned', why: 'Iterum watched the installer create it.', on: true },
  { path: 'C:\\Users\\Sam\\.docker', size: '14 KB', date: '1 Dec', grade: 'Likely', why: 'It appeared during the install, but holds a settings file you edited.', on: false },
  { path: 'C:\\ProgramData\\SharedNet', size: '2 MB', date: '1 Dec', grade: 'Uncertain', why: 'It appeared at the same time, but could belong to something else.', on: false },
]
export const quarantine = [
  { name: 'Leftovers of an old editor', from: 'C:\\ProgramData\\OldEditor', size: '640 MB', left: 7 },
  { name: 'Python 3.8 folder', from: 'C:\\Python38', size: '96 MB', left: 21 },
]

export const inside: { icon: IconName; name: string; kind: string; size: string; date: string }[] = [
  { icon: 'folder', name: 'Documents', kind: '18,204 files', size: '22 GB', date: '21 Dec' }, { icon: 'folder', name: 'Projects', kind: '12 projects', size: '3.4 GB', date: '21 Dec' },
  { icon: 'folder', name: 'Photos', kind: '9,310 files', size: '54 GB', date: '14 Dec' }, { icon: 'app', name: 'App settings', kind: '41 apps', size: '2.1 GB', date: '21 Dec' },
  { icon: 'vault', name: 'Vault', kind: 'Locked. It needs its own unlock.', size: '1.3 MB', date: '21 Dec' }, { icon: 'file', name: 'budget-2026.xlsx', kind: '7 earlier versions', size: '84 KB', date: '20 Dec' },
]
export const diffs = [
  { k: 'Added', what: 'App', name: 'pixel-snap 0.7.1', d: '+11 MB' }, { k: 'Changed', what: 'App', name: 'Node.js 26.11 → 26.13', d: '' },
  { k: 'Changed', what: 'PATH', name: 'Python310 moved below Python312', d: '' }, { k: 'Removed', what: 'App', name: 'Old photo viewer 2.4', d: '−180 MB' },
  { k: 'Added', what: 'Files', name: 'D:\\Photos\\2026-12', d: '+5.8 GB' }, { k: 'Changed', what: 'Driver', name: 'Graphics driver 581.2 → 584.0', d: '' },
  { k: 'Changed', what: 'Vault', name: '2 entries changed', d: 'Unlock to see' },
]
