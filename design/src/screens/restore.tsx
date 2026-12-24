import { useEffect, useMemo, useRef, useState } from 'react'
import { bed } from '../bed/bed'
import { sound } from '../bed/sound'
import { hardware, policy, snapshots, type Failure } from '../data'
import { get, go, link, set, toast, use } from '../store'
import { Btn, Check, Fold, Num, Page, Pick, Seg, Select, Status } from '../ui/kit'
import { Icon, type IconName } from '../ui/icons'
import { PolicyTree } from './places'

const steps: [string, string][] = [['choose', 'Choose'], ['place', 'Place'], ['check', 'Check'], ['review', 'Review'], ['run', 'Restore']]
const Stepper = ({ at }: { at: string }) => { const i = steps.findIndex((s) => s[0] === at); return <ol className="stepper" aria-label="Steps">{steps.map(([v, t], k) => <li key={v} className={k === i ? 'on' : k < i ? 'past' : ''} aria-current={k === i ? 'step' : undefined}>{k < i ? <button type="button" {...link('restore/wizard/' + v)}><i />{t}</button> : <span><i />{t}</span>}</li>)}</ol> }
const Foot = ({ back, to, label = 'Next', off }: { back?: string; to: string; label?: string; off?: string | false }) => <>{back && <Btn kind="quiet" icon="back" {...link('restore/wizard/' + back)}>Back</Btn>}<span className="gap" /><Btn kind="main" after="arrow" off={off} {...link('restore/wizard/' + to)}>{label}</Btn></>

function Start() {
  return (
    <Page title="Bring it back." scene={['hand', { pose: 'open', gesture: 'wave' }]} lead="Five steps. You see every change before it happens, and you can undo it afterwards.">
      <button type="button" className="pick-card" {...link('restore/wizard/choose')}><Icon n="restore" size={30} /><span><b>Restore from 21 December</b><small>Your newest backup on BACKUP-2. 86 GB, 41 apps, complete and checked.</small></span></button>
      <div className="rows">
        <button type="button" className="row" onClick={() => toast('A file window would open here.')}><span className="tile"><Icon n="file" /></span><span><b>Open another backup</b><small>An .iterum file, a folder, a network drive or S3 storage</small></span><Icon n="arrow" /></button>
        <button type="button" className="row" {...link('restore/profiles')}><span className="tile"><Icon n="star" /></span><span><b>Restore profiles</b><small>Saved choices, such as “Work laptop”</small></span><Icon n="arrow" /></button>
        <button type="button" className="row" {...link('restore/rescue')}><span className="tile"><Icon n="usb" /></span><span><b>There is no backup</b><small>Rescue files and lists from an old drive or Windows.old</small></span><Icon n="arrow" /></button>
      </div>
    </Page>
  )
}

const cats: { id: string; icon: IconName; t: string; d: string; n: string; first: boolean }[] = [
  { id: 'net', icon: 'wifi', t: 'Network and Wi-Fi', d: '1 driver, 3 networks', n: '40 MB', first: true }, { id: 'vault', icon: 'vault', t: 'Notes and vault', d: '8 entries', n: '1 MB', first: true },
  { id: 'web', icon: 'globe', t: 'Browsers', d: 'Firefox, Edge', n: '900 MB', first: true }, { id: 'proj', icon: 'code', t: 'Current projects and their tools', d: '4 projects, Python, Node.js, Git', n: '2.9 GB', first: true },
  { id: 'apps', icon: 'app', t: 'Apps', d: '41 apps, 3 of them yours', n: '5.3 GB', first: false }, { id: 'files', icon: 'folder', t: 'Personal files', d: 'Documents, Photos, Music', n: '58 GB', first: false }, { id: 'win', icon: 'settings', t: 'Windows settings', d: '64 settings, 12 fonts', n: '8 MB', first: false },
]

