import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import type { Fault, Job } from './types'

export const fault = (e: unknown): Fault => (e && typeof e === 'object' && 'code' in e ? (e as Fault) : { code: 'UNKNOWN', message: String((e as Error)?.message ?? e) })
/** One question to the engine. */
export const ask = <T = any>(cmd: string, args: object = {}) => invoke<T>('call', { cmd, args })
/** One question to the window's own side: tray, updates, Explorer. */
export const shell = <T = any>(cmd: string, args: Record<string, unknown> = {}) => invoke<T>(cmd, args)
export const on = <T>(name: string, f: (v: T) => void) => void listen<T>(name, (e) => f(e.payload))

// Jobs report through events. The last word of each is kept, because it can come before the answer does.
const last = new Map<string, Job>(), waiting = new Map<string, (j: Job) => void>()
export function heardJob(j: Job) {
  last.set(j.id, j)
  if (last.size > 40) last.delete(last.keys().next().value!)
  if (j.ended) { waiting.get(j.id)?.(j); waiting.delete(j.id) }
}
/** Starts work and waits for its end. Throws what went wrong, or null when the person stopped it. */
export async function work<T = any>(cmd: string, args: object = {}): Promise<T> {
  const j = await ask<Job>(cmd, args)
  const end = last.get(j.id)?.ended ? last.get(j.id)! : j.ended ? j : await new Promise<Job>((r) => waiting.set(j.id, r))
  if (end.state === 'failed') throw end.error ?? { code: 'UNKNOWN', message: 'It did not work.' }
  if (end.state === 'stopped') throw null
  return end.result as T
}

// Windows draws these dialogs, so no test can press their buttons. On a made-up PC it may answer instead.
let tests: string[] | null = null
export const madeUp = () => { tests = (window as unknown as { answers: string[] }).answers = [] }
const dialog = (real: () => Promise<unknown>) => (tests?.length ? Promise.resolve(tests.shift()!) : real()) as Promise<string | null>

type Filter = { name: string; extensions: string[] }
export const pickFolder = (title: string, defaultPath?: string) => dialog(() => openDialog({ directory: true, title, defaultPath }))
export const pickFile = (title: string, filters?: Filter[]) => dialog(() => openDialog({ title, filters }))
export const saveAs = (title: string, defaultPath: string, filters?: Filter[]) => dialog(() => saveDialog({ title, defaultPath, filters }))
