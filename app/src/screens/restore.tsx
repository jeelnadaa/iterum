import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Field, Fold, Num, Page, Pick, Plate, Seg, Select, Status, type Mark } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, fault, pickFile, pickFolder, shell, work } from '../api'
import { Crumb, Empty, Good, JobButtons, Oops, Progress, RowOf, Term, Wait, live, part, useJob, useLeft, usePlaces } from '../parts'
import { act, bump, change, confirm, doing, get, go, link, openDialog, opened, params, set as put, to, toast, use, useAsk, useBusy, useParams, useSettings, useSteps } from '../store'
import type { Clash, Fault, Item, Place, Plan, Request, RunRow, Step, Summary, Task } from '../types'
import { advice, ago, base, category, clock, day, kindIcon, lasted, list, many, num, size, stepState, when } from '../words'
import { Closed, useBackups } from './backups'
import { NewPlace } from './place'
import { FolderIn, PolicyTree, always, merged } from './places'
import { Review, useFound } from './review'
import { taskIcon } from './home'

// ---- what is being decided. It outlives the single pages. --------------------------------------

export interface About {
  place: string; snapshot: string; name: string; time: number; computer: string; user: string; windows: string; stats: any; items: Item[]; locations: { location: string; name: string; original: string; files: number; bytes: number }[]
  comparison: { overall: string; parts: { part: string; result: string; was: string; now: string; effect: string; items: string[] }[] }; present: Record<string, { version: string }>; installers: Record<string, [string, any]>; vault: boolean; settings: boolean; same_pc: boolean
}
interface Draft { about: About | null; q: Request | null; own: 'yes' | 'no' | ''; vault: 'done' | 'later' | ''; loading: boolean; err: Fault | null }
let draft: Draft = { about: null, q: null, own: '', vault: '', loading: false, err: null }
const heard = new Set<() => void>()
const say = (p: Partial<Draft>) => { draft = { ...draft, ...p }; heard.forEach((f) => f()) }
const useDraft = () => useSyncExternalStore((f) => { heard.add(f); return () => heard.delete(f) }, () => draft)
const tell = (w: Partial<Request>) => say({ q: { ...draft.q!, ...w } })
const fresh = (): Request => ({ mode: 'smart', items: null, destinations: {}, template: always(get().e.settings), conflict: null, files: {}, versions: {}, sources: {}, saved_installers: [], trusted: [], anyway: {}, essential: {}, without_variables: [], restore_point: true })

/** Reads the backup and compares it with this PC. The choices from last time come back. */
async function load(place: string, snapshot: string, from: { template?: string; profile?: string }) {
  if (draft.loading) return
  say({ about: null, q: null, own: '', vault: '', loading: true, err: null })
  try {
    if (!place.startsWith('setup:')) {
      const p = (await ask<Place[]>('places')).find((x) => x.id === place)
      if (!p) throw { code: 'NEVER_SEEN', message: 'Iterum doesn’t know this place any more' }
      if (!(await opened(p))) throw { code: 'AUTH_REQUIRED', message: 'the backup is still locked' }
    }
    const r = await work<{ asked: Request | null }>('restore_look', { place, snapshot }), about = await ask<About>('restore_about'), s = get().e.settings
    const profile = s.profiles.find((p) => p.id === from.profile), t = s.templates.find((x) => x.id === from.template)
    let q: Request = { ...fresh(), ...(profile?.request ?? r.asked ?? {}) }
    // A profile can name things this backup does not have.
    if (q.items) { const have = new Set(about.items.map((i) => i.id)); q = { ...q, items: q.items.filter((i) => have.has(i)) } }
    if (t || !q.template?.id) q = { ...q, template: merged(s, t) }
    say({ about, q, loading: false, own: about.settings ? ((localStorage.getItem('iterum.own.' + snapshot) as Draft['own']) ?? '') : 'no' })
  } catch (e) { say({ loading: false, err: e === null ? { code: 'UNKNOWN', message: 'it was stopped' } : fault(e) }) }
}

const steps: [string, string][] = [['choose', 'Choose'], ['place', 'Place'], ['check', 'Check'], ['review', 'Review'], ['run', 'Restore']]
const Stepper = ({ at }: { at: string }) => { const i = steps.findIndex((s) => s[0] === at); return <ol className="stepper" aria-label="Steps">{steps.map(([v, t], k) => <li key={v} className={k === i ? 'on' : k < i ? 'past' : ''} aria-current={k === i ? 'step' : undefined}>{k < i && at !== 'run' ? <button type="button" {...link('restore/wizard/' + v)}><i />{t}</button> : <span><i />{t}</span>}</li>)}</ol> }
const Foot = ({ back, to: next, label = 'Next', off }: { back?: string; to: string; label?: string; off?: string | false }) => <>{back && <Btn kind="quiet" icon="back" {...link('restore/wizard/' + back)}>Back</Btn>}<span className="gap" /><Btn kind="main" after="arrow" off={off} {...link('restore/wizard/' + next)}>{label}</Btn></>

/** Asks the engine what would happen with the choices so far. Nothing is changed by asking. */
function usePlan() {
  const { q } = useDraft(), a = useAsk<Plan>(q ? 'plan' : null, { request: q })
  return { ...a, p: a.v, fresh: !a.wait }
}

// ---- Start -----------------------------------------------------------------------------------

function Start() {
  const a = useBackups(), l = a.l.filter((b) => !b.trashed), b = l.findLast((x) => x.files > 0), p = useParams(), e = use((s) => s.e), up = use((s) => s.update), [add, setAdd] = useState(false), sure = useRef(false)
  const more = Object.fromEntries(['template', 'profile'].flatMap((k) => (p.get(k) ? [[k, p.get(k)!]] : [])))
  // A newer Iterum may read more and repair more, so it is looked for before a restore.
  useEffect(() => { if (!sure.current && e.settings.updates.mode !== 'off') { sure.current = true; void shell('update_check', { fetch: false }).catch(() => {}) } }, []) // eslint-disable-line
  const newer = up && up.state !== 'none' && up.version
  return (
    <Page title="Bring it back." scene={['hand', { pose: 'open', gesture: 'wave' }]} lead="Five steps. You see every change before it happens, and you can undo it afterwards.">
      {newer && <div className="box"><b>Iterum {up.version} is out.</b><p className="note">Update before a restore, if you can. It may know more about your apps.</p><div className="line"><Btn small icon="update" onClick={() => openDialog('update')}>Look at it</Btn></div></div>}
      {e.interrupted.map((run) => <RowOf key={run} icon="retry" hot title="A restore was interrupted" sub="It goes on from where it stopped. Nothing is done twice." onClick={(x) => go(to('restore/results', { run }), x)} />)}
      {b ? <button type="button" className="pick-card" onClick={(x) => { sound.press(); go(to('restore/wizard/choose', { place: b.place, snapshot: b.id, ...more }), x) }}><Icon n="restore" size={30} /><span><b>Restore from {b.name ? `“${b.name}”` : day(b.time)}</b><small>Your newest backup, {ago(b.time)}, on {b.place_name}. {size(b.bytes)}{b.computer && `, from ${b.computer}`}{b.damaged.length ? '. Part of it is damaged' : b.verified ? ', read back and checked' : ''}.</small></span></button>
        : a.v ? <Status k="wait">{a.v.closed.length ? 'Your backups are locked. Open their place first.' : 'Iterum doesn’t know a backup yet. Connect the drive it is on.'}</Status> : a.err ? <Oops e={a.err} /> : <Wait />}
      <Closed a={a} />
      <div className="rows">
        {l.length > 1 && <RowOf icon="clock" title="An earlier backup" sub={`${l.length} are here, from ${day(l[0].time)} on`} onClick={(x) => go('backups', x)} />}
        <RowOf icon="file" title="Open another backup" sub="A folder, a USB drive, the network or online storage" onClick={() => setAdd(true)} />
        <RowOf icon="open" title="Open one file" sub="A backup in a single .iterum file" onClick={() => void pickFile('A backup in one file', [{ name: 'Iterum backup', extensions: ['iterum'] }]).then((x) => { if (x) put({ dropped: [x], dialog: 'openfile' }) })} />
        <RowOf icon="star" title="Restore profiles" sub="Saved choices, such as “Work laptop”" onClick={(x) => go('restore/profiles', x)} />
        <RowOf icon="hand" title="A setup from a friend" sub="A list of apps and tools, without files" onClick={() => void pickFile('A setup from somebody else', [{ name: 'Iterum setup', extensions: ['yaml', 'yml'] }]).then((path) => { if (path) void act(() => ask('share_open', { path }), (r) => go(to('restore/wizard/choose', { place: r.place, snapshot: r.snapshot }))) })} />
        <RowOf icon="usb" title="There is no backup" sub="Rescue files and lists from an old drive or Windows.old" onClick={(x) => go('restore/rescue', x)} />
      </div>
      <NewPlace find open={add} close={(x) => { setAdd(false); if (x) a.again() }} />
    </Page>
  )
}

