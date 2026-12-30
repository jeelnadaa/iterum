import { useEffect, useRef, useState } from 'react'
import { bed } from '@/bed/bed'
import { countPose } from '@/bed/hand'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Field, Fold, Page, Path, Plate, Select, Status, Title } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, fault, pickFile } from '../api'
import { Crumb, Empty, Learn, Oops, RowOf, Wait, copy, live, print, usePlaces } from '../parts'
import { act, bump, confirm, doing, get, go, link, to, toast, unlocked, use, useAsk, useBusy, useDrop, useParams } from '../store'
import type { Fault, Item, Place, Secret, Task, Verdict, Warning } from '../types'
import { ago, kindIcon, list, many, num, size, when } from '../words'

const counts = ['Nothing needs', 'One thing needs', 'Two things need', 'Three things need', 'Four things need', 'Five things need']
const headline = (n: number) => (n < counts.length ? `${counts[n]} you.` : `${n} things need you.`)

/** Where the engine’s buttons lead. */
export function follow(where: string, e?: React.MouseEvent) {
  const at = e ? { clientX: e.clientX, clientY: e.clientY, currentTarget: e.currentTarget } : null
  const map: Record<string, string> = { 'backups/create': get().e.scanned ? 'backups/new/run' : 'backups/new/situation', 'backups/schedules': 'backups/schedule', 'backups/copy': 'settings/storage', 'backups/storage': 'settings/storage', 'pc/new': 'pc/found?tab=unsure', 'wipe/verify': 'settings/storage', 'wipe/passphrase': 'home/wipe?prove=1' }
  go(map[where] ?? where, at)
}

export const taskIcon: Record<string, IconName> = { key: 'key', passwords: 'globe', browser: 'globe', bitlocker: 'key', licence: 'licence', driver: 'chip', wifi: 'wifi', installer: 'app', app: 'app', uninstall: 'bin', default_apps: 'app', scheduled: 'clock', drive: 'disk', sign_in: 'key', own: 'hand' }

// ---- Home ------------------------------------------------------------------------------------

