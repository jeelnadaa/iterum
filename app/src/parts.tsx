// Pieces that several pages use.
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Field, Status, type Mark } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, fault, pickFolder } from './api'
import { bump, complain, doing, get, link, openDialog, sentence, set, toast, use, useAsk, useBusy } from './store'
import type { Fault, Job, Place } from './types'
import { help } from './help'
import { advice, ago, lasted, many, num, size, stages } from './words'

export const Crumb = ({ to, children }: { to: string; children: string }) => <button type="button" className="crumb" {...link(to)} data-tip={`Back to ${children}`}><Icon n="back" size={13} />{children}</button>

/** A problem in four parts: what, why, what it touches, what to do. The code stays for looking it up. */
export function Oops({ e, children, title }: { e: Fault | null | undefined; children?: ReactNode; title?: string }) {
  if (!e) return null
  // Nothing broke: a wrong password, or a wrong folder. One sentence is enough.
  const plain = e.code === 'PLAIN' || (e.code === 'AUTH_REQUIRED' && title)
  return (
    <div className="box oops" role="alert">
      <p className="line" style={{ alignItems: 'start', flexWrap: 'nowrap' }}><Icon n="bang" size={18} /><b>{title ?? sentence(e.message)}</b></p>
      {title && !plain && <p>{sentence(e.message)}</p>}
      {!plain && <p className="note">{advice[e.code] ?? advice.UNKNOWN} <code data-tip="The name of this problem. It stays the same in every language.">{e.code}</code></p>}
      {children && <div className="line">{children}</div>}
    </div>
  )
}
export const Wait = ({ children = 'One moment.' }: { children?: string }) => <p className="line spin wait" role="status"><Icon n="retry" size={18} />{children}</p>
export const Empty = ({ icon, title, children, actions }: { icon: IconName; title: string; children?: ReactNode; actions?: ReactNode }) => <div className="box empty"><Icon n={icon} size={34} /><p className="big">{title}</p>{children && <p>{children}</p>}{actions && <div className="line">{actions}</div>}</div>

/** A technical word. It opens its meaning. */
export function Term({ of, children }: { of: string; children: string }) {
  return <button type="button" className="term" data-tip={help[of]?.[1][0]} aria-description={help[of]?.[1][0]} onClick={() => openDialog('help:' + of)}>{children}</button>
}
export const Learn = ({ of, children = 'Learn more' }: { of: string; children?: string }) => <button type="button" className="link" onClick={() => openDialog('help:' + of)}>{children}</button>

export function RowOf({ icon, hot, title, sub, end, onClick, children, sel, gone, tip }: { icon: IconName; hot?: boolean; title: ReactNode; sub?: ReactNode; end?: ReactNode; onClick?: (e: React.MouseEvent) => void; children?: ReactNode; sel?: boolean; gone?: boolean; tip?: string }) {
  const inner = <><span className={`tile ${hot ? 'hot' : ''}`}><Icon n={icon} /></span><span><b>{title}</b>{sub && <small>{sub}</small>}{children}</span><span className="end">{end ?? (onClick && <Icon n="arrow" />)}</span></>
  const cls = `row ${sel ? 'sel' : ''} ${gone ? 'gone' : ''}`
  return onClick ? <button type="button" className={cls} data-tip={tip} onClick={(e) => { sound.press(); onClick(e) }}>{inner}</button> : <div className={cls}>{inner}</div>
}

// ---- progress --------------------------------------------------------------------------------