function Choose() {
  const [on, setOn] = useState(cats.map((c) => c.id)), [date, setDate] = useState('21 Dec'), [imp, setImp] = useState<'yes' | 'no' | ''>('')
  return (
    <Page title="What do you want back?" kicker={<Stepper at="choose" />} scene={['hand', { pose: 'one', gesture: 'nod' }]} foot={<Foot to="place" off={!on.length ? 'Choose at least one thing' : !imp && 'Answer the question about Iterum’s own settings first'} />}>
      <div className="box"><b>Import previous Iterum settings?</b><p className="note">Your backup contains settings from a previous installation of Iterum. Would you like to restore those settings? This is separate from restoring Windows.</p>
        <Seg label="Import previous Iterum settings?" value={imp} set={setImp} options={[['yes', 'Yes, import previous settings'], ['no', 'No, use current settings']]} />{imp === 'yes' && <p className="note">Schedules arrive paused, and storage will ask for its password again.</p>}</div>
      <div className="line" style={{ justifyContent: 'space-between' }}><Select label="From" value={date} set={setDate} options={snapshots.map((s) => s.d).reverse()} /><Check on={on.length === cats.length} mixed={on.length > 0 && on.length < cats.length} set={(v) => setOn(v ? cats.map((c) => c.id) : [])} label="Everything" /></div>
      <div className="rows">{cats.map((c) => <div className={`row ${on.includes(c.id) ? '' : 'gone'}`} key={c.id}><span className="line" style={{ flexWrap: 'nowrap' }}><Check hide on={on.includes(c.id)} set={(v) => setOn(v ? [...on, c.id] : on.filter((x) => x !== c.id))} label={c.t} /><span className="tile"><Icon n={c.icon} /></span></span><span><b>{c.t}</b><small>{c.d}</small></span><span className="num note">{c.n}</span></div>)}</div>
    </Page>
  )
}

function Place() {
  const [mode, setMode] = useState<'auto' | 'smart' | 'manual'>('smart'), [g, setG] = useState('')
  return (
    <Page title="Where should it go?" kicker={<Stepper at="place" />} scene={['hand', { pose: 'two', gesture: 'nod' }]} foot={<Foot back="choose" to="check" off={!g && 'Pick a place for the game library first'} />}>
      <div className="box"><Status k="warn">One question</Status><b>Your game library was in D:\Games. Two drives have that folder now.</b><Seg label="Game library" value={g} set={setG} options={[['d', 'D:\\Games, 23 games inside'], ['g', 'G:\\Games, empty']]} /><p className="note">The serial number matches D:, but G: is new. Iterum doesn’t guess when two places fit.</p></div>
      <Seg label="How much to ask" value={mode} set={setMode} options={[['auto', 'Fully automatic'], ['smart', 'Ask when unclear'], ['manual', 'Ask about everything']]} />
      <PolicyTree rows={policy} />
    </Page>
  )
}

function CheckStep() {
  const [ch, setCh] = useState<Record<string, string>>({})
  return (
    <Page title="Not quite the same PC." kicker={<Stepper at="check" />} scene={['hand', { pose: 'three', gesture: 'nod' }]} lead="2 parts are the same, 2 are different and 1 is missing. That changes a few things." foot={<Foot back="place" to="review" />}>
      <div className="rows">{hardware.map((h) => <div className="row" key={h.part} style={{ alignItems: 'start' }}><span style={{ width: 96 }}><Status k={h.s}>{h.w}</Status></span><span><b>{h.part}</b><small>{h.was}{h.now && <> → <b>{h.now}</b></>}</small><small>{h.effect}</small></span>
        <span className="end">{h.w === 'Different' && <Select hide label={`What to do with ${h.part}`} value={ch[h.part] ?? 'Use the right version'} set={(v) => { setCh({ ...ch, [h.part]: v }); if (v === 'Install anyway') toast('Added as you asked. Windows will probably not use it.') }} options={['Use the right version', 'Install anyway', 'Skip']} />}{h.w === 'Missing' && <Btn small onClick={() => toast('Windows Hello settings would open here.')}>Set up a PIN</Btn>}</span></div>)}</div>
      <Fold title="How this was decided">By hardware IDs, not product names. Overclocking, voltage and fan settings never come back by themselves, not even on the same PC.</Fold>
    </Page>
  )
}