function Home() {
  const e = use((s) => s.e), tasks = use((s) => s.tasks), places = usePlaces(), warnings = useAsk<Warning[]>('warnings'), lost = useAsk<{ report: { lost: any[] } }>(e.scanned ? 'found' : null)
  const open = tasks.filter((t) => t.state === 'open' && !(t.later && t.later > Date.now() / 1000)), first = useRef(true)
  useEffect(() => { first.current = false }, [])
  const l = places.v, last = l?.filter((p) => p.last_backup).sort((a, b) => b.last_backup! - a.last_backup!)[0], gone = lost.v?.report.lost.filter((x) => !x.accepted).length ?? 0
  const fixes = warnings.v ?? [], bad = fixes.find((w) => w.bad)
  if (l && !l.length && !e.last_restore && !e.interrupted.length) return (
    <Page title="This PC has no backup." scene={['hand', { pose: 'open', gesture: 'wave' }]} lead="If it broke today, you’d start from zero. The first backup takes a few questions and then runs by itself.">
      <div className="line"><Btn kind="main" icon="backups" {...link('backups/new/situation')}>Make the first backup</Btn><Btn {...link('restore')}>I have a backup already</Btn><Btn kind="quiet" {...link('restore/rescue')}>My old PC won’t start</Btn></div>
      <p className="note">Nothing is uploaded. Iterum looks at what’s here, shows you, and asks before it saves anything.</p>
      {open.length > 0 && <button type="button" className="link" {...link('home/tasks')}>See {many(open.length, 'task')}</button>}
    </Page>)
  // The one step that helps most right now.
  const next: { title: string; why: string; cta: string; run: (e: React.MouseEvent) => void } | null =
    e.interrupted.length ? { title: 'A restore was interrupted', why: 'It goes on from where it stopped. Nothing is done twice.', cta: 'Go on with it', run: (x) => go(to('restore/results', { run: e.interrupted[0] }), x) }
      : bad ? { title: bad.title, why: bad.text, cta: bad.button?.label ?? 'See it', run: (x) => (bad.button ? follow(bad.button.with, x) : go('settings/storage', x)) }
        : open[0] ? { title: open[0].title, why: open[0].why, cta: 'Show me how', run: (x) => go(to('home/tasks', { task: open[0].id }), x) }
          : fixes[0] ? { title: fixes[0].title, why: fixes[0].text, cta: fixes[0].button?.label ?? 'See it', run: (x) => (fixes[0].button ? follow(fixes[0].button.with, x) : go('settings/storage', x)) } : null
  const state = last && (last.last_verified ?? 0) >= last.last_backup!
  return (
    <Page title={open.length || !bad ? headline(open.length) : 'Something’s off.'} scene={['hand', { pose: open.length <= 5 ? countPose(open.length) : 'open', gesture: first.current ? 'wave' : 'nod' }]}
      lead={last ? <>Your last backup is from {ago(last.last_backup!)}{state ? ', and it was read back and checked' : ', and it was not read back yet'}. {open.length ? 'These are the parts only you can do.' : ''}</> : 'There is no backup from this PC yet.'}
      side={last && <Plate label="Last backup"><div className="line" style={{ justifyContent: 'space-between' }}><b>Last backup</b>{state ? <Status k="ok" tip={`Read back from ${last.name} and matched, ${ago(last.last_verified!)}.`}>Checked</Status> : <Status k="warn" tip="Nobody knows if it works until it was read back.">Not checked</Status>}</div><p className="note">{when(last.last_backup!)}. {last.newest ? size(last.newest.bytes) : ''} on {last.name}.</p>{last.drill && !last.drill.bad.length && <p className="note">Proven {ago(last.drill.time)}: {many(last.drill.files, 'file')} really came back.</p>}</Plate>}
      foot={<><Btn kind={open.length || bad ? 'plain' : 'main'} icon="hand" {...link('home/wipe')} tip="Shows what would be gone if you reset this PC now. Nothing is changed.">Is it safe to wipe?</Btn><Btn icon="backups" {...link('backups/new/run')} tip={last ? `Saves what changed since ${ago(last.last_backup!)}.` : 'Saves this PC.'}>Back up now</Btn></>}>
      <Oops e={places.err ?? warnings.err} />
      {next ? (
        <div className="box"><p className="note" style={{ fontWeight: 700 }}>What should I do now?</p><p className="big">{next.title}</p><p>{next.why}</p>
          <div className="line"><Btn kind="main" after="arrow" onClick={next.run}>{next.cta}</Btn>{open.length > 0 && <Btn kind="quiet" {...link('home/tasks')}>See {open.length === 1 ? 'the task' : `all ${open.length} tasks`}</Btn>}</div></div>
      ) : l && <div className="box"><p className="big">You’re done here.</p><p>{l.some((p) => p.schedules) ? 'The next backup runs by itself.' : 'Nothing is waiting for you.'}</p></div>}
      <div className="rows">
        {gone > 0 && <RowOf icon="warn" title={`${many(gone, 'thing exists', 'things exist')} only on this PC`} sub={`A wipe would destroy ${gone === 1 ? 'it' : 'them'}. No backup has ${gone === 1 ? 'it' : 'them'} yet.`} onClick={(x) => go('home/lost', x)} />}
        {fixes.filter((w) => w !== bad || e.interrupted.length).filter((w) => w.title !== next?.title).map((w) => <Warn key={w.id} w={w} />)}
        {e.vault.exists && !e.vault.saved && <RowOf icon="vault" title="The vault has changes no backup has" sub="They’re encrypted on this PC and go into the next backup." onClick={(x) => go('vault', x)} />}
        {tasks.some((t) => t.later && t.later > Date.now() / 1000 && t.state === 'open') && <RowOf icon="clock" title="Some tasks are put off" sub="They come back by themselves." onClick={(x) => go('home/tasks', x)} />}
      </div>
    </Page>
  )
}
function Warn({ w }: { w: Warning }) {
  return <RowOf icon={w.bad ? 'bang' : 'bell'} hot={w.bad} title={w.title} sub={w.text} end={<>{w.button && <Btn small onClick={(e) => follow(w.button!.with, e)}>{w.button.label}</Btn>}
    <Btn small kind="quiet" onClick={() => void doing('warning_later', { id: w.id, days: 7 }, 'I’ll say it again in a week.')} tip="Comes back in 7 days">Later</Btn><Btn small kind="quiet" icon="mute" label="Don’t tell me again" tip="Don’t tell me again. Settings can bring it back." onClick={() => void doing('warning_off', { id: w.id, on: false }, 'You won’t hear about it again. Settings, Security brings it back.')} /></>} />
}

// ---- Tasks -----------------------------------------------------------------------------------

function Tasks() {
  const tasks = use((s) => s.tasks), p = useParams(), now = Date.now() / 1000, open = tasks.filter((t) => t.state === 'open'), due = open.filter((t) => !(t.later && t.later > now)), rest = open.filter((t) => t.later && t.later > now), done = tasks.filter((t) => t.state !== 'open')
  const [sel, pick] = useState(p.get('task') ?? due[0]?.id ?? ''), [own, setOwn] = useState('')
  const add = () => { if (own.trim()) void doing('task_add', { title: own.trim() }).then(() => setOwn('')) }
  return (
    <Page title={due.length ? 'Things only you can do.' : 'Nothing left for you.'} kicker={<Crumb to="home">Home</Crumb>} scene={['hand', { pose: due.length ? (due.length <= 5 ? countPose(due.length) : 'open') : 'up', gesture: 'nod' }]}
      lead={due.length ? 'Windows and some apps keep a step for you on purpose. Each task says why, and what happens if you skip it.' : 'When something needs your hand, it waits here.'}>
      <div className="rows">{due.map((t) => <TaskRow key={t.id} t={t} open={sel === t.id} toggle={() => pick(sel === t.id ? '' : t.id)} />)}</div>
      <form className="line" onSubmit={(e) => { e.preventDefault(); add() }}><div className="field grow"><input value={own} onChange={(e) => setOwn(e.target.value)} placeholder="Something of your own, such as “sign out of the old phone app”" aria-label="Add a task of your own" /></div><Btn type="submit" icon="plus" off={!own.trim() && 'Type it first'} onClick={add}>Add</Btn></form>
      {rest.length > 0 && <Fold title={`Put off (${rest.length})`}><div className="rows">{rest.map((t) => <TaskRow key={t.id} t={t} open={sel === t.id} toggle={() => pick(sel === t.id ? '' : t.id)} />)}</div></Fold>}
      {done.length > 0 && <Fold title={`Done or skipped (${done.length})`}><div className="rows">{done.map((t) => <TaskRow key={t.id} t={t} open={false} toggle={() => {}} />)}</div></Fold>}
    </Page>
  )
}