// ---- 1. Choose -------------------------------------------------------------------------------

const order = ['driver', 'browser', 'mail', 'keys', 'app', 'my_app', 'tool', 'project', 'folder', 'file', 'saves', 'wsl', 'docker', 'fonts', 'windows', 'settings', 'variables']
const chosen = (q: Request, items: Item[]) => new Set(q.items ?? items.filter((i) => (i.selected || (i.kind === 'keys' && i.group === 'only')) && !i.facts?.remember).map((i) => i.id))

function Choose() {
  const d = useDraft(), p = useParams(), job = useJob('look'), place = p.get('place') ?? d.about?.place ?? '', snapshot = p.get('snapshot') ?? d.about?.snapshot ?? '', [open, setOpen] = useState(''), [q, setQ] = useState(''), [vault, setVault] = useState(false), [own, setOwn] = useState(false)
  useEffect(() => { const x = params(); if (place && (d.about?.place !== place || d.about?.snapshot !== snapshot || x.get('profile') || x.get('template')) && !d.loading) void load(place, snapshot, { template: x.get('template') ?? '', profile: x.get('profile') ?? '' }) }, [place, snapshot]) // eslint-disable-line
  const a = d.about, on = useMemo(() => (a && d.q ? chosen(d.q, a.items) : new Set<string>()), [a, d.q])
  if (!place && !d.err && !live(job)) return <Need />
  if (!a || !d.q) return (
    <Page title={d.err ? 'It won’t open.' : 'Reading the backup.'} kicker={<Stepper at="choose" />} scene={['hand', { pose: d.err ? 'down' : 'open', gesture: d.err ? 'nod' : 'tap' }]} lead={d.err ? undefined : 'Iterum looks at what is in it and what this PC has already.'} foot={live(job) ? <JobButtons job={job} /> : <Btn kind="quiet" icon="back" {...link('restore')}>Back</Btn>}>
      {d.err ? <Oops e={d.err}><Btn small icon="retry" onClick={() => void load(place, snapshot, {})}>Try again</Btn></Oops> : live(job) ? <Progress job={job} /> : <Wait />}
    </Page>)
  const able = a.items.filter((i) => i.group !== 'junk'), kinds = [...new Set(able.map((i) => i.kind))].sort((x, y) => (order.indexOf(x) + 99) % 99 - (order.indexOf(y) + 99) % 99)
  const pick = (ids: string[], v: boolean) => { const n = new Set(on); for (const i of ids) if (v) n.add(i); else n.delete(i); tell({ items: [...n] }) }
  const text = q.trim().toLowerCase(), hit = (i: Item) => !text || `${i.name} ${i.detail} ${i.location}`.toLowerCase().includes(text)
  const year = Date.now() / 1000 - 365 * 86400, idle = able.filter((i) => on.has(i.id) && i.kind === 'app' && i.last_used && i.last_used < year), bytes = able.filter((i) => on.has(i.id)).reduce((n, i) => n + i.bytes, 0)
  const row = (i: Item) => <div className={`row pickable ${on.has(i.id) ? '' : 'gone'}`} key={i.id}><Check hide on={on.has(i.id)} set={(v) => pick([i.id], v)} label={i.name} /><span className="tile"><Icon n={kindIcon[i.kind] ?? 'file'} /></span><span><b>{i.name}</b> {i.version && <span className="note">{i.version}</span>}<small>{a.present[i.id] ? `Here already${a.present[i.id].version ? `, ${a.present[i.id].version}` : ''}` : !i.selected ? 'Only its name is in this backup' : i.detail || i.why[0]}</small></span><span className="end">{['app', 'tool', 'my_app'].includes(i.kind) && i.version && on.has(i.id) && <Select hide label={`Version of ${i.name}`} value={d.q!.versions[i.id] ?? i.policy} set={(v) => tell({ versions: { ...d.q!.versions, [i.id]: v as Item['policy'] } })} options={[['exact', `Exactly ${i.version}`], ['same_line', 'Same line'], ['latest', 'Newest']]} />}<span className="num note">{i.bytes ? size(i.bytes) : ''}</span></span></div>
  return (
    <Page title="What do you want back?" kicker={<Stepper at="choose" />} scene={['hand', { pose: 'one', gesture: 'nod' }]} side={<Plate label="Chosen"><p className="big">{size(bytes)}</p><p className="note">{many(on.size, 'thing')} from {a.name ? `“${a.name}”` : when(a.time)}{a.computer && `, ${a.computer}`}</p></Plate>}
      foot={<Foot to="place" off={!on.size && !a.vault ? 'Choose at least one thing' : !d.own && 'Answer the question about Iterum’s own settings first'} />}>
      {a.settings && <div className="box"><b>Import previous Iterum settings?</b><p className="note">Your backup contains settings from a previous installation of Iterum. Would you like to restore those settings? This is separate from restoring Windows.</p>
        {d.own === 'yes' ? <Good>Your previous settings are in use. Schedules are paused until you look at them.</Good> : <div className="line"><Btn kind="main" onClick={() => setOwn(true)}>Yes, import previous settings</Btn><Btn pressed={d.own === 'no'} onClick={() => { localStorage.setItem('iterum.own.' + a.snapshot, 'no'); say({ own: 'no' }) }}>No, use current settings</Btn></div>}</div>}
      {a.vault && <RowOf icon="vault" hot={d.vault !== 'done'} title="Your vault" sub={d.vault === 'done' ? 'It’s open, with everything in it.' : 'Passwords, codes and notes from the old PC. It opens with its own password.'} end={d.vault === 'done' ? <Status k="ok">Back</Status> : <Btn small icon="key" onClick={() => setVault(true)}>Bring it back now</Btn>} />}
      <div className="filters"><div className="field"><input type="search" value={q} onChange={(x) => setQ(x.target.value)} placeholder="Find something in it" aria-label="Find something in this backup" /></div><Check on={on.size >= able.length} mixed={on.size > 0 && on.size < able.length} set={(v) => tell({ items: v ? able.map((i) => i.id) : [] })} label="Everything" /><Btn small kind="quiet" onClick={() => tell({ items: null })}>As it was chosen for the backup</Btn></div>
      {idle.length > 0 && !text && <Fold title={`A fresh start: ${many(idle.length, 'app')} you may not need`}><p className="note">Iterum found no recent use of these. They stay in the backup, so leaving them out loses nothing.</p><div className="rows">{idle.map(row)}</div><Btn small onClick={() => pick(idle.map((i) => i.id), false)}>Leave all of them out</Btn></Fold>}
      <div className="rows">{kinds.map((k) => {
        const all = able.filter((i) => i.kind === k), l = all.filter(hit), n = all.filter((i) => on.has(i.id)).length, show = open === k || (!!text && l.length > 0)
        if (text && !l.length) return null
        return <div key={k}><div className={`row pickable ${n ? '' : 'gone'}`}><Check hide on={n === all.length} mixed={n > 0 && n < all.length} set={(v) => pick(all.map((i) => i.id), v)} label={category[k] ?? k} /><span className="tile"><Icon n={kindIcon[k] ?? 'file'} /></span><button type="button" className="plain" aria-expanded={show} onClick={() => setOpen(open === k ? '' : k)}><b>{category[k] ?? k}</b><small>{list([...new Set(all.map((i) => i.name))], 4)}</small></button><span className="end"><span className="num note">{n} of {all.length}{all.some((i) => i.bytes) && `, ${size(all.reduce((s, i) => s + i.bytes, 0))}`}</span><Icon n="down" className={show ? 'flip' : ''} /></span></div>
          {show && <div className="rows" style={{ paddingLeft: 24 }}>{l.slice(0, 400).map(row)}{l.length > 400 && <p className="more note">and {num(l.length - 400)} more. Search to find them.</p>}</div>}</div>
      })}</div>
      <VaultBack open={vault} close={() => setVault(false)} a={a} />
      <OwnSettings open={own} source={{ place: a.place, snapshot: a.snapshot }} close={(took) => { setOwn(false); if (took) localStorage.setItem('iterum.own.' + a.snapshot, 'yes'); if (took) say({ own: 'yes', q: { ...draft.q!, template: merged(get().e.settings, get().e.settings.templates.find((t) => t.id === draft.q!.template.id)) } }) }} />
    </Page>
  )
}

