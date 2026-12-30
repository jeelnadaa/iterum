import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { flushSync } from 'react-dom'
import { bed, type Look as Drawn } from '@/bed/bed'
import { paint, palettes, type SectionId, type Theme } from '@/bed/palette'
import { sound } from '@/bed/sound'
import { ask, fault, heardJob, madeUp, on, shell, work } from './api'
import type { Fault, Job, Look, Place, Settings, Started, State as Engine, Task, UpdateState, VaultState } from './types'

export interface Toast { id: number; text: string; undo?: () => void; undoText?: string; bad?: boolean }
export interface Question { title: string; text?: React.ReactNode; yes: string; no?: string; bad?: boolean; list?: string[]; answer: (v: boolean) => void }

export interface State {
  path: string
  theme: Theme
  drawn: Drawn             // what is on screen
  why: string              // the reason, when Iterum chose Minimal
  e: Engine                // this PC and the settings, as the engine sees them
  job: Job | null
  tasks: Task[]
  update: UpdateState | null
  start: Started
  rev: number              // goes up when something changed, so pages ask again
  toasts: Toast[]
  dialog: string | null
  opening: { place: Place; done: (ok: boolean) => void } | null
  unlocking: { prove: boolean; done: (ok: boolean) => void } | null
  question: Question | null
  dropped: string[]        // files from Explorer or from a drag
  offline: boolean
}

const query = matchMedia('(prefers-color-scheme: dark)')
const resolve = (c: Look['theme']): Theme => (c === 'auto' ? (query.matches ? 'night' : 'day') : c)
let state = { path: 'home', theme: 'day', drawn: 'full', why: '', job: null, tasks: [], update: null, rev: 0, toasts: [], dialog: null, opening: null, unlocking: null, question: null, dropped: [], offline: !navigator.onLine } as unknown as State
const subs = new Set<() => void>()
export const get = () => state
export function set(p: Partial<State>) { state = { ...state, ...p }; subs.forEach((f) => f()) }
export function use<T>(pick: (s: State) => T): T {
  return useSyncExternalStore((f) => { subs.add(f); return () => subs.delete(f) }, () => pick(state))
}
export const look = () => state.e.settings.look
export const useSettings = () => use((s) => s.e.settings)

// ---- asking the engine -----------------------------------------------------------------------

let soon = 0
/** Something changed. Pages that are open ask again. */
export function bump() {
  if (soon) return
  soon = window.setTimeout(() => { soon = 0; void refresh() }, 30)
}
export async function refresh() {
  const [e, tasks] = await Promise.all([ask<Engine>('state'), ask<Task[]>('tasks')])
  set({ e, tasks: tasks, job: e.job && !e.job.quiet && (!state.job || state.job.id !== e.job.id || e.job.ended) ? e.job : state.job, rev: state.rev + 1 })
}
/** Asks and keeps the answer fresh. The old answer stays while a new one is on its way. */
export function useAsk<T = any>(cmd: string | null, args: object = {}) {
  const rev = use((s) => s.rev), key = JSON.stringify([cmd, args])
  const [r, setR] = useState<{ key: string; v?: T; err?: Fault }>({ key: '' }), turn = useRef(0)
  const again = useCallback(async () => {
    if (!cmd) return
    const n = ++turn.current
    try { const v = await ask<T>(cmd, args); if (n === turn.current) setR({ key, v }) } catch (e) { if (n === turn.current) setR({ key, err: fault(e) }) }
  }, [key]) // eslint-disable-line
  useEffect(() => { void again() }, [again, rev])
  useEffect(() => () => { turn.current = -1e9 }, [])
  const mine = r.key === key || (r.v !== undefined && r.key.startsWith(`["${cmd}"`))
  return { v: mine ? r.v : undefined, err: r.key === key ? r.err : undefined, wait: r.key !== key, again }
}
/** Runs something a person clicked. Says so when it fails, and refreshes what is on screen. */
export async function act<T>(f: () => Promise<T>, done?: string | ((v: T) => string | void)): Promise<T | undefined> {
  try {
    const v = await f()
    bump()
    const t = typeof done === 'function' ? done(v) : done
    if (t) toast(t)
    return v
  } catch (e) {
    bump()
    if (e !== null) complain(e)
  }
}
export const doing = <T = any>(cmd: string, args: object = {}, done?: string | ((v: T) => string | void)) => act<T>(() => ask<T>(cmd, args), done)
export const working = <T = any>(cmd: string, args: object = {}, done?: string | ((v: T) => string | void)) => act<T>(() => work<T>(cmd, args), done)
export const change = (w: { [K in keyof Settings]?: Partial<Settings[K]> | Settings[K] }) => act(async () => {
  const settings = await ask<Settings>('settings_change', { with: w })
  set({ e: { ...state.e, settings } })
})
/** What something waits for. The button shows it, and can't be pressed twice. */
export function useBusy() {
  const [busy, setBusy] = useState(false), here = useRef(true)
  useEffect(() => { here.current = true; return () => { here.current = false } }, [])
  return [busy, async <T,>(f: () => Promise<T>) => { setBusy(true); try { return await f() } finally { if (here.current) setBusy(false) } }] as const
}
/** While this is true, updates and closing wait. */
export function useUnsaved(v: boolean) {
  useEffect(() => { if (v) { void shell('set_unsaved', { on: true }); return () => void shell('set_unsaved', { on: false }) } }, [v])
}