/** What the person once wrote down about setting this app up. Only while the vault is open. */
function SetupNotes({ title }: { title: string }) {
  const open = use((s) => s.e.vault.open), all = useAsk<Secret[]>(open ? 'vault_list' : null)
  return <>{all.v?.filter((e) => e.kind === 'setup_note' && e.about && title.includes(e.about)).map((e) => <div className="box" key={e.id}><b>Your note: {e.title}</b>{e.fields.filter((f) => f.filled && !f.hidden).map((f) => <p key={f.name} style={{ whiteSpace: 'pre-wrap' }}>{f.value}</p>)}<div className="line"><Btn small kind="quiet" {...link(to('vault', { q: e.title }))}>Open it in the vault</Btn></div></div>)}</>
}

function TaskRow({ t, open, toggle }: { t: Task; open: boolean; toggle: () => void }) {
  const done = t.state !== 'open', put = t.later && t.later > Date.now() / 1000 ? t.later : 0, [file, setFile] = useState<{ path: string; hash: string; file: string; signer: string | null } | null>(null), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy()
  const attach = t.buttons.findIndex((b) => b.does === 'attach')
  const press = (button: number, more: object = {}) => wait(async () => {
    setErr(null)
    if (t.buttons[button]?.does === 'page') return go(t.buttons[button].with)
    try {
      const r = await ask<any>('task_do', { id: t.id, button, ...more })
      bump()
      if (r?.go === 'passwords') go(to('home/passwords', { way: 'give', browser: r.browser, profile: r.profile ?? '' }))
      else if (r?.copy) copy(r.copy)
      else if (r?.file) setFile({ ...r.saved, path: r.file })
      else if (r?.saved) { setFile(null); toast(typeof r.saved === 'string' ? `Saved in ${r.saved}` : 'Saved.') }
    } catch (e) { setErr(fault(e)) }
  })
  const take = (path: string) => void press(attach, { path })
  useDrop(open && attach >= 0 ? (v) => take(v[0]) : null)
  const state = (state: Task['state'], later: number | null, said: string) => { const was = { id: t.id, state: t.state, later: t.later }; if (state === 'done') { sound.done(); bed.ring(2.4) } void doing('task_set', { id: t.id, state, later }).then(() => toast(`${said}: ${t.title}`, { undo: () => void doing('task_set', was) })) }
  return (
    <div className={`row ${done ? 'gone' : ''}`} style={{ alignItems: 'start' }}>
      <span className={`tile ${done || put ? '' : 'hot'}`}><Icon n={t.state === 'done' ? 'check' : taskIcon[t.kind] ?? 'hand'} /></span>
      <div><button type="button" className="plain" aria-expanded={open} onClick={toggle}><b>{t.title}</b></button><small>{t.why}</small>
        {open && !done && <div className="body rise" style={{ gap: 14, paddingTop: 14 }}>
          {t.steps.length > 0 && <ol className="steps">{t.steps.map((s) => <li key={s}><span>{s}</span></li>)}</ol>}
          {t.exact.map(([n, v]) => <div key={n}><small>{n}</small><Path>{v}</Path></div>)}
          <SetupNotes title={t.title} />
          {attach >= 0 && (file ? <div className="box"><Status k={file.signer ? 'ok' : 'warn'}>{file.file}, {file.signer ? `signed by ${file.signer}` : 'not signed by anyone'}</Status><p className="note">{file.signer ? 'Windows confirms who made it. ' : 'Nobody vouches for this file. Use it only if you know where it is from. '}Its <Learn of="hash">fingerprint</Learn> is <code>{file.hash.slice(0, 16)}</code>.</p><div className="line"><Btn kind="main" small icon="check" onClick={() => void press(attach, { path: file.path, hash: file.hash })}>I trust it, use it</Btn><Btn small kind="quiet" onClick={() => setFile(null)}>Choose another</Btn></div></div>
            : <button type="button" className="drop" onClick={() => void pickFile(t.title).then((x) => { if (x) take(x) })}><Icon n="file" size={28} /><b>Drop the file here, or choose it</b></button>)}
          <div className="line">{t.buttons.map((b, i) => b.does !== 'attach' && <Btn key={b.label} small icon={b.does === 'uninstall' ? 'bin' : b.does === 'save_task' ? 'file' : 'open'} off={busy && 'One moment'} onClick={() => void press(i)}>{b.label}</Btn>)}</div>
          <Oops e={err} />
          {t.if_skipped && <p className="note"><b>If you skip it:</b> {t.if_skipped}</p>}
        </div>}
        {!open && !done && t.if_skipped && <small><b>If you skip it:</b> {t.if_skipped}</small>}
        {!done && <div className="line" style={{ paddingTop: 12 }}>
          {!open && <Btn small onClick={toggle}>Show me how</Btn>}
          {t.run && t.step ? <Btn small kind={open ? 'main' : 'plain'} icon="retry" tip="Looks whether it works now" onClick={() => void act(async () => { await ask('check_again', { run: t.run, step: t.step }) }, 'Looked again.')}>Check again</Btn> : <Btn small kind={open ? 'main' : 'plain'} icon="check" onClick={() => state('done', null, 'Done')}>I did it</Btn>}
          {!put && <Btn small kind="quiet" onClick={() => state('open', Math.round(Date.now() / 1000) + 86400, 'I’ll bring it back tomorrow')}>Remind me later</Btn>}
          <Btn small kind="quiet" onClick={() => state('skipped', null, 'Skipped')} tip={t.if_skipped || undefined}>Skip</Btn></div>}
      </div>
      <span className="end">{done ? <><Status k={t.state === 'done' ? 'ok' : 'off'}>{t.state === 'done' ? 'Done' : 'Skipped'}</Status><Btn small kind="quiet" onClick={() => void doing('task_set', { id: t.id, state: 'open', later: null })}>Open again</Btn></> : put ? <Status k="wait">Until {when(put)}</Status> : null}</span>
    </div>
  )
}

