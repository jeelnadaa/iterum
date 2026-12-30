// Making a backup, step by step. Every step can be skipped with what Iterum recommends.
import { useEffect, useMemo, useRef, useState } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Num, Page, Pick, Plate, Seg, Status } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, pickFolder } from '../api'
import { Elapsed, Good, JobButtons, Learn, Oops, Progress, RowOf, Term, Wait, live, part, placeAt, placeIcon, placeMark, useJob, useLeft, usePlaces } from '../parts'
import { act, change, confirm, doing, get, go, link, opened, to, use, useDrop, useSettings } from '../store'
import type { Item, Job, Place } from '../types'
import { ago, base, kindIcon, lasted, list, many, num, size } from '../words'
import { DriveList, cityOf, useDrives } from './drives'
import { NewPlace } from './place'
import { Review, useFound } from './review'

const steps: [string, string][] = [['situation', 'Why'], ['drives', 'Drives'], ['scan', 'Look'], ['review', 'Review'], ['missed', 'Missed?'], ['limits', 'Limits'], ['run', 'Back up']]
const Stepper = ({ at }: { at: string }) => {
  const i = steps.findIndex((s) => s[0] === at)
  return <ol className="stepper" aria-label="Steps">{steps.map(([v, t], k) => <li key={v} className={k === i ? 'on' : k < i ? 'past' : ''} aria-current={k === i ? 'step' : undefined}>{k < i ? <button type="button" {...link('backups/new/' + v)}><i />{t}</button> : <span><i />{t}</span>}</li>)}</ol>
}
const Back = ({ to: t }: { to: string }) => <Btn kind="quiet" icon="back" {...link('backups/new/' + t)}>Back</Btn>
const Next = ({ to: t, back, children = 'Next' }: { to: string; back?: string; children?: string }) => <>{back && <Back to={back} />}<span className="gap" /><Btn kind="main" after="arrow" {...link('backups/new/' + t)}>{children}</Btn></>

type Why = 'reset' | 'move' | 'drive' | 'regular'
/** What the person said on the way through. It lives as long as the window. */
const said: { why: Why; name: string; place: string; wizard: boolean } = { why: 'reset', name: '', place: '', wizard: false }

function Situation() {
  const [v, setV] = useState<Why>(said.why), d = useDrives()
  const next = (e: React.MouseEvent) => {
    said.why = v
    said.wizard = true
    // A guess for drives nobody was asked about. The next page shows it and asks.
    const guess = d.v?.drives.filter((x) => !x.asked && !['network', 'optical'].includes(x.volume.kind) && (v === 'move' ? x.volume.kind === 'fixed' : v === 'reset' && x.volume.is_windows)) ?? []
    if (guess.length) void doing('drives_set', { drives: guess.map((x) => ({ identity: x.identity, letter: x.volume.letter, care: x.care, fate: 'erase' })) })
    go(v === 'regular' ? 'backups/new/scan' : 'backups/new/drives', e)
  }
  return (
    <Page title="What’s about to happen?" kicker={<Stepper at="situation" />} scene={['hand', { pose: 'one', gesture: 'nod' }]} foot={<><span className="gap" /><Btn kind="main" after="arrow" onClick={next}>Next</Btn></>}>
      <Pick label="Situation" value={v} set={setV} options={[
        { v: 'reset', icon: 'retry', t: 'I’m resetting this PC', d: 'The Windows drive gets erased. We’ll check the other drives.' }, { v: 'move', icon: 'pc', t: 'I’m moving to a new PC', d: 'Every drive in here is treated as left behind.' },
        { v: 'drive', icon: 'disk', t: 'I’m replacing a drive', d: 'You pick which one on the next page.' }, { v: 'regular', icon: 'clock', t: 'Nothing. Just in case.', d: 'No drive is assumed to be safe.' }]} />
    </Page>
  )
}