function VaultBack({ open, close, a }: { open: boolean; close: () => void; a: About }) {
  const [text, setText] = useState(''), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy(), there = use((s) => s.e.vault.exists)
  useEffect(() => { setText(''); setErr(null) }, [open])
  const go = () => wait(async () => { setErr(null); try { const r = await ask<{ both: number }>('backup_vault', { place: a.place, snapshot: a.snapshot, password: text }); sound.done(); bed.ring(2); say({ vault: 'done' }); bump(); close(); toast(r.both ? `The vault is back. ${many(r.both, 'entry was', 'entries were')} changed on both PCs, so both versions are kept.` : 'The vault is back.') } catch (e) { setErr(fault(e)); sound.wrong() } })
  return <Dialog open={open} close={close} title="Open the old vault." foot={<><Btn kind="quiet" onClick={close}>Later</Btn><Btn kind="main" icon="key" off={busy ? 'It is being checked' : !text && 'Type its password first'} onClick={() => void go()}>{busy ? 'Checking' : 'Bring it back'}</Btn></>}>
    <form className="body" style={{ gap: 14 }} onSubmit={(e) => { e.preventDefault(); if (text && !busy) void go() }}><Field label="Vault password, or the recovery key" type="password" value={text} set={setText} auto /><Oops e={err} title={err?.code === 'AUTH_REQUIRED' ? 'That doesn’t open it.' : undefined} />{there && <p className="note">This PC has a vault already. Both are put together, and nothing in either is lost.</p>}<input type="submit" hidden /></form></Dialog>
}

interface Offer { made_with: string; groups: { id: string; title: string; same: boolean; note: string; broken: boolean; theirs: any; here: any }[]; unknown: string[] }
/** The question about Iterum’s own settings, with one line for each group. */
export function OwnSettings({ open, close, source }: { open: boolean; close: (took: boolean) => void; source: { path: string } | { place: string; snapshot: string } }) {
  const file = 'path' in source, o = useAsk<Offer>(open ? (file ? 'own_offer' : 'backup_settings') : null, source), [off, setOff] = useState<string[]>([]), l = o.v?.groups.filter((g) => !g.same) ?? []
  const take = () => void act(async () => { await ask(file ? 'own_take' : 'backup_settings_take', { ...source, groups: l.filter((g) => !g.broken && !off.includes(g.id)).map((g) => g.id) }); return true }).then((ok) => { if (ok) { toast('Your previous settings are in use.', { undo: () => void doing('own_undo', {}, 'Back to the settings from before.') }); close(true) } })
  return <Dialog open={open} close={() => close(false)} title="Import previous Iterum settings?" foot={<><Btn onClick={() => close(false)}>No, use current settings</Btn><Btn kind="main" off={!o.v ? 'One moment' : !l.length && 'They are the same as here'} onClick={take}>Yes, import previous settings</Btn></>}>
    {!file && <p>Your backup contains settings from a previous installation of Iterum. Would you like to restore those settings?</p>}<Oops e={o.err} />{!o.v && !o.err && <Wait />}
    {o.v && !l.length && <p>They are exactly like the ones here.</p>}
    <div>{l.map((g) => <div key={g.id} style={{ paddingBottom: 8 }}><Check on={!g.broken && !off.includes(g.id)} set={(v) => !g.broken && setOff(v ? off.filter((x) => x !== g.id) : [...off, g.id])} label={g.title} />{g.note && <p className="note">{g.note}</p>}</div>)}</div>
    {!!o.v?.unknown.length && <p className="note">Not understood, so left out: {o.v.unknown.join(', ')}. It comes from another version of Iterum.</p>}<p className="note">You can take this back in Settings, Iterum itself.</p></Dialog>
}

const Need = () => <Page title="Choose a backup first." kicker={<Crumb to="restore">Restore</Crumb>} scene={['hand', { pose: 'open', gesture: 'nod' }]} foot={<Btn kind="main" {...link('restore')}>Choose one</Btn>} />

// ---- 2. Place --------------------------------------------------------------------------------

function PlaceStep() {
  const d = useDraft(), s = useSettings(), { p, err } = usePlan(), q = d.q!, open = p?.questions.filter((x) => x.kind === 'place') ?? [], clash = p?.questions.filter((x) => x.kind === 'conflict') ?? [], [other, setOther] = useState<Record<string, string>>({}), [own, setOwn] = useState(false)
  const goes = (id: string, path: string) => tell({ destinations: { ...q.destinations, [id]: path } }), names = s.templates.filter((t) => t.name), families = [...new Set(d.about!.items.filter((i) => i.kind === 'tool' && i.family).map((i) => i.family))]
  const custom = Object.keys(q.destinations)
  return (
    <Page title="Where should it go?" kicker={<Stepper at="place" />} scene={['hand', { pose: 'two', gesture: 'nod' }]} foot={<Foot back="choose" to="check" off={!p ? 'One moment' : open.length > 0 ? `${open.length === 1 ? 'One place is' : `${open.length} places are`} still open` : clash.length > 0 && 'Say what happens to files that are here already'} />}>
      <Oops e={err} />{!p && !err && <Wait>Working out where things go.</Wait>}
      {open.map((x) => <div className="box" key={x.about}><Status k="warn">Your decision</Status><b>{x.name}</b><p>{x.text}</p>
        <div className="line">{x.options.map((o) => <Btn small key={o.path} onClick={() => goes(x.about, o.path)} tip={o.why}>{o.path}</Btn>)}<Btn small icon="folder" onClick={() => void pickFolder(`Where should ${x.name} go?`).then((v) => { if (v) goes(x.about, v) })}>Another folder</Btn></div>{x.options.length > 0 && <p className="note">{x.options.map((o) => `${o.path}: ${o.why}`).join('. ')}.</p>}</div>)}
      {(clash.length > 0 || q.conflict) && <div className="box"><b>Files that are here already, but different</b><Seg label="Files that are here already" value={q.conflict ?? ''} set={(v) => tell({ conflict: (v || null) as Request['conflict'] })} options={[['keep', 'Keep mine'], ['replace', 'Take the backup’s'], ['both', 'Keep both'], ['', 'Ask me']]} /><p className="note">Files that are the same are never touched. A file that is newer here is never replaced by this choice, and what is replaced can be brought back.</p>
        {clash.map((x) => <Clashes key={x.about} x={x} each={q.files[x.about]?.each ?? {}} all={q.files[x.about]?.all ?? null} set={(v) => tell({ files: { ...q.files, [x.about]: { each: {}, without: [], ...q.files[x.about], ...v } } })} />)}</div>}
      <Seg label="How much to ask" value={q.mode} set={(mode) => tell({ mode })} options={[['automatic', 'Fully automatic'], ['smart', 'Ask when unclear'], ['manual', 'Ask about everything']]} />
      {p && <section><p className="group">Places <small>Matched by what drives are, not only by their letter</small></p><div className="rows">{p.places.filter((x) => x.now).map((x) => <div className="row" key={x.id} style={{ alignItems: 'start' }}><span className="tile"><Icon n="folder" /></span><span><b>{x.name}</b><small><code>{x.was}</code>{x.was !== x.now && <> <Icon n="arrow" size={11} /> <code>{x.now}</code></>}</small><small>{x.how}{x.inherited && `, from ${x.inherited}`}</small>
        {other[x.id] !== undefined && <span className="line" style={{ flexWrap: 'nowrap', paddingTop: 8 }}><FolderIn label={`Folder for ${x.name}`} value={other[x.id]} set={(v) => { goes(x.id, v); const { [x.id]: _, ...r } = other; setOther(r) }} /></span>}</span><span className="end">{custom.includes(x.id) ? <Btn small kind="quiet" icon="undo" onClick={() => { const { [x.id]: _, ...r } = q.destinations; tell({ destinations: r }) }}>Undo</Btn> : x.sure === 'high' ? <Status k="ok">Known</Status> : <Status k="wait" tip="This is the likely one. Have a look.">Likely</Status>}<Btn small onClick={() => setOther({ ...other, [x.id]: x.now })}>Change</Btn></span></div>)}</div></section>}
      <Fold title={`Rules for kinds of things${q.template.name ? `: ${q.template.name}` : ''}`} open={own}><div className="line">{names.length > 0 && <Select label="Template" value={q.template.name ? q.template.id : ''} set={(id) => { setOwn(true); tell({ template: merged(s, names.find((t) => t.id === id)) }) }} options={[['', 'What always counts'], ...names.map((t): [string, string] => [t.id, t.name])]} />}</div>
        <PolicyTree policies={q.template.policies} set={(policies) => tell({ template: { ...q.template, policies } })} families={families} /></Fold>
    </Page>
  )
}
type Conflict = 'keep' | 'replace' | 'both'
function Clashes({ x, each, all, set }: { x: { name: string; text: string; count: number; files: Clash[] }; each: Record<string, Conflict>; all: Conflict | null; set: (v: { each?: Record<string, Conflict>; all?: Conflict | null }) => void }) {
  const [l] = useState(x.files), opts: [Conflict, string][] = [['keep', 'Mine'], ['replace', 'Backup'], ['both', 'Both']]
  return <Fold title={`${x.name}: ${x.text}`}><div className="line"><Seg label={`All files in ${x.name}`} value={all ?? ('' as Conflict)} set={(v) => set({ all: v })} options={opts} /></div><div className="rows lots">{l.map((f) => <div className="row" key={f.path}><span /><span><b>{base(f.path)}</b><small>{f.path}</small><small>Here: {size(f.here_size)}, {when(f.here_time)}{f.here_is_newer && ' (newer)'}. Backup: {size(f.saved_size)}, {when(f.saved_time)}</small></span><Seg label={`What to do with ${f.path}`} value={each[f.path] ?? ('' as Conflict)} set={(v) => set({ each: { ...each, [f.path]: v } })} options={opts} /></div>)}</div>{x.count > l.length && <p className="note">Only the first {l.length} of {num(x.count)} are listed.</p>}</Fold>
}

