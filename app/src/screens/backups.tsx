import { useEffect, useRef, useState } from 'react'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Fold, Page, Path, Pick, Plate, Seg, Select, Status, Switch, Tabs } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, pickFolder } from '../api'
import { Empty, JobButtons, Learn, Oops, Progress, RowOf, Wait, live, useJob, usePlaces } from '../parts'
import { act, change, confirm, doing, go, link, opened, to, toast, use, useAsk, useParams, useSettings, working } from '../store'
import type { Backup, Drive, Entry, Place, Schedule as Plan } from '../types'
import { ago, base, clock, day, days, list, many, num, size, when } from '../words'
import { useDrives } from './drives'
import { VersionsPage } from './versions'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Backups" value={at} set={(v) => go(v === 'list' ? 'backups' : 'backups/' + v)} tabs={[{ v: 'list', t: 'All backups' }, { v: 'inside', t: 'Look inside' }, { v: 'versions', t: 'One file' }, { v: 'compare', t: 'Compare' }, { v: 'usb', t: 'Reset USB' }, { v: 'schedule', t: 'Schedule' }]} />
export interface All { backups: Backup[]; closed: { place: string; name: string; error: { code: string; message: string } | null; known: any[] }[]; notes: { place: string; kind: string; text: string }[] }
export const useBackups = () => { const a = useAsk<All>('backups'); return { ...a, l: [...(a.v?.backups ?? [])].sort((x, y) => x.time - y.time) } }
export const nameOf = (b: { name: string; time: number }) => b.name || when(b.time)
const key = (b: Backup) => b.place + '|' + b.id

/** Places that are there but locked. Opening one shows its backups. */
export function Closed({ a }: { a: ReturnType<typeof useBackups> }) {
  const places = usePlaces()
  if (!a.v?.closed.length) return null
  return <div className="rows">{a.v.closed.map((c) => {
    const p = places.v?.find((x) => x.id === c.place), away = p && !p.connected
    return <RowOf key={c.place} icon={away ? 'usb' : 'key'} title={c.name} sub={`${away ? 'Not connected' : 'Locked'}${c.known.length ? `. It has ${many(c.known.length, 'backup')}, the newest from ${ago(Math.max(...c.known.map((k: any) => k.time)))}` : ''}`} end={away ? <Status k="off">Away</Status> : <Btn small icon="key" onClick={() => void opened(p)}>Open it</Btn>} />
  })}</div>
}

interface Alarm { time: number; place: string; place_name: string; before: string; after: string; pinned: boolean; files: number; kind: 'ruined' | 'renamed' | 'many'; ending: string; note: string; examples: string[] }
/** Many files changed in a way that programs do which hold them to ransom. */
function Alarmed({ a }: { a: Alarm }) {
  const sure = a.kind !== 'many'
  const well = async () => { if (!sure || await confirm({ title: 'Was that you?', yes: 'Yes, all is well', text: 'Say yes only if you know which program did it. After that, cleaning up works again.' })) void doing('alarm_over', {}, 'Good. The warning is gone.') }
  return (
    <div className="box" role="alert"><p className="big">{sure ? 'Something may be encrypting your files.' : 'Most of your files changed at once.'}</p>
      <p>{a.kind === 'renamed' ? <>{many(a.files, 'file')} now end in <b>{a.ending}</b>.</> : a.kind === 'ruined' ? 'Photos and documents that opened before no longer look like photos and documents.' : <>{many(a.files, 'file')} changed between two backups.</>} {a.note && <>Many folders also have a new file named <b>{a.note}</b>.</>}</p>
      {a.examples.length > 0 && <div>{a.examples.map((e) => <Path key={e}>{e}</Path>)}</div>}
      {sure && <p><b>If that wasn’t you:</b> disconnect this PC from the network and unplug your backup drive. Look for the program with a virus scanner. Restore only after it is gone.</p>}
      <p className="note">Noticed {when(a.time)}. Your older backups are untouched. {sure && 'The last one from before is kept for good, and nothing is cleaned up until you decide.'}</p>
      <div className="line"><Btn icon="search" {...link(to('backups/compare', { a: `${a.place}|${a.before}`, b: `${a.place}|${a.after}` }))}>See what changed</Btn><Btn icon="restore" {...link(to('restore/wizard/choose', { place: a.place, snapshot: a.before }))}>Restore from before</Btn><Btn kind="quiet" onClick={() => void well()}>That was me</Btn></div></div>
  )
}