function Drives() {
  const d = useDrives(), [pick, setPick] = useState(''), l = d.v?.drives ?? [], unsure = l.filter((x) => x.fate === 'unsure' && !['network', 'optical'].includes(x.volume.kind)).length
  return (
    <Page title="Which drives go?" kicker={<Stepper at="drives" />} scene={cityOf(l, pick)} lead="The coloured blocks get erased. Everything on them has to be somewhere else first."
      foot={<><Back to="situation" />{unsure > 0 && <Status k="wait">{many(unsure, 'drive')} not decided. {unsure === 1 ? 'It is' : 'They are'} treated as erased.</Status>}<span className="gap" /><Btn kind="main" after="arrow" onClick={(e) => { void doing('drives_set', { drives: [], confirmed: true }); go('backups/new/scan', e) }}>That’s right</Btn></>}>
      {d.v ? <DriveList drives={l} onPick={setPick} /> : <Wait>Looking at the drives.</Wait>}
      <Oops e={d.err} />
      <p className="note">“Reset this PC” erases the Windows drive. With “Clean all drives” it erases every built-in one. <Learn of="reset">About resetting Windows</Learn></p>
    </Page>
  )
}

function Scan() {
  const job = useJob('scan'), s = useSettings(), scanned = use((x) => x.e.scanned), f = useFound(), running = live(job), n = running ? job.progress?.items ?? 0 : f.v?.items.length ?? 0
  const asked = s.looking.online !== null, started = useRef(false), recent = !!scanned && Date.now() / 1000 - scanned < 1800
  const look = () => { started.current = true; void doing('scan', {}) }
  useEffect(() => { if (asked && !started.current && !recent && !live(get().job)) look() }, [asked]) // eslint-disable-line
  useEffect(() => { if (running) bed.tap(innerWidth * (0.68 + Math.random() * 0.28), innerHeight * (0.15 + Math.random() * 0.7), 1.1) }, [Math.floor(n / 4)]) // eslint-disable-line
  const failed = job?.state === 'failed', done = !running && !!f.v && !failed
  const count = (g: (i: Item) => boolean) => f.v?.items.filter(g).length ?? 0
  if (!asked) return (
    <Page title="May I look things up?" kicker={<Stepper at="scan" />} scene={['hand', { pose: 'point', gesture: 'nod' }]} lead="Knowing where an app comes from is what brings it back later."
      foot={<><Btn onClick={() => void change({ looking: { online: false } })}>No, stay offline</Btn><Btn kind="main" icon="globe" onClick={() => void change({ looking: { online: true } })}>Yes, look apps up</Btn></>}>
      <Good>Iterum compares the apps here with the list of <Term of="winget">WinGet</Term>, Microsoft’s own tool, and asks GitHub about programs that came from there.</Good>
      <Good>Only names of apps are looked up. No files, no names of files, nothing about you.</Good>
      <Good>You can change this in Settings. Without it, more apps end up as “you install it yourself”.</Good>
    </Page>)
  return (
    <Page title={done ? 'Found all this.' : failed ? 'That stopped early.' : 'Having a look.'} kicker={<Stepper at="scan" />} scene={done ? ['hand', { pose: 'three', gesture: 'nod' }] : ['hand', { pose: 'open', gesture: 'tap' }]}
      lead={done ? 'Does it look right? You don’t have to remember anything, only check.' : 'You can keep working. File contents aren’t read, and nothing leaves this PC.'}
      foot={done ? <><Back to={said.why === 'regular' ? 'situation' : 'drives'} /><Btn kind="quiet" icon="retry" onClick={look}>Look again</Btn><span className="gap" /><Btn {...link('backups/new/limits')}>Take everything recommended</Btn><Btn kind="main" after="arrow" {...link('backups/new/review')}>Review</Btn></>
        : running ? <><JobButtons job={job} /><span className="note" role="status">{job.progress?.what ?? 'Starting'}</span></> : <Btn kind="main" icon="search" onClick={look}>Look around</Btn>}>
      <Oops e={failed ? job.error : undefined} />
      {running ? <><div className="tally"><div><strong><Num to={n} /></strong><span>things found</span></div><div><strong><Num to={job.progress?.files ?? 0} /></strong><span>files counted</span></div><div><strong style={{ whiteSpace: 'nowrap' }}><Elapsed from={job.started} /></strong><span>so far</span></div></div>{job.progress?.now && <p className="note now"><code>{job.progress.now}</code></p>}</>
        : done && <><div className="tally">{([[count((i) => i.kind === 'app'), 'apps', 'apps'], [count((i) => i.tab === 'mine'), 'made or found by you', 'mine'], [count((i) => i.kind === 'project'), 'projects', 'dev'], [count((i) => i.tab === 'unsure'), 'things nobody can explain', 'unsure']] as const).map(([k, t, tab]) => <button key={t} type="button" {...link(to('backups/new/review', { tab }))}><strong><Num to={k} /></strong><span>{t}</span></button>)}</div>
          <div className="rows">{f.v!.items.filter((i) => i.group === 'only' || i.group === 'hard').sort((a, b) => b.bytes - a.bytes).slice(0, 7).map((i) => <RowOf key={i.id} icon={kindIcon[i.kind]} title={i.name} sub={i.why[0]} end={<span className="note num">{size(i.bytes)}</span>} />)}</div>
          <p className="note">Took {lasted(f.v!.seconds)}, {ago(f.v!.time)}.</p></>}
    </Page>
  )
}

