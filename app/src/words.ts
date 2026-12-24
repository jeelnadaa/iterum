// Sizes, times and names in words, in one place so they can be translated.
import type { Mark } from '@/ui/kit'
import type { IconName } from '@/ui/icons'
import type { Item } from './types'

const lang = 'en-GB'
export const num = (n: number) => Math.round(n).toLocaleString(lang)
export const many = (n: number, one: string, more = one + 's') => `${num(n)} ${n === 1 ? one : more}`
export function size(b: number | null | undefined) {
  if (b == null) return ''
  const u = ['bytes', 'KB', 'MB', 'GB', 'TB', 'PB']
  let i = 0, v = b
  while (v >= 1000 && i < u.length - 1) { v /= 1024; i++ }
  return i ? `${v.toLocaleString(lang, { maximumFractionDigits: v < 10 ? 1 : 0 })} ${u[i]}` : many(b, 'byte')
}
const d = (t: number) => new Date(t * 1000)
export const day = (t: number) => d(t).toLocaleDateString(lang, { day: 'numeric', month: 'long', ...(d(t).getFullYear() === new Date().getFullYear() ? {} : { year: 'numeric' }) })
export const clock = (t: number) => d(t).toLocaleTimeString(lang, { hour: '2-digit', minute: '2-digit' })
export const when = (t: number) => (d(t).toDateString() === new Date().toDateString() ? `today, ${clock(t)}` : `${day(t)}, ${clock(t)}`)
export function ago(t: number) {
  const s = Date.now() / 1000 - t
  if (s < 90) return 'just now'
  if (s < 5400) return `${Math.round(s / 60)} minutes ago`
  if (s < 86400 * 1.5) return many(Math.round(s / 3600), 'hour') + ' ago'
  if (s < 86400 * 60) return many(Math.round(s / 86400), 'day') + ' ago'
  if (s < 86400 * 700) return many(Math.round(s / 86400 / 30.4), 'month') + ' ago'
  return many(Math.round(s / 86400 / 365.25), 'year') + ' ago'
}
export const lasted = (s: number) => (s < 90 ? many(Math.max(1, Math.round(s)), 'second') : s < 5400 ? many(Math.round(s / 60), 'minute') : `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min`)
export const list = (v: string[], max = 3) => (v.length > max ? `${v.slice(0, max).join(', ')} and ${v.length - max} more` : v.length > 1 ? `${v.slice(0, -1).join(', ')} and ${v.at(-1)}` : v[0] ?? '')
/** What several things have in common: “Python” for “Python 3.10.11” and “Python 3.12.8”. */
export const shared = (names: string[], family: string) => {
  const all = names.map((n) => n.split(/[\s,]+/)), same = all[0].slice(0, all[0].findIndex((w, i) => /^v?\d/.test(w) || all.some((o) => o[i]?.toLowerCase() !== w.toLowerCase())) >>> 0)
  return same.join(' ') || cap(family.replace(/^(tool|browser|driver)-/, '').replaceAll('-', ' '))
}
export const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)
export const base = (p: string) => p.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || p
export const parent = (p: string) => p.replace(/[\\/]+$/, '').replace(/[\\/][^\\/]*$/, '')