// ---- 3. Check --------------------------------------------------------------------------------

const match: Record<string, [Mark, string]> = { same: ['ok', 'Same'], similar: ['ok', 'Similar'], different: ['warn', 'Different'], missing: ['off', 'Missing'], new: ['ok', 'New'], unknown: ['wait', 'Not certain'] }
const overall: Record<string, string> = { same: 'The same PC.', changed: 'The same PC, a bit changed.', different: 'Not the same PC.', uncertain: 'Hard to say.' }
function CheckStep() {
  const d = useDraft(), { p, err } = usePlan(), q = d.q!, a = d.about!, c = a.comparison, items = new Map(a.items.map((i) => [i.id, i])), ask_ = p?.questions.filter((x) => x.kind === 'hardware' || x.kind === 'installer') ?? [], decided = Object.keys(q.anyway).filter((i) => items.has(i)), n = (r: string[]) => c.parts.filter((x) => r.includes(x.result)).length
  const drop = (id: string) => { const { [id]: _, ...r } = q.anyway; tell({ anyway: r }) }, short = p?.space.filter((s) => !s.enough) ?? []
  return (
    <Page title={overall[c.overall] ?? 'Have a look.'} kicker={<Stepper at="check" />} scene={['hand', { pose: 'three', gesture: 'nod' }]} lead={`${many(n(['same', 'similar']), 'part is', 'parts are')} the same, ${n(['different'])} different and ${n(['missing'])} missing.${ask_.length ? ' That changes a few things.' : ''}`} foot={<Foot back="place" to="review" off={!p ? 'One moment' : ask_.length > 0 ? `${ask_.length === 1 ? 'One question is' : `${ask_.length} questions are`} still open` : short.length > 0 && `${list(short.map((s) => s.drive))} is too full`} />}>
      <Oops e={err} />{!p && !err && <Wait />}
      {ask_.map((x) => <div className="box" key={x.kind + x.about}><Status k="warn">{x.kind === 'installer' ? 'Do you trust it?' : 'May not work here'}</Status><b>{x.name}</b><p>{x.text}</p><div className="line">{x.kind === 'installer' ? <><Btn small icon="shield" onClick={() => tell({ trusted: [...q.trusted, x.about] })}>I trust it, use it</Btn><Btn small onClick={() => { const i = a.items.find((y) => y.name === x.name); if (i) tell({ items: [...chosen(q, a.items)].filter((y) => y !== i.id) }) }}>Leave it out</Btn></>
        : <><Btn small onClick={() => tell({ anyway: { ...q.anyway, [x.about]: true } })}>Install anyway</Btn>{items.get(x.about)?.source.kind && <Btn small onClick={() => tell({ anyway: { ...q.anyway, [x.about]: true }, versions: { ...q.versions, [x.about]: 'latest' } })}>Use the newest version</Btn>}<Btn small onClick={() => tell({ anyway: { ...q.anyway, [x.about]: false } })}>Leave it out</Btn></>}</div></div>)}
      {short.map((s) => <Status key={s.drive} k="bad">{s.drive} has {size(s.free)} free, but this needs {size(s.peak)} while it runs. Send something to another drive, or leave something out.</Status>)}
      <div className="rows">{c.parts.map((x) => <div className="row" key={x.part + x.was + x.now} style={{ alignItems: 'start' }}><span style={{ width: 104 }}><Status k={match[x.result]?.[0] ?? 'wait'}>{match[x.result]?.[1] ?? x.result}</Status></span><span><b>{x.part}</b><small>{x.was}{x.now && x.now !== x.was && <>{x.was && ' → '}<b>{x.now}</b></>}</small><small>{x.effect}</small>{x.items.length > 0 && <small>Affects: {list(x.items.map((i) => items.get(i)?.name ?? i), 5)}</small>}</span><span /></div>)}</div>
      {decided.length > 0 && <Fold title={`${many(decided.length, 'decision')} by you`} open><div className="rows">{decided.map((i) => <div className="row" key={i}><span /><span><b>{items.get(i)?.name}</b><small>{q.anyway[i] ? 'Installed anyway' : 'Left out'}</small></span><Btn small kind="quiet" icon="undo" onClick={() => drop(i)}>Undo</Btn></div>)}</div></Fold>}
      {!!p?.drivers.length && <Fold title={`Drivers: ${p.drivers.filter((x) => x.selected).length} of ${p.drivers.length} fit this PC`}><div className="rows">{p.drivers.map((x) => <div className={`row ${x.selected ? '' : 'gone'}`} key={x.driver.published + x.driver.original}><Status k={x.selected ? 'ok' : 'off'}><span className="vh">{x.selected ? 'Used' : 'Not used'}</span></Status><span><b>{x.driver.devices[0] ?? x.driver.original}</b><small>{x.driver.provider} {x.driver.version}{x.here && `. Here now: ${x.here}`}</small><small>{x.note}</small></span><span /></div>)}</div></Fold>}
      <Fold title="How this was decided">By hardware IDs, not product names. Overclocking, voltage and fan settings never come back by themselves, not even on the same PC.</Fold>
    </Page>
  )
}

// ---- 4. Review -------------------------------------------------------------------------------

const levels: Record<string, string> = { A: 'Put back exactly', B: 'Uninstalled for you', C: 'We do it together', D: 'You look at what is left first', E: 'Can’t be undone' }
const does: Record<string, string> = { install: 'Install', setup: 'Install from the backup', release: 'Install from GitHub', files: 'Copy', paths: 'Correct old folders in a settings file', registry: 'Put settings back', packages: 'Install packages', environment: 'Build a Python environment again', variables: 'Change variables', settings: 'Set Windows settings', clone: 'Download the project again', driver: 'Add a driver', feature: 'Turn on a Windows feature', fonts: 'Add fonts', wsl: 'Bring back a Linux system', volume: 'Bring back a Docker volume', person: 'Your turn' }
const changeId = (c: any) => (c.do === 'add_path' || c.do === 'remove_path' ? `${c.scope}:PATH:${c.path}` : `${c.scope}:${c.name}`)