const best = (l: Place[] | undefined, id = '') => l?.find((p) => p.id === id) ?? l?.filter((p) => p.can_write && p.connected).sort((a, b) => (b.last_backup ?? 0) - (a.last_backup ?? 0))[0] ?? l?.find((p) => p.can_write)

function ReviewStep() {
  const r = useFound(), places = usePlaces(), p = best(places.v, said.place)
  return (
    <Page title="Does this look right?" kicker={<Stepper at="review" />} scene={['hand', { pose: 'four', gesture: 'nod' }]}
      side={<Plate label="Room"><p className="big">{r.v ? size(r.bytes) : 'Counting'}</p><p className="note">to save, in {many(r.files, 'file')}. {p?.free != null && `${p.name} has ${size(p.free)} free.`} Files that a backup has already don’t take room again.</p>{p?.free != null && r.bytes > p.free && !p.backups && <Status k="bad">That doesn’t fit.</Status>}</Plate>}
      foot={<Next back="scan" to="missed" />}>
      {r.v ? <Review r={r} /> : r.err ? <Oops e={r.err}><Btn small {...link('backups/new/scan')}>Look around</Btn></Oops> : <Wait />}
    </Page>
  )
}

const prompts: { icon: IconName; t: string; of: (i: Item) => boolean; add: string }[] = [
  { icon: 'star', t: 'Photos', of: (i) => /photo|picture|foto|camera|dcim|\braw\b/i.test(i.name + ' ' + base(i.location)), add: 'A folder with photos' },
  { icon: 'file', t: 'School or work', of: (i) => i.tab === 'files' && /document|school|uni|work|thesis|desktop|paper/i.test(i.name + ' ' + base(i.location)), add: 'A folder with documents' },
  { icon: 'play', t: 'Music and video projects', of: (i) => /music|audio|video|premiere|reaper|ableton|resolve|obs/i.test(i.name + ' ' + base(i.location)), add: 'A folder with music or videos' },
  { icon: 'app', t: 'Saved games', of: (i) => i.kind === 'saves', add: 'A folder with saved games' },
  { icon: 'note', t: 'Notes', of: (i) => /note|sticky|obsidian/i.test(i.name), add: 'A folder with notes' },
  { icon: 'mail', t: 'Mail', of: (i) => i.kind === 'mail', add: 'A folder with mail' },
  { icon: 'key', t: 'Keys and licences', of: (i) => i.kind === 'keys' || /licen[cs]e/i.test(i.name), add: 'A folder with keys or licences' },
]
function Missed() {
  const r = useFound(), [ok, setOk] = useState<string[]>([]), items = r.v?.items ?? []
  const add = (path: string) => void act(async () => { await ask('add_item', { path }) }, `${base(path)} is in.`)
  useDrop((v) => v.forEach(add))
  const forgotten = items.filter((i) => i.forgotten)
  return (
    <Page title="Did we miss anything?" kicker={<Stepper at="missed" />} scene={['hand', { pose: 'open', gesture: 'wave' }]} lead="These are the things people remember a day too late. You can also drop files on this page." foot={<Next back="review" to="limits">{ok.length ? 'Next' : 'Skip'}</Next>}>
      <div className="rows">{prompts.map(({ icon, t, of, add: what }) => {
        const on = ok.includes(t), l = items.filter((i) => of(i)), sum = l.filter((i) => i.selected).reduce((n, i) => n + i.bytes, 0)
        return <RowOf key={t} icon={on ? 'check' : icon} hot={on} title={t} sub={l.length ? `${list(l.map((i) => i.name))}${icon === 'key' ? '' : sum ? `, ${size(sum)} selected` : ', nothing selected'}` : 'Nothing found'} end={<>{icon === 'key' && l.some((i) => i.kind === 'keys') && <Btn small icon="vault" tip="They go into your vault, which is part of every backup" {...link('vault/keys')}>See your keys</Btn>}<Btn small kind="quiet" icon="plus" onClick={() => void pickFolder(what).then((x) => { if (x) add(x) })}>Add more</Btn><Btn small pressed={on} onClick={() => setOk(on ? ok.filter((x) => x !== t) : [...ok, t])}>{on ? 'All there' : 'That’s all'}</Btn></>} />
      })}
        <RowOf icon="vault" title="Passwords or details to write down" sub="Bank PINs, Wi-Fi, the door code. The vault keeps them, and it is part of every backup." end={<Btn small {...link('vault/add')}>Write some down</Btn>} /></div>
      {forgotten.length > 0 && <section><p className="group">Easy to forget <small>Iterum found these in odd places</small></p><div className="rows">{forgotten.slice(0, 40).map((i) => <div className={`row pickable ${i.selected || i.kind === 'keys' ? '' : 'gone'}`} key={i.id}>{i.kind === 'keys' ? <span /> : <Check hide label={i.name} on={i.selected} set={(on) => void doing('choose', { ids: [i.id], on })} />}<span className="tile"><Icon n={kindIcon[i.kind]} /></span><span><b>{i.name}</b><small>{i.why[0]}</small></span><span className="note num">{size(i.bytes)}</span></div>)}</div></section>}
    </Page>
  )
}