export const confirm = (q: Omit<Question, 'answer'>) => new Promise<boolean>((answer) => set({ question: { ...q, answer: (v) => { set({ question: null }); answer(v) } } }))
/** Opens a place if it is not open yet. Asks for the passphrase in the same window. */
export const opened = (p: Place | undefined) => new Promise<boolean>((done) => { if (!p) return done(false); if (p.open) return done(true); set({ opening: { place: p, done: (ok) => { set({ opening: null }); if (ok) bump(); done(ok) } } }) })

/** Opens the vault if it is shut. With `prove`, the password has to be fresh: that is needed before keys are shown. */
export const unlocked = (prove = false) => new Promise<boolean>((done) => {
  const v = state.e.vault
  if (!v.exists) { toast('Make the vault first. It keeps the recovery key.'); go('vault'); return done(false) }
  if (v.open && (!prove || v.proven)) return done(true)
  set({ unlocking: { prove: v.open, done: (ok) => { set({ unlocking: null }); if (ok) bump(); done(ok) } } })
})

// ---- pages -----------------------------------------------------------------------------------

export const sectionOf = (path: string): SectionId => {
  const s = path.split('/')
  if (path === 'home/wipe') return 'blank'
  return (['home', 'backups', 'restore', 'pc', 'vault', 'places', 'activity', 'settings'].includes(s[0]) ? s[0] : 'home') as SectionId
}
const colours = () => { const p = palettes[state.theme][sectionOf(state.path)]; void shell('bar_colour', { back: p.floor, text: '#ffffff', dark: true }) }
const seen = new Set<string>()
type From = { clientX: number; clientY: number; currentTarget?: EventTarget | null } | null
/** Go to a page. A new section wipes the bed flat from where you clicked and raises it again. */
export function go(path: string, from?: From, push = true) {
  if (path === state.path) return
  const a = sectionOf(state.path), b = sectionOf(path), welcome = path.startsWith('welcome') !== state.path.startsWith('welcome')
  const swap = () => {
    flushSync(() => set({ path }))
    if (push) history.pushState(null, '', '#/' + path)
    paint(sectionOf(path), state.theme)
    colours()
    document.querySelector<HTMLElement>('main h1')?.focus({ preventScroll: true })
  }
  if (a !== b || welcome) {
    let x = from?.clientX ?? 0, y = from?.clientY ?? 0
    if (!x && !y) {
      const r = (from?.currentTarget as Element | undefined)?.getBoundingClientRect?.() ?? document.querySelector('[aria-current=page]')?.getBoundingClientRect()
      x = r ? r.left + r.width / 2 : 100; y = r ? r.top + r.height / 2 : 100
    }
    bed.light(b, state.theme)
    bed.go(x, y, swap, seen.has(b))
    seen.add(b)
  } else swap()
}
export const link = (path: string) => ({ onClick: (e: React.MouseEvent) => go(path, e) })
/** The address can carry what a page is about: `backups/inside?place=…&snapshot=…`. */
export const params = () => new URLSearchParams(state.path.split('?')[1] ?? '')
export const useParams = () => { const p = use((s) => s.path); return new URLSearchParams(p.split('?')[1] ?? '') }
export const to = (path: string, p: Record<string, string>) => `${path}?${new URLSearchParams(p)}`
addEventListener('popstate', () => go(location.hash.replace(/^#\/?/, '') || 'home', null, false))

// ---- look and feel ---------------------------------------------------------------------------

const keep = (l: Partial<Look>) => change({ look: l })
export function setTheme(theme: Look['theme'], e?: { clientX: number; clientY: number }) {
  void keep({ theme })
  turn(resolve(theme), e)
}
function turn(theme: Theme, e?: { clientX: number; clientY: number }) {
  if (theme === state.theme) return
  bed.light(sectionOf(state.path), theme)
  bed.go(e?.clientX || innerWidth - 120, e?.clientY || 24, () => { flushSync(() => set({ theme })); paint(sectionOf(state.path), theme); colours() })
}
query.addEventListener('change', () => { if (state.e && look().theme === 'auto') turn(resolve('auto')) })
export function setSound(v: boolean) { sound.set(v); void keep({ sound: v }) }
export function setCalm(v: boolean) { calm(v); void keep({ calm: v }) }
function calm(v: boolean) { bed.forceCalm = v; document.documentElement.dataset.calm = String(v) }

/** What suits this PC, by the rule in SPEC.md 22.5. */
function suits(): [Drawn, string] {
  if (localStorage.getItem('iterum.slow') === 'on') return ['minimal', '3D was slow here']
  if (state.e.memory <= 4.2 * 2 ** 30) return ['minimal', 'this PC has little memory']
  if (state.e.cores <= 2) return ['minimal', 'this PC has few processor cores']
  return ['full', '']
}
export async function startLook() {
  const m = look().mode, auto = m === 'auto', [want, why] = auto ? suits() : [m as Drawn, '']
  const drawn = await bed.use(want, auto)
  set({ drawn, why: drawn === want ? why : 'there is no graphics card for 3D' })
}
export async function setLook(mode: Look['mode']) {
  localStorage.removeItem('iterum.slow') // choosing again means trying again
  await keep({ mode })
  await startLook()
}
// Too slow even with everything turned down. Change over only if the choice was left to Iterum.
bed.slow = () => {
  if (look().mode !== 'auto' || document.hidden) return
  localStorage.setItem('iterum.slow', 'on')
  void startLook().then(() => toast('3D was slow on this PC, so this is the Minimal look.', { undo: () => void setLook('full') }))
}
/** Text size, and how much room is left with it. Styles use the room, not the pixels. */
export function measure() {
  const scale = (look().text / 100) * (state.start.text / 100), root = document.documentElement
  root.style.fontSize = 16 * Math.min(2.25, scale) + 'px'
  const w = innerWidth / scale, h = innerHeight / scale
  root.dataset.room = w < 760 ? 's' : w < 1080 ? 'm' : 'l'
  root.dataset.low = String(h < 640)
}
addEventListener('resize', measure)
export const setText = (text: number) => { void keep({ text }).then(measure) }

// ---- messages --------------------------------------------------------------------------------

let tid = 0
export function toast(text: string, more: Partial<Toast> = {}) {
  const t = { id: ++tid, text, ...more }
  set({ toasts: [...state.toasts.slice(-1), t] })
  setTimeout(() => dropToast(t.id), more.undo ? 9000 : Math.max(5200, text.length * 75))
  if (more.bad) sound.wrong()
}
export const dropToast = (id: number) => set({ toasts: state.toasts.filter((t) => t.id !== id) })
export const complain = (e: unknown) => { const f = fault(e); toast(sentence(f.message), { bad: true }) }
/** The engine's messages start small, because they can stand inside a sentence. */
export const sentence = (m: string) => { const s = m.charAt(0).toUpperCase() + m.slice(1); return /[.!?”)]$/.test(s) ? s : s + '.' }
export const openDialog = (d: string | null) => set({ dialog: d })

// ---- start -----------------------------------------------------------------------------------

export async function begin() {
  const [e, tasks, start] = await Promise.all([ask<Engine>('state'), ask<Task[]>('tasks'), shell<Started>('started')])
  if (start.made_up) madeUp()
  const l = e.settings.look
  set({ e, tasks, start, job: e.job?.quiet ? null : e.job, theme: resolve(l.theme), dropped: start.add, path: l.welcomed ? (start.rescue ? 'restore/rescue' : location.hash.replace(/^#\/?/, '') || 'home') : 'welcome' })
  if (sound.on !== l.sound) { localStorage.setItem('iterum.sound', l.sound ? 'on' : 'off'); if (l.sound) sound.set(true) }
  calm(l.calm)
  measure()
  colours()
  on<{ what: string; value: any }>('engine', ({ what, value }) => {
    if (what === 'job') {
      heardJob(value)
      // What Iterum does by itself is nobody's to wait for, so it is not shown as work.
      if (!value.quiet) set({ job: value })
      if (value.ended) bump()
      // A setup or an uninstaller ran for a step of a restore. Its own word is not proof, so look.
      const { run, step } = value.result ?? {}
      if (value.state === 'done' && ['install', 'uninstall'].includes(value.kind) && run && step) void ask('check_again', { run, step }).then(bump, () => {})
    } else if (what === 'vault') { set({ e: { ...state.e, vault: value as VaultState } }); bump() }
    else if (what === 'step') listeners.forEach((f) => f(value))
  })
  const updates = () => void shell<UpdateState>('update_state').then((update) => set({ update }))
  on('update', updates); updates()
  on('closing', () => openDialog('closing'))
  on<string>('go', (p) => go(p))
  on<string>('versions', (path) => go(to('backups/versions', { path })))
  on('added', () => void shell<Started>('started').then((s) => took(s.add)))
  on<{ paths: string[] }>('tauri://drag-drop', (p) => { document.documentElement.dataset.drag = ''; took(p.paths) })
  on('tauri://drag-enter', () => { document.documentElement.dataset.drag = 'on' })
  on('tauri://drag-leave', () => { document.documentElement.dataset.drag = '' })
  if (start.add.length) took(start.add)
  if (start.versions) go(to('backups/versions', { path: start.versions }))
  if (start.redrawn) toast('The window broke and was opened again. Work went on, but text you were typing is gone.')
  for (const n of ['online', 'offline']) addEventListener(n, () => set({ offline: !navigator.onLine }))
}
const listeners = new Set<(v: any) => void>()
/** Every single step of a restore, as it happens. */
export function useSteps(f: (v: any) => void) {
  const r = useRef(f); r.current = f
  useEffect(() => { const g = (v: any) => r.current(v); listeners.add(g); return () => void listeners.delete(g) }, [])
}

// Files can be dropped anywhere. A page that wants them takes them, otherwise they are added to the backup.
let taker: ((files: string[]) => void) | null = null
export function useDrop(f: ((files: string[]) => void) | null) {
  const r = useRef(f); r.current = f
  useEffect(() => { if (!f) return; const g = (v: string[]) => r.current?.(v); taker = g; return () => { if (taker === g) taker = null } }, [!f]) // eslint-disable-line
}
function took(files: string[]) {
  if (!files.length) return
  if (taker) return taker(files)
  set({ dropped: files })
  const one = files[0].toLowerCase()
  openDialog(files.length === 1 && one.endsWith('.iterum') ? 'openfile' : 'added')
}
