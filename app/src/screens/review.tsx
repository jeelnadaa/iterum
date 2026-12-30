// What was found on this PC, and what of it goes into a backup. Used by the wizard, by My PC and by Rescue.
import { useEffect, useMemo, useState } from 'react'
import { Btn, Check, Fold, Path, Select, Status, Tabs } from '@/ui/kit'
import { Icon } from '@/ui/icons'
import { ask, pickFile, pickFolder } from '../api'
import { Empty, Learn, Term } from '../parts'
import { act, doing, link, to, toast, useAsk, useDrop, useParams } from '../store'
import type { Found, Item } from '../types'
import { ago, cap, coverage, groupName, kindIcon, kindName, list, many, returns, shared, size } from '../words'

type Order = 'precious' | 'large' | 'used' | 'name'
const groups: Item['group'][] = ['only', 'hard', 'unsure', 'again', 'junk']
const tabs: [string, string][] = [['all', 'Suggested'], ['apps', 'Apps'], ['mine', 'My apps'], ['dev', 'Developer tools'], ['files', 'Files and folders'], ['unsure', 'Not sure'], ['off', 'Skipped']]
const STEP = 60

export function useFound(from?: 'old') {
  const a = useAsk<Found>('found', from ? { from } : {})
  const room = useAsk<{ files: number; bytes: number; things: number }>(a.v ? 'preview_backup' : null, { ...(from ? { from } : {}), t: a.v?.time })
  return { ...a, from, bytes: room.v?.bytes ?? 0, things: room.v?.things ?? 0, files: room.v?.files ?? 0 }
}