function Limits() {
  const r = useFound(), s = useSettings()
  const groups = useMemo(() => {
    const f = r.v
    if (!f) return []
    const picked = f.items.filter((i) => i.selected), gone = f.report.rows.filter((x) => x.state === 'cannot_be_saved'), known = new Set(gone.map((x) => x.id))
    const seen = (i: Item, text: string) => ({ id: i.id, name: i.name, text, ok: !!s.choices['limit:' + i.id] })
    return [
      { h: 'Can’t be saved', k: 'bad' as const, real: true, l: gone.map((x) => ({ id: x.id, name: x.name, text: x.reason, ok: x.accepted })) },
      { h: 'Partly saved', k: 'warn' as const, real: false, l: picked.filter((i) => i.limits.length && !known.has(i.id) && i.returns !== 'untested').map((i) => seen(i, i.limits.map((l) => l.text).join(' '))) },
      { h: 'Saved, not tested', k: 'wait' as const, real: false, l: picked.filter((i) => i.returns === 'untested' && !known.has(i.id)).map((i) => seen(i, i.limits[0]?.text ?? 'Its folder is copied, but nobody knows yet if it runs on another PC.')) },
    ].filter((g) => g.l.length)
  }, [r.v, s])
  const left = groups.flatMap((g) => g.l.filter((x) => !x.ok).map((x) => ({ id: x.id, real: g.real })))
  // Only what can’t be saved at all is accepted for the wipe check. For the rest it is enough to have seen it.
  const accept = (l: { id: string; real: boolean }[], on: boolean) => {
    const a = l.filter((x) => x.real).map((x) => x.id), b = l.filter((x) => !x.real)
    if (a.length) void doing('accept', { ids: a, off: !on })
    if (b.length) void change({ choices: Object.fromEntries(b.map((x) => ['limit:' + x.id, on])) })
  }
  const nothing = !!r.v && !groups.length
  return (
    <Page title={nothing ? 'Everything can come along.' : 'What won’t come back.'} kicker={<Stepper at="limits" />} scene={['hand', { pose: nothing ? 'up' : 'down', gesture: 'nod' }]} lead={nothing ? 'Iterum found nothing it can’t save.' : 'Better to hear it now than after the reset.'}
      foot={<><Back to="missed" /><span className="gap" />{left.length > 0 && <Btn onClick={() => accept(left, true)}>{left.length === 1 ? 'I’m fine with it' : `I’m fine with all ${left.length}`}</Btn>}<Btn kind="main" icon="backups" off={!r.v ? 'One moment' : left.length > 0 && `${left.length} still ${left.length === 1 ? 'needs' : 'need'} a yes from you`} {...link('backups/new/run')}>Next</Btn></>}>
      {!r.v && (r.err ? <Oops e={r.err}><Btn small {...link('backups/new/scan')}>Look around</Btn></Oops> : <Wait />)}
      {groups.map((g) => <section key={g.h}><p className="group"><Status k={g.k}>{g.h}</Status></p><div className="rows">{g.l.map((x) => <div className={`row ${x.ok ? 'gone' : ''}`} key={x.id}><span /><span><b>{x.name}</b><small>{x.text}</small></span><Btn small pressed={x.ok} onClick={() => accept([{ id: x.id, real: g.real }], !x.ok)}>{x.ok ? 'Accepted' : 'That’s fine'}</Btn></div>)}</div></section>)}
    </Page>
  )
}

