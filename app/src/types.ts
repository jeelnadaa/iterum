// What the engine sends, as far as the window uses it. The Rust types are the source.
export type Id = string
export interface Fault { code: string; message: string }

export interface Look { mode: 'auto' | 'full' | 'minimal'; theme: 'auto' | 'day' | 'night'; calm: boolean; sound: boolean; detailed: boolean; tips: boolean; text: number; welcomed: boolean }
export interface Schedule { id: Id; place: Id; on: boolean; when: 'daily' | 'weekly' | 'connected' | 'change'; hour: number; minute: number; day: number; idle_minutes: number; after_minutes: number; mains_only: boolean; unmetered_only: boolean; paused: string; last_try: number; last_good: number; last_error: string }
export interface Policy { target: string; mode: 'original' | 'folder' | 'auto' | 'ask'; path: string }
export interface Template { id: Id; name: string; policies: Policy[]; rules: { kind: string; larger_than: number; name: string; path: string }[]; mappings: Record<string, string> }
export interface Settings {
  look: Look
  backup: { names: string[]; folders: string[]; rebuildable: boolean; larger_than: number; download_cloud: boolean; installers: 'none' | 'hard' | 'all'; with_settings: boolean; include_new: string[]; drill_days: number; keep: { last: number; daily: number; weekly: number; monthly: number } }
  looking: { use_history: boolean; online: boolean | null; private: string[] }
  drives: { identity: string; letter: string; fate: string; care: string }[]
  vault: { lock_minutes: number; clear_seconds: number }
  updates: { mode: 'auto' | 'ask' | 'tell' | 'off'; channel: 'stable' | 'preview'; metered: boolean; skip: string }
  warnings: { limit_days: number; notify: boolean; off: string[] }
  alerts: { quiet_days: number; weekly: boolean; pc: string }
  schedules: Schedule[]
  templates: Template[]
  profiles: { id: Id; name: string; request: Request }[]
  choices: Record<string, boolean>
}
export interface VaultState { exists: boolean; open: boolean; saved: boolean; proven: boolean; hello: boolean; recovery: boolean; shares: [number, number] | null }
export interface Job { id: Id; kind: string; name: string; about: string; state: 'running' | 'paused' | 'done' | 'failed' | 'stopped'; progress: any; result: any; error: Fault | null; started: number; ended: number | null; quiet?: boolean }
export interface Drill { time: number; place: Id; snapshot: Id; made: number; files: number; bytes: number; folders: number; of: number; same: number; bad: { path: string; why: string }[] }
export interface State {
  version: string; computer: string; user: string; windows: string; build: number; live: boolean; memory: number; cores: number; on_battery: boolean; admin: boolean
  settings: Settings; vault: VaultState; job: Job | null; tasks: number; interrupted: Id[]; scanned: number | null; places: number; last_backup: number; last_restore: number | null; exports: number
}
export interface Known { id: Id; time: number; name: string; computer: string; user: string; files: number; bytes: number; problems: number; quick?: boolean; stats: any; roots: any; verified: number | null; damaged: string[] }
export interface Backup extends Known { place: Id; place_name: string; pinned: boolean; trashed: number | null; copies: number }
export type At = { kind: 'folder' | 'file'; path: string } | { kind: 's3'; endpoint: string; region: string; bucket: string; prefix: string; key_id: string; limit?: number } | { kind: 'dav'; url: string; user: string }
export interface Place {
  id: Id; name: string; at: At; cloud: string | null; path: string; connected: boolean; open: boolean; remembered: boolean; imported: boolean; needs_secret: boolean; secret?: string
  free: number | null; total: number | null; drive: { letter: string; label: string; windows: boolean; kind: string } | null; erased: boolean; warnings: string[]; backups: number; newest: Known | null
  last_backup: number | null; last_verified: number | null; last_good: number | null; can_write: boolean; add_only: boolean; schedules: number; last_quick: number | null; drill: Drill | null
}
export interface Item {
  id: Id; kind: string; tab: 'apps' | 'mine' | 'dev' | 'files' | 'unsure'; name: string; detail: string; publisher: string; version: string; arch: string; scope: string; location: string; drive: string
  bytes: number; files: number; last_used: number | null; why: string[]; group: 'only' | 'hard' | 'again' | 'junk' | 'unsure'; selected: boolean; returns: 'auto' | 'help' | 'own' | 'untested' | 'none'
  support: 'full' | 'basic' | 'listed'; policy: 'exact' | 'same_line' | 'latest'; source: { kind: string; id: string; url: string; release: string; file: string; hash: string; sure: number }
  parts: { role: string; location: string; path: string; known: boolean; include: string[]; exclude: string[]; bytes: number; files: number }[]; needs: Id[]; used_by: Id[]; limits: { code: string | null; text: string }[]
  signer: string | null; trusted: boolean; adapter: string; family: string; is_default: boolean; facts: any; forgotten: boolean
}
export interface Row { id: Id; name: string; detail: string; drive: string; bytes: number; state: string; code: string | null; reason: string; accepted: boolean; lost: boolean }
export interface Found { time: number; seconds: number; computer: string; user: string; windows: string; items: Item[]; areas: any[]; volumes: any[]; notes: { code: string; text: string }[]; no_history: boolean; hardware: any; report: { rows: Row[]; lost: Row[]; counts: Record<string, number> }; new: Id[]; touched: Record<string, any> }
export interface Volume { letter: string; label: string; serial: string; guid: string; file_system: string; total: number; free: number; disks: number[]; bus: string; kind: string; bitlocker: string; is_windows: boolean; model: string; ssd: boolean | null }
export interface Drive { volume: Volume; identity: string; fate: 'erase' | 'stay' | 'unsure'; asked: boolean; care: 'backup' | 'remember' | 'ignore'; places: string[]; things: number; bytes: number }
export interface Entry { name: string; location: string; path: string; kind: 'folder' | 'file' | 'link' | 'online'; size: number; modified: number; files: number; problem: string | null; was: string }
export interface Task { id: Id; kind: string; title: string; why: string; steps: string[]; buttons: { label: string; does: string; with: any }[]; exact: [string, string][]; if_skipped: string; run: Id | null; step: Id | null; item: Id | null; facts: any; created: number; state: 'open' | 'done' | 'skipped'; later: number | null }
export interface Warning { id: Id; title: string; text: string; brief: string; button: { label: string; does: string; with: any } | null; bad: boolean }
export interface Verdict { result: 'ready' | 'accepted' | 'not_ready'; checks: { id: Id; must: boolean; ok: boolean; accepted: boolean; can_accept: boolean; title: string; text: string; list: string[]; count: number; button: { label: string; does: string; with: any } | null }[]; blockers: number; accepted: string[]; time: number }
export interface Request {
  mode: 'automatic' | 'smart' | 'manual'; items: Id[] | null; destinations: Record<string, string>; template: Template; conflict: 'keep' | 'replace' | 'both' | null; files: Record<Id, any>; versions: Record<Id, Item['policy']>; sources: Record<Id, any>
  saved_installers: Id[]; trusted: Id[]; anyway: Record<Id, boolean>; essential: Record<Id, boolean>; without_variables: string[]; restore_point: boolean
}
export interface Step { id: Id; item: Id; name: string; category: string; action: any; needs: Id[]; after: Id[]; undo: string; admin: boolean; essential: boolean; help: 1 | 2 | 3; bytes: number; files: number; detail: string; notes: { code: string | null; text: string }[] }
export interface Clash { path: string; saved_size: number; saved_time: number; here_size: number; here_time: number; here_is_newer: boolean }
export interface Plan {
  id: Id; snapshot: Id; place: Id; request: Request; steps: Step[]; questions: { kind: string; about: Id; name: string; text: string; options: { path: string; why: string }[]; files: Clash[]; count: number; bytes: number }[]
  places: { id: Id; name: string; was: string; now: string; how: string; sure: 'high' | 'medium' | 'ask'; options: { path: string; why: string }[]; inherited: string | null }[]; moves: any[]; comparison: any; drivers: { driver: { published: string; original: string; provider: string; class: string; version: string; devices: string[] }; result: string; selected: boolean; here: string; note: string }[]
  space: { drive: string; need: number; peak: number; free: number; enough: boolean }[]; skipped: [Id, string, string][]; restore_point: boolean; hash: string; ok: boolean
}
export interface Summary { run: Id; state: string; overall: string; message: string; total: number; done: number; attention: number; differs: number; skipped: number; restart: boolean; essentials: any; left: number; categories: { category: string; total: number; done: number; failed: number; waiting: number; skipped: number }[] }
export interface RunRow { seq: number; step: Step; state: string; code: string | null; message: string; back: any; result: any; tries: number }
export interface Run { id: Id; kind: string; name: string; state: string; started: number; ended: number | null; summary: any }
export interface Secret { id: Id; kind: string; title: string; user: string; folder: string; tags: string[]; favourite: boolean; colour: string; about: string; changed: number; saved: boolean; fields: { name: string; kind: string; value: string; hidden: boolean; filled: boolean }[]; versions: number }
export interface UpdateState { state: 'none' | 'found' | 'loading' | 'ready' | 'installing'; version: string; notes: string; date: string; preview: boolean; got: number; size: number; waits: string; offline: boolean; error: Fault | null; current: string; checked: number | null; history: { from: string; to: string; time: number; notes: string }[]; news: { from: string; to: string; time: number; notes: string } | null; at_close: boolean }
export interface Started { version: string; add: string[]; versions: string | null; rescue: boolean; redrawn: boolean; admin: boolean; text: number; explorer: boolean; background: boolean; made_up: boolean }