function List() {
  const a = useBackups(), [small, setSmall] = useState(false), quick = a.l.filter((b) => b.quick && !b.trashed), whole = a.l.filter((b) => !b.quick), l = small || !whole.length ? a.l : a.l.filter((b) => !b.quick || b.pinned || b.damaged.length > 0), [pick, setPick] = useState(''), [on, setOn] = useState(''), places = usePlaces(), detailed = useSettings().look.detailed, alarm = useAsk<Alarm | null>('alarm').v
  const at = Math.max(0, l.findIndex((b) => key(b) === (on || pick))), i = (on || pick) && l.some((b) => key(b) === (on || pick)) ? at : l.length - 1, s = l[i], most = Math.max(1, ...l.map((b) => b.bytes))
  if (!a.v) return <Page title="Your backups." scene={['hand', { pose: 'open', lift: 0.14, gesture: 'still' }]} tabs={<SubTabs at="list" />}>{a.err ? <Oops e={a.err} /> : <Wait />}</Page>
  if (!l.length) return (
    <Page title={a.v.closed.length ? 'They’re locked.' : 'Nothing pressed yet.'} scene={['hand', { pose: 'open', lift: 0.14, gesture: 'still' }]} tabs={a.v.closed.length ? <SubTabs at="list" /> : undefined} lead={a.v.closed.length ? 'Open a place to see the backups in it.' : 'Your backups will stand here, one ridge for each. The first one takes the longest.'}>
      <Closed a={a} />
      <div className="line"><Btn kind="main" icon="backups" {...link('backups/new/situation')}>{a.v.closed.length ? 'New backup' : 'Make the first backup'}</Btn><Btn {...link('settings/storage')}>I have backups somewhere else</Btn></div></Page>)
  const mark = (b: Backup) => b.damaged.length ? <Status k="bad" tip="Part of it can’t be read any more. Iterum can try to repair it from other copies.">Damaged</Status> : b.problems ? <Status k="warn" tip="These files could not be read when it was made.">{many(b.problems, 'file')} missing</Status> : b.verified ? <Status k="ok" tip={`Read back and matched, ${ago(b.verified)}.`}>Checked</Status> : <Status k="wait" tip="Nobody read it back yet, so nobody knows for sure.">Not read back</Status>
  const bin = async (b: Backup) => { if (await confirm({ title: 'Throw this backup away?', text: `“${nameOf(b)}” waits 7 days before it is really deleted. Until then you can take it back.`, yes: 'Throw it away', bad: true })) void doing('trash', { place: b.place, id: b.id }).then(() => toast('It waits 7 days, then it goes.', { undo: () => void doing('untrash', { place: b.place, id: b.id }) })) }
  return (
    <Page wide title={many(l.length, 'backup') + '.'} scene={['range', { bars: l.map((b) => ({ v: 0.12 + 0.88 * (b.bytes / most), kind: b.damaged.length ? 'bad' : b.pinned ? 'pin' : undefined })), pick: i, onHover: undefined }]} tabs={<SubTabs at="list" />}
      tools={<Btn kind="main" icon="plus" {...link('backups/new/situation')}>New backup</Btn>}
      side={s && <Plate label="Selected backup"><p className="big">{s.name || day(s.time)}</p><p>{size(s.bytes)}, {many(s.files, 'file')}</p><p style={{ paddingTop: 6 }}>{mark(s)}</p></Plate>}>
      <Oops e={a.err} />
      {alarm && <Alarmed a={alarm} />}
      <Closed a={a} />
      {a.v.notes.map((n) => <Status k="warn" key={n.place + n.kind + n.text}>{places.v?.find((p) => p.id === n.place)?.name}: {n.text}</Status>)}
      <div className="rows" onPointerLeave={() => setOn('')}>{l.map((b, k) => (
        <div className={`row ${k === i ? 'sel' : ''} ${b.trashed ? 'gone' : ''}`} key={key(b)} onPointerEnter={() => setOn(key(b))}>
          <button type="button" className={`tile ${k === i ? 'hot' : ''}`} aria-label={`Select ${nameOf(b)}`} aria-pressed={k === i} onClick={() => { sound.press(); setPick(key(b)) }}><Icon n={b.damaged.length ? 'bang' : b.pinned ? 'star' : 'backups'} /></button>
          <span><b>{nameOf(b)}</b> {b.quick && <span className="note">Changes only</span>} {b.pinned && <span className="note">Kept for good</span>}<small>{b.name && `${when(b.time)}. `}{size(b.bytes)}, on {b.place_name}{b.computer && `, from ${b.computer}`}{b.trashed ? `. Goes on ${day(b.trashed + 14 * 86400)}` : ''}</small>{detailed && <small className="mono">{b.id}</small>}</span>
          <span className="end">{mark(b)}{b.trashed ? <Btn small icon="undo" onClick={() => void doing('untrash', { place: b.place, id: b.id }, 'It stays.')}>Keep it</Btn> : <>
            <Btn small {...link(to('backups/inside', { place: b.place, snapshot: b.id }))}>Look inside</Btn><Btn small icon="restore" {...link(to('restore/wizard/choose', { place: b.place, snapshot: b.id }))} label={`Restore ${nameOf(b)}`} tip="Restore from this one" />
            <Btn small icon="star" pressed={b.pinned} label={b.pinned ? 'Stop keeping it for good' : 'Keep it for good'} tip={b.pinned ? 'It is kept for good. Press to let the usual rules decide' : 'Cleaning up never removes it'} onClick={() => void doing('pin', { place: b.place, id: b.id, on: !b.pinned })} /><Btn small kind="quiet" icon="bin" label={`Throw away ${nameOf(b)}`} tip={b.pinned ? undefined : 'It waits 7 days first'} off={b.pinned && 'It is kept for good. Take the star off first'} onClick={() => void bin(b)} /></>}</span>
        </div>)).reverse()}</div>
      {quick.length > 0 && whole.length > 0 && <div className="box"><b>{many(quick.length, 'small one')} in between</b><p className="note">Saved soon after you changed something, last {ago(quick.at(-1)!.time)}. Those of the last day all stay, then one a day for a month.</p><div className="line"><Btn small pressed={small} onClick={() => setSmall(!small)}>{small ? 'Hide them' : 'Show them'}</Btn><Btn small icon="clock" {...link('backups/versions')}>Find a version of a file</Btn></div></div>}
    </Page>
  )
}