/** How far a job is, when that can be measured. */
export function part(j: Job | null): number | null {
  const p = j?.progress
  if (!p) return null
  if (p.total_bytes) return Math.min(1, p.bytes / p.total_bytes)
  if (p.total) return Math.min(1, p.done / p.total)
  return null
}
/** Time that is left. Nothing until there is enough to judge by. */
export function useLeft(j: Job | null) {
  const p = part(j), r = useRef<{ id: string; t: number; p: number }[]>([])
  if (!j || p === null || j.state !== 'running') { r.current = []; return null }
  const now = performance.now() / 1000, l = r.current
  if (l[0]?.id !== j.id) l.length = 0
  if (!l.length || now - l.at(-1)!.t > 2) l.push({ id: j.id, t: now, p })
  if (l.length > 30) l.shift()
  const a = l[0], dt = now - a.t, dp = p - a.p
  return dt > 12 && dp > 0.004 ? ((1 - p) * dt) / dp : null
}
export function Elapsed({ from }: { from: number }) {
  const [, tick] = useState(0)
  useEffect(() => { const i = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(i) }, [])
  return <>{lasted(Math.max(1, Date.now() / 1000 - from))}</>
}
export function Progress({ job }: { job: Job }) {
  const p = part(job), left = useLeft(job), g = job.progress ?? {}
  const facts: [string, string][] = []
  if (g.total_bytes) facts.push(['Copied', `${size(g.bytes)} of ${size(g.total_bytes)}`], ['Files', `${num(g.files)} of ${num(g.total_files)}`])
  else if (g.total && g.total > 5000) facts.push([stages[g.stage] ?? 'Done', `${size(g.done)} of ${size(g.total)}`])
  else if (g.total) facts.push([stages[g.stage] ?? 'Done', `${num(g.done)} of ${num(g.total)}`])
  if (g.stage === 'scan') facts.push(['Looked at', many(g.files, 'file')], ['Found', many(g.items, 'thing')])
  if (g.unchanged) facts.push(['Already there', many(g.unchanged, 'file')])
  return (
    <div className="body" style={{ gap: 14 }}>
      {p !== null ? <div className="track" role="progressbar" aria-label={job.name} aria-valuenow={Math.round(p * 100)} aria-valuemin={0} aria-valuemax={100}><i style={{ transform: `scaleX(${p})` }} /></div>
        : <p className="line spin"><Icon n="retry" size={18} /><b>{job.state === 'paused' ? 'Paused' : job.name}</b></p>}
      <div className="tally">{facts.map(([a, b]) => <div key={a}><strong style={{ fontSize: '1.7rem', whiteSpace: 'nowrap' }}>{b}</strong><span>{a}</span></div>)}
        <div><strong style={{ fontSize: '1.7rem', whiteSpace: 'nowrap' }}><Elapsed from={job.started} /></strong><span>{left !== null ? `so far. About ${lasted(left)} left` : 'so far'}</span></div></div>
      {(g.now || g.what) && <p className="note now"><code>{g.now || g.what}</code></p>}
      {g.problems > 0 && <Status k="warn">{many(g.problems, 'file')} could not be read so far</Status>}
    </div>
  )
}
export function JobButtons({ job, stop = 'Stop' }: { job: Job; stop?: string }) {
  if (job.ended) return null
  const paused = job.state === 'paused'
  return <><Btn icon={paused ? 'play' : 'pause'} onClick={() => void doing('job_pause', { off: paused })} tip={paused ? undefined : 'Finishes the file it is working on, then waits'}>{paused ? 'Go on' : 'Pause'}</Btn>
    <Btn kind="quiet" icon="stop" onClick={() => void doing('job_stop')} tip="Ends it cleanly. Nothing half-written stays.">{stop}</Btn></>
}
/** The finished or running job of one kind, if it is the latest one. */
export const useJob = (...kinds: string[]) => use((s) => (s.job && kinds.includes(s.job.kind) ? s.job : null))
export const live = (j: Job | null): j is Job & { ended: null } => !!j && !j.ended

// ---- choosing --------------------------------------------------------------------------------

export function FolderField({ label, value, set: put, note, bad, title }: { label: string; value: string; set: (v: string) => void; note?: string; bad?: string; title?: string }) {
  return (
    <div className="line folder" style={{ alignItems: 'end', flexWrap: 'nowrap' }}><div className="grow"><Field label={label} value={value} set={put} note={note} bad={bad} mono /></div>
      <Btn icon="folder" onClick={() => void pickFolder(title ?? label, value || undefined).then((p) => p && put(p))}>Choose</Btn></div>
  )
}
/** A passphrase that is typed twice, with what is still missing in words. */
export function useNewPass(min = 14) {
  const [a, setA] = useState(''), [b, setB] = useState('')
  const off: string | false = a.length < min ? `Type at least ${min} characters first` : a !== b ? 'Type the same thing twice' : false
  const fields = (word: string) => <><Field label={word} type="password" value={a} set={setA} bad={a.length > 0 && a.length < min ? `Too short. Use at least ${min} characters.` : undefined} />
    <Field label="Type it again" type="password" value={b} set={setB} bad={b.length > 0 && !a.startsWith(b) ? 'These two don’t match yet.' : undefined} /></>
  return { value: a, off, fields, clear: () => { setA(''); setB('') } }
}

