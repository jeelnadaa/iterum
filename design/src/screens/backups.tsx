import { useEffect, useRef, useState } from 'react'
import { bed } from '../bed/bed'
import { sound } from '../bed/sound'
import { blocks, diffs, found, inside, snapshots, volumes, type Volume } from '../data'
import { get, go, link, openDialog, set, toast, use } from '../store'
import { Btn, Dialog, Num, Page, Pick, Plate, Seg, Select, Status, Switch, Tabs } from '../ui/kit'
import { Icon, type IconName } from '../ui/icons'
import { Review, useReview } from './review'

const sub = [{ v: 'list', t: 'All backups' }, { v: 'inside', t: 'Look inside' }, { v: 'compare', t: 'Compare' }, { v: 'usb', t: 'Reset USB' }, { v: 'schedule', t: 'Schedule' }]
const SubTabs = ({ at }: { at: string }) => <Tabs label="Backups" tabs={sub} value={at} set={(v) => go(v === 'list' ? 'backups' : 'backups/' + v)} />
const bars = snapshots.map((s) => ({ v: 0.12 + ((s.s - 52) / 34) * 0.86, kind: s.bad ? 'bad' : undefined }))

function List() {
  const empty = use((s) => s.empty), [pick, setPick] = useState(snapshots.length - 1), [on, setOn] = useState(-1)
  if (empty) return <Page title="Nothing pressed yet." scene={['hand', { pose: 'open', lift: 0.14, gesture: 'still' }]} lead="Your backups will stand here, one ridge for each. The first one takes the longest."><div className="line"><Btn kind="main" icon="backups" onClick={(e) => { set({ empty: false }); go('backups/new/situation', e) }}>Make the first backup</Btn></div></Page>
  const show = on >= 0 ? on : pick, s = snapshots[show]
  return (
    <Page wide title={`${snapshots.length} backups.`} scene={['range', { bars, pick }]} tabs={<SubTabs at="list" />}
      tools={<Btn kind="main" icon="plus" {...link('backups/new/situation')}>New backup</Btn>}
      side={<Plate label="Selected backup"><p className="big">{s.d}</p><p>{s.s} GB, {s.n} apps</p><p style={{ paddingTop: 6 }}>{s.bad ? <Status k="bad">Finished: 2 items need attention</Status> : <Status k="ok">Complete and checked</Status>}</p></Plate>}>
      <div className="rows" onPointerLeave={() => setOn(-1)}>{snapshots.map((x, i) => (
        <div className={`row ${i === pick ? 'sel' : ''}`} key={x.d} onPointerEnter={() => setOn(i)}>
          <button type="button" className={`tile ${i === pick ? 'hot' : ''}`} aria-label={`Select ${x.d}`} aria-pressed={i === pick} onClick={() => { sound.press(); setPick(i) }}><Icon n={x.bad ? 'bang' : x.pin ? 'star' : 'backups'} /></button>
          <span><b>{x.d}</b> {x.pin && <span className="note">Pinned: before the new graphics card</span>}<small>{x.s} GB, {x.n} apps, on BACKUP-2</small></span>
          <span className="end">{x.bad ? <Status k="bad">2 need attention</Status> : <Status k="ok">Complete</Status>}<Btn small {...link('backups/inside')}>Look inside</Btn><Btn small icon="restore" {...link('restore/wizard/choose')} label={`Restore ${x.d}`} tip="Restore from this one" /></span>
        </div>)).reverse()}</div>
    </Page>
  )
}