// ---- the backup itself -----------------------------------------------------------------------

/** A finished backup is shown once. Coming back later starts a new one. */
let read = ''
function Run() {
  const job = useJob('backup')
  useEffect(() => () => { const j = get().job; if (j?.kind === 'backup' && j.ended) read = j.id }, [])
  if (live(job)) return <Running job={job} />
  if (job && job.id !== read) return job.state === 'done' ? <Done job={job} /> : <Failed job={job} again={() => { read = job.id; go('backups'); go('backups/new/run') }} />
  return <Start />
}

const usbArt = ['..#####..', '..#.#.#..', '..#####..', '.#######.', '.#ooooo#.', '.#o...o#.', '.#ooooo#.', '.#######.', '..#####..']
function Start() {
  const places = usePlaces(), s = useSettings(), scanned = use((x) => x.e.scanned), battery = use((x) => x.e.on_battery), [id, setId] = useState(said.place), [add, setAdd] = useState(false), r = useFound()
  const [check, setCheck] = useState<'none' | 'new' | 'full'>('new'), [open, setOpen] = useState(false), [name, setName] = useState(said.name)
  const p = best(places.v, id), l = places.v?.filter((x) => x.at.kind !== 'file') ?? [], recent = !!scanned && Date.now() / 1000 - scanned < 1800
  const waits = r.v?.areas.reduce((n: number, a: any) => n + a.cloud_bytes, 0) ?? 0
  const start = async () => {
    said.place = p!.id; said.name = name
    if (await opened(p)) void act(async () => { await ask('backup', { place: p!.id, name, check, open_files: open, scan: !recent }) })
  }
  return (
    <Page title="Where does it go?" kicker={<Stepper at="run" />} scene={['picture', { art: usbArt, bob: true }]} lead="Best on something you can unplug and put in a drawer."
      side={r.v && <Plate label="To save"><p className="big">{size(r.bytes)}</p><p className="note">{many(r.things, 'thing')}, {many(r.files, 'file')}. {p?.backups ? 'Only what changed is copied.' : ''}</p></Plate>}
      foot={<><Back to="limits" /><span className="gap" /><Btn kind="main" icon="backups" off={!p ? 'Add a place for backups first' : !p.connected ? `Connect ${p.name} first` : p.erased ? `${p.name} gets erased. Choose another place` : false} onClick={() => void start()}>Start the backup</Btn></>}>
      {!places.v ? <Wait /> : <div className="rows">{l.map((x) => { const m = placeMark(x); return (
        <label className="row pickable" key={x.id}><input type="radio" name="place" checked={p?.id === x.id} onChange={() => { sound.press(); setId(x.id) }} aria-label={x.name} /><span className="tile"><Icon n={placeIcon(x)} /></span>
          <span><b>{x.name}</b><small>{placeAt(x)}{x.free != null && `, ${size(x.free)} free`}{x.last_backup ? `, last used ${ago(x.last_backup)}` : ''}</small>{x.erased && <span className="warnline s-bad"><Icon n="cross" size={11} />You said this drive gets erased.</span>}{x.warnings.slice(0, 1).map((w) => <span className="warnline" key={w}><Icon n="bang" size={11} />{w}</span>)}</span><Status k={m[0]} tip={m[2]}>{m[1]}</Status></label>) })}
        <RowOf icon="plus" title={l.length ? 'Another place' : 'Add a place'} sub="A USB drive, a folder, the network or online storage" onClick={() => setAdd(true)} /></div>}
      <div className="field"><label htmlFor="bname">Give it a name, if you like</label><input id="bname" value={name} onChange={(e) => setName(e.target.value)} placeholder={said.why === 'reset' && said.wizard ? 'Before the reset' : 'Before the new graphics card'} /></div>
      <div className="line"><b>Afterwards</b><Seg label="Check afterwards" value={check} set={setCheck} options={[['new', 'Read back what is new'], ['full', 'Read back everything'], ['none', 'Don’t check']]} />{check === 'none' && <Status k="warn">Without reading it back, nobody knows if it works.</Status>}</div>
      <Check on={open} set={setOpen} label="Also copy files that are open right now. Windows asks for permission once." />
      {waits > 0 && <Check on={s.backup.download_cloud} set={(v) => void change({ backup: { download_cloud: v } })} label={`Download ${size(waits)} that is only online, and save it too`} />}
      {battery && <Status k="warn">This PC runs on battery. Plug it in, so it doesn’t stop halfway.</Status>}
      {s.backup.installers === 'none' && <p className="note">Installers are not kept. If you’ll be offline after the reset, turn that on in <button type="button" className="link" {...link('settings/storage')}>Settings, Storage</button>.</p>}
      <NewPlace open={add} close={(x) => { setAdd(false); if (x) setId(x.id) }} />
    </Page>
  )
}