function ReviewStep() {
  const d = useDraft(), { p, err, wait } = usePlan(), q = d.q!, a = d.about!, [ok, setOk] = useState(''), [busy, hold] = useBusy(), [name, setName] = useState(''), [saveAs_, setSaveAs] = useState(false), places = usePlaces(), items = new Map(a.items.map((i) => [i.id, i]))
  useEffect(() => { if (ok && p && p.hash !== ok) setOk('') }, [p?.hash]) // eslint-disable-line
  if (!p) return <Page title="Read it before you say yes." kicker={<Stepper at="review" />} scene={['hand', { pose: 'four', gesture: 'nod' }]}>{err ? <Oops e={err} /> : <Wait>Making the plan.</Wait>}</Page>
  const S = p.steps, sum = (f: (s: Step) => boolean, g: (s: Step) => number = () => 1) => S.filter(f).reduce((n, s) => n + g(s), 0), vars = S.flatMap((s) => (s.action.do === 'variables' ? s.action.changes : [])) as any[], first = [...new Set(S.filter((s) => s.essential).map((s) => s.item))].filter((i) => items.has(i)), later = [...new Set(S.filter((s) => !s.essential).map((s) => s.item))].filter((i) => items.has(i)), noted = S.filter((s) => s.notes.length), admin = S.filter((s) => s.admin).length, mine = S.filter((s) => s.help > 1)
  const start = () => hold(async () => { const place = places.v?.find((x) => x.id === a.place); if (place && !(await opened(place))) return; const j = await act(() => ask('restore_start', { hash: p.hash })); if (j) { seenRun = ''; go('restore/wizard/run') } })
  const levelsUsed = ['A', 'B', 'C', 'D', 'E'].map((l) => [l, S.filter((s) => s.undo === l && s.action.do !== 'person')] as const).filter((x) => x[1].length)
  return (
    <Page title={S.length ? 'Read it before you say yes.' : 'Nothing to do.'} kicker={<Stepper at="review" />} scene={['hand', { pose: 'four', gesture: 'nod' }]} lead={S.length ? undefined : 'Everything you chose is here already.'}
      foot={<><Btn kind="quiet" icon="back" {...link('restore/wizard/check')}>Back</Btn><span className="gap" />{S.length > 0 && <><Check on={ok === p.hash} set={(v) => setOk(v ? p.hash : '')} label="I’ve read the plan" /><Btn kind="main" icon="restore" off={wait || busy ? 'One moment' : !p.ok ? 'Something is still open. Go back one step' : ok !== p.hash && 'Tick “I’ve read the plan” first'} onClick={() => void start()}>Restore</Btn></>}</>}>
      <Oops e={err} />
      {p.questions.length > 0 && <Status k="bad">{many(p.questions.length, 'question is', 'questions are')} still open: {list(p.questions.map((x) => x.name))}.</Status>}
      <div className="tally"><div><strong><Num to={sum((s) => ['install', 'setup', 'release'].includes(s.action.do))} /></strong><span>installs</span></div><div><strong><Num to={sum(() => true, (s) => s.files)} /></strong><span>files, {size(sum(() => true, (s) => s.bytes))}</span></div><div><strong><Num to={vars.length} /></strong><span>PATH and variable changes</span></div><div><strong><Num to={mine.length} /></strong><span>need your hand</span></div></div>
      {admin > 0 && <p className="note">{many(admin, 'step')} need an administrator. Windows asks you once, and the helper closes afterwards.</p>}
      {first.length > 0 && <section><p className="group">You can start working after these</p><div className="rows">{first.map((i) => <RowOf key={i} icon={kindIcon[items.get(i)!.kind]} title={items.get(i)!.name} sub={category[items.get(i)!.kind]} end={<Btn small kind="quiet" icon="down" onClick={() => { tell({ essential: { ...q.essential, [i]: false } }); bed.wake() }}>Later</Btn>} />)}</div></section>}
      <Fold title={`Then the rest: ${many(later.length, 'thing')}`}><div className="rows">{later.slice(0, 300).map((i) => <RowOf key={i} icon={kindIcon[items.get(i)!.kind]} title={items.get(i)!.name} sub={category[items.get(i)!.kind]} end={<Btn small kind="quiet" onClick={() => tell({ essential: { ...q.essential, [i]: true } })}>Do it first</Btn>} />)}{later.length > 300 && <p className="more note">and {num(later.length - 300)} more</p>}</div></Fold>
      {noted.length > 0 && <Fold title={`${many(noted.length, 'thing')} to know`} open={noted.length < 8}><div className="rows">{noted.map((s) => <div className="row" key={s.id}><Status k="warn"><span className="vh">Note</span></Status><span><b>{s.name}</b>{s.notes.map((x) => <small key={x.text}>{x.text}</small>)}</span><span className="end">{a.installers[s.item] && s.action.do === 'install' && <Btn small onClick={() => tell({ saved_installers: [...q.saved_installers, s.item] })}>Use the saved installer</Btn>}</span></div>)}</div></Fold>}
      {vars.length > 0 && <Fold title={`Before and after: ${many(vars.length, 'variable')}`}><div className="lots">{vars.map((c) => <div key={changeId(c) + c.do}><Check on set={() => tell({ without_variables: [...q.without_variables, changeId(c)] })} label={c.path ? `${c.do === 'add_path' ? 'PATH gets' : 'PATH loses'} ${c.path}` : `${c.name} = ${c.value ?? '(removed)'}`} /></div>)}</div></Fold>}
      {q.without_variables.length > 0 && <p className="note">{many(q.without_variables.length, 'variable is', 'variables are')} left out by you. <button type="button" className="link" onClick={() => tell({ without_variables: [] })}>Take them all</button></p>}
      <Fold title={`Every step (${num(S.length)})`}><div className="rows">{S.slice(0, 600).map((s) => <div className="row" key={s.id}><span className="tile"><Icon n={kindIcon[s.category] ?? 'file'} /></span><span><b>{s.name}</b><small>{does[s.action.do]}{s.detail && `: ${s.detail}`}</small>{s.action.to && <small className="mono">{s.action.to}</small>}</span><span className="end"><span className="note">{s.admin ? 'Administrator' : s.help > 1 ? 'With you' : ''}</span><span className="num note">{s.bytes ? size(s.bytes) : ''}</span></span></div>)}{S.length > 600 && <p className="more note">and {num(S.length - 600)} more</p>}</div></Fold>
      <Fold title="How each part can be undone">{levelsUsed.map(([l, x]) => <p key={l}><b>{levels[l]}:</b> {many(x.length, 'step')}{l !== 'A' && `, such as ${list(x.map((s) => s.name))}`}.</p>)}</Fold>
      <Fold title="Room needed">{p.space.map((s) => <p key={s.drive}>{s.drive} {size(s.need)}, and {size(s.peak)} while it runs. {size(s.free)} are free. {s.enough ? 'It fits.' : <b>It doesn’t fit.</b>}</p>)}</Fold>
      {p.skipped.length > 0 && <Fold title={`${many(p.skipped.length, 'thing')} left out, and why`}><div className="rows">{p.skipped.slice(0, 300).map(([id, n, why]) => <div className="row" key={id + n}><span /><span><b>{n}</b><small>{why}</small></span><span /></div>)}</div></Fold>}
      <Check on={q.restore_point} set={(restore_point) => tell({ restore_point })} label="Make a Windows restore point first, as a last resort" />
      <div className="line"><Btn small kind="quiet" icon="star" onClick={() => setSaveAs(true)}>Save these choices as a profile</Btn></div>
      <Dialog open={saveAs_} close={() => setSaveAs(false)} title="A profile" foot={<><Btn kind="quiet" onClick={() => setSaveAs(false)}>Cancel</Btn><Btn kind="main" off={!name.trim() && 'Give it a name first'} onClick={() => { void change({ profiles: [...get().e.settings.profiles, { id: crypto.randomUUID(), name: name.trim(), request: q }] }).then(() => toast('Saved. It is in Restore, Restore profiles.')); setSaveAs(false) }}>Save</Btn></>}><Field label="Its name" value={name} set={setName} auto placeholder="Work laptop" /></Dialog>
    </Page>
  )
}

// ---- 5. Run ----------------------------------------------------------------------------------

let seenRun = ''
interface Rows { summary: Summary; rows: RunRow[]; tasks: Task[] }
const busyStates = ['checking', 'preparing', 'running', 'verifying'], bad = ['failed', 'impossible', 'undo_stuck'], fine = ['done', 'differs']
/** The steps of one run. They are asked for once and then kept up to date by what the engine says. */
function useRows(run: string) {
  const a = useAsk<Rows>(run ? 'restore_rows' : null, { run }), [late, setLate] = useState<Record<string, { state: string; message: string }>>({})
  useEffect(() => setLate({}), [a.v]); useSteps((x) => { if (x.run === run && x.step) setLate((l) => ({ ...l, [x.step]: { state: x.state, message: x.message } })) })
  const rows = useMemo(() => a.v?.rows.map((r) => (late[r.step.id] ? { ...r, ...late[r.step.id] } : r)) ?? [], [a.v, late])
  return { ...a, rows, sum: a.v?.summary, tasks: a.v?.tasks ?? [] }
}