/** Which backup a page is about: from the address, or the newest. */
export function BackupSelect({ l, value, set, label = 'Which backup', extra = [] }: { l: Backup[]; value: string; set: (v: string) => void; label?: string; extra?: [string, string][] }) {
  return <Select label={label} value={value} set={set} options={[...[...l].reverse().map((b): [string, string] => [key(b), `${nameOf(b)}${b.name ? `, ${day(b.time)}` : ''} (${b.place_name})`]), ...extra]} />
}

// ---- Look inside -----------------------------------------------------------------------------

const folderArt = ['.........', '.###.....', '#########', '#oooooo.#', '#.......#', '#.......#', '#.......#', '#########']
const entryIcon = (e: Entry): IconName => (e.kind === 'folder' ? 'folder' : e.kind === 'online' ? 'cloud' : e.kind === 'link' ? 'link' : 'file')
interface Look { kind: 'text' | 'image' | 'pdf' | 'none'; text: string; mime: string; cut: boolean; why: string; bytes: string }

function Inside() {
  const p = useParams(), a = useBackups(), job = useJob('out'), l = a.l
  const here = l.find((b) => b.place === p.get('place') && b.id === p.get('snapshot')) ?? l.findLast((b) => !b.trashed), place = here?.place ?? '', snapshot = here?.id ?? '', location = p.get('location') ?? '', path = p.get('path') ?? ''
  const [q, setQ] = useState(''), [slow, setSlow] = useState(''), [see, setSee] = useState<Entry | null>(null), [ver, setVer] = useState<Entry | null>(null), [picks, setPicks] = useState<Map<string, Entry>>(new Map()), [most, setMost] = useState(300)
  useEffect(() => { const t = setTimeout(() => setSlow(q.trim()), 250); return () => clearTimeout(t) }, [q])
  useEffect(() => { setSee(null); setMost(300) }, [snapshot, location, path, slow]); useEffect(() => setPicks(new Map()), [snapshot])
  const f = useAsk<Entry[]>(here ? (slow ? 'look_search' : 'look') : null, { place, snapshot, location, path, ...(slow ? { text: slow } : {}) })
  const goTo = (x: Record<string, string>) => { setQ(''); go(to('backups/inside', { place, snapshot, ...x })) }
  const open = (e: Entry) => (e.kind === 'folder' ? goTo({ location: e.location, path: e.path }) : setSee(e))
  const id = (e: Entry) => e.location + '|' + e.path, tick = (e: Entry, on: boolean) => setPicks((m) => { const n = new Map(m); if (on) n.set(id(e), e); else n.delete(id(e)); return n })
  const out = async (v: Entry[], from = snapshot) => {
    const target = await pickFolder('Copy it to this folder')
    if (target) void working('look_out', { place, snapshot: from, picks: v.map((e) => ({ location: e.location, path: e.path })), to: target }, (r) => { sound.done(); setPicks(new Map()); toast(`${many(r.files, 'file')} copied${r.problems.length ? `, ${r.problems.length} could not be read` : ' and compared'}.`, { undo: () => void doing('show', { path: r.first || r.to }), undoText: 'Show me' }) })
  }
  const crumbs = path.split(/[\\/]/).filter(Boolean), rows = f.v ?? [], root = rows[0]?.was
  if (a.v && !here) return <Page title="Look inside." scene={['picture', { art: folderArt, bob: true }]} tabs={<SubTabs at="inside" />}><Closed a={a} />{!a.v.closed.length && <Empty icon="backups" title="There is no backup yet." actions={<Btn kind="main" {...link('backups/new/situation')}>Make one</Btn>} />}</Page>
  return (
    <Page title="Look inside." scene={['picture', { art: folderArt, bob: true }]} tabs={<SubTabs at="inside" />} lead="Open any backup like a folder. Looking never changes it."
      side={<Plate label="About this backup"><p className="big">{here ? nameOf(here) : ''}</p><p className="note">{here && `${size(here.bytes)} on ${here.place_name}. `}Only the parts you open are read, so a big online backup doesn’t have to download first.</p></Plate>}
      foot={picks.size > 0 ? <><Btn kind="main" icon="copy" onClick={() => void out([...picks.values()])}>Copy out {picks.size === 1 ? 'one' : String(picks.size)}</Btn><Btn kind="quiet" onClick={() => setPicks(new Map())}>Untick all</Btn></> : undefined}>
      <Oops e={a.err} />
      {live(job) && <div className="box"><Progress job={job} /><div className="line"><JobButtons job={job} /></div></div>}
      <div className="filters"><div className="field"><input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search by name" aria-label="Search this backup" /></div>{here && <BackupSelect l={l} value={key(here)} set={(v) => { const [x, y] = v.split('|'); go(to('backups/inside', { place: x, snapshot: y })) }} />}</div>
      {!slow && location && <nav className="crumbs" aria-label="Where you are"><button type="button" onClick={() => goTo({})}>This PC</button>{[(root && base(root.split(/[\\/]/).slice(0, -crumbs.length - 1).join('\\'))) || 'Folder', ...crumbs].map((c, i, all) => <span key={i}><Icon n="right" size={10} /> {i === all.length - 1 ? <span aria-current="page">{c}</span> : <button type="button" onClick={() => goTo({ location, path: crumbs.slice(0, i).join('/') })}>{c}</button>}</span>)}</nav>}
      <div className={see ? 'inside' : ''}>
        <div className="rows">{rows.slice(0, most).map((e) => (
          <div className={`row pickable ${see && id(see) === id(e) ? 'sel' : ''}`} key={id(e)}><Check hide on={picks.has(id(e))} set={(v) => tick(e, v)} label={`Pick ${e.name}`} /><span className="tile"><Icon n={entryIcon(e)} /></span>
            <button type="button" className="plain" onClick={() => { sound.press(); open(e) }}><b>{e.name}</b><small>{e.kind === 'folder' ? many(e.files, 'file') : e.modified ? when(e.modified) : ''}{slow && `, in ${e.was.replace(/[\\/][^\\/]*$/, '')}`}{e.kind === 'online' && '. Only its name is here: it was online and never downloaded'}</small>{e.problem && <span className="warnline"><Icon n="bang" size={11} />{e.problem}</span>}</button>
            <span className="end"><span className="note num">{size(e.size)}</span>{e.kind === 'file' && <Btn small kind="quiet" icon="clock" label={`Other versions of ${e.name}`} tip="Other versions" onClick={() => setVer(e)} />}<Btn small icon="copy" label={`Copy ${e.name} out`} tip="Copy it out of the backup" onClick={() => void out([e])} /></span></div>))}
          {rows.length > most && <div className="more"><Btn small onClick={() => setMost(most + 1000)}>Show more of {num(rows.length)}</Btn></div>}</div>
        {see && <Preview place={place} snapshot={snapshot} e={see} close={() => setSee(null)} />}
      </div>
      <Oops e={f.err}>{f.err?.code === 'AUTH_REQUIRED' && <Btn small icon="key" onClick={() => void ask<Place[]>('places').then((v) => opened(v.find((x) => x.id === place)))}>Open the place</Btn>}</Oops>
      {!f.v && !f.err && <Wait />}
      {f.v && !rows.length && <p>{slow ? `Nothing in this backup is called “${slow}”.` : 'This folder was empty.'}</p>}
      <Versions place={place} e={ver} close={() => setVer(null)} out={out} />
    </Page>
  )
}