function ReviewStep() {
  const [first, setFirst] = useState(cats.filter((c) => c.first).map((c) => c.id)), [ok, setOk] = useState(false)
  const move = (i: number, d: number) => { const n = [...first], [x] = n.splice(i, 1); n.splice(i + d, 0, x); setFirst(n); bed.wake() }
  return (
    <Page title="Read it before you say yes." kicker={<Stepper at="review" />} scene={['hand', { pose: 'four', gesture: 'nod' }]}
      foot={<><Btn kind="quiet" icon="back" {...link('restore/wizard/check')}>Back</Btn><span className="gap" /><Check on={ok} set={setOk} label="I’ve read the plan" /><Btn kind="main" icon="restore" off={!ok && 'Tick “I’ve read the plan” first'} {...link('restore/wizard/run')}>Restore</Btn></>}>
      <div className="tally"><div><strong><Num to={41} /></strong><span>installs</span></div><div><strong><Num to={18204} /></strong><span>files</span></div><div><strong><Num to={14} /></strong><span>PATH and variable changes</span></div><div><strong><Num to={2} /></strong><span>Windows prompts</span></div></div>
      <div><p className="group">You can start working after these <small>Change the order with the arrows.</small></p><div className="rows">{first.map((id, i) => { const c = cats.find((x) => x.id === id)!; return <div className="row" key={id}><span className="tile"><Icon n={c.icon} /></span><span><b>{i + 1}. {c.t}</b><small>{c.d}</small></span><span className="end"><button className="mini" type="button" disabled={i === 0} aria-label={`Move ${c.t} up`} onClick={() => move(i, -1)}><Icon n="down" className="flip" size={13} /></button><button className="mini" type="button" disabled={i === first.length - 1} aria-label={`Move ${c.t} down`} onClick={() => move(i, 1)}><Icon n="down" size={13} /></button></span></div> })}</div></div>
      <Fold title="1 substitution" open><div className="rows"><div className="row"><Status k="warn"><span className="vh">Different</span></Status><span><b>Node.js 26.13.0 → 26.13.2</b><small>The exact version is gone. This is the same line, so your projects keep working.</small></span><Btn small onClick={() => toast('A file window would open here.')}>Attach 26.13.0</Btn></div></div></Fold>
      <Fold title="3 apps you marked “Trusted by me”"><p>cat-feeder, pixel-snap and label-printer.exe are unsigned. Each file must match the one in your backup exactly, or it won’t run.</p></Fold>
      <Fold title="How each part can be undone"><p>Files, PATH and variables: put back exactly. 38 apps: uninstalled for you. 3 apps: we do it together. Nothing in this plan is permanent.</p></Fold>
      <Fold title="Room needed"><p>C: 24 GB, and 31 GB while it runs. D: 64 GB. Both fit.</p></Fold>
    </Page>
  )
}

const line = ['Wi-Fi driver', 'Home Wi-Fi', 'Notes and vault', 'Firefox, 2 profiles', 'Microsoft Edge', 'Git', 'Node.js 26.13.2', 'Python 3.12.8', 'Rust 1.94', 'shop-api', 'cat-feeder', 'Visual Studio Code', 'Windows Terminal', 'Photo editor', 'OBS Studio', 'pixel-snap', 'label-printer.exe', 'Discord', 'Fonts', 'Documents', 'Photos', 'Game library location', 'PATH and variables']