function Run() {
  const job = useJob('restore'), run = job?.about ?? '', { rows } = useRows(run), left = useLeft(job), g = job?.progress ?? {}, essential = rows.filter((r) => r.step.essential), ended = (r: RunRow) => !['pending', 'waiting_item', ...busyStates].includes(r.state), early = essential.length > 0 && essential.every(ended) && essential.some((r) => fine.includes(r.state)), told = useRef(false)
  useEffect(() => { if (early && !told.current && rows.some((r) => !ended(r))) { told.current = true; bed.ring(3); sound.done() } }, [early]) // eslint-disable-line
  useEffect(() => { if (job?.ended && job.id !== seenRun) { seenRun = job.id; const t = setTimeout(() => go(to('restore/results', { run })), 500); return () => clearTimeout(t) } }, [job?.ended]) // eslint-disable-line
  if (!live(job)) return <Page title="Nothing is running." kicker={<Crumb to="restore">Restore</Crumb>} scene={['hand', { pose: 'open', gesture: 'nod' }]} foot={<>{job && <Btn kind="main" {...link(to('restore/results', { run }))}>See how it went</Btn>}<Btn {...link('restore')}>Start a restore</Btn></>} />
  const n = rows.filter(ended).length, now = rows.findIndex((r) => busyStates.includes(r.state)), at = now >= 0 ? now : rows.findIndex((r) => !ended(r)), from = Math.max(0, at - 3), paused = job.state === 'paused', p = rows.length ? n / rows.length : 0, inner = part(job)
  return (
    <Page title={paused ? 'Paused.' : early ? 'You can start working.' : 'Coming back up.'} kicker={<Stepper at="run" />} scene={['hand', { pose: 'open', fill: 0.06 + p * 0.94, gesture: 'still' }]}
      lead={early ? `${many(rows.length - n, 'thing is', 'things are')} still being restored in the background. If you change a file first, yours wins until you decide.` : essential.length ? 'What you need first comes first: network, browser, current projects.' : 'You can keep using this PC.'}
      foot={<><JobButtons job={job} stop="Stop here" /><span className="gap" /><span className="note num">{left !== null && !paused ? `About ${lasted(left)} left` : <>since {clock(job.started)}</>}</span></>}>
      <div><p className="big num">{num(n)} of {num(rows.length)} done</p><div className="track" style={{ marginTop: 10 }} role="progressbar" aria-label="Restore" aria-valuenow={n} aria-valuemin={0} aria-valuemax={rows.length}><i style={{ transform: `scaleX(${p})` }} /></div></div>
      <div className="rows">{rows.slice(from, from + 8).map((r) => { const s = stepState[r.state] ?? stepState.pending, on = busyStates.includes(r.state), t = rowTile(r); return <div className={`row ${ended(r) || on ? '' : 'gone'}`} key={r.step.id}><span className={`tile ${on ? 'hot spin' : ''}`}><Icon n={t} /></span><span><b>{r.step.name}</b><small>{r.message || (on ? s[2] : does[r.step.action.do])}</small>{on && g.step === r.step.id && inner !== null && <div className="track" style={{ marginTop: 6 }}><i style={{ transform: `scaleX(${inner})` }} /></div>}{on && g.step === r.step.id && g.now && <small className="mono now">{g.now}</small>}</span>{ended(r) ? <Status k={s[1]}>{s[0]}</Status> : <span className="note">{s[0]}</span>}</div> })}</div>
    </Page>
  )
}
const rowTile = (r: RunRow): IconName => (bad.includes(r.state) ? 'cross' : fine.includes(r.state) ? 'check' : r.state === 'needs_you' ? taskIcon[r.step.action.kind] ?? 'hand' : r.state === 'partly' ? 'bang' : r.state === 'skipped' ? 'minus' : r.state === 'undone' ? 'undo' : busyStates.includes(r.state) ? 'retry' : 'clock')

// ---- Results ---------------------------------------------------------------------------------

// Each failure is a hole in the hand. Fixing it fills the hole.
const holes = ([[0.02, 0.02], [-0.15, -0.28], [0.2, -0.2], [-0.13, 0.62], [0.06, 0.4], [-0.3, 0.1], [0.24, 0.12], [0.1, -0.42], [-0.05, 0.22]] as [number, number][])
const reasons: Record<string, string> = { NETWORK_UNAVAILABLE: 'No internet', VERIFY_FAILED: 'Its check failed', ADMIN_REQUIRED: 'Needs an administrator', WAITING_ON_ITEM: 'Waits for something', REBOOT_REQUIRED: 'Needs a restart', VERSION_UNAVAILABLE: 'Version is gone', INSUFFICIENT_SPACE: 'Not enough room', ACCESS_DENIED: 'No permission', FILE_IN_USE: 'File is in use', SECURITY_BLOCKED: 'Blocked by security', REPEATED_FAILURE: 'Failed again', DEPENDENCY_FAILED: 'What it needs failed', AUTH_REQUIRED: 'Needs a sign-in', SOURCE_REMOVED: 'Source is gone', SOURCE_UNTRUSTED: 'Source isn’t trusted', POLICY_BLOCKED: 'Not allowed here', DATA_CORRUPT: 'Damaged in the backup', DESTINATION_AMBIGUOUS: 'Needs a folder', DESTINATION_UNSUPPORTED: 'Folder isn’t supported', VOLUME_LOCKED: 'Drive is locked', INCOMPATIBLE_WINDOWS: 'Needs another Windows', INCOMPATIBLE_HARDWARE: 'Doesn’t fit this PC', HARDWARE_CHANGED: 'Doesn’t fit this PC', HARDWARE_FEATURE_OFF: 'Turned off in the firmware', DEVICE_PROBLEM: 'Device problem', LICENSE_REQUIRED: 'Needs a licence', MODIFIED_SINCE: 'Changed since', FORMAT_UNSUPPORTED: 'Not understood', UNKNOWN: 'Other' }

function Results() {
  const p = useParams(), runs = useAsk<{ id: string; kind: string }[]>(p.get('run') ? null : 'runs', { limit: 50 }), run = p.get('run') ?? runs.v?.find((r) => r.kind === 'restore')?.id ?? '', job = useJob('restore'), on = live(job) && job.about === run
  const { rows, sum, tasks, err, v } = useRows(run), plan = useAsk<Plan>(run ? 'restore_plan' : null, { run }), [sel, setSel] = useState<string[]>([]), [cat, setCat] = useState(''), [why, setWhy] = useState(''), [all, setAll] = useState(false)
  const settled = ['done', 'skipped', 'undone', 'differs'], unsettled = rows.filter((r) => !settled.includes(r.state)), behind = useMemo(() => following(unsettled), [rows]) // eslint-disable-line
  // What only waits for something else is told once, next to what it waits for.
  const open = unsettled.filter((r) => ![...behind.values()].flat().includes(r)), can = (r: RunRow) => ['failed', 'partly', 'waiting_restart'].includes(r.state), done = !!v && rows.length > 0 && !open.length && sum?.overall !== 'undone', cats = [...new Set(open.map((r) => r.step.category))], codes = [...new Set(open.map((r) => r.code ?? '').filter(Boolean))]
  const match_ = (r: RunRow) => (!cat || r.step.category === cat) && (!why || r.code === why), shown = (all ? rows.filter((r) => !unsettled.includes(r) || open.includes(r)) : open).filter(match_), able = open.filter(can), some = able.filter((r) => sel.includes(r.step.id)), filtered = able.filter(match_)
  const retry = (pick: object) => { setSel([]); void doing('retry', { run, pick }) }, scar = useMemo(() => open.slice(0, holes.length).map((_, i) => holes[i]), [open.length]), go_ = () => void act(async () => { const pl = plan.v && (await ask<Place[]>('places')).find((x) => x.id === plan.v!.place); if (pl && !(await opened(pl))) return; await ask('restore_go', { run }) })
  useEffect(() => { if (done) bed.ring(4) }, [done])
  if (!run && runs.v) return <Page title="No restore yet." kicker={<Crumb to="restore">Restore</Crumb>} scene={['hand', { pose: 'open', gesture: 'nod' }]} foot={<Btn kind="main" {...link('restore')}>Start one</Btn>} />
  if (!v || !sum) return <Page title="How it went." kicker={<Crumb to="restore">Restore</Crumb>} scene={['hand', { pose: 'open', gesture: 'still' }]}>{err ? <Oops e={err} /> : <Wait />}</Page>
  const stopped = !on && ['paused', 'stopped', 'interrupted'].includes(sum.state), again = rows.some((r) => r.state === 'waiting_restart')
  return (
    <Page title={sum.overall === 'undone' ? 'Taken back.' : done ? 'Again.' : stopped ? 'It isn’t finished.' : `${open.length === 1 ? 'One thing needs' : `${num(open.length)} things need`} attention`} scene={['hand', done ? { pose: 'up', gesture: 'nod' } : { pose: 'open', scar, gesture: 'still' }]}
      kicker={<Crumb to="activity">Activity</Crumb>} lead={done ? `Your PC, the way you left it. Every one of ${many(rows.length - sum.skipped, 'step')} passed its check.` : stopped ? sum.message : 'Everything else is back and checked. Each hole in the hand is something that isn’t.'}
      foot={on ? <><JobButtons job={job} /><Btn {...link('restore/wizard/run')}>Watch it</Btn></> : stopped ? <Btn kind="main" icon="play" onClick={go_}>Go on</Btn> : done ? <><Btn kind="main" icon="home" {...link('home')}>Done</Btn><Btn {...link('activity/health')}>Run a health check</Btn></>
        : <><Btn kind="main" icon="retry" off={!able.length && 'Nothing here can be tried again right now'} onClick={() => retry({})} tip={`Tries ${able.length} again. What already works is not touched.`}>{`Try all again (${able.length})`}</Btn><Btn off={!some.length && 'Tick some first'} onClick={() => retry({ steps: some.map((r) => r.step.id) })}>{`Try selected (${some.length})`}</Btn>{(cat || why) && <Btn off={!filtered.length && 'Nothing in this filter can be tried again'} onClick={() => retry({ categories: cat ? [cat] : [], codes: why ? [why] : [] })}>{`Try this filter (${filtered.length})`}</Btn>}</>}>
      {done && <div className="tally">{sum.categories.filter((c) => c.done).slice(0, 5).map((c) => <div key={c.category}><strong><Num to={c.done} /></strong><span>{category[c.category]?.toLowerCase()}</span></div>)}</div>}
      {again && <div className="box"><Status k="wait">Windows has to restart</Status><p>Save your work and restart when it suits you. Iterum goes on from here afterwards.</p></div>}
      {sum.differs > 0 && !all && <p className="note">{many(sum.differs, 'thing is', 'things are')} back, but a bit different. <button type="button" className="link" onClick={() => setAll(true)}>See every step</button></p>}
      <div className="filters">{cats.length > 1 && <Select hide label="Category" value={cat} set={setCat} options={[['', 'All categories'], ...cats.map((c): [string, string] => [c, `${category[c] ?? c} (${open.filter((r) => r.step.category === c).length})`])]} />}{codes.length > 1 && <Select hide label="Reason" value={why} set={setWhy} options={[['', 'Any reason'], ...codes.map((c): [string, string] => [c, `${reasons[c] ?? c.toLowerCase().replaceAll('_', ' ')} (${open.filter((r) => r.code === c).length})`])]} />}<Check on={all} set={setAll} label="Show what worked too" /></div>
      <p className="note">{sum.categories.map((c) => `${category[c.category] ?? c.category}: ${c.done} of ${c.total}`).join('. ')}.</p>
      <div className="rows">{shown.slice(0, 500).map((r) => <ResultRow key={r.step.id} r={r} run={run} task={tasks.find((t) => t.step === r.step.id && t.state === 'open')} rows={rows} behind={behind.get(r.step.id)} sel={can(r) ? sel.includes(r.step.id) : undefined} pick={(x) => setSel(x ? [...sel, r.step.id] : sel.filter((y) => y !== r.step.id))} still={!on} />)}</div>
      {!shown.length && open.length > 0 && <p>Nothing matches both filters.</p>}
      <div className="line"><Btn small kind="quiet" icon="undo" {...link(to('activity/undo', { run }))}>Undo this restore</Btn><Btn small kind="quiet" icon="file" onClick={() => void act(() => ask<string>('run_report', { run }), (t) => { void navigator.clipboard.writeText(t); return 'Copied, without names or folders of yours.' })}>Copy a report for somebody who helps</Btn></div>
    </Page>
  )
}