export function Review({ r, compact }: { r: ReturnType<typeof useFound>; compact?: boolean }) {
  const p = useParams(), f = r.v!
  const [tab, setTab] = useState(p.get('tab') ?? 'all'), [q, setQ] = useState(p.get('q') ?? ''), [order, setOrder] = useState<Order>('precious'), [drive, setDrive] = useState('')
  const [mine, setMine] = useState<Record<string, boolean>>({}), [open, setOpen] = useState(p.get('item') ?? ''), [more, setMore] = useState<Record<string, number>>({})
  useEffect(() => setMine({}), [f])
  const on = (i: Item) => mine[i.id] ?? i.selected
  const byId = useMemo(() => new Map(f.items.map((i) => [i.id, i])), [f])
  const fresh = useMemo(() => new Set(f.new), [f])
  const states = useMemo(() => new Map(f.report.rows.map((x) => [x.id, x])), [f])
  const extra = r.from ? { from: r.from } : {}
  const choose = (ids: string[], v: boolean) => {
    setMine((m) => ({ ...m, ...Object.fromEntries(ids.map((i) => [i, v])) }))
    void doing('choose', { ids, on: v, ...extra })
    if (v || ids.length !== 1) return
    const i = byId.get(ids[0])!, users = i.used_by.map((u) => byId.get(u)).filter((u): u is Item => !!u && on(u))
    if (users.length) toast(`${list(users.map((u) => u.name))} ${users.length === 1 ? 'needs' : 'need'} ${i.name}. Without it, ${users.length === 1 ? 'it' : 'they'} won’t start.`, { bad: true, undo: () => choose(ids, true) })
  }
  const add = async (files: string[]) => act(async () => { for (const path of files) await ask('add_item', { path }); return files.length }, (n) => `Added ${many(n, 'thing')}.`)
  useDrop(r.from ? null : (v) => void add(v))

  const of = (t: string) => f.items.filter((i) => (t === 'all' ? on(i) || i.group === 'only' || i.group === 'hard' : t === 'off' ? !on(i) && i.group !== 'unsure' : i.tab === t))
  const t = q.trim().toLowerCase()
  const drives = [...new Set(f.items.map((i) => i.drive).filter(Boolean))].sort()
  let shown = (t && tab === 'all' ? f.items : of(tab)).filter((i) => (!drive || i.drive === drive) && (!t || `${i.name} ${i.detail} ${i.location} ${i.publisher} ${i.version}`.toLowerCase().includes(t)))
  const by: Record<Order, (a: Item, b: Item) => number> = { precious: (a, b) => b.bytes - a.bytes, large: (a, b) => b.bytes - a.bytes, used: (a, b) => (b.last_used ?? 0) - (a.last_used ?? 0), name: (a, b) => a.name.localeCompare(b.name) }
  shown = [...shown].sort(by[order])
  // Several versions of one thing stay together.
  const families = new Map<string, Item[]>()
  if (!t) for (const i of shown) if (i.family) families.set(i.family, [...(families.get(i.family) ?? []), i])
  for (const [k, v] of families) if (v.length < 2) families.delete(k)
  const rest = shown.filter((i) => !families.has(i.family))
  const parts = order === 'precious' ? groups.filter((g) => rest.some((i) => i.group === g)) : [null]
  const line = (i: Item) => <Line key={i.id} i={i} on={on(i)} set={(v) => choose([i.id], v)} open={open === i.id} toggle={() => setOpen(open === i.id ? '' : i.id)} fresh={fresh.has(i.id)} f={f} byId={byId} state={states.get(i.id)} old={!!r.from} />

  return (<>
    {!compact && <Tabs label="What was found" value={tab} set={(v) => { setTab(v); setMore({}) }} tabs={tabs.map(([v, n]) => ({ v, t: n, n: of(v).length }))} />}
    <div className="filters">
      <div className="field"><input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Find in this list" aria-label="Find in this list" /></div>
      {compact && <Select label="Show" hide value={tab} set={(v) => { setTab(v); setMore({}) }} options={tabs.map(([v, n]) => [v, `${n} (${of(v).length})`])} />}
      <Select label="Order" hide value={order} set={(v) => setOrder(v as Order)} options={[['precious', 'Most precious first'], ['large', 'Largest first'], ['used', 'Last used first'], ['name', 'By name']]} />
      {drives.length > 1 && <Select label="Drive" hide value={drive} set={setDrive} options={[['', 'All drives'], ...drives.map((d): [string, string] => [d, `Only ${d}`])]} />}
      {!r.from && <><Btn icon="folder" onClick={() => void pickFolder('Add a folder to every backup').then((x) => { if (x) void add([x]) })} tip="It stays part of every backup from now on">Add folder</Btn><Btn icon="file" onClick={() => void pickFile('Add a file to every backup').then((x) => { if (x) void add([x]) })}>Add file</Btn></>}
    </div>
    {(tab === 'all' || tab === 'dev') && [...families].map(([name, v]) => {
      const n = v.filter(on).length
      return <div className="box" key={name}><div className="line"><Check on={n === v.length} mixed={n > 0 && n < v.length} set={(x) => choose(v.map((i) => i.id), x)} label={`Every ${shared(v.map((i) => i.name), name)}`} hide /><b className="grow">{shared(v.map((i) => i.name), name)} <span className="note">{n} of {v.length} versions selected</span></b></div><div className="rows">{v.map(line)}</div></div>
    })}
    {parts.map((g) => {
      const l = rest.filter((i) => !g || i.group === g), key = g ?? 'all', n = more[key] ?? STEP
      return <section key={key}>{g && <p className="group">{groupName[g][0]} <small>{groupName[g][1]}</small></p>}<div className="rows">{l.slice(0, n).map(line)}
        {l.length > n && <div className="more"><Btn small onClick={() => setMore({ ...more, [key]: n + 200 })}>Show {Math.min(200, l.length - n)} more of {l.length - n}</Btn></div>}</div></section>
    })}
    {!shown.length && <Empty icon={t ? 'search' : 'check'} title={t ? `Nothing here is called “${q}”.` : 'Nothing here.'}>{t ? 'If it should be, add its folder yourself. Dropping it on this page works too.' : tab === 'off' ? 'You haven’t skipped anything.' : 'Nothing was found for this list.'}</Empty>}
    <Sure f={f} />
  </>)
}