function Preview({ place, snapshot, e, close }: { place: string; snapshot: string; e: Entry; close: () => void }) {
  const a = useAsk<Look>('look_preview', { place, snapshot, location: e.location, path: e.path }), v = a.v, src = v?.bytes ? `data:${v.mime};base64,${v.bytes}` : ''
  return (
    <aside className="look" aria-label={`Preview of ${e.name}`}><div className="line" style={{ justifyContent: 'space-between', flexWrap: 'nowrap' }}><b style={{ overflowWrap: 'anywhere' }}>{e.name}</b><button type="button" className="mini" aria-label="Close the preview" onClick={close}><Icon n="cross" size={13} /></button></div>
      {a.wait && !a.err && <Wait />}<Oops e={a.err} />
      {!a.wait && v && (v.kind === 'text' ? <pre tabIndex={0}>{v.text}</pre> : v.kind === 'image' ? <img src={src} alt={`Preview of ${e.name}`} /> : v.kind === 'pdf' ? <iframe src={src} title={e.name} /> : <p className="note">{v.why || 'There is no preview for this kind of file. Copy it out to open it.'}</p>)}
      {v?.cut && <p className="note">Only the beginning is shown.</p>}
      <p className="note">{size(e.size)}{e.modified ? `, changed ${when(e.modified)}` : ''}</p><Path>{e.was}</Path></aside>
  )
}