// ---- What only this PC has ---------------------------------------------------------------------

function Lost() {
  const f = useAsk<any>('found'), l = (f.v?.report.lost ?? []) as { id: string; name: string; detail: string; reason: string; bytes: number; accepted: boolean; key: boolean }[], items = new Map<string, Item>((f.v?.items ?? []).map((i: Item) => [i.id, i])), open = l.filter((x) => !x.accepted)
  return (
    <Page title={open.length ? 'Only here.' : 'Nothing is only here.'} kicker={<Crumb to="home/wipe">Is it safe to wipe?</Crumb>} scene={['hand', { pose: open.length ? 'point' : 'up', gesture: 'nod' }]} lead={open.length ? 'No backup has these. A wipe would destroy them.' : 'Everything worth keeping is in a backup, or you said you can lose it.'}
      foot={open.length > 0 && <><Btn kind="main" icon="backups" onClick={(e) => { void doing('choose', { ids: open.filter((x) => items.has(x.id) && !x.key).map((x) => x.id), on: true }); go('backups/new/run', e) }}>Take all of them into a backup</Btn></>}>
      {!f.v && (f.err ? <Oops e={f.err}><Btn small {...link('backups/new/scan')}>Look around</Btn></Oops> : <Wait />)}
      <LostRows l={l} items={items} />
    </Page>
  )
}
function LostRows({ l, items }: { l: { id: string; name: string; reason: string; bytes: number; accepted: boolean; key?: boolean }[]; items: Map<string, Item> }) {
  const [n, setN] = useState(60)
  const accept = (id: string, name: string, on: boolean) => void doing('accept', { ids: [id], off: !on }).then(() => { if (on) toast(`You can lose ${name}. It stays in the report.`, { undo: () => accept(id, name, false) }) })
  return <div className="rows">{l.slice(0, n).map((x) => {
    const i = items.get(x.id)
    return <div className={`row ${x.accepted ? 'gone' : ''}`} key={x.id}><span className={`tile ${x.accepted ? '' : 'hot'}`}><Icon n={i ? kindIcon[i.kind] : 'folder'} /></span><span><b>{x.name}</b><small>{x.reason}</small>{i?.location && <small className="mono">{i.location}</small>}</span>
      <span className="end"><span className="note num">{size(x.bytes)}</span>{!x.accepted && x.id === 'area:app-data' ? <Btn small {...link('pc/found?tab=unsure')}>Look at them</Btn> : !x.accepted && x.key ? <Btn small kind="main" {...link('vault/keys')}>See your keys</Btn> : !x.accepted && <Btn small kind="main" onClick={() => void act(async () => { if (i && i.location) { await ask('choose', { ids: [x.id], on: true }) } else await ask('add_item', { path: x.name }) }, `${x.name} goes into the next backup.`)}>Back it up</Btn>}<Btn small kind="quiet" pressed={x.accepted} onClick={() => accept(x.id, x.name, !x.accepted)} tip="It leaves this list, but stays in the report">{x.accepted ? 'Accepted' : 'I can lose it'}</Btn></span></div>
  })}{l.length > n && <div className="more"><Btn small onClick={() => setN(n + 200)}>Show more of {l.length}</Btn></div>}</div>
}

// ---- Passwords -------------------------------------------------------------------------------

interface Work { id: string; way: 'take' | 'give'; browser: string; name: string; profile: string; page: string; folder: string; files: string[]; entries: number; left: string[] }
const browsers: Record<string, string> = { chrome: 'Google Chrome', edge: 'Microsoft Edge', brave: 'Brave', vivaldi: 'Vivaldi', opera: 'Opera', chromium: 'Chromium', firefox: 'Firefox' }