function Run() {
  const [n, setN] = useState(0), [state, setState] = useState<'run' | 'pause'>('run'), told = useRef(false), ESS = 11
  useEffect(() => { if (state !== 'run' || n >= line.length) return; const t = setTimeout(() => setN(n + 1), 520 + (n % 3) * 160); return () => clearTimeout(t) }, [n, state])
  useEffect(() => {
    if (n === ESS && !told.current) { told.current = true; bed.ring(3); sound.done() }
    if (n >= line.length) { const t = setTimeout(() => go('restore/results'), 700); return () => clearTimeout(t) }
  }, [n])
  const bad = new Set(get().failed.filter((f) => f.state !== 'done').map((f) => f.name)), early = n >= ESS
  const from = Math.max(0, n - 4)
  return (
    <Page title={state === 'pause' ? 'Paused.' : early ? 'You can start working.' : 'Coming back up.'} kicker={<Stepper at="run" />} scene={['hand', { pose: 'open', fill: 0.06 + (n / line.length) * 0.94, gesture: 'still' }]}
      lead={early ? `${line.length - n} items are still being restored in the background. If you change a file first, yours wins until you decide.` : 'Essentials first: network, vault, browser, current projects.'}
      foot={<><Btn kind="main" icon={state === 'pause' ? 'play' : 'pause'} onClick={() => setState(state === 'pause' ? 'run' : 'pause')}>{state === 'pause' ? 'Go on' : 'Pause'}</Btn><span className="gap" /><Btn kind="quiet" onClick={() => setN(line.length)}>Skip to the end</Btn></>}>
      <div><p className="big num">{n} of {line.length} items</p><div className="track" style={{ marginTop: 10 }} role="progressbar" aria-label="Restore" aria-valuenow={n} aria-valuemin={0} aria-valuemax={line.length}><i style={{ transform: `scaleX(${n / line.length})` }} /></div></div>
      <div className="rows">{line.slice(from, from + 8).map((t, k) => { const i = from + k, fail = bad.has(t) && i < n; return <div className={`row ${i > n ? 'gone' : ''}`} key={t}><span className={`tile ${i === n ? 'hot spin' : ''}`}><Icon n={fail ? 'cross' : i < n ? 'check' : i === n ? 'retry' : 'clock'} /></span><span><b>{t}</b><small>{fail ? 'Failed. The rest goes on without it.' : i < n ? 'Restored and checked' : i === n ? 'Installing' : 'Pending'}</small></span>{fail ? <Status k="bad">Failed</Status> : i < n ? <Status k="ok">Done</Status> : <span />}</div> })}</div>
    </Page>
  )
}

// Each failure is a hole in the hand. Fixing it fills the hole.
const holes: Record<string, [number, number]> = { py: [0.02, 0.02], env: [-0.15, -0.28], obs: [0.2, -0.2], label: [-0.13, 0.62] }