function Inside() {
  const [q, setQ] = useState(''), [when, setWhen] = useState('21 Dec'), [ver, setVer] = useState(false)
  const list = inside.filter((f) => f.name.toLowerCase().includes(q.toLowerCase()))
  return (
    <Page title="Look inside." scene={['picture', { art: folderArt, bob: true }]} tabs={<SubTabs at="inside" />} lead="Open any backup like a folder. Looking never changes it."
      side={<Plate label="About this backup"><p className="note">Only the parts you open are read, so a big online backup doesn’t have to download first.</p></Plate>}>
      <div className="line"><div className="field grow"><input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search by name" aria-label="Search this backup" /></div><Select hide label="Which backup" value={when} set={setWhen} options={snapshots.map((s) => s.d).reverse()} /></div>
      <div className="rows" key={when}>{list.map((f) => <div className="row" key={f.name}><span className="tile"><Icon n={f.icon} /></span><span><b>{f.name}</b><small>{f.kind}</small></span><span className="end"><span className="note num">{f.size}</span>{f.icon === 'file' && <Btn small icon="clock" onClick={() => setVer(true)}>Versions</Btn>}{f.icon === 'vault' ? <Btn small {...link('vault')}>Unlock</Btn> : <Btn small icon="copy" onClick={() => toast(`${f.name} would be copied to the folder you choose.`)}>Copy out</Btn>}</span></div>)}</div>
      {!list.length && <p>Nothing in this backup is called “{q}”.</p>}
      <Dialog open={ver} close={() => setVer(false)} title="budget-2026.xlsx"><div className="rows">{['20 Dec, 84 KB', '14 Dec, 81 KB', '7 Dec, 79 KB', '30 Nov, 41 KB'].map((v, i) => <div className="row" key={v}><span className="tile"><Icon n="clock" /></span><span><b>{v}</b><small>{i === 0 ? 'Newest in a backup' : i === 3 ? 'Half the size. Something was removed after this.' : 'Changed'}</small></span><Btn small onClick={() => { setVer(false); toast('Restored beside the current file as “budget-2026 (14 Dec)”.') }}>Restore beside it</Btn></div>)}</div></Dialog>
    </Page>
  )
}
const folderArt = ['.........', '.###.....', '#########', '#oooooo.#', '#.......#', '#.......#', '#.......#', '#########']

function Compare() {
  const [a, setA] = useState('30 Nov'), [b, setB] = useState('21 Dec'), [f, setF] = useState<'all' | 'App' | 'Files' | 'PATH'>('all')
  const dates = snapshots.map((s) => s.d), list = diffs.filter((d) => f === 'all' || d.what === f), ia = dates.indexOf(a), ib = dates.indexOf(b)
  const mark = { Added: 'plus', Removed: 'minus', Changed: 'retry' } as Record<string, IconName>
  return (
    <Page title="What changed?" scene={['range', { bars: bars.map((x, i) => ({ v: i === ia || i === ib ? x.v * 0.85 : x.v * 0.34 })), picks: [ia, ib] }]} tabs={<SubTabs at="compare" />}
      side={<Plate label="Limits"><p className="note">A difference is a clue, not proof. Iterum can only compare what it recorded.</p></Plate>}>
      <div className="line"><Select label="Between" value={a} set={setA} options={dates} /><Select label="and" value={b} set={setB} options={[...dates, 'This PC now']} /></div>
      <Seg label="Show" value={f} set={setF} options={[['all', 'Everything'], ['App', 'Apps'], ['Files', 'Files'], ['PATH', 'PATH']]} />
      {a === b ? <div className="box"><p className="big">Same backup twice.</p><p>Nothing changed, as you’d hope. Pick two different dates.</p></div>
        : <div className="rows">{list.map((d) => <div className="row" key={d.name}><span className="tile"><Icon n={mark[d.k]} /></span><span><b>{d.name}</b><small>{d.k}, {d.what}</small></span><span className="end"><span className="num note">{d.d}</span>{d.what === 'Vault' ? <Btn small {...link('vault')}>Unlock</Btn> : d.k !== 'Added' && <Btn small icon="undo" onClick={() => go('restore/wizard/review')}>Bring back</Btn>}</span></div>)}</div>}
    </Page>
  )
}

function Usb() {
  const [v, setV] = useState(-1), t = useRef(0)
  useEffect(() => () => clearInterval(t.current), [])
  const start = () => { setV(0); t.current = window.setInterval(() => setV((x) => { if (x >= 100) { clearInterval(t.current); sound.done(); bed.ring(2); return 100 } return x + 2 }), 60) }
  const parts: [string, string][] = [['Iterum’s offline installer and recovery tool', '96 MB'], ['Network and storage drivers for this PC', '212 MB'], ['The essentials backup', '24.1 GB'], ['Recovery sheet, without passwords or keys', '1 MB'], ['“Start here” guide', '40 KB']]
  return (
    <Page title={v >= 100 ? 'Pull it out.' : 'One stick, after the reset.'} scene={['picture', { art: usbArt, bob: v >= 0 && v < 100 }]} tabs={<SubTabs at="usb" />} lead={v >= 100 ? 'Everything was read back and matches. It’s safe to remove.' : 'A fresh Windows may have no internet. This drive has what you need to begin.'}
      foot={v < 0 ? <><Btn kind="main" icon="usb" onClick={start}>Copy to G:</Btn><span className="note">G: USB, 58 GB free. Files already on it stay there.</span></> : v < 100 ? <div className="grow" role="status"><div className="track"><i style={{ transform: `scaleX(${v / 100})` }} /></div><p className="note num" style={{ paddingTop: 8 }}>{(v * 0.244).toFixed(1)} of 24.4 GB copied</p></div> : <Btn onClick={() => setV(-1)}>Make another</Btn>}>
      <div className="rows">{parts.map(([a, b], i) => <div className="row" key={a}><span className={`tile ${v >= (i + 1) * 20 ? 'hot' : ''}`}><Icon n={v >= (i + 1) * 20 ? 'check' : 'file'} /></span><span><b>{a}</b></span><span className="num note">{b}</span></div>)}</div>
      <div className="warnline"><Icon n="bang" size={12} />This stick doesn’t install Windows. Microsoft’s tool for that erases the drive it uses, so take a second one.</div>
    </Page>
  )
}
const usbArt = ['..#####..', '..#.#.#..', '..#####..', '.#######.', '.#ooooo#.', '.#o...o#.', '.#ooooo#.', '.#######.', '..#####..']