function Versions({ place, e, close, out }: { place: string; e: Entry | null; close: () => void; out: (v: Entry[], from: string) => Promise<void> }) {
  const a = useAsk<{ snapshot: string; time: number; modified: number; size: number }[]>(e ? 'look_versions' : null, { place, location: e?.location, path: e?.path }), l = a.v ?? []
  return (
    <Dialog open={!!e} close={close} title={e?.name ?? ''}>
      <Oops e={a.err} />{!a.v && !a.err && <Wait>Looking through all backups here.</Wait>}
      <div className="rows">{l.map((v, i) => <div className="row" key={v.snapshot}><span className="tile"><Icon n="clock" /></span><span><b>{when(v.modified || v.time)}, {size(v.size)}</b><small>{i === 0 ? 'The newest one here' : l[i - 1].size > v.size * 1.4 ? 'Much smaller than the next one' : l[i - 1].size * 1.4 < v.size ? 'Much larger than the next one. Something was removed after this' : `In the backup from ${day(v.time)}`}</small></span><Btn small icon="copy" onClick={() => { close(); void out([e!], v.snapshot) }}>Copy out</Btn></div>)}</div>
      {a.v && !l.length && <p>No other version is in this place.</p>}
      <p className="note">Files that stayed the same are listed once.</p>
    </Dialog>
  )
}

// ---- Compare ---------------------------------------------------------------------------------

interface Diff { rows: { group: string; change: 'added' | 'removed' | 'changed' | 'moved'; name: string; before: string; after: string; bytes: number; item: string | null; location: string | null; path: string | null }[]; counts: Record<string, number>; total: number }
const groups: [string, string][] = [['', 'Everything'], ['apps', 'Apps'], ['tools', 'Tools'], ['path', 'PATH'], ['variables', 'Variables'], ['settings', 'Settings'], ['drivers', 'Drivers'], ['startup', 'Startup'], ['files', 'Files'], ['other', 'Other']]
const changes: Record<string, [IconName, string]> = { added: ['plus', 'Added'], removed: ['minus', 'Gone'], changed: ['retry', 'Changed'], moved: ['arrow', 'Moved'] }

function Compare() {
  const a = useBackups(), l = a.l.filter((b) => !b.trashed && b.files > 0), scanned = use((s) => s.e.scanned), p = useParams(), [x, setX] = useState(p.get('a') ?? ''), [y, setY] = useState(p.get('b')?.split('|')[1] ?? ''), [g, setG] = useState(''), [n, setN] = useState(200)
  const one = l.find((b) => key(b) === x) ?? l.at(-2) ?? l.at(-1), same = l.filter((b) => b.place === one?.place), two = y || (scanned ? 'now' : same.filter((b) => b !== one).at(-1)?.id ?? ''), first = two !== 'now' && same.find((b) => b.id === two)
  const d = useAsk<Diff>(one && two && two !== one.id ? 'compare' : null, { place: one?.place, snapshot: one?.id, with: two })
  const rows = d.v?.rows.filter((r) => !g || r.group === g) ?? [], most = Math.max(1, ...l.map((b) => b.bytes)), ia = l.indexOf(one!), ib = first ? l.indexOf(first) : -1, per = (k: string) => d.v!.rows.filter((r) => r.group === k).length
  const back = async (r: Diff['rows'][number]) => { const target = await pickFolder('Copy the old one to this folder'); if (target) void working('look_out', { place: one!.place, snapshot: one!.id, picks: [{ location: r.location, path: r.path }], to: target }, (z) => { toast('It’s back, beside what you have now.', { undo: () => void doing('show', { path: z.first || z.to }), undoText: 'Show me' }) }) }
  return (
    <Page title="What changed?" scene={l.length ? ['range', { bars: l.map((b, i) => ({ v: (0.2 + 0.8 * (b.bytes / most)) * (i === ia || i === ib ? 0.9 : 0.36) })), picks: [ia, ib].filter((i) => i >= 0) }] : ['rest']} tabs={<SubTabs at="compare" />}
      side={<Plate label="Limits"><p className="note">A difference is a clue, not proof. Iterum can only compare what it recorded.</p></Plate>}>
      <Closed a={a} />
      {a.v && !l.length ? !a.v.closed.length && <Empty icon="backups" title="There is no backup yet." actions={<Btn kind="main" {...link('backups/new/situation')}>Make one</Btn>} /> : one && <>
        <div className="line"><BackupSelect label="Between" l={l} value={key(one)} set={(v) => { setX(v); setN(200) }} /><Select label="and" value={two} set={setY} options={[...[...same].reverse().map((b): [string, string] => [b.id, nameOf(b)]), ...(scanned ? [['now', `This PC, ${ago(scanned)}`] as [string, string]] : [])]} /></div>
        {two === one.id ? <div className="box"><p className="big">Same backup twice.</p><p>Nothing changed, as you’d hope. Pick two different ones.</p></div> : <>
          <Oops e={d.err} />{!d.v && !d.err && <Wait>Comparing.</Wait>}
          {d.v && <><Seg label="Show" value={g} set={(v) => { setG(v); setN(200) }} options={groups.filter(([k]) => !k || per(k)).map(([k, t]) => [k, k ? `${t} (${num(per(k))})` : t])} />
            <div className="rows">{rows.slice(0, n).map((r, i) => <div className="row" key={r.group + r.name + i}><span className="tile"><Icon n={changes[r.change][0]} /></span><span><b>{r.name}</b><small>{changes[r.change][1]}, {groups.find((z) => z[0] === r.group)?.[1]}{r.before && r.after ? <>. {r.before} → <b>{r.after}</b></> : r.before || r.after ? `. ${r.before || r.after}` : ''}</small></span><span className="end"><span className="num note">{r.bytes ? size(Math.abs(r.bytes)) : ''}</span>{r.change !== 'added' && r.location && r.path && <Btn small icon="undo" onClick={() => void back(r)}>Bring back</Btn>}</span></div>)}
              {rows.length > n && <div className="more"><Btn small onClick={() => setN(n + 1000)}>Show more of {num(rows.length)}</Btn></div>}</div>
            {!rows.length && <p>Nothing changed that Iterum recorded.</p>}{d.v.total > d.v.rows.length && <p className="note">{num(d.v.total - d.v.rows.length)} more changes are not listed.</p>}</>}
        </>}</>}
    </Page>
  )
}