/** The steps that wait, by the step that holds them up in the end. */
function following(open: RunRow[]) {
  const by = new Map(open.map((r) => [r.step.id, r])), m = new Map<string, RunRow[]>()
  for (const r of open) {
    let x: RunRow | undefined = r
    for (let n = 0; x && x.state === 'waiting_item' && n < 50; n++) x = x.step.needs.map((id) => by.get(id)).find(Boolean)
    if (x && x !== r) m.set(x.step.id, [...(m.get(x.step.id) ?? []), r])
  }
  return m
}

function ResultRow({ r, run, task, rows, behind = [], sel, pick, still }: { r: RunRow; behind?: RunRow[]; run: string; task?: Task; rows: RunRow[]; sel?: boolean; pick: (v: boolean) => void; still: boolean }) {
  const s = stepState[r.state] ?? stepState.pending, able = ['failed', 'partly', 'impossible'].includes(r.state), waits = r.state === 'waiting_item' ? rows.find((x) => r.step.needs.includes(x.step.id) && !fine.includes(x.state)) : null, on = busyStates.includes(r.state), a = r.step.action, [past, setPast] = useState(false), [pack, setPack] = useState(''), off = !still && 'Wait until this round is over'
  const tries = useAsk<{ time: number; state: string; code: string; message: string; log: string }[]>(past ? 'attempts' : null, { run, step: r.step.id }), other = (to_: object) => void doing('change_step', { run, step: r.step.id, to: to_, go: true }), saved = draft.about?.installers[r.step.item], movable = ['install', 'setup', 'release', 'files', 'clone', 'wsl'].includes(a.do)
  const skip = () => void doing('accept_step', { run, step: r.step.id }).then(() => toast('It stays in the report.', { undo: () => void doing('retry', { run, pick: { steps: [r.step.id] } }), undoText: 'Try it after all' }))
  return (
    <div className={`row ${fine.includes(r.state) || ['skipped', 'undone'].includes(r.state) ? 'gone' : ''}`} style={{ alignItems: 'start' }}>
      <span className="line" style={{ flexWrap: 'nowrap', width: 78 }}>{sel !== undefined ? <Check hide on={sel} set={pick} label={`Select ${r.step.name}`} /> : <span style={{ width: 23 }} />}<span className={`tile ${on ? 'hot spin' : ''}`}><Icon n={rowTile(r)} /></span></span>
      <div><b>{r.step.name}</b><small>{r.message || s[2]}</small>{r.code && !fine.includes(r.state) && <small>{advice[r.code]} <code data-tip="A stable name for this cause. Handy when you ask for help.">{r.code}</code>{r.tries > 1 && `, tried ${r.tries} times`}</small>}
        {behind.length > 0 && <small>Afterwards, by itself: {list([...new Set(behind.map((x) => `${does[x.step.action.do]?.toLowerCase() ?? x.step.action.do}${x.step.item === r.step.item ? '' : ` (${x.step.name})`}`))], 6)}.</small>}
        {able && still && <Fold title="Try it another way" open={r.code === 'REPEATED_FAILURE' || r.code === 'VERSION_UNAVAILABLE'}><div className="line">
          {a.do === 'install' && a.policy !== 'latest' && <Btn small onClick={() => other({ change: 'version', version: null, policy: 'latest' })}>The newest version</Btn>}
          {a.do !== 'setup' && saved && <Btn small onClick={() => other({ change: 'saved', location: saved[0], saved: saved[1] })}>The installer from the backup</Btn>}
          {movable && <Btn small icon="folder" onClick={() => void pickFolder(`Where should ${r.step.name} go?`).then((x) => { if (x) other({ change: 'folder', to: x }) })}>Another folder</Btn>}
          {task?.buttons.some((b) => b.does === 'attach') && <Btn small icon="file" {...link(to('home/tasks', { task: task.id }))}>An installer I have</Btn>}
          <Btn small kind="quiet" onClick={skip}>{r.state === 'partly' ? 'It’s fine like this' : 'Go on without it'}</Btn></div>
          {['install', 'setup', 'release', 'person'].includes(a.do) && <div className="line"><div className="field grow"><input value={pack} onChange={(e) => setPack(e.target.value)} placeholder="Another WinGet name, such as Publisher.App" aria-label="Another WinGet name" className="mono" spellCheck={false} /></div><Btn small off={!pack.trim() && 'Type its name first'} onClick={() => other({ change: 'package', package: { by: 'winget', id: pack.trim(), version: null, folder: null, machine: r.step.admin, again: false } })}>Use this one</Btn></div>}</Fold>}
        {r.tries > 0 && !fine.includes(r.state) && <details className="fold" onToggle={(e) => setPast((e.target as HTMLDetailsElement).open)}><summary><Icon n="right" size={12} /><span>What happened</span></summary><div>{tries.v?.map((x, i) => <div key={i}><p className="note">{clock(x.time)}: {x.message} {x.code && <code>{x.code}</code>}</p>{x.log && <pre className="mono preview" tabIndex={0}>{x.log}</pre>}</div>) ?? <Wait />}</div></details>}</div>
      <span className="end">{on ? <Status k="wait">{s[0]}</Status> : r.state === 'failed' || r.state === 'partly' || r.state === 'waiting_restart' ? <Btn small icon="retry" off={off} onClick={() => void doing('retry', { run, pick: { steps: [r.step.id] } })}>Try again</Btn> : r.state === 'needs_you' ? <><Btn small kind="main" {...link(task ? to('home/tasks', { task: task.id }) : 'home/tasks')}>Show me how</Btn><Btn small off={off} onClick={() => void doing('check_again', { run, step: r.step.id })}>Check again</Btn></> : waits ? <Status k="wait" tip={`It starts by itself when ${waits.step.name} is there.`}>{`Waiting for ${waits.step.name}`}</Status> : r.state === 'skipped' ? <Btn small kind="quiet" off={off} onClick={() => void doing('retry', { run, pick: { steps: [r.step.id] } })}>Do it after all</Btn> : <Status k={s[1]} tip={s[2]}>{s[0]}</Status>}</span>
    </div>
  )
}

