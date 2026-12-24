import { useSyncExternalStore } from 'react'
import { flushSync } from 'react-dom'
import { bed, type Look } from './bed/bed'
import { paint, type SectionId, type Theme } from './bed/palette'
import { sound } from './bed/sound'
import { failures, tasks as seedTasks, type Failure, type Task } from './data'

export interface Toast { id: number; text: string; undo?: () => void; bad?: boolean }

const query = matchMedia('(prefers-color-scheme: dark)')
const saved = (k: string) => localStorage.getItem('iterum.' + k)

export interface State {
  path: string
  themeChoice: 'system' | Theme
  theme: Theme
  sound: boolean
  calm: boolean
  look: 'auto' | Look      // what was asked for
  drawn: Look              // what is on screen
  why: string              // the reason, when Iterum chose Minimal
  detailed: boolean
  tips: boolean
  tasks: Task[]
  unlocked: boolean
  vaultSaved: boolean
  lost: string[]          // things a wipe would destroy, not yet dealt with
  failed: Failure[]
  update: 'none' | 'ready' | 'waiting' | 'installing' | 'done'
  offline: boolean
  empty: boolean          // preview: a PC that has never been backed up
  toasts: Toast[]
  dialog: string | null
}

const choice = (saved('theme') as State['themeChoice']) ?? 'system'
const resolve = (c: State['themeChoice']): Theme => (c === 'system' ? (query.matches ? 'night' : 'day') : c)

let state: State = {
  path: location.hash.replace(/^#\/?/, '') || 'home',
  themeChoice: choice, theme: resolve(choice), sound: sound.on,
  calm: saved('calm') === 'on', look: (saved('look') as State['look']) ?? 'auto', drawn: 'full', why: '', detailed: saved('detailed') === 'on', tips: saved('tips') !== 'off',
  tasks: seedTasks, unlocked: false, vaultSaved: false, lost: ['notes', 'shop', 'raw'], failed: failures,
  update: 'ready', offline: false, empty: false, toasts: [], dialog: null,
}
const subs = new Set<() => void>()
export const get = () => state
export function set(p: Partial<State>) { state = { ...state, ...p }; subs.forEach((f) => f()) }
export function use<T>(pick: (s: State) => T): T {
  return useSyncExternalStore((f) => { subs.add(f); return () => subs.delete(f) }, () => pick(state))
}

export const sectionOf = (path: string): SectionId => {
  const s = path.split('/')
  if (path === 'home/wipe') return 'blank'
  return (['home', 'backups', 'restore', 'pc', 'vault', 'places', 'activity', 'settings'].includes(s[0]) ? s[0] : 'home') as SectionId
}

let seen = new Set<string>()
/** Go to a page. A new section wipes the bed flat from where you clicked and raises it again. */
export function go(path: string, from?: { clientX: number; clientY: number; currentTarget?: EventTarget | null } | null, push = true) {
  if (path === state.path) return
  const a = sectionOf(state.path), b = sectionOf(path), welcome = path.startsWith('welcome') !== state.path.startsWith('welcome')
  const swap = () => {
    flushSync(() => set({ path }))
    if (push) history.pushState(null, '', '#/' + path)
    paint(sectionOf(path), state.theme)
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

addEventListener('popstate', () => go(location.hash.replace(/^#\/?/, '') || 'home', null, false))

export function setTheme(c: State['themeChoice'], e?: { clientX: number; clientY: number }) {
  localStorage.setItem('iterum.theme', c)
  const theme = resolve(c), change = theme !== state.theme
  if (!change) return set({ themeChoice: c })
  bed.light(sectionOf(state.path), theme)
  bed.go(e?.clientX || innerWidth - 120, e?.clientY || 24, () => { flushSync(() => set({ themeChoice: c, theme })); paint(sectionOf(state.path), theme) })
}
query.addEventListener('change', () => { if (state.themeChoice === 'system') setTheme('system') })

export function setSound(v: boolean) { sound.set(v); set({ sound: v }) }
export function setCalm(v: boolean) { localStorage.setItem('iterum.calm', v ? 'on' : 'off'); bed.forceCalm = v; document.documentElement.dataset.calm = String(v); set({ calm: v }) }

/** What suits this PC. The real app asks Windows; a browser only gives hints. */
function suits(): [Look, string] {
  const memory = (navigator as { deviceMemory?: number }).deviceMemory ?? 8, cores = navigator.hardwareConcurrency || 8
  if (saved('slow') === 'on') return ['minimal', '3D was slow here']
  if (memory <= 4) return ['minimal', 'this PC has little memory']
  if (cores <= 2) return ['minimal', 'this PC has few processor cores']
  return ['full', '']
}
export async function startLook() {
  const auto = state.look === 'auto', [want, why] = auto ? suits() : [state.look as Look, '']
  const drawn = await bed.use(want, auto)
  set({ drawn, why: drawn === want ? why : 'there is no graphics card for 3D' })
}
export function setLook(look: State['look']) {
  localStorage.setItem('iterum.look', look)
  localStorage.removeItem('iterum.slow') // choosing again means trying again
  set({ look })
  return startLook()
}
// Too slow even with everything turned down. Change over only if the choice was left to Iterum.
bed.slow = () => {
  if (state.look !== 'auto') return
  localStorage.setItem('iterum.slow', 'on')
  void startLook().then(() => toast('3D was slow on this PC, so this is the Minimal look.', { undo: () => void setLook('full') }))
}

export function setDetailed(v: boolean) { localStorage.setItem('iterum.detailed', v ? 'on' : 'off'); set({ detailed: v }) }
export function setTips(v: boolean) { localStorage.setItem('iterum.tips', v ? 'on' : 'off'); set({ tips: v }) }

let tid = 0
export function toast(text: string, more: Partial<Toast> = {}) {
  const t = { id: ++tid, text, ...more }
  set({ toasts: [...state.toasts.slice(-1), t] })
  setTimeout(() => dropToast(t.id), more.undo ? 9000 : 5200)
  if (more.bad) sound.wrong()
}
export const dropToast = (id: number) => set({ toasts: state.toasts.filter((t) => t.id !== id) })

export function finishTask(id: string, how: 'done' | 'skipped' | 'later' = 'done') {
  const before = state.tasks, t = before.find((x) => x.id === id)
  if (!t || t.state !== 'open') return
  set({ tasks: before.map((x) => (x.id === id ? { ...x, state: how } : x)) })
  if (how === 'done') { sound.done(); bed.ring(2.4) }
  toast(how === 'done' ? `Done: ${t.title}` : how === 'skipped' ? `Skipped: ${t.title}` : `I’ll bring it back tomorrow: ${t.title}`, { undo: () => set({ tasks: before }) })
}
export const openDialog = (d: string | null) => set({ dialog: d })
// Lets the browser checks jump to a state. Left out of the build.
if (import.meta.env.DEV) Object.assign(window, { __store: { get, set, go } })