// ---- Reset USB -------------------------------------------------------------------------------

const usbArt = ['..#####..', '..#.#.#..', '..#####..', '.#######.', '.#ooooo#.', '.#o...o#.', '.#ooooo#.', '.#######.', '..#####..']
let seen = ''
function Usb() {
  const drives = useDrives(), a = useBackups(), job = useJob('usb'), l = a.l.filter((b) => !b.trashed && b.files > 0), newest = l.at(-1), [load, setLoad] = useState<'essentials' | 'full' | 'without'>('essentials'), [at, setAt] = useState(''), [which, setWhich] = useState('')
  const last = useRef(job); last.current = job
  useEffect(() => () => { if (last.current?.ended) seen = last.current.id }, [])
  const b = l.find((x) => key(x) === which) ?? newest, sticks = drives.v?.drives.filter((d: Drive) => !d.volume.is_windows && ['removable', 'fixed'].includes(d.volume.kind) && d.volume.bitlocker !== 'locked') ?? [], stick = sticks.find((d) => d.volume.letter === at) ?? sticks.find((d) => d.volume.kind === 'removable'), use2 = b ? load : 'without'
  const what = { to: stick ? stick.volume.letter + '\\' : '', load: use2, ...(use2 !== 'without' && b ? { place: b.place, snapshot: b.id } : {}) }
  const need = useAsk<{ need: number; free: number }>(stick ? 'usb' : null, { ...what, only_size: true }), fits = !need.v || need.v.need <= need.v.free, done = job?.state === 'done' && job.id !== seen ? job.result : null, on = live(job)
  return (
    <Page title={done ? (done.left_out?.length ? 'Nearly ready.' : 'Pull it out.') : on ? 'Copying.' : 'One stick, after the reset.'} scene={['picture', { art: usbArt, bob: on }]} tabs={<SubTabs at="usb" />} lead={done ? 'Everything on it was read back and matches. Eject it in Explorer, then take it out.' : 'A fresh Windows may have no internet. This drive has what you need to begin.'}
      foot={on ? <JobButtons job={job} /> : done ? <><Btn kind="main" icon="open" onClick={() => void doing('show', { path: done.folder })}>Show it</Btn><Btn onClick={() => { seen = job!.id; go('backups'); go('backups/usb') }}>Make another</Btn></>
        : <><Btn kind="main" icon="usb" off={!stick ? 'Plug in a USB drive first' : !fits && 'It doesn’t fit on this drive'} onClick={() => void doing('usb', what)}>Copy to {stick?.volume.letter ?? 'the drive'}</Btn>{need.v && <span className="note">Needs {size(need.v.need)}, {size(need.v.free)} are free. Files already on it stay there.</span>}</>}>
      {on ? <Progress job={job} /> : done ? <>
        <div className="rows">{done.parts.map((x: any) => { const [n, s] = Array.isArray(x) ? x : [x.name, x.bytes]; return <RowOf key={n} icon="check" title={n} end={<span className="num note">{size(s)}</span>} /> })}</div>
        {done.left_out?.length > 0 && <div className="box"><b>Not on it</b><p>{list(done.left_out.map((x: any) => (typeof x === 'string' ? x : x.name)), 12)}</p></div>}
        {done.notes.map((x: string) => <Status k="warn" key={x}>{x}</Status>)}<Path>{done.folder}</Path></> : <>
        <Oops e={job?.state === 'failed' && job.id !== seen ? job.error : need.err} />
        {sticks.length ? <div className="rows">{sticks.map((d) => <label className="row pickable" key={d.identity + d.volume.letter}><input type="radio" name="stick" checked={d === stick} onChange={() => { sound.press(); setAt(d.volume.letter) }} aria-label={d.volume.letter} /><span className="tile"><Icon n={d.volume.kind === 'removable' ? 'usb' : 'disk'} /></span><span><b>{d.volume.letter} {d.volume.label}</b><small>{size(d.volume.free)} free of {size(d.volume.total)}</small>{d.fate !== 'stay' && d.volume.kind !== 'removable' && <span className="warnline"><Icon n="bang" size={11} />This drive may be erased with the PC.</span>}</span><span /></label>)}</div> : drives.v && <Empty icon="usb" title="No USB drive here.">Plug one in. It shows up by itself.</Empty>}
        <Pick label="What goes on it" value={use2} set={setLoad} options={[
          { v: 'essentials', icon: 'star', t: 'Iterum and the essentials', d: b ? 'Your backup with the apps, tools and settings you need first. Large folders stay in the big backup.' : 'Needs a backup first.' },
          { v: 'full', icon: 'backups', t: 'Iterum and the whole backup', d: b ? `All ${size(b.bytes)} of it. Then you need nothing else.` : 'Needs a backup first.' },
          { v: 'without', icon: 'tool', t: 'Only Iterum', d: 'The installer that works offline, the recovery tool, network drivers and the instructions.' }]} />
        {b && l.length > 1 && use2 !== 'without' && <BackupSelect l={l} value={key(b)} set={setWhich} />}
        <Closed a={a} /></>}
      <div className="warnline"><Icon n="bang" size={12} />This stick doesn’t install Windows. Microsoft’s tool for that erases the drive it uses, so take a second one. <Learn of="reset" /></div>
    </Page>
  )
}