function Running({ job }: { job: Job }) {
  const p = part(job), left = useLeft(job), paused = job.state === 'paused', g = job.progress ?? {}
  const stop = async () => { if (await confirm({ title: 'Stop this backup?', text: `It won’t count as a backup until it’s finished. ${g.bytes ? `The ${size(g.bytes)} already copied stay there and are used next time.` : ''}`, yes: 'Stop it', no: 'Keep going', bad: true })) void doing('job_stop') }
  return (
    <Page title={paused ? 'Holding still.' : 'Hold still.'} kicker={<Stepper at="run" />} scene={['hand', { pose: 'open', fill: p ?? 0.04, gesture: 'still' }]} lead={paused ? 'Nothing is lost. It goes on from here.' : g.stage === 'copy' || !g.stage ? 'Taking the shape of your PC. You can keep using it.' : g.stage === 'scan' ? 'Looking at what is new first.' : 'Reading it back, to be sure.'}
      foot={<><Btn kind="main" icon={paused ? 'play' : 'pause'} onClick={() => void doing('job_pause', { off: paused })}>{paused ? 'Go on' : 'Pause'}</Btn><Btn kind="quiet" onClick={() => void stop()}>Stop</Btn><span className="gap" /><span className="note num">{paused ? 'Paused' : left !== null ? `About ${lasted(left)} left` : ''}</span></>}>
      <Progress job={job} />
      {g.root && <RowOf icon="folder" hot title={g.root} sub="Now" end={<span />} />}
      <p className="note">You can look at other pages meanwhile. Closing Iterum stops the backup, and the next one goes on from there.</p>
    </Page>
  )
}

function Failed({ job, again }: { job: Job; again: () => void }) {
  const stopped = job.state === 'stopped'
  return <Page title={stopped ? 'Stopped.' : 'That didn’t work.'} scene={['hand', { pose: 'down', gesture: 'nod' }]} lead={stopped ? 'There is no new backup. What was copied is used next time.' : 'There is no new backup. Your earlier ones are not affected.'}
    foot={<Btn kind="main" icon="retry" onClick={again}>Try again</Btn>}><Oops e={job.error} /></Page>
}