// ---- Rescue ----------------------------------------------------------------------------------

const digArt = ['....#....', '....#....', '....#....', '....#....', '..#####..', '..#ooo#..', '..#ooo#..', '...#o#...', '....#....']
interface Old { id: string; root: string; is_windows_old: boolean; computer: string; windows: string; people: { name: string; profile: string; sid: string; readable: boolean; last_used: number }[]; needs_admin: boolean; gone_after: number | null; sick: string | boolean | null; drive: string; label: string }

function Rescue() {
  const [path, setPath] = useState(''), a = useAsk<{ found: Old[]; admin: boolean }>('rescue_find', path ? { path } : {}), job = useJob('rescue'), [pick, setPick] = useState(''), [step, setStep] = useState(0), r = useFound('old'), places = usePlaces(), [place, setPlace] = useState(''), [add, setAdd] = useState(false)
  const all = (a.v?.found ?? []).flatMap((o) => o.people.map((p) => ({ o, p, v: o.id + '|' + p.profile }))), one = all.find((x) => x.v === pick), p = places.v?.find((x) => x.id === place) ?? places.v?.find((x) => x.can_write && x.connected)
  useEffect(() => { if (job?.state === 'done') setStep(1) }, [job?.state])
  const save = async () => { if (!(await opened(p))) return; void act(async () => { await ask('backup', { place: p!.id, name: `Rescued from ${r.v?.computer || 'an old drive'}`, from: 'old', check: 'new' }); go('backups/new/run') }) }
  if (step === 1 && r.v) return (
    <Page title="Look what’s left." kicker={<Crumb to="restore">Restore</Crumb>} scene={['picture', { art: digArt, bob: true }]} lead={`From ${r.v.computer || 'the old Windows'}, ${r.v.user}. Tick what you want. Nothing is changed on the old drive.`} side={<Plate label="To rescue"><p className="big">{size(r.bytes)}</p><p className="note">{many(r.things, 'thing')}, {many(r.files, 'file')}</p></Plate>}
      foot={<><Btn kind="quiet" icon="back" onClick={() => setStep(0)}>Another one</Btn><span className="gap" />{places.v && places.v.length > 1 && <Select hide label="Save to" value={p?.id ?? ''} set={setPlace} options={places.v.filter((x) => x.can_write).map((x) => [x.id, x.name])} />}{p ? <Btn kind="main" icon="backups" off={!r.things && 'Tick something first'} onClick={() => void save()}>{`Save to ${p.name}`}</Btn> : <Btn kind="main" icon="plus" onClick={() => setAdd(true)}>Choose where to save it</Btn>}</>}>
      {r.v.notes.map((n) => <Status k="wait" key={n.text}>{n.text}</Status>)}<Review r={r} /><p className="note">It is saved as a backup first. From there you restore it like any other, onto this PC.</p><NewPlace open={add} close={(x) => { setAdd(false); if (x) setPlace(x.id) }} /></Page>)
  return (
    <Page title="No backup? Let’s dig." kicker={<Crumb to="restore">Restore</Crumb>} scene={['picture', { art: digArt, bob: true }]} lead="Connect the old drive. Iterum only reads it, never writes to it."
      foot={live(job) ? <JobButtons job={job} /> : <><Btn kind="main" icon="search" off={!one ? 'Choose where the old Windows is first' : !one.p.readable && 'Windows doesn’t let you read this folder. Open Iterum as administrator'} onClick={() => void doing('rescue_open', { root: one!.o.root, profile: one!.p.profile })}>Look through it</Btn>{r.v && <Btn onClick={() => setStep(1)}>Go on with {r.v.computer || 'the last one'}</Btn>}</>}>
      <Oops e={a.err ?? (job?.state === 'failed' ? job.error : undefined)} />
      {live(job) ? <Progress job={job} /> : <>
        {!a.v && !a.err && <Wait>Looking for an old Windows.</Wait>}
        {all.length > 0 && <Pick label="Old Windows" value={pick} set={setPick} options={all.map(({ o, p: x, v }) => ({ v, icon: o.is_windows_old ? 'folder' : 'usb', t: `${o.is_windows_old ? o.root : `${o.drive} ${o.label}`}, ${x.name}`, d: [o.windows, o.computer, x.last_used && `last used ${ago(x.last_used)}`, o.gone_after ? `Windows deletes it around ${day(o.gone_after)}` : '', !x.readable && 'locked for you'].filter(Boolean).join('. ') + '.' }))} />}
        {a.v && !all.length && <Empty icon="usb" title="No old Windows found.">Connect the drive with an adapter. If it is locked with BitLocker, unlock it in Explorer first.</Empty>}
        {a.v?.found.some((o) => o.sick) && <Status k="bad">This drive reports problems. Copy the most important things first, and don’t run long scans.</Status>}
        <div className="line"><Btn small icon="folder" onClick={() => void pickFolder('The folder that holds “Windows” and “Users”').then((x) => { if (x) setPath(x) })}>It’s in another folder</Btn><Btn small icon="retry" onClick={() => void a.again()}>Look again</Btn>{a.v && !a.v.admin && all.some((x) => x.o.needs_admin || !x.p.readable) && <Btn small icon="shield" tip="Windows asks once. Iterum closes and opens again with the right to read all folders" onClick={() => void act(() => shell('relaunch_admin'))}>Open as administrator</Btn>}</div></>}
      <div className="cols"><div className="box"><b>Usually comes back</b><ul className="ticks">{['Files, projects and Git data', 'The list of apps and versions', 'Settings, bookmarks, Firefox profiles', 'Fonts, PATH and drivers'].map((t) => <li key={t}><Icon n="check" size={12} />{t}</li>)}</ul></div>
        <div className="box"><b>Usually doesn’t</b><ul className="ticks">{['Chrome and Edge passwords', 'Passkeys and Windows Hello', 'Licences tied to that PC', 'Encrypted files without their key'].map((t) => <li key={t}><Icon n="cross" size={12} />{t}</li>)}</ul></div></div>
      <p className="note">Why passwords stay behind: <Term of="browser passwords">they are locked to the old PC</Term>. If it still starts, take them out there first.</p>
      <div className="warnline"><Icon n="bang" size={12} />If the drive clicks or keeps disconnecting, stop and ask a recovery specialist. A long scan can finish it off.</div>
    </Page>
  )
}

// ---- Profiles --------------------------------------------------------------------------------

const starArt = ['....#....', '...###...', '...###...', '#########', '.##ooo##.', '..#ooo#..', '..#####..', '.###.###.', '.#.....#.']
function Profiles() {
  const s = useSettings(), modes = { automatic: 'asks as little as possible', smart: 'asks when unclear', manual: 'asks about everything' }
  return (
    <Page title="Saved ways to restore." kicker={<Crumb to="restore">Restore</Crumb>} scene={['picture', { art: starArt }]} lead="What to bring back, which versions, and how much to ask.">
      <div className="rows"><RowOf icon="star" title="Everything, asks when unclear" sub="The usual way" end={<Btn small kind="main" {...link('restore')}>Use it</Btn>} />
        {s.profiles.map((p) => <RowOf key={p.id} icon="pc" title={p.name} sub={`${p.request.items ? many(p.request.items.length, 'thing') : 'Everything'}, ${modes[p.request.mode]}${p.request.template?.name ? `, places from “${p.request.template.name}”` : ''}`} end={<><Btn small kind="quiet" icon="bin" label={`Delete ${p.name}`} tip="Delete" onClick={() => void confirm({ title: `Delete “${p.name}”?`, yes: 'Delete it', bad: true }).then((y) => { if (y) void change({ profiles: s.profiles.filter((x) => x.id !== p.id) }) })} /><Btn small kind="main" {...link(to('restore', { profile: p.id }))}>Use it</Btn></>} />)}</div>
      <p className="note">Make one in the last step before a restore. They are exported with <button type="button" className="link" {...link('settings/own')}>Iterum’s own settings</button>.</p>
    </Page>
  )
}

export function RestorePages({ at, step }: { at?: string; step?: string }) {
  const d = useDraft()
  if (at === 'wizard') { if (step === 'run') return <Run />; if (step === 'choose' || !step) return <Choose />; if (!d.about || !d.q) return <Need />; return { place: <PlaceStep />, check: <CheckStep />, review: <ReviewStep /> }[step] ?? <Choose /> }
  return at === 'results' ? <Results /> : at === 'rescue' ? <Rescue /> : at === 'profiles' ? <Profiles /> : <Start />
}