function Results() {
  const list = use((s) => s.failed), [sel, setSel] = useState<string[]>([]), [cat, setCat] = useState('All categories'), [why, setWhy] = useState('Any reason')
  const open = list.filter((f) => !['done', 'accepted'].includes(f.state)), shown = list.filter((f) => (cat === 'All categories' || f.cat === cat) && (why === 'Any reason' || f.reason === why))
  const able = (l: Failure[]) => l.filter((f) => f.state === 'failed')
  const upd = (ids: string[], p: (f: Failure) => Partial<Failure>) => set({ failed: get().failed.map((f) => (ids.includes(f.id) ? { ...f, ...p(f) } : f)) })
  const retry = (ids: string[], changed = false) => {
    if (!ids.length) return
    upd(ids, (f) => ({ state: 'retrying', tries: f.tries + 1 })); setSel([])
    setTimeout(() => {
      const good = ids.filter((id) => id !== 'label' || changed), badOnes = ids.filter((id) => !good.includes(id))
      upd(good, () => ({ state: 'done' })); upd(badOnes, () => ({ state: 'failed', code: 'REPEATED_FAILURE', text: 'It closed again, the same way. Another try won’t help, but a different method might.' }))
      if (good.length) { sound.done(); bed.ring(2) } if (badOnes.length) sound.wrong()
      if (good.includes('py')) { upd(['env'], () => ({ state: 'retrying' })); setTimeout(() => { upd(['env'], () => ({ state: 'done' })); bed.ring(1.6) }, 1300) }
    }, 1500)
  }
  const accept = (id: string) => { const before = get().failed; upd([id], () => ({ state: 'accepted' })); toast('Accepted. It stays in the report.', { undo: () => set({ failed: before }) }) }
  const scar = useMemo(() => open.map((f) => holes[f.id]), [open.length]) // eslint-disable-line
  const all = able(list), some = able(shown).filter((f) => sel.includes(f.id)), filtered = able(shown), done = !open.length
  useEffect(() => { if (done) bed.ring(4) }, [done])
  return (
    <Page title={done ? 'Again.' : `Finished: ${open.length} ${open.length === 1 ? 'item needs' : 'items need'} attention`} scene={['hand', done ? { pose: 'up', gesture: 'nod' } : { pose: 'open', scar, gesture: 'still' }]}
      lead={done ? 'Your PC, the way you left it. Every item you chose passed its check.' : 'Everything else is back and checked. Each hole in the hand is something that isn’t.'}
      foot={done ? <><Btn kind="main" icon="home" {...link('home')}>Done</Btn><Btn {...link('activity/health')}>Run a health check</Btn></> : <><Btn kind="main" icon="retry" off={!all.length && 'Nothing here can be retried right now'} onClick={() => retry(all.map((f) => f.id))} tip={`Tries ${all.length} failed items again. Items that already work are not touched.`}>{`Retry all failed (${all.length})`}</Btn><Btn off={!some.length && 'Tick some items first'} onClick={() => retry(some.map((f) => f.id))}>{`Retry selected (${some.length})`}</Btn>{(cat !== 'All categories' || why !== 'Any reason') && <Btn off={!filtered.length && 'Nothing in this filter can be retried'} onClick={() => retry(filtered.map((f) => f.id))}>{`Retry this filter (${filtered.length})`}</Btn>}</>}>
      {done ? <><div className="tally"><div><strong><Num to={41} /></strong><span>apps</span></div><div><strong><Num to={12} /></strong><span>projects</span></div><div><strong><Num to={18204} /></strong><span>files compared</span></div></div>
        <div className="box"><b>After the reset <span className="note">your own checklist</span></b>{['Sign in to mail', 'Turn on BitLocker', 'Pair the headphones'].map((t) => <Todo key={t} t={t} />)}</div></>
        : <><div className="line"><Select hide label="Category" value={cat} set={setCat} options={['All categories', 'Developer tools', 'Apps']} /><Select hide label="Reason" value={why} set={setWhy} options={['Any reason', 'No internet', 'Check failed', 'Waiting']} /><span className="note">Developer tools: {13 - open.filter((f) => f.cat === 'Developer tools').length} of 13 done. Apps: {41 - open.filter((f) => f.cat === 'Apps').length} of 41 done.</span></div>
          <div className="rows">{shown.map((f) => <div className={`row ${f.state === 'done' || f.state === 'accepted' ? 'gone' : ''}`} key={f.id} style={{ alignItems: 'start' }}>
            <span className="line" style={{ flexWrap: 'nowrap', width: 78 }}>{f.state === 'failed' ? <Check hide on={sel.includes(f.id)} set={(v) => setSel(v ? [...sel, f.id] : sel.filter((x) => x !== f.id))} label={`Select ${f.name}`} /> : <span style={{ width: 23 }} />}<span className={`tile ${f.state === 'retrying' ? 'hot spin' : ''}`}><Icon n={{ failed: 'cross', waiting: 'clock', retrying: 'retry', done: 'check', accepted: 'minus' }[f.state] as IconName} /></span></span>
            <div><b>{f.name}</b><small>{f.state === 'done' ? 'Restored and checked.' : f.state === 'retrying' ? 'Trying again.' : f.text}</small><small><code data-tip="A stable name for this cause. Handy when you ask for help.">{f.code}</code>{f.tries > 0 && `, tried ${f.tries} ${f.tries === 1 ? 'time' : 'times'}`}</small>
              {f.state === 'failed' && <Fold title="Try it another way" open={f.code === 'REPEATED_FAILURE'}><div className="line">{(f.id === 'label' ? ['Install the older runtime first', 'Show its window', 'Finish it by hand'] : ['Another download server', 'Use an attached installer', 'Another version']).map((t) => <Btn small key={t} onClick={() => retry([f.id], true)}>{t}</Btn>)}<Btn small kind="quiet" onClick={() => accept(f.id)}>Accept without it</Btn></div></Fold>}</div>
            <span className="end">{f.state === 'failed' ? <Btn small icon="retry" onClick={() => retry([f.id])} tip={f.id === 'py' ? 'Tries it again, then starts the shop-api environment that waits for it.' : undefined}>Retry</Btn> : f.state === 'waiting' ? <Status k="wait" tip="This needs Python 3.12.8, which failed. It will start by itself once Python is installed.">Waiting for Python 3.12.8</Status> : f.state === 'done' ? <Status k="ok">Done</Status> : f.state === 'accepted' ? <Status k="off">Accepted</Status> : <Status k="wait">Working</Status>}</span></div>)}</div>{!shown.length && <p>Nothing matches both filters.</p>}</>}
    </Page>
  )
}
function Todo({ t }: { t: string }) { const [on, setOn] = useState(false); return <Check on={on} set={setOn} label={t} /> }