/** What to do about each reason. The codes are the ones of SPEC.md, Appendix A. */
export const advice: Record<string, string> = {
  AUTH_REQUIRED: 'Prove it’s you, then try again.', ADMIN_REQUIRED: 'Say yes when Windows asks, then try again.', POLICY_BLOCKED: 'A rule of this managed PC prevents it. Only its administrator can change that.',
  HARDWARE_BOUND: 'The key is locked to the old device. Register or sign in again.', APP_BOUND: 'Another app protects this. Use its own export or sync.', SESSION_NOT_PORTABLE: 'Sign in again on the new PC.',
  EXPORT_UNAVAILABLE: 'The maker offers no export. Look for another way in the app.', FORMAT_UNSUPPORTED: 'Update Iterum, or use a newer export.', VERSION_UNAVAILABLE: 'Choose another version, or attach an installer you have.',
  SOURCE_UNTRUSTED: 'Get a copy from its maker.', LICENSE_REQUIRED: 'Activate it on the maker’s page.', INCOMPATIBLE_HARDWARE: 'Look for the right driver, add it anyway, or skip it.',
  HARDWARE_CHANGED: 'Install it anyway, choose another version, or skip it.', HARDWARE_FEATURE_OFF: 'Turn the feature on in the PC’s firmware, then try again.', DEVICE_PROBLEM: 'Go back to the driver from before, or try another.',
  VERIFY_FAILED: 'Repair it, then try again.', WAITING_ON_ITEM: 'Something else has to work first.', REPEATED_FAILURE: 'Try another source, version or folder instead of the same thing again.',
  INCOMPATIBLE_WINDOWS: 'Update Windows, or choose another version.', DEPENDENCY_FAILED: 'Repair what it needs, then go on.', DESTINATION_AMBIGUOUS: 'Choose where it goes.', DESTINATION_UNSUPPORTED: 'This one only works in its usual folder.',
  INSUFFICIENT_SPACE: 'Make room, or use another drive.', FILE_IN_USE: 'Close the program that has it open, then try again.', ACCESS_DENIED: 'Check who owns it. Iterum doesn’t take over files of others.',
  NETWORK_UNAVAILABLE: 'Go on when you’re online again, or attach the file.', SECURITY_BLOCKED: 'Look it up in your security software. Don’t turn that off.', REBOOT_REQUIRED: 'Restart Windows. Iterum goes on from there.',
  UNINSTALLER_MISSING: 'Repair the app first, or remove what is left after looking at it.', UNINSTALLER_FAILED: 'Try again with its window open, or use the maker’s own tool.', SHARED_COMPONENT: 'Other software needs it, so it stays.',
  PREEXISTING_ITEM: 'It was there before. Keep it, or put the earlier one back.', MODIFIED_SINCE: 'You changed it after the restore. Choose which one to keep.', IRREVERSIBLE_CHANGE: 'There is no supported way back.',
  DEVICE_ENCRYPTED: 'Its app locked this data to the old PC. Use its export, or sign in again.', ORIGIN_UNKNOWN: 'Add a link, attach its installer, or copy its folder.', SOURCE_REMOVED: 'Use the saved copy.',
  TOOL_UNRECOGNISED: 'Name it, copy its folder, or skip it.', VOLUME_LOCKED: 'Unlock or connect the drive, then look again.', OTHER_USER_DATA: 'Sign in as that person, or ask an administrator.', EXCLUDED_BY_USER: 'Add it back while the original is still there.',
  NEVER_SEEN: 'Look in another backup, on another drive, or on the old PC.', DATA_CORRUPT: 'Use another backup, or a copy of this one.', UPDATE_UNVERIFIED: 'This version stays. Download it again later.', UPDATE_FAILED: 'This version stays. Try again later.',
  UNKNOWN: 'Try again. If it stays like this, save the report from Activity.',
}