function Schedule() {
  const [on, setOn] = useState(true), [day, setDay] = useState('Every Sunday'), [plug, setPlug] = useState(true), [bat, setBat] = useState(false)
  return (
    <Page title="Every Sunday." scene={['picture', { art: calArt }]} tabs={<SubTabs at="schedule" />} lead="A backup you have to remember is one you’ll forget.">
      <div><Switch on={on} set={setOn} label="Back up by itself" note="Uses a key that Windows protects for your account." /><Switch on={plug} set={setPlug} label="Also when BACKUP-2 is plugged in" note="At most once a day." /><Switch on={bat} set={setBat} label="Run on battery" note="Off means it waits for mains power." /></div>
      <div className="line"><Select label="When" value={day} set={setDay} options={['Every day', 'Every Sunday', 'First day of the month']} /><Select label="Keep" value="Daily for a week, weekly for 3 months" set={() => {}} options={['Daily for a week, weekly for 3 months', 'Everything', 'The last 10']} /></div>
      <p className="note">Old backups are never deleted straight away. You see the list first, then they wait 14 days.</p>
    </Page>
  )
}
const calArt = ['.#.....#.', '#########', '#ooooooo#', '#########', '#.#.#.#.#', '#.......#', '#.#.#.o.#', '#########']

// ---- making a backup ---------------------------------------------------------------

const steps: [string, string][] = [['situation', 'Why'], ['drives', 'Drives'], ['scan', 'Look'], ['review', 'Review'], ['missed', 'Missed?'], ['limits', 'Limits'], ['run', 'Back up']]
const Stepper = ({ at }: { at: string }) => {
  const i = steps.findIndex((s) => s[0] === at)
  return <ol className="stepper" aria-label="Steps">{steps.map(([v, t], k) => <li key={v} className={k === i ? 'on' : k < i ? 'past' : ''} aria-current={k === i ? 'step' : undefined}>{k < i ? <button type="button" {...link('backups/new/' + v)}><i />{t}</button> : <span><i />{t}</span>}</li>)}</ol>
}
const Next = ({ to, back, children = 'Next' }: { to: string; back?: string; children?: string }) => <>{back && <Btn kind="quiet" icon="back" {...link('backups/new/' + back)}>Back</Btn>}<span className="gap" /><Btn kind="main" after="arrow" {...link('backups/new/' + to)}>{children}</Btn></>

let why = 'reset'
function Situation() {
  const [v, setV] = useState(why)
  return (
    <Page title="What’s about to happen?" kicker={<Stepper at="situation" />} scene={['hand', { pose: 'one', gesture: 'nod' }]} foot={<Next to="drives" />}>
      <Pick label="Situation" value={v} set={(x) => { why = x; setV(x) }} options={[
        { v: 'reset', icon: 'retry', t: 'I’m resetting this PC', d: 'C: gets erased. We’ll check the other drives.' }, { v: 'move', icon: 'pc', t: 'I’m moving to a new PC', d: 'Every drive in here is treated as left behind.' },
        { v: 'drive', icon: 'disk', t: 'I’m replacing a drive', d: 'Pick which one on the next page.' }, { v: 'regular', icon: 'clock', t: 'Nothing. Just in case.', d: 'No drive is assumed to be safe.' }]} />
    </Page>
  )
}