/** Moves passwords from a browser into the vault, or back. The person proves who they are only to the browser. */
function Passwords() {
  const p = useParams(), a = useAsk<{ works: Work[]; left: string[]; done: Record<string, number> }>('pass_list'), f = useAsk<any>('found')
  const [id, setId] = useState(p.get('id') ?? ''), work = a.v?.works.find((w) => w.id === id), profiles = ((f.v?.items ?? []) as Item[]).filter((i) => i.kind === 'browser')
  const [result, setResult] = useState<any>(null), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy(), give = p.get('way') === 'give' || work?.way === 'give'
  const begin = (cmd: string, args: object) => wait(async () => { setErr(null); if (!(await unlocked())) return; try { const w = await ask<Work>(cmd, args); bump(); setId(w.id); setResult(null) } catch (e) { setErr(fault(e)) } })
  const end = (w: Work) => void doing('pass_end', { id: w.id }).then(() => { setId(''); setResult(null) })
  const step = result ? 3 : !work ? 0 : 1
  const found = useAsk<{ path: string; count: number; skipped: number; private: boolean; cloud: boolean }[]>(work?.way === 'take' && !result ? 'pass_found' : null, { id })
  useEffect(() => { if (work?.way !== 'take' || result) return; const t = setInterval(() => void found.again(), 2500); return () => clearInterval(t) }, [work, result, found])
  const file = found.v?.[0], at = file && step === 1 ? 2 : step
  const take = (path: string) => wait(async () => { setErr(null); if (!(await unlocked())) return; try { const r = await ask('pass_take', { id, file: path }); sound.wave(0.5); bed.ring(2); setResult(r); bump() } catch (e) { setErr(fault(e)) } })
  useDrop(work?.way === 'take' && !result ? (v) => void take(v[0]) : null)
  const name = work ? work.name || browsers[work.browser] || work.browser : ''
  const says = give ? ['Back into the browser.', `Your turn, in ${name}.`, '', 'Done.'] : ['Browsers will hand them over.', `Your turn, in ${name}.`, 'Got the file.', 'In the vault.']
  return (
    <Page title={says[at]} kicker={<Crumb to={give ? 'home/tasks' : 'home'}>{give ? 'Tasks' : 'Home'}</Crumb>} scene={['hand', at === 0 ? { pose: 'one', gesture: 'nod' } : at === 1 ? { pose: 'open', gesture: 'tap' } : at === 2 ? { pose: 'three', gesture: 'nod' } : { pose: 'fist', gesture: 'nod' }]}
      foot={work && !result ? (work.way === 'give' ? <><Btn kind="main" icon="check" onClick={() => { void (async () => { await doing('pass_end', { id }, 'The readable file is deleted.'); setResult({ given: work.entries }) })() }}>I imported them</Btn><Btn icon="open" onClick={() => void doing('pass_page', { id })}>Open {name} again</Btn><Btn kind="quiet" onClick={() => end(work)}>Cancel</Btn></>
        : <>{file ? <Btn kind="main" icon="vault" off={busy && 'It is being encrypted'} onClick={() => void take(file.path)}>Encrypt into the vault</Btn> : <Btn icon="file" onClick={() => void pickFile('The passwords your browser saved', [{ name: 'CSV', extensions: ['csv'] }]).then((x) => { if (x) void take(x) })}>I saved it somewhere else</Btn>}<Btn icon="open" onClick={() => void doing('pass_page', { id })}>Open {name} again</Btn><Btn kind="quiet" onClick={() => end(work)}>Cancel</Btn></>)
        : result ? <><Btn kind="main" onClick={() => { setResult(null); setId('') }}>{give ? 'Finish' : 'Another browser'}</Btn>{!give && <Btn {...link('vault')}>See the vault</Btn>}</> : undefined}>
      <ol className="stepper" aria-label="Progress">{(give ? ['Get ready', 'Import', 'Done'] : ['Get ready', 'Export', 'Check', 'Locked away']).map((t, i) => { const k = give && at === 3 ? 2 : at; return <li key={t} className={i === k ? 'on' : i < k ? 'past' : ''} aria-current={i === k ? 'step' : undefined}><i />{t}</li> })}</ol>
      <Oops e={err ?? a.err} />
      {at === 0 && (a.v?.left.length ?? 0) > 0 && <div className="box"><Status k="bad">Readable password files are lying around</Status>{a.v!.left.map((x) => <div className="line" key={x}><code className="grow">{x}</code><Btn small kind="bad" icon="bin" onClick={() => void confirm({ title: 'Delete this file?', text: <><code>{x}</code><p>It is overwritten and removed, and can’t be brought back.</p></>, yes: 'Delete it', bad: true }).then((y) => { if (y) void doing('pass_shred', { path: x }, 'Gone.') })}>Delete it</Btn></div>)}</div>}
      {at === 0 && (give ? <>
        <p>Iterum writes a file only you can read, opens the browser’s import page, and deletes the file when you’re done.</p>
        <GiveForm start={(browser, profile, name) => void begin('pass_give_begin', { browser, profile, name })} browser={p.get('browser') ?? ''} profile={p.get('profile') ?? ''} busy={busy} /></>
        : <><p>Browsers lock passwords to this PC, so copying their file would give you locked boxes. Exporting works, and takes about a minute. <Learn of="browser passwords" /></p>
          {(a.v?.works.length ?? 0) > 0 && <div className="rows">{a.v!.works.map((w) => <RowOf key={w.id} icon="globe" hot title={`${w.name || browsers[w.browser]} is not finished`} sub={w.way === 'take' ? 'Waiting for the file it exports' : 'Waiting for you to import'} onClick={() => setId(w.id)} />)}</div>}
          <div className="rows">{profiles.map((i) => { const ok = a.v?.done[i.id]; return <RowOf key={i.id} icon={ok ? 'check' : 'globe'} title={i.name} sub={ok ? `Dealt with, ${ago(ok)}` : i.detail || i.why[0]} end={<><Btn small kind={ok ? 'plain' : 'main'} icon="open" off={busy && 'One moment'} onClick={() => void begin('pass_take_begin', { browser: i.facts.browser, profile: i.facts.profile ?? '', name: i.name })}>{ok ? 'Once more' : 'Export'}</Btn><Btn small kind="quiet" pressed={!!ok} tip="For passwords that sync with an account, or that you don’t need" onClick={() => void doing('pass_done', { item: i.id, on: !ok })}>{ok ? 'Not yet' : 'They sync already'}</Btn></>} /> })}</div>
          {f.v && !profiles.length && <Empty icon="globe" title="No browser found." actions={<Btn {...link('backups/new/scan')}>Look again</Btn>} />}
          {!f.v && f.err && <Oops e={f.err}><Btn small {...link('backups/new/scan')}>Look around</Btn></Oops>}</>)}
      {at === 1 && work && (work.way === 'take' ? <>
        <ol className="steps"><li><span>In {name}, choose <b>Export passwords</b>.{work.page && <> If its page didn’t open, type this into the address bar:</>}</span></li></ol>{work.page && <Path>{work.page}</Path>}
        <ol className="steps"><li><span><b>Windows asks for your PIN, not Iterum.</b> Iterum never asks for it.</span></li><li><span>Save the file in this folder:</span></li></ol><Path>{work.folder}</Path>
        <p className="note wait line spin"><Icon n="retry" size={14} />Waiting for the file. Iterum looks in that folder and in your Downloads. You can also drop it here.</p></>
        : <><p>{many(work.entries, 'password is', 'passwords are')} ready in this file. Iterum deletes it afterwards.</p>{work.files.map((x) => <Path key={x}>{x}</Path>)}
          <ol className="steps"><li><span>In {name}, open <b>Settings, Passwords</b> and choose <b>Import passwords</b>.{work.page && <> Its address is <code>{work.page}</code>.</>}</span></li><li><span>Pick the file above.</span></li><li><span>Come back here and say so.</span></li></ol>
          {work.left.length > 0 && <Fold title={`${work.left.length} can’t go into a browser`}><p>{list(work.left, 20)}</p></Fold>}</>)}
      {at === 2 && file && <div className="box"><p className="big">{num(file.count)} passwords found</p><Path>{file.path}</Path>{file.skipped > 0 && <Status k="warn">{many(file.skipped, 'row')} could not be read</Status>}{file.cloud && <Status k="bad">This folder syncs to the internet, so a readable copy may be online already. Change these passwords when you can.</Status>}<p className="note">Iterum doesn’t show the passwords or write them to a log.</p></div>}
      {at === 3 && (give ? <p>The readable file is deleted. Check one website to see that it works.</p> : <div className="rows">
        <RowOf icon="check" title={`${many(result.new, 'password')} encrypted`} sub={[result.same && `${num(result.same)} were there already`, result.differs && `${num(result.differs)} had another password, so both are kept`].filter(Boolean).join(', ') || 'They go into the next backup.'} end={<span />} />
        <RowOf icon={result.deleted ? 'bin' : 'bang'} hot={!result.deleted} title={result.deleted ? 'The readable file is deleted' : 'The readable file is still there'} sub={result.deleted ? 'It skipped the Recycle Bin.' : result.left?.join(', ') || 'Delete it yourself.'} end={<span />} /></div>)}
      {at === 3 && !give && <Fold title="What deleting can’t promise">On an SSD, traces of a deleted file can survive for a while. A drive locked with BitLocker takes care of that.</Fold>}
    </Page>
  )
}
function GiveForm({ start, browser, profile, busy }: { start: (b: string, p: string, n: string) => void; browser: string; profile: string; busy: boolean }) {
  const [b, setB] = useState(browser || 'edge')
  return <div className="line"><Select label="Browser" value={b} set={setB} options={Object.entries(browsers)} /><Btn kind="main" icon="open" off={busy && 'One moment'} onClick={() => start(b, profile, browsers[b])}>Get them ready</Btn></div>
}