export const kindIcon: Record<string, IconName> = {
  app: 'app', my_app: 'star', tool: 'tool', project: 'code', folder: 'folder', file: 'file', browser: 'globe', driver: 'chip', windows: 'settings', wsl: 'tool', docker: 'tool', fonts: 'note', saves: 'star', mail: 'mail',
  keys: 'key', vault: 'vault', settings: 'settings', variables: 'settings', leftover: 'bin',
}
export const kindName: Record<string, string> = {
  app: 'App', my_app: 'My app', tool: 'Developer tool', project: 'Project', folder: 'Folder', file: 'File', browser: 'Browser profile', driver: 'Driver', windows: 'Windows setting', wsl: 'Linux in Windows', docker: 'Docker data', fonts: 'Fonts',
  saves: 'Saved games', mail: 'Mail', keys: 'Keys', vault: 'Vault', settings: 'Settings', variables: 'Variables', leftover: 'Leftover',
}
export const returns: Record<Item['returns'], [string, Mark, string]> = {
  auto: ['Comes back by itself', 'ok', 'Iterum installs or copies it, puts its settings back and checks it.'],
  help: ['Comes back with your help', 'warn', 'Iterum prepares everything. You sign in or approve one step.'],
  own: ['You install it yourself', 'wait', 'Its link and settings are saved. You run the installer.'],
  untested: ['Saved, not tested', 'wait', 'The files are copied, but nobody knows yet if it runs on another PC.'],
  none: ['Only its name is kept', 'off', 'Its name, version and place are written down. Nothing else.'],
}
export const groupName: Record<Item['group'], [string, string]> = {
  only: ['Only copy', 'It exists nowhere else as far as Iterum can see.'], hard: ['Hard to get again', 'It would take you real work to make or find it again.'], again: ['Can be downloaded again', 'It is safe to leave out, and quick to get back.'],
  junk: ['Can be made again', 'Caches and build output. Programs make them again by themselves.'], unsure: ['Not sure', 'Iterum can’t tell. You decide.'],
}
export const coverage: Record<string, [string, Mark]> = {
  backed_up: ['In the backup', 'ok'], will_be_reinstalled: ['Will be installed again', 'ok'], needs_user: ['Needs you', 'warn'], skipped_by_user: ['Skipped by you', 'off'], cannot_be_saved: ['Can’t be saved', 'bad'], not_reviewed: ['Not looked at yet', 'warn'], not_checked: ['Not checked', 'warn'],
}
export const stepState: Record<string, [string, Mark, string]> = {
  pending: ['Waiting', 'wait', 'Its turn has not come yet.'], checking: ['Checking', 'wait', 'Looking whether it is here already.'], preparing: ['Getting ready', 'wait', 'Downloading or unpacking.'], running: ['Working', 'wait', 'It is being put back right now.'], verifying: ['Testing', 'wait', 'Looking whether it really works.'],
  done: ['Back', 'ok', 'It is there, and its check passed.'], differs: ['Back, a bit different', 'ok', 'It works, but not exactly like before. Its line says how.'], partly: ['Partly back', 'warn', 'Some of it is there. Its line says what is missing.'], needs_you: ['Needs you', 'warn', 'One step only you can do.'],
  waiting_item: ['Waits for another', 'wait', 'It starts by itself when the thing it needs is there.'], waiting_restart: ['Waits for a restart', 'wait', 'Windows has to restart first.'], failed: ['Didn’t work', 'bad', 'Nothing half-done was left behind.'], impossible: ['Can’t come back', 'bad', 'There is no way to do this on this PC.'],
  skipped: ['Skipped', 'off', 'You left it out.'], undone: ['Undone', 'off', 'It is as it was before.'], undo_stuck: ['Undo needs you', 'warn', 'Part of it could not be taken back.'],
}
export const category: Record<string, string> = { app: 'Apps', my_app: 'My apps', tool: 'Developer tools', project: 'Projects', folder: 'Folders', file: 'Files', browser: 'Browsers', driver: 'Drivers', windows: 'Windows', wsl: 'Linux in Windows', docker: 'Docker', fonts: 'Fonts', saves: 'Saved games', mail: 'Mail', keys: 'Keys', vault: 'Vault', settings: 'App settings', variables: 'Variables', leftover: 'Leftovers' }
export const fate: Record<string, string> = { erase: 'Gets erased', stay: 'Stays', unsure: 'Not sure' }
export const days = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
/** What a job is doing, from its measured progress. */
export const stages: Record<string, string> = { scan: 'Looking', copy: 'Copying', check: 'Reading back', verify: 'Reading back', read: 'Reading', write: 'Writing', wipe: 'Checking', health: 'Checking', look: 'Reading the backup' }