export function DriveList({ vols, setVols, onPick }: { vols: Volume[]; setVols: (v: Volume[]) => void; onPick: (id: string) => void }) {
  return <div className="drives">{['Disk 0', 'Disk 1', 'Disk 2'].map((d) => { const l = vols.filter((v) => v.disk === d); return (
    <section className="disk" key={d}><p><span>{d}</span><span>{l[0].kind}</span></p>{l.map((v) => (
      <div className="vol" key={v.id} onPointerEnter={() => onPick(v.id)} onFocus={() => onPick(v.id)}><strong>{v.letter}</strong><span><b>{v.name}</b><small> {v.used.toLocaleString('en-GB')} of {v.size.toLocaleString('en-GB')} GB used</small></span>
        <Seg label={`What happens to ${v.letter}`} value={v.stays} set={(s) => setVols(vols.map((x) => (x.id === v.id ? { ...x, stays: s } : x)))} options={[['erase', 'Erased'], ['stay', 'Staying'], ['unsure', 'Not sure']]} />
        {(v.note || v.stays === 'unsure') && <span className="warnline"><Icon n="bang" size={11} />{v.stays === 'unsure' ? 'Treated as if it gets erased.' : v.note}</span>}</div>))}</section>) })}</div>
}
export const cityOf = (vols: Volume[], pick: string) => ['city', { blocks: blocks.map((b) => ({ ...b, hot: vols.find((v) => v.id === b.id)!.stays !== 'stay' })), pick }] as ['city', Record<string, unknown>]

function Drives() {
  const [vols, setVols] = useState(volumes), [pick, setPick] = useState(''), f = vols.find((v) => v.id === 'f')!
  return (
    <Page title="Which drives go?" kicker={<Stepper at="drives" />} scene={cityOf(vols, pick)} lead="The coloured blocks get erased. Everything on them has to be somewhere else first."
      foot={<Next back="situation" to="scan">Look around</Next>}>
      <DriveList vols={vols} setVols={setVols} onPick={setPick} />
      {f.stays !== 'stay' && <div className="warnline s-bad"><Icon n="cross" size={12} />F: holds your backups. If it’s erased, they go with it.</div>}
    </Page>
  )
}

function Scan() {
  const [n, setN] = useState(bed.still ? found.length : 0)
  useEffect(() => { if (n >= found.length) return; const t = setTimeout(() => { setN(n + 1); if (n % 4 === 0) bed.tap(innerWidth * (0.68 + Math.random() * 0.28), innerHeight * (0.15 + Math.random() * 0.7), 1.1) }, 130 + (n % 5) * 45); return () => clearTimeout(t) }, [n])
  const done = n >= found.length, u = n / found.length
  return (
    <Page title={done ? 'Found all this.' : 'Having a look.'} kicker={<Stepper at="scan" />} scene={done ? ['hand', { pose: 'three', gesture: 'nod' }] : ['hand', { pose: 'open', gesture: 'tap' }]} lead={done ? 'Does it look right? You don’t have to remember anything, only check.' : 'You can keep working. File contents aren’t read, and nothing leaves this PC.'}
      foot={done ? <><Btn kind="quiet" icon="back" {...link('backups/new/drives')}>Back</Btn><span className="gap" /><Btn {...link('backups/new/limits')}>Back up everything recommended</Btn><Btn kind="main" after="arrow" {...link('backups/new/review')}>Review</Btn></> : <><Btn onClick={() => setN(found.length)}>Skip ahead</Btn><span className="note" role="status">Reading install records, folders and shortcuts</span></>}>
      <div className="tally"><div><strong><Num to={Math.round(41 * u)} /></strong><span>apps</span></div><div><strong><Num to={Math.round(3 * u)} /></strong><span>made or found by you</span></div><div><strong><Num to={Math.round(12 * u)} /></strong><span>projects</span></div><div><strong><Num to={Math.round(2 * u)} /></strong><span>things nobody can explain</span></div></div>
      <div className="rows">{found.slice(Math.max(0, n - 6), n).reverse().map((f) => <div className="row" key={f.id}><span className="tile"><Icon n={f.icon} /></span><span><b>{f.name}</b><small>{f.why}</small></span><span className="note num">{f.size}</span></div>)}</div>
    </Page>
  )
}

function ReviewStep() {
  const r = useReview()
  return (
    <Page title="Does this look right?" kicker={<Stepper at="review" />} scene={['hand', { pose: 'four', gesture: 'nod' }]} side={<Plate label="Room"><p className="big"><Num to={r.total} dp={1} /> GB</p><p className="note">to save. BACKUP-2 has 2,600 GB free.</p></Plate>}
      foot={<Next back="scan" to="missed" />}><Review r={r} /></Page>
  )
}