function Done({ job }: { job: Job }) {
  const r = job.result, f = useFound(), items = f.v?.items.filter((i) => i.selected) ?? [], n = (g: (i: Item) => boolean) => items.filter(g).length, rows = f.v?.report.rows.filter((x) => ['cannot_be_saved', 'needs_user', 'not_reviewed', 'not_checked'].includes(x.state)) ?? []
  const good = r.checked && !r.problem_count, inside = to('backups/inside', { place: r.place, snapshot: r.snapshot }), told = useRef(false)
  useEffect(() => { if (told.current) return; told.current = true; bed.ring(good ? 4 : 1.4); sound[good ? 'done' : 'wrong']() }, [good])
  const pythons = n((i) => i.family === 'python')
  const numbers = ([[n((i) => i.kind === 'app'), 'apps', 'apps'], [n((i) => i.kind === 'my_app'), 'of your own apps', 'mine'], [n((i) => i.kind === 'project'), 'projects', 'dev'], [pythons || n((i) => i.kind === 'tool'), pythons ? 'Python versions' : 'developer tools', 'dev']] as const).filter((x) => x[0] > 0)
  const words: Record<string, string> = { cannot_be_saved: 'Can’t be saved', needs_user: 'Needs you', not_reviewed: 'Not looked at', not_checked: 'Not checked' }
  return (
    <Page title={good ? (rows.length ? 'Got it. All of it?' : 'Got it. All of it.') : r.check_error ? 'Saved, but not proven.' : 'Got it. Mostly.'} scene={['hand', { pose: good ? 'up' : 'open', gesture: 'nod' }]}
      lead={<>{size(r.stats.bytes)} on {r.place_name}{r.checked ? ', read back and checked' : r.check_error ? '. Reading it back did not work' : ', not read back yet'}. {rows.length ? <b>Almost all of it. {many(rows.length, 'thing')} couldn’t come along or {rows.length === 1 ? 'needs' : 'need'} you.</b> : <b>Nothing was left behind.</b>}</>}
      foot={<><Btn kind="main" icon="hand" {...link('home/wipe')}>Is it safe to wipe?</Btn><Btn icon="file" {...link(inside)}>Look inside</Btn><Btn icon="usb" {...link('backups/usb')}>Make a Reset USB</Btn></>}>
      <Oops e={r.check_error} title="The backup is there, but reading it back failed."><Btn small icon="retry" onClick={() => void doing('verify', { place: r.place, how: 'new' })}>Read it back again</Btn></Oops>
      <div className="tally">{numbers.map(([k, t, tab]) => <button key={t} type="button" {...link(to('pc/found', { tab }))}><strong><Num to={k} /></strong><span>{t}</span></button>)}<button type="button" {...link(inside)}><strong><Num to={r.stats.files} /></strong><span>files, {size(r.stats.bytes)}</span></button></div>
      {r.much_changed && <Status k="warn">Far more files changed than usual. If you don’t know why, look at this backup before you rely on it, and keep the earlier ones.</Status>}
      {r.vault && <Good>The vault is in it, locked with its own password.</Good>}
      {r.waiting.length > 0 && <Status k="wait">{list(r.waiting)} {r.waiting.length === 1 ? 'is' : 'are'} only online and not saved.</Status>}
      {r.notes.map((x: string) => <Status k="warn" key={x}>{x}</Status>)}
      {r.problem_count > 0 && <section><p className="group">{many(r.problem_count, 'file')} could not be read</p><div className="rows">{r.problems.slice(0, 50).map((x: any) => <RowOf key={x.location + x.path} icon="file" title={base(x.path) || x.location} sub={<><code>{x.path}</code> {x.message}</>} end={<code>{x.code}</code>} />)}{r.problem_count > 50 && <p className="more note">and {num(r.problem_count - 50)} more</p>}</div></section>}
      {rows.length > 0 && <section><p className="group">What was not saved <small>and what to do about it</small></p><div className="rows">{rows.slice(0, 80).map((x) => <div className="row" key={x.id}><Status k={x.state === 'cannot_be_saved' ? 'bad' : 'warn'}>{null}</Status><span><b>{x.name}</b><small>{x.reason}</small></span><small>{words[x.state]}</small></div>)}</div></section>}
    </Page>
  )
}

export function NewBackup({ step }: { step?: string }) {
  return { situation: <Situation />, drives: <Drives />, scan: <Scan />, review: <ReviewStep />, missed: <Missed />, limits: <Limits />, run: <Run /> }[step ?? 'situation'] ?? <Situation />
}