const recoveryParts = (t: string) => t.split(/\n\s*\n|\n/).map((x) => x.trim()).filter(Boolean)
/** Opens a place: with the passphrase, the recovery key, or the parts of it. */
export function OpenPlace() {
  const o = use((s) => s.opening), p = o?.place
  const [way, setWay] = useState<'pass' | 'key' | 'parts'>('pass'), [text, setText] = useState(''), [secret, setSecret] = useState(''), [who, setWho] = useState(''), [remember, setRemember] = useState(false), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy()
  useEffect(() => { setText(''); setErr(null); setWay('pass'); setSecret(''); setWho(''); setRemember(!!p?.remembered) }, [p?.id]) // eslint-disable-line
  const open = () => wait(async () => {
    setErr(null)
    const how = way === 'pass' ? { passphrase: text } : way === 'key' ? { recovery: text } : { parts: recoveryParts(text) }
    try { await ask('place_open', { ...(p!.id ? { id: p!.id } : { at: p!.at, name: p!.name }), ...how, remember, ...(secret || p!.secret ? { secret: secret || p!.secret } : {}), ...(who.trim() ? { key_id: who.trim() } : {}) }); sound.done(); bed.ring(2); o!.done(true) } catch (e) { setErr(fault(e)); sound.wrong() }
  })
  // Settings from another PC don't say who somebody is there.
  const dav = p?.at.kind === 'dav', nameless = !!p?.needs_secret && ((p.at.kind === 's3' && !p.at.key_id) || (p.at.kind === 'dav' && !p.at.user))
  const short = nameless && !who.trim() ? (dav ? 'Type your name there first' : 'Type the access key first') : p?.needs_secret && !secret ? (dav ? 'Type the password of the storage first' : 'Type the secret key of the storage first') : !text ? 'Type it first' : false
  return (
    <Dialog open={!!p} close={() => o?.done(false)} title={`Open “${p?.name ?? ''}”`} foot={<><Btn kind="quiet" onClick={() => o?.done(false)}>Not now</Btn><Btn kind="main" icon="key" type="submit" off={busy ? 'It is being checked' : short} onClick={() => void open()}>{busy ? 'Checking' : 'Open'}</Btn></>}>
      <form className="body" style={{ gap: 14 }} onSubmit={(e) => { e.preventDefault(); if (!short && !busy) void open() }}>
        {nameless && <Field label={dav ? 'Your name there' : 'Access key of the storage'} value={who} set={setWho} mono />}
        {p?.needs_secret && <Field label={dav ? 'Password of the storage' : 'Secret key of the storage'} type="password" value={secret} set={setSecret} note="From the company that stores it. It is not the passphrase of your backup." />}
        {way === 'pass' ? <Field key="p" label="Passphrase" type="password" value={text} set={setText} auto />
          : way === 'key' ? <Field key="k" label="Recovery key" value={text} set={setText} auto mono note="From the sheet you printed. Spaces and small letters don’t matter." />
          : <div className="field"><label htmlFor="parts">Parts of the recovery key, one in each line</label><textarea id="parts" value={text} onChange={(e) => setText(e.target.value)} /></div>}
        <Oops e={err} title={err?.code === 'AUTH_REQUIRED' ? (way === 'pass' ? 'That isn’t the passphrase of this place.' : 'That doesn’t open this place.') : undefined} />
        <Check on={remember} set={setRemember} label="Let Windows keep the key, so I’m not asked on this PC" />
        <div className="line">{way !== 'pass' && <button type="button" className="link" onClick={() => { setWay('pass'); setText('') }}>I know the passphrase</button>}{way !== 'key' && <button type="button" className="link" onClick={() => { setWay('key'); setText('') }}>Use the recovery key</button>}{way !== 'parts' && <button type="button" className="link" onClick={() => { setWay('parts'); setText('') }}>We have parts of the key</button>}</div>
        <input type="submit" hidden />
      </form>
    </Dialog>
  )
}