// ---- Wipe ------------------------------------------------------------------------------------

/** The passphrase, tried once more, so nobody finds out after the reset that it was another one. */
function Prove({ open, close, places }: { open: boolean; close: () => void; places: Place[] }) {
  const [id, setId] = useState(''), [text, setText] = useState(''), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy(), p = places.find((x) => x.id === id) ?? places[0]
  useEffect(() => { setText(''); setErr(null) }, [open])
  const go = () => wait(async () => { setErr(null); try { await ask('prove', { place: p.id, passphrase: text }); sound.done(); toast('That’s the one.'); bump(); close() } catch (e) { setErr(fault(e)); sound.wrong() } })
  return <Dialog open={open} close={close} title="Do you still know it?" foot={<><Btn kind="quiet" onClick={close}>Not now</Btn><Btn kind="main" off={busy ? 'It is being checked' : !text ? 'Type it first' : !p && 'There is no backup yet'} onClick={() => void go()}>Try it</Btn></>}>
    <form className="body" style={{ gap: 14 }} onSubmit={(e) => { e.preventDefault(); if (text && p) void go() }}>{places.length > 1 && <Select label="Which backup" value={p?.id ?? ''} set={setId} options={places.map((x) => [x.id, x.name])} />}<Field label={`Passphrase of ${p?.name ?? 'your backup'}`} type="password" value={text} set={setText} auto /><Oops e={err} title={err?.code === 'AUTH_REQUIRED' ? 'That isn’t it. Find it before you wipe anything.' : undefined} /><input type="submit" hidden /></form></Dialog>
}