function Line({ i, on, set, open, toggle, fresh, f, byId, state, old }: { i: Item; on: boolean; set: (v: boolean) => void; open: boolean; toggle: () => void; fresh: boolean; f: Found; byId: Map<string, Item>; state?: Found['report']['rows'][number]; old: boolean }) {
  const w = returns[i.returns]
  return (
    <div className={`row pickable ${on || i.kind === 'keys' ? '' : 'gone'}`}>
      {i.kind === 'keys' ? <span /> : <Check on={on} set={set} label={i.name} hide />}
      <span className="tile"><Icon n={kindIcon[i.kind] ?? 'file'} /></span>
      <button type="button" className="plain" onClick={toggle} aria-expanded={open} data-tip={open ? 'Close' : 'Show the details'}><b>{i.name}</b> {i.version && <span className="note">{i.version}</span>} {fresh && <Status k="warn" tip="It was not here at the last look.">New</Status>}
        <small>{i.why[0] ?? i.detail ?? kindName[i.kind]}</small>{i.location && <small className="mono">{i.location}</small>}
        {i.limits.length > 0 && <span className="warnline"><Icon n="bang" size={11} />{i.limits[0].text}</span>}</button>
      <span className="end" style={{ flexDirection: 'column', alignItems: 'flex-end', gap: 4 }}>{i.kind === 'keys' ? <Btn small icon="vault" tip="Keys are saved in your vault, not as ordinary files" {...link('vault/keys')}>See your keys</Btn> : <><span className="num">{i.bytes > 0 ? size(i.bytes) : ''}</span><Status k={w[1]} tip={w[2]}>{w[0]}</Status></>}</span>
      {open && <Details i={i} f={f} byId={byId} state={state} old={old} />}
    </div>
  )
}