/** The vault password, for things that need it. */
export function Unlock() {
  const u = use((s) => s.unlocking), hello = use((s) => s.e.vault.hello), [text, setText] = useState(''), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy()
  useEffect(() => { setText(''); setErr(null) }, [u])
  const run = (cmd: string, args: object) => wait(async () => { setErr(null); try { await ask(cmd, args); sound.done(); u!.done(true) } catch (e) { setErr(fault(e)); sound.wrong() } })
  const go = () => void run(u!.prove ? 'vault_prove' : 'vault_unlock', { password: text })
  return (
    <Dialog open={!!u} close={() => u?.done(false)} title={u?.prove ? 'Is it still you?' : 'Open the vault first.'} foot={<><Btn kind="quiet" onClick={() => u!.done(false)}>Not now</Btn>{hello && !u?.prove && <Btn icon="hand" onClick={() => void run('vault_unlock_hello', {})}>Windows Hello</Btn>}<Btn kind="main" icon="key" off={busy ? 'It is being checked' : !text && 'Type it first'} onClick={go}>{busy ? 'Checking' : 'Open'}</Btn></>}>
      <form className="body" style={{ gap: 14 }} onSubmit={(e) => { e.preventDefault(); if (text && !busy) go() }}><Field label="Vault password" type="password" value={text} set={setText} auto />
        <Oops e={err} title={err?.code === 'AUTH_REQUIRED' ? 'That isn’t the vault password.' : undefined} /><p className="note">The vault keeps your recovery key, so one key opens everything.</p><input type="submit" hidden /></form>
    </Dialog>
  )
}

export function Ask() {
  const q = use((s) => s.question)
  return (
    <Dialog open={!!q} close={() => q?.answer(false)} title={q?.title ?? ''} foot={<><Btn kind="quiet" onClick={() => q!.answer(false)} autoFocus={q?.bad}>{q?.no ?? 'Cancel'}</Btn><Btn kind={q?.bad ? 'bad' : 'main'} autoFocus={!q?.bad} onClick={() => q!.answer(true)}>{q?.yes ?? 'Yes'}</Btn></>}>
      {q?.text && <div>{q.text}</div>}
      {q?.list && <ul className="ticks lots">{q.list.slice(0, 60).map((x) => <li key={x}><Icon n="right" size={9} /><span>{x}</span></li>)}{q.list.length > 60 && <li>and {num(q.list.length - 60)} more</li>}</ul>}
    </Dialog>
  )
}

// ---- places ----------------------------------------------------------------------------------

export const usePlaces = () => useAsk<Place[]>('places')
export function placeMark(p: Place): [Mark, string, string] {
  if (!p.connected) return ['off', 'Not connected', online(p) ? 'It can’t be reached right now.' : 'Plug the drive in, and Iterum sees it.']
  if (p.last_verified && p.last_verified >= (p.last_backup ?? 0)) return ['ok', 'Read back', `Everything new in it was read back and matched, ${ago(p.last_verified)}.`]
  if (p.newest) return ['warn', 'Not read back', 'The newest backup here was not read back yet.']
  return ['wait', 'Empty', 'No backup in it yet.']
}
/** Reached over the internet, with a name and a secret. */
export const online = (p: { at: Place['at'] }) => p.at.kind === 's3' || p.at.kind === 'dav'
/** Where it is, in words that say something for every kind. */
export const placeAt = (p: Place) => p.path || (p.at.kind === 's3' ? `${p.at.bucket}${p.at.prefix && `/${p.at.prefix}`} at ${p.at.endpoint.replace(/^https?:\/\//, '') || 'Amazon S3'}` : p.at.kind === 'dav' ? p.at.url.replace(/^https?:\/\//, '') : p.at.path)
export const placeIcon = (p: Place): IconName => (online(p) ? 'cloud' : p.at.kind === 'file' ? 'file' : p.drive?.kind === 'removable' ? 'usb' : p.drive?.kind === 'network' ? 'globe' : 'disk')

export const copy = (text: string, said = 'Copied.') => void navigator.clipboard.writeText(text).then(() => toast(said), complain)
/** Prints a page that exists only in memory. */
export function print(html: string) {
  const f = document.createElement('iframe')
  f.className = 'printer'
  f.title = 'Print'
  f.srcdoc = html
  f.onload = () => { const w = f.contentWindow!; w.onafterprint = () => setTimeout(() => f.remove(), 200); w.focus(); w.print() }
  document.body.append(f)
}
export const escape = (s: string) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!)
export const Good = ({ children }: { children: ReactNode }) => <p className="line" style={{ alignItems: 'start', flexWrap: 'nowrap' }}><Icon n="check" size={16} /><span>{children}</span></p>
export { bump, get, set }