function Wipe() {
  const v = useAsk<Verdict | null>('wipe'), f = useAsk<any>('found'), job = use((s) => (s.job?.kind === 'wipe' ? s.job : null)), places = usePlaces(), pr = useParams()
  const [prove, setProve] = useState(!!pr.get('prove')), [sheet, setSheet] = useState(false), started = useRef(false)
  const w = v.v ?? null, old = w && Date.now() / 1000 - w.time > 600, checking = live(job)
  useEffect(() => { if (v.v !== undefined && !started.current && !live(get().job) && (!w || old)) { started.current = true; if (get().e.scanned) void doing('wipe_check', {}) } }, [v.v]) // eslint-disable-line
  const items = new Map<string, Item>((f.v?.items ?? []).map((i: Item) => [i.id, i])), lost = ((f.v?.report.lost ?? []) as any[]).filter((x) => !x.accepted), blockers = w?.checks.filter((c) => c.must && !c.ok && !c.accepted) ?? [], good = w?.checks.filter((c) => c.ok) ?? [], worth = w?.checks.filter((c) => !c.must && !c.ok) ?? [], known = w?.checks.filter((c) => c.must && !c.ok && c.accepted) ?? []
  const ready = !!w && w.result !== 'not_ready' && !lost.length, most = Math.max(1, ...lost.map((x) => x.bytes))
  const [held, setHeld] = useState(0), [flat, setFlat] = useState(false), raf = useRef(0), val = useRef(0), down = useRef(false), auto = useRef(false), t0 = useRef(0), pressed = useRef(0)
  const marks = lost.slice(0, 14).map((x, i) => ({ x: 0.5 + 0.36 * Math.cos(i * 2.4) * Math.sqrt((i + 0.6) / 14), y: 0.5 + 0.36 * Math.sin(i * 2.4) * Math.sqrt((i + 0.6) / 14), size: 0.05 + 0.09 * Math.sqrt(x.bytes / most) }))
  const paint = () => bed.shape('wipe', { lost: marks, flat: val.current, word: val.current >= 1 && ready ? 'again' : undefined })
  useEffect(paint, [lost.length, ready]) // eslint-disable-line
  useEffect(() => () => cancelAnimationFrame(raf.current), [])
  const loop = (t: number) => {
    const dt = Math.min(0.05, (t - t0.current) / 1000); t0.current = t
    const on = down.current || auto.current
    val.current = Math.max(0, Math.min(1, val.current + (on ? dt / 1.15 : -dt / 0.35)))
    setHeld(val.current); paint()
    if (val.current >= 1) { down.current = auto.current = false; setFlat(true); bed.ring(lost.length ? 1.2 : 3.4); sound[ready ? 'done' : 'wrong'](); return }
    if (val.current > 0 || on) raf.current = requestAnimationFrame(loop)
  }
  const start = (a: boolean) => { if (flat) return; if (a) auto.current = true; else down.current = true; t0.current = performance.now(); cancelAnimationFrame(raf.current); raf.current = requestAnimationFrame(loop) }
  const release = () => { if (!down.current) return; down.current = false; if (performance.now() - pressed.current < 220) auto.current = true }
  const reset = () => { val.current = 0; setHeld(0); setFlat(false); bed.ring(1.6); requestAnimationFrame(paint) }
  const does = (c: Verdict['checks'][number]) => c.button && <Btn small onClick={(e) => (c.button!.with === 'wipe/passphrase' ? setProve(true) : c.button!.does === 'page' ? follow(c.button!.with, e) : void doing('open', { what: c.button!.with }))}>{c.button.label}</Btn>
  const row = (c: Verdict['checks'][number]) => <div className={`row ${c.accepted ? 'gone' : ''}`} key={c.id} style={{ alignItems: 'start' }}><Status k={c.ok ? 'ok' : c.must && !c.accepted ? 'bad' : 'warn'}><span className="vh">{c.ok ? 'Passed' : c.must ? 'Not done' : 'Worth a look'}</span></Status>
    <span><b>{c.title}</b><small>{c.text}</small>{c.list.length > 0 && <Fold title={many(c.count, 'thing')}><ul className="ticks lots">{c.list.map((x) => <li key={x}><Icon n="right" size={9} /><span>{x}</span></li>)}{c.count > c.list.length && <li>and {num(c.count - c.list.length)} more</li>}</ul></Fold>}</span>
    <span className="end">{!c.ok && does(c)}{!c.ok && c.can_accept && <Btn small kind="quiet" pressed={c.accepted} onClick={() => void doing('accept', { ids: [c.id], off: c.accepted }).then(() => doing('wipe_check', {}))}>{c.accepted ? 'Accepted' : 'I know'}</Btn>}</span></div>
  if (v.v !== undefined && !get().e.scanned) return <Page title="I haven’t looked yet." kicker={<Crumb to="home">Home</Crumb>} scene={['hand', { pose: 'point', gesture: 'nod' }]} lead="Iterum can only say what you would lose after it has seen what is here."><div className="line"><Btn kind="main" icon="search" {...link('backups/new/situation')}>Look around and back up</Btn></div></Page>
  return (
    <div className="page" style={{ gridTemplateColumns: 'minmax(0,1.1fr) minmax(0,1fr)' }}>
      <section className="panel" data-well aria-labelledby="page-title"><div className="scroll">
        <header className="head"><Crumb to="home">Home</Crumb>
          <Title id="page-title">{!w ? 'Checking.' : flat ? (lost.length ? 'This is what’s gone.' : ready ? 'And again.' : 'Almost flat.') : ready ? 'Ready to wipe.' : 'Not ready to wipe.'}</Title>
          <p className="lead" role="status">{!w ? 'Going through everything a wipe would touch.' : flat ? (lost.length ? `Everything else comes back. ${lost.length === 1 ? 'This one wouldn’t' : `These ${lost.length} wouldn’t`}.` : ready ? 'Nothing left standing. Everything you kept comes back.' : `Your files come back. ${blockers.length === 1 ? 'One thing is' : `${blockers.length} things are`} still open.`) : 'Press your PC flat and see what’s left standing. It’s only a picture. Nothing on your PC changes.'}</p></header>
        <div className="body">
          <Oops e={v.err ?? job?.error} />
          {checking && <Wait>{job.progress?.what || 'Checking'}</Wait>}
          {w && <>
            <div className="line">{flat ? <Btn icon="retry" onClick={reset}>Raise it again</Btn> : (
              <button type="button" className="hold btn" style={{ ['--held' as string]: held }} data-tip="A quick tap works too" aria-description="Shows what a reset would destroy. Nothing is changed."
                onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); pressed.current = performance.now(); start(false) }} onPointerUp={release} onPointerCancel={release}
                onClick={(e) => { if (e.detail === 0) start(true) }}><span className="face">Press and hold<small>Show me a wipe</small></span></button>)}<Btn kind="quiet" icon="retry" off={checking && 'It is being checked'} onClick={() => void doing('wipe_check', {})}>Check again</Btn></div>
            {lost.length > 0 && <div><p className="group">What you would lose if you wiped now</p><LostRows l={lost.slice(0, 8)} items={items} />{lost.length > 8 && <Btn small {...link('home/lost')}>See all {lost.length}</Btn>}</div>}
            {blockers.length > 0 && <div><p className="group">Still open</p><div className="rows">{blockers.map(row)}</div></div>}
            {worth.length > 0 && <div><p className="group">Worth a look <small>These don’t stop you</small></p><div className="rows">{worth.map(row)}</div></div>}
            {known.length > 0 && <div><p className="group">You know about these</p><div className="rows">{known.map(row)}</div></div>}
            <div><p className="group">Checked {ago(w.time)}</p><div className="rows">{good.map(row)}</div></div></>}
          <p className="note">Iterum never starts the reset itself. That button is in Windows, and it’s yours. <Learn of="reset">What it does</Learn></p>
        </div></div>
        <footer className="foot"><Btn icon="print" kind={ready ? 'main' : 'plain'} onClick={() => setSheet(true)}>Print the recovery sheet</Btn><Btn icon="usb" {...link('backups/usb')}>Make a Reset USB</Btn></footer>
      </section>
      <div className="apron"><div className="stage" data-stage /></div>
      <Prove open={prove} close={() => setProve(false)} places={places.v?.filter((p) => p.backups > 0) ?? []} />
      <Sheet open={sheet} close={() => setSheet(false)} />
    </div>
  )
}