const sources: Record<string, string> = { winget: 'WinGet', store: 'Microsoft Store', choco: 'Chocolatey', scoop: 'Scoop', github: 'GitHub', rustup: 'rustup', web: 'its maker’s page', saved: 'a saved installer' }
function Details({ i, f, byId, state, old }: { i: Item; f: Found; byId: Map<string, Item>; state?: Found['report']['rows'][number]; old: boolean }) {
  const t = { mode: null, policy: null, folders: [], installer: null, ...f.touched[i.id] }, change = (w: object) => void doing('touch', { id: i.id, with: { ...t, ...w } })
  const names = (ids: string[]) => list(ids.map((x) => byId.get(x)?.name ?? '').filter(Boolean), 6), repo = i.facts?.repository
  const app = i.kind === 'app' || i.kind === 'my_app' || i.kind === 'tool'
  return (
    <div className="under rise">
      {state && <div className="line"><Status k={coverage[state.state]?.[1] ?? 'wait'}>{coverage[state.state]?.[0] ?? state.state}</Status><span className="note">{state.reason}</span></div>}
      <ul className="ticks">{i.why.map((w) => <li key={w}><Icon n="right" size={9} /><span>{w}</span></li>)}</ul>
      {i.location && <Path>{i.location}</Path>}
      {i.limits.slice(1).map((l) => <span className="warnline" key={l.text}><Icon n="bang" size={11} />{l.text}</span>)}
      <p className="note">{[kindName[i.kind], i.publisher && `by ${i.publisher}`, i.signer ? `signed by ${i.signer}` : app && i.location ? 'not signed' : '', i.arch, i.last_used && `last used ${ago(i.last_used)}`, i.source.kind && `comes again from ${sources[i.source.kind] ?? i.source.kind}${i.source.id ? ` (${i.source.id})` : ''}`].filter(Boolean).join(', ')}</p>
      {i.needs.length > 0 && <p className="note"><b>Needs</b> {names(i.needs)}</p>}
      {i.used_by.length > 0 && <p className="note"><b>Needed by</b> {names(i.used_by)}</p>}
      {repo?.known && <p className="note"><b>Git</b> {repo.remotes?.length ? `${repo.branch || 'no branch'}, ${repo.changed + repo.untracked ? many(repo.changed + repo.untracked, 'change') + ' not committed' : 'nothing uncommitted'}, ${repo.unpushed ? many(repo.unpushed, 'commit') + ' not pushed' : 'everything pushed'}` : 'No remote. This is the only copy.'}</p>}
      {i.parts.length > 0 && <Fold title={`What is saved of it (${many(i.parts.length, 'folder')})`}><div className="rows">{i.parts.map((x) => <div className="row" key={x.location + x.path}><Icon n="folder" size={14} /><span><code>{x.path}</code><small>{cap(x.role.replace('_', ' '))}{x.exclude.length ? `. Left out: ${list(x.exclude)}` : ''}</small></span><span className="note num">{size(x.bytes)}</span></div>)}</div></Fold>}
      {!old && ['app', 'my_app'].includes(i.kind) && i.support !== 'full' && <p className="note">Iterum doesn’t know where this app keeps its settings. <button type="button" className="link" {...link(to('pc/watch', { name: i.name }))}>Find out together</button></p>}
      {!old && <div className="line">
        {app && i.version && <Select label="Which version comes back" value={i.policy} set={(policy) => change({ policy })} options={[['exact', `Exactly ${i.version}`], ['same_line', 'Newest of the same line'], ['latest', 'Newest of all']]} />}
        {i.kind === 'project' && repo?.remotes?.length > 0 && <Select label="How to save it" value={t.mode ?? i.facts?.mode ?? 'full'} set={(mode) => change({ mode })} options={[['full', 'Everything in the folder'], ['reference', 'Its address, and what isn’t pushed']]} />}
        {app && <Btn small icon="folder" tip="For portable apps that keep files elsewhere" onClick={() => void pickFolder(`A folder that belongs to ${i.name}`).then((x) => { if (x) void change({ folders: [...t.folders, x] }) })}>Add a folder to it</Btn>}
        {app && <Btn small icon="file" tip="It is saved with the backup and used if nothing else works" onClick={() => void pickFile(`The installer of ${i.name}`, [{ name: 'Installers', extensions: ['exe', 'msi', 'msix', 'appx', 'msixbundle', 'appxbundle', 'zip'] }]).then((x) => { if (x) void change({ installer: x }) })}>{t.installer ? 'Another installer' : 'Attach its installer'}</Btn>}
        {i.location && <Btn small kind="quiet" icon="open" onClick={() => void doing('show', { path: i.location })}>Show in Explorer</Btn>}
      </div>}
      {t.folders.length > 0 && <p className="note"><b>Also saved with it</b> {t.folders.map((x: string) => <button key={x} type="button" className="link" data-tip="Take it out again" onClick={() => change({ folders: t.folders.filter((y: string) => y !== x) })}>{x}</button>)}</p>}
      {t.installer && <p className="note"><b>Its installer</b> <code>{t.installer}</code> <button type="button" className="link" onClick={() => change({ installer: null })}>Take it out</button></p>}
    </div>
  )
}

function Sure({ f }: { f: Found }) {
  const closed = f.areas.reduce((n: number, a: any) => n + a.closed, 0)
  return (
    <Fold title="How sure is this list?">
      <p>{f.no_history ? 'Windows’ list of recently used files was off or empty, so “last used” is often missing.' : 'Windows’ list of recently used files was on, so “last used” is fairly good.'} {closed > 0 && `${many(closed, 'folder')} could not be opened, mostly because they belong to Windows or to someone else.`}</p>
      {f.notes.length > 0 && <ul className="ticks">{f.notes.map((n) => <li key={n.text}><Icon n="right" size={9} /><span>{n.text}</span></li>)}</ul>}
      <p className="note">Sizes of caches that <Term of="snapshot">a backup</Term> leaves out are not counted. <Learn of="online-only">About files that are only online</Learn></p>
    </Fold>
  )
}