const prompts: [IconName, string, string][] = [['star', 'Photos', '9,310 photos on D:, and 6.2 GB in C:\\RAW that no backup has'], ['file', 'School or work', 'Thesis, CV and 3 folders in Documents'], ['play', 'Music and video projects', 'Nothing found'], ['app', 'Game saves', '6 games without cloud sync'], ['note', 'Notes', '14 sticky notes and 4 unsaved Notepad tabs'], ['licence', 'Licences', '1 in the vault, 1 missing'], ['key', 'Passwords or details to write down', '2 mail accounts in the vault']]
function Missed() {
  const [ok, setOk] = useState<string[]>([])
  return (
    <Page title="Did we miss anything?" kicker={<Stepper at="missed" />} scene={['hand', { pose: 'open', gesture: 'wave' }]} lead="These are the things people remember a day too late." foot={<Next back="review" to="limits">{ok.length ? 'Next' : 'Skip'}</Next>}>
      <div className="rows">{prompts.map(([i, t, d]) => { const on = ok.includes(t); return <div className="row" key={t}><span className={`tile ${on ? 'hot' : ''}`}><Icon n={on ? 'check' : i} /></span><span><b>{t}</b><small>{d}</small></span><span className="end">{t.startsWith('Pass') ? <Btn small {...link('vault/add')}>Write some down</Btn> : <Btn small kind="quiet" icon="plus" onClick={() => toast('A file window would open here.')}>Add more</Btn>}<Btn small pressed={on} onClick={() => setOk(on ? ok.filter((x) => x !== t) : [...ok, t])}>{on ? 'All there' : 'That’s all'}</Btn></span></div> })}</div>
    </Page>
  )
}

const limits: { h: string; k: 'bad' | 'warn' | 'wait'; l: [string, string][] }[] = [
  { h: 'Can’t be saved', k: 'bad', l: [['Discord', 'You’ll need to sign in again. Its login is locked to this PC.'], ['Website logins in Edge', 'You’ll need to sign in to websites again. Passwords are a separate task.'], ['2 passkeys', 'They live in this PC’s security chip. Add another passkey on your phone first.']] },
  { h: 'Partly saved', k: 'warn', l: [['Photo editor', 'We saved your brushes and settings, but not the licence.']] },
  { h: 'Saved, not tested', k: 'wait', l: [['label-printer.exe', 'We copied this app’s folder, but we don’t know if it will run on another PC.']] },
]
function Limits() {
  const [ok, setOk] = useState<string[]>([]), n = limits.reduce((s, g) => s + g.l.length, 0)
  return (
    <Page title="What won’t come back." kicker={<Stepper at="limits" />} scene={['hand', { pose: 'down', gesture: 'nod' }]} lead="Better to hear it now than after the reset."
      foot={<><Btn kind="quiet" icon="back" {...link('backups/new/missed')}>Back</Btn><span className="gap" />{ok.length < n && <Btn onClick={() => setOk(limits.flatMap((g) => g.l.map((x) => x[0])))}>I’m fine with all {n}</Btn>}<Btn kind="main" icon="backups" off={ok.length < n && `${n - ok.length} still need a yes from you`} {...link('backups/new/run')}>Start the backup</Btn></>}>
      {limits.map((g) => <section key={g.h}><p className="group"><Status k={g.k}>{g.h}</Status></p><div className="rows">{g.l.map(([a, b]) => { const on = ok.includes(a); return <div className={`row ${on ? 'gone' : ''}`} key={a}><span /><span><b>{a}</b><small>{b}</small></span><Btn small pressed={on} onClick={() => setOk(on ? ok.filter((x) => x !== a) : [...ok, a])}>{on ? 'Accepted' : 'That’s fine'}</Btn></div> })}</div></section>)}
    </Page>
  )
}

const parts: [IconName, string, number][] = [['folder', 'Files and folders', 57.9], ['app', '41 apps and their settings', 5.2], ['hand', '3 of your own apps', 0.1], ['code', '12 projects', 3.4], ['chip', 'WSL: Ubuntu 26.04', 18.4], ['vault', 'Vault', 0.1]]
const GB = parts.reduce((s, p) => s + p[2], 0)