/** The page for the drawer. Vault entries are on it only when somebody ticks them. */
export function Sheet({ open, close }: { open: boolean; close: () => void }) {
  const vault = use((s) => s.e.vault), all = useAsk<{ id: string; title: string; user: string }[]>(open && vault.open ? 'vault_list' : null), [on, setOn] = useState<string[]>([])
  useEffect(() => setOn([]), [open])
  return <Dialog open={open} close={close} title="A page for the drawer" foot={<><Btn kind="quiet" onClick={close}>Cancel</Btn><Btn kind="main" icon="print" onClick={() => void act(async () => { if (on.length && !(await unlocked(true))) return; print(await ask<string>('sheet', { entries: on })); close() })}>Print it</Btn></>}>
    <p>It says where your backups are, what to do on the new PC and what is still open. <b>Your passphrase and the recovery key are not on it.</b></p>
    {vault.open ? <Fold title={`Also print entries of the vault${on.length ? ` (${on.length})` : ''}`}><Status k="warn">They are printed readable. Anyone who finds the paper can use them.</Status><div className="lots" style={{ paddingTop: 10 }}>{all.v?.map((e) => <div key={e.id}><Check on={on.includes(e.id)} set={(v) => setOn(v ? [...on, e.id] : on.filter((x) => x !== e.id))} label={`${e.title}${e.user ? `, ${e.user}` : ''}`} /></div>)}</div></Fold> : vault.exists && <button type="button" className="link" onClick={() => void unlocked()}>Open the vault to add entries of it</button>}
  </Dialog>
}

export function HomePages({ at }: { at?: string }) {
  return at === 'tasks' ? <Tasks /> : at === 'passwords' ? <Passwords /> : at === 'wipe' ? <Wipe /> : at === 'lost' ? <Lost /> : <Home />
}