function Rescue() {
  const [src, setSrc] = useState<'' | 'usb' | 'old'>('')
  return (
    <Page title="No backup? Let’s dig." kicker={<button className="crumb" {...link('restore')}><Icon n="back" size={13} />Restore</button>} scene={['picture', { art: digArt, bob: true }]} lead="Connect the old drive. Iterum only reads it, never writes to it."
      foot={<Btn kind="main" icon="search" off={!src && 'Choose where the old Windows is first'} {...link('backups/new/scan')}>Look through it</Btn>}>
      <Pick label="Old Windows" value={src} set={setSrc} options={[{ v: 'usb', icon: 'usb', t: 'H: Old laptop drive', d: 'USB adapter. Windows 10, user “sam”. Last used 2 October.' }, { v: 'old', icon: 'folder', t: 'C:\\Windows.old', d: 'Windows deletes it in 6 days. Rescue this one first.' }]} />
      <div className="cols"><div className="box"><b>Usually comes back</b><ul className="ticks">{['Files, projects and Git data', 'The list of apps and versions', 'Settings, bookmarks, Firefox profiles', 'Fonts, PATH and drivers'].map((t) => <li key={t}><Icon n="check" size={12} />{t}</li>)}</ul></div>
        <div className="box"><b>Usually doesn’t</b><ul className="ticks">{['Chrome and Edge passwords', 'Passkeys and Windows Hello', 'Licences tied to that PC', 'Encrypted files without their key'].map((t) => <li key={t}><Icon n="cross" size={12} />{t}</li>)}</ul></div></div>
      <div className="warnline"><Icon n="bang" size={12} />If the drive clicks or keeps disconnecting, stop and ask a recovery specialist. A long scan can finish it off.</div>
    </Page>
  )
}
const digArt = ['....#....', '....#....', '....#....', '....#....', '..#####..', '..#ooo#..', '..#ooo#..', '...#o#...', '....#....']

function Profiles() {
  return (
    <Page title="Saved ways to restore." kicker={<button className="crumb" {...link('restore')}><Icon n="back" size={13} />Restore</button>} scene={['picture', { art: starArt }]} lead="What to bring back, which versions, and how much to ask.">
      <div className="rows">{([['Everything, asks when unclear', 'The default. Exact versions for tools, newest for browsers.', 'star'], ['Work laptop', '14 apps, 6 projects, no games or photos. Places from “Laptop”.', 'pc'], ['Just my files', 'Documents, Photos and the vault.', 'folder']] as [string, string, IconName][]).map(([a, b, i]) => <div className="row" key={a}><span className="tile"><Icon n={i} /></span><span><b>{a}</b><small>{b}</small></span><span className="end"><Btn small icon="open" kind="quiet" onClick={() => toast(`“${a}” would be exported as a readable file.`)}>Export</Btn><Btn small kind="main" {...link('restore/wizard/choose')}>Use it</Btn></span></div>)}</div>
      <div className="line"><Btn icon="plus" onClick={() => toast('A new profile starts from the choices you make in the restore steps.')}>New profile</Btn><Btn kind="quiet" onClick={() => toast('A file window would open here.')}>Import one</Btn></div>
    </Page>
  )
}
const starArt = ['....#....', '...###...', '...###...', '#########', '.##ooo##.', '..#ooo#..', '..#####..', '.###.###.', '.#.....#.']

export function RestorePages({ at }: { at?: string }) {
  const step = use((s) => s.path.split('/')[2])
  if (at === 'wizard') return { choose: <Choose />, place: <Place />, check: <CheckStep />, review: <ReviewStep />, run: <Run /> }[step] ?? <Choose />
  return at === 'results' ? <Results /> : at === 'rescue' ? <Rescue /> : at === 'profiles' ? <Profiles /> : <Start />
}