// ---- Schedule --------------------------------------------------------------------------------

const calArt = ['.#.....#.', '#########', '#ooooooo#', '#########', '#.#.#.#.#', '#.......#', '#.#.#.o.#', '#########']
interface Due { schedule: Plan; next: number | null; due: { due: 'no' | 'yes' | 'waits'; why?: string }; place: { name: string; remembered: boolean } | null }
const blank = (place: string): Plan => ({ id: '', place, on: true, when: 'change', hour: 20, minute: 0, day: 6, idle_minutes: 0, after_minutes: 5, mains_only: true, unmetered_only: true, paused: '', last_try: 0, last_good: 0, last_error: '' })

function Schedule() {
  const a = useAsk<Due[]>('schedules'), places = usePlaces(), s = useSettings(), background = use((x) => x.start.background), l = a.v ?? [], usable = places.v?.filter((p) => p.can_write) ?? [], keep = s.backup.keep
  const add = async () => { const p = usable.find((x) => x.remembered) ?? usable[0]; if (p && (p.remembered || (await opened(p)))) void act(async () => { if (!p.remembered) await ask('place_remember', { id: p.id, on: true }); await ask('schedule_set', { schedule: blank(p.id) }) }, 'It runs by itself from now on.') }
  const keeps: Record<string, [string, typeof keep]> = { usual: ['Daily for a week, weekly for a month, monthly for a year', { last: 3, daily: 7, weekly: 4, monthly: 12 }], few: ['The last 5', { last: 5, daily: 0, weekly: 0, monthly: 0 }], many: ['Daily for a month, weekly for a year, monthly for 5 years', { last: 10, daily: 30, weekly: 52, monthly: 60 }] }
  const now = Object.entries(keeps).find(([, v]) => JSON.stringify(v[1]) === JSON.stringify({ last: keep.last, daily: keep.daily, weekly: keep.weekly, monthly: keep.monthly }))?.[0] ?? 'own', first = l.find((x) => x.schedule.on)
  return (
    <Page title={first ? (first.schedule.when === 'weekly' ? `Every ${days[first.schedule.day]}.` : first.schedule.when === 'daily' ? 'Every day.' : first.schedule.when === 'change' ? 'As you work.' : 'When it’s plugged in.') : 'Let it remember.'} scene={['picture', { art: calArt }]} tabs={<SubTabs at="schedule" />} lead="A backup you have to remember is one you’ll forget."
      foot={usable.length ? <Btn kind={l.length ? 'plain' : 'main'} icon="plus" onClick={() => void add()}>{l.length ? 'Another schedule' : 'Back up by itself'}</Btn> : undefined}>
      <Oops e={a.err ?? places.err} />
      {places.v && !usable.length && <Empty icon="usb" title="There is no place for backups yet." actions={<Btn kind="main" icon="plus" {...link('settings/storage')}>Add one</Btn>} />}
      {l.map((x) => <One key={x.schedule.id} x={x} places={usable} />)}
      {l.length > 0 && !background && <Status k="warn">Iterum has to run for this. <button type="button" className="link" {...link('settings/look')}>Let it start with Windows</button></Status>}
      <div className="line"><Select label="Keep" value={now} set={(v) => keeps[v] && void change({ backup: { keep: keeps[v][1] } })} options={[...Object.entries(keeps).map(([k, v]): [string, string] => [k, v[0]]), ...(now === 'own' ? [['own', `Last ${keep.last}, ${keep.daily} days, ${keep.weekly} weeks, ${keep.monthly} months`] as [string, string]] : [])]} /></div>
      <p className="note">Old backups are never deleted straight away. You see the list first, in <button type="button" className="link" {...link('settings/storage')}>Storage</button>, then they wait 7 days.</p>
    </Page>
  )
}