function Run() {
  const [v, setV] = useState(0), [state, setState] = useState<'run' | 'pause' | 'done'>('run'), [stop, setStop] = useState(false), r = useRef(0)
  useEffect(() => { if (state !== 'run') return; r.current = window.setInterval(() => setV((x) => Math.min(GB, x + 0.55 + Math.random() * 0.5)), 90); return () => clearInterval(r.current) }, [state])
  useEffect(() => { if (v >= GB && state === 'run') { setState('done'); set({ vaultSaved: true }); bed.ring(4); sound.done(); if (get().update === 'waiting') { set({ update: 'ready' }); setTimeout(() => openDialog('update'), 1600) } } }, [v, state])
  let sum = 0
  if (state === 'done') return (
    <Page title="Got it. All of it?" scene={['hand', { pose: 'up', gesture: 'nod' }]} lead={<>85.1 GB is on BACKUP-2, read back and checked. <b>Almost all of it.</b> 5 things couldn’t come along.</>}
      foot={<><Btn kind="main" icon="hand" {...link('home/wipe')}>Is it safe to wipe?</Btn><Btn icon="file" {...link('backups/inside')}>Look inside</Btn></>}>
      <div className="tally">{([[41, 'apps', 'pc/found'], [3, 'of your own apps', 'pc/found'], [12, 'projects', 'pc/found'], [2, 'Python versions', 'pc/found'], [58, 'GB of files', 'backups/inside']] as const).map(([n, t, to]) => <button key={t} type="button" {...link(to)}><strong><Num to={n} /></strong><span>{t}</span></button>)}</div>
      <div><p className="group">What was not saved</p><div className="rows">{limits.flatMap((g) => g.l.map(([a, b]) => <div className="row" key={a}><Status k={g.k}><span className="vh">{g.h}</span></Status><span><b>{a}</b><small>{b}</small></span><small>{g.h}</small></div>))}</div></div>
    </Page>)
  const eta = Math.ceil((GB - v) / 8)
  return (
    <Page title={state === 'pause' ? 'Holding still.' : 'Hold still.'} kicker={<Stepper at="run" />} scene={['hand', { pose: 'open', fill: v / GB, gesture: 'still' }]} lead={state === 'pause' ? 'Nothing is lost. It goes on from here, even after a restart.' : 'Taking the shape of your PC. You can keep using it.'}
      foot={<><Btn kind="main" icon={state === 'pause' ? 'play' : 'pause'} onClick={() => setState(state === 'pause' ? 'run' : 'pause')}>{state === 'pause' ? 'Go on' : 'Pause'}</Btn><Btn kind="quiet" onClick={() => { setState('pause'); setStop(true) }}>Stop</Btn><span className="gap" /><span className="note num">{state === 'pause' ? 'Paused' : eta > 1 ? `About ${eta} minutes left` : 'Less than a minute left'}</span></>}>
      <div><p className="big num" role="status" aria-live="off">{v.toFixed(1)} of {GB.toFixed(1)} GB</p><div className="track" style={{ marginTop: 10 }} role="progressbar" aria-label="Backup" aria-valuenow={Math.round((v / GB) * 100)} aria-valuemin={0} aria-valuemax={100}><i style={{ transform: `scaleX(${v / GB})` }} /></div></div>
      <div className="rows">{parts.map(([i, t, s]) => { const a = sum; sum += s; const d = v >= sum, on = v > a && !d; return <div className={`row ${v <= a ? 'gone' : ''}`} key={t}><span className={`tile ${on ? 'hot' : ''}`}><Icon n={d ? 'check' : i} /></span><span><b>{t}</b><small className="num">{d ? 'Saved and read back' : on ? `${(v - a).toFixed(1)} of ${s} GB` : 'Waiting its turn'}</small></span><span className="num note">{s} GB</span></div> })}</div>
      <Dialog open={stop} close={() => setStop(false)} title="Stop this backup?" foot={<><Btn autoFocus onClick={() => { setStop(false); setState('run') }}>Keep going</Btn><Btn kind="bad" onClick={(e) => { setStop(false); go('backups', e); toast('Stopped. What was saved is reused next time.') }}>Stop it</Btn></>}><p>It won’t count as a backup until it’s finished. The {v.toFixed(1)} GB already copied stays on BACKUP-2 and is reused next time.</p></Dialog>
    </Page>
  )
}

export function BackupPages({ at, step }: { at?: string; step?: string }) {
  if (at === 'new') return { situation: <Situation />, drives: <Drives />, scan: <Scan />, review: <ReviewStep />, missed: <Missed />, limits: <Limits />, run: <Run /> }[step ?? 'situation'] ?? <Situation />
  return at === 'inside' ? <Inside /> : at === 'compare' ? <Compare /> : at === 'usb' ? <Usb /> : at === 'schedule' ? <Schedule /> : <List />
}