function One({ x, places }: { x: Due; places: Place[] }) {
  const s = x.schedule, put = (w: Partial<Plan>) => void doing('schedule_set', { schedule: { ...s, ...w } }), at = `${String(s.hour).padStart(2, '0')}:${String(s.minute).padStart(2, '0')}`
  return (
    <div className="box"><Switch on={s.on} set={(on) => put({ on })} label={`To ${x.place?.name ?? 'a place that is gone'}`} note={!s.on ? 'Off' : x.due.due === 'waits' ? `Waits: ${x.due.why}` : x.due.due === 'yes' ? 'Starts in a moment' : x.next ? `Next: ${when(x.next)}` : s.when === 'connected' ? 'When the drive is plugged in, at most once a day' : ''} />
      <div className="line"><Select label="When" value={s.when} set={(w) => put({ when: w as Plan['when'] })} options={[['change', 'Soon after something changes'], ['daily', 'Every day'], ['weekly', 'Every week'], ['connected', 'When it’s plugged in']]} />{s.when === 'weekly' && <Select label="Day" value={String(s.day)} set={(d) => put({ day: +d })} options={days.map((d, i) => [String(i), d])} />}
        {s.when !== 'connected' && <div className="field"><label htmlFor={s.id + 't'}>{s.when === 'change' ? 'Whole one at' : 'Time'}</label><input id={s.id + 't'} type="time" defaultValue={at} onBlur={(e) => { const [h, m] = e.target.value.split(':').map(Number); if (!Number.isNaN(h) && e.target.value !== at) put({ hour: h, minute: m }) }} /></div>}
        {places.length > 1 && <Select label="Where" value={s.place} set={(place) => put({ place })} options={places.filter((p) => p.remembered || p.id === s.place).map((p) => [p.id, p.name])} />}</div>
      {s.when === 'change' && <><Select label="Wait until it was quiet for" value={String(s.after_minutes)} set={(v) => put({ after_minutes: +v })} options={[['1', '1 minute'], ['5', '5 minutes'], ['15', '15 minutes'], ['60', '1 hour']]} /><p className="note">Your folders, projects and saved games are followed, and only what changed is saved. Once a day everything is, with apps and settings. <Learn of="changes">More about this</Learn></p></>}
      <Fold title="Only when"><Switch on={s.mains_only} set={(mains_only) => put({ mains_only })} label="The PC is plugged in" /><Switch on={s.unmetered_only} set={(unmetered_only) => put({ unmetered_only })} label="The connection isn’t metered" note="Only matters for online places." /><Switch on={s.idle_minutes > 0} set={(v) => put({ idle_minutes: v ? 10 : 0 })} label="Nobody has used the PC for 10 minutes" /></Fold>
      {x.place && !x.place.remembered && <Status k="bad">Windows doesn’t have the key for this place, so it can’t run by itself.</Status>}
      {s.paused && <Status k="wait">{s.paused}</Status>}
      {s.last_error && <Status k="bad">Last time: {s.last_error}</Status>}{s.last_good > 0 && <span className="note">Last worked {ago(s.last_good)}, at {clock(s.last_good)}.</span>}
      <div className="line"><Btn small icon="play" onClick={() => void act(async () => { await ask('backup', { place: s.place, scan: true, check: 'new' }); go('backups/new/run') })}>Run it now</Btn><Btn small kind="quiet" icon="bin" onClick={() => void doing('schedule_remove', { id: s.id }).then(() => toast('It won’t run any more.', { undo: () => void doing('schedule_set', { schedule: s }) }))}>Remove</Btn></div></div>
  )
}

export function BackupPages({ at }: { at?: string }) {
  return at === 'versions' ? <VersionsPage tabs={<SubTabs at="versions" />} /> : at === 'inside' ? <Inside /> : at === 'compare' ? <Compare /> : at === 'usb' ? <Usb /> : at === 'schedule' ? <Schedule /> : <List />
}
