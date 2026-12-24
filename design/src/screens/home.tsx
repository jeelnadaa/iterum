import { useEffect, useRef, useState } from 'react'
import { bed } from '../bed/bed'
import { countPose } from '../bed/hand'
import { sound } from '../bed/sound'
import { lostItems, type Lost, type Task } from '../data'
import { finishTask, get, go, link, set, toast, use } from '../store'
import { Btn, Fold, Page, Path, Plate, Status, Title } from '../ui/kit'
import { Icon } from '../ui/icons'

const words = ['Nothing needs', 'One thing needs', 'Two things need', 'Three things need', 'Four things need', 'Five things need']

function Home() {
  const tasks = use((s) => s.tasks), empty = use((s) => s.empty), lost = use((s) => s.lost), saved = use((s) => s.vaultSaved)
  const open = tasks.filter((t) => t.state === 'open'), first = useRef(true)
  useEffect(() => { first.current = false }, [])
  if (empty) return (
    <Page title="This PC has no backup." scene={['hand', { pose: 'open', gesture: 'wave' }]} lead="If it broke today, you’d start from zero. The first backup takes a few questions and then runs by itself.">
      <div className="line"><Btn kind="main" icon="backups" onClick={(e) => { set({ empty: false }); go('backups/new/situation', e) }}>Make the first backup</Btn><Btn {...link('restore/rescue')}>My old PC won’t start</Btn></div>
      <p className="note">Nothing is uploaded. Iterum looks at what’s here, shows you, and asks before it saves anything.</p>
    </Page>)
  const next = open[0]
  return (
    <Page title={`${words[open.length]} you.`} scene={['hand', { pose: countPose(open.length), gesture: first.current ? 'wave' : 'nod' }]}
      lead={open.length ? 'Your last backup is 3 days old and its files were read back and checked. These are the parts only you can do.' : 'Your last backup is 3 days old and its files were read back and checked.'}
      side={<Plate label="Last backup"><div className="line" style={{ justifyContent: 'space-between' }}><b>Last backup</b><Status k="ok" tip="Every byte was read back from BACKUP-2 and matched.">Checked</Status></div><p className="note">21 December, 20:14. 86 GB on BACKUP-2.</p></Plate>}
      foot={<><Btn kind={open.length ? 'plain' : 'main'} icon="hand" {...link('home/wipe')} tip="Shows what would be gone if you reset this PC now. Nothing is changed.">Is it safe to wipe?</Btn><Btn icon="backups" {...link('backups/new/run')} tip="Saves what changed since 21 December to BACKUP-2.">Back up now</Btn></>}>
      {next ? (
        <div className="box"><p className="note" style={{ fontWeight: 700 }}>Start with this one</p><p className="big">{next.title}</p><p>{next.why}</p>
          <div className="line"><Btn kind="main" after="arrow" onClick={(e) => go(next.page ?? 'home/tasks', e)}>{next.cta}</Btn><Btn kind="quiet" {...link('home/tasks')}>See all {open.length === 1 ? '' : open.length} tasks</Btn></div></div>
      ) : <div className="box"><p className="big">You’re done here.</p><p>The next backup runs on Sunday at 20:00, if BACKUP-2 is plugged in.</p></div>}
      <div className="rows">
        {lost.length > 0 && <button className="row" type="button" {...link('home/wipe')}><span className="tile"><Icon n="warn" /></span><span><b>{lost.length} {lost.length === 1 ? 'thing exists' : 'things exist'} only on this PC</b><small>A wipe would destroy {lost.length === 1 ? 'it' : 'them'}. No backup has {lost.length === 1 ? 'it' : 'them'} yet.</small></span><Icon n="arrow" /></button>}
        <div className="row"><span className="tile"><Icon n="disk" /></span><span><b>There’s only one copy</b><small>If BACKUP-2 breaks, so does the plan. Two copies on two devices is safer.</small></span><span className="end"><Btn small {...link('settings/storage')}>Add a second place</Btn></span></div>
        {!saved && <button className="row" type="button" {...link('vault')}><span className="tile"><Icon n="vault" /></span><span><b>2 vault entries aren’t in a backup yet</b><small>They’re encrypted on this PC and go into the next backup.</small></span><Icon n="arrow" /></button>}
      </div>
    </Page>
  )
}

function Tasks() {
  const tasks = use((s) => s.tasks), open = tasks.filter((t) => t.state === 'open')
  const [sel, pick] = useState(open.find((t) => !t.page)?.id ?? '')
  return (
    <Page title="Things only you can do." kicker={<button className="crumb" {...link('home')}><Icon n="back" size={13} />Home</button>} scene={['hand', { pose: open.length ? countPose(open.length) : 'up', gesture: 'nod' }]}
      lead="Windows and some apps keep a step for you on purpose. Each task says why, and what happens if you skip it.">
      <div className="rows">{tasks.map((t) => <TaskRow key={t.id} t={t} open={sel === t.id} toggle={() => pick(sel === t.id ? '' : t.id)} />)}</div>
    </Page>
  )
}

function TaskRow({ t, open, toggle }: { t: Task; open: boolean; toggle: () => void }) {
  const [over, setOver] = useState(false), [file, setFile] = useState('')
  const done = t.state !== 'open'
  const take = (name: string) => { setFile(name); setOver(false) }
  return (
    <div className={`row ${done ? 'gone' : ''}`} style={{ alignItems: 'start' }}>
      <span className={`tile ${done ? '' : 'hot'}`}><Icon n={t.state === 'done' ? 'check' : t.icon} /></span>
      <div><b>{t.title}</b><small>{t.why}</small>
        {open && !done && !t.page && <div className="body rise" style={{ gap: 14, paddingTop: 14 }}>
          <ol className="steps">{t.steps.map((s) => <li key={s}><span>{s}</span></li>)}</ol>
          {t.path && <Path>{t.path}</Path>}
          {t.id === 'licence' && (file ? <div className="box"><Status k="ok">{file}</Status><p className="note">Looks like a licence file: product, name and 2 devices. It will go into the vault, encrypted.</p><div className="line"><Btn kind="main" small icon="check" onClick={() => finishTask(t.id)}>Keep it</Btn><Btn small kind="quiet" onClick={() => setFile('')}>Choose another</Btn></div></div>
            : <label className={`drop ${over ? 'over' : ''}`} onDragOver={(e) => { e.preventDefault(); setOver(true) }} onDragLeave={() => setOver(false)} onDrop={(e) => { e.preventDefault(); take(e.dataTransfer.files[0]?.name ?? 'photo-editor.lic') }}>
              <input type="file" aria-label="Attach the licence file" onChange={(e) => take(e.target.files?.[0]?.name ?? 'photo-editor.lic')} /><Icon n="file" size={28} /><b>Drop the file here, or choose it</b><small>This prototype reads only its name.</small></label>)}
          <p className="note"><b>If you skip it:</b> {t.skip}</p>
        </div>}
        {(!open || t.page) && !done && <small><b>If you skip it:</b> {t.skip}</small>}
        {!done && <div className="line" style={{ paddingTop: 12 }}>
          {t.page ? <Btn small kind="main" after="arrow" {...link(t.page)}>{t.cta}</Btn> : open ? (t.id === 'bitlocker' && <><Btn small icon="open" onClick={() => toast('Windows Settings would open here.')}>{t.cta}</Btn><Btn small kind="main" icon="retry" onClick={() => finishTask(t.id)}>Check again</Btn></>) : <Btn small onClick={toggle}>Show me how</Btn>}
          <Btn small kind="quiet" onClick={() => finishTask(t.id, 'later')}>Remind me later</Btn><Btn small kind="quiet" onClick={() => finishTask(t.id, 'skipped')}>Skip</Btn></div>}
      </div>
      <span className="end">{done ? <Status k={t.state === 'done' ? 'ok' : t.state === 'later' ? 'wait' : 'off'}>{t.state === 'done' ? 'Done' : t.state === 'later' ? 'Tomorrow' : 'Skipped'}</Status> : <Status k={t.level === 2 ? 'warn' : 'wait'} tip={t.level === 2 ? 'Iterum opens the right screen and notices when you’re finished.' : 'Iterum gives you the exact steps, then checks the result.'}>{t.level === 2 ? 'We do it together' : 'You do it, I check'}</Status>}</span>
    </div>
  )
}

/** Assisted password export. The person types their PIN only into the real Windows prompt. */
function Passwords() {
  const [step, go2] = useState(0), timer = useRef(0)
  useEffect(() => () => clearTimeout(timer.current), [])
  const forward = (n: number, wait = 0) => { clearTimeout(timer.current); timer.current = window.setTimeout(() => { go2(n); bed.ring(1.4) }, wait) }
  const says = ['Edge will hand them over.', 'Your turn, in Edge.', 'Got the file.', 'In the vault.']
  return (
    <Page title={says[step]} kicker={<button className="crumb" {...link('home/tasks')}><Icon n="back" size={13} />Tasks</button>}
      scene={['hand', step === 0 ? { pose: 'one', gesture: 'nod' } : step === 1 ? { pose: 'open', gesture: 'tap' } : step === 2 ? { pose: 'three', gesture: 'nod' } : { pose: 'fist', gesture: 'nod' }]}
      foot={step === 0 ? <><Btn kind="main" icon="open" onClick={() => forward(1)}>Open Edge</Btn><Btn {...link('home/tasks')}>Use browser sync instead</Btn></> : step === 1 ? <><Btn kind="main" icon="check" onClick={() => forward(2)}>I saved the file</Btn><Btn kind="quiet" onClick={() => forward(0)}>Start over</Btn></>
        : step === 2 ? <Btn kind="main" icon="vault" onClick={() => { sound.wave(0.5); forward(3, 300) }}>Encrypt into the vault</Btn> : <Btn kind="main" onClick={(e) => { finishTask('edge'); go('home', e) }}>Finish</Btn>}>
      <ol className="stepper" aria-label="Progress">{['Get ready', 'Export', 'Check', 'Locked away'].map((t, i) => <li key={t} className={i === step ? 'on' : i < step ? 'past' : ''} aria-current={i === step ? 'step' : undefined}><i />{t}</li>)}</ol>
      {step === 0 && <><p>Browsers lock passwords to this PC, so copying the file would give you 312 locked boxes. Exporting works. It takes about a minute.</p>
        <ol className="steps"><li><span>Iterum opens Edge at the right page.</span></li><li><span>You choose Export and prove it’s you. <b>Windows asks for your PIN, not Iterum.</b> Iterum never asks for it.</span></li><li><span>You save the file. Iterum checks it, encrypts it and deletes the readable copy.</span></li></ol></>}
      {step === 1 && <><ol className="steps"><li><span>In Edge, choose <b>Export passwords</b>.</span></li><li><span>Confirm with Windows Hello.</span></li><li><span>Save the file in this folder:</span></li></ol><Path>C:\Users\sam\AppData\Local\Iterum\drop\edge</Path><p className="note">Only you can open this folder. Iterum watches it, and your Downloads folder, until this task is over.</p></>}
      {step === 2 && <div className="box"><p className="big">312 passwords found</p><Status k="ok">All columns are there</Status><Status k="warn">4 rows have no website. They’re kept as notes.</Status><p className="note">Iterum doesn’t show the passwords or write them to a log.</p></div>}
      {step === 3 && <><div className="rows"><div className="row"><span className="tile"><Icon n="check" /></span><span><b>312 passwords encrypted and read back</b><small>They go into the next backup.</small></span><span /></div><div className="row"><span className="tile"><Icon n="bin" /></span><span><b>The readable file is deleted</b><small>It skipped the Recycle Bin.</small></span><span /></div></div>
        <Fold title="What deleting can’t promise">On an SSD, traces of a deleted file can survive for a while. Turning on BitLocker for C: takes care of that.</Fold></>}
    </Page>
  )
}

const checks: [string, string][] = [
  ['The backup was read back and every file matched', 'BACKUP-2, 21 December'], ['The backup isn’t on a drive that gets erased', 'F: is a separate USB drive'],
  ['You still know the passphrase', 'You typed it on 21 December'], ['No readable password file is left behind', 'Drop folder and Downloads checked'],
]

function Wipe() {
  const lost = use((s) => s.lost), tasks = use((s) => s.tasks), blockers = tasks.filter((t) => t.state === 'open')
  const left = lostItems.filter((l) => lost.includes(l.id)), ready = !left.length && !blockers.length
  const [held, setHeld] = useState(0), [flat, setFlat] = useState(false), raf = useRef(0), btn = useRef<HTMLButtonElement>(null)
  const v = useRef(0), down = useRef(false), auto = useRef(false), t0 = useRef(0)
  const paint = () => {
    const word = v.current >= 1 && ready ? 'again' : undefined
    bed.shape('wipe', { lost: left.map(({ x, y, size }) => ({ x, y, size })), flat: v.current, word })
  }
  useEffect(paint, [lost.length]) // eslint-disable-line
  useEffect(() => () => cancelAnimationFrame(raf.current), [])
  const loop = (t: number) => {
    const dt = Math.min(0.05, (t - t0.current) / 1000); t0.current = t
    const on = down.current || auto.current
    v.current = Math.max(0, Math.min(1, v.current + (on ? dt / 1.15 : -dt / 0.35)))
    setHeld(v.current); paint()
    if (v.current >= 1) { down.current = auto.current = false; setFlat(true); bed.ring(left.length ? 1.2 : 3.4); sound[left.length ? 'wrong' : 'done'](); return }
    if (v.current > 0 || on) raf.current = requestAnimationFrame(loop)
  }
  const start = (a: boolean) => { if (flat) return; if (a) auto.current = true; else down.current = true; t0.current = performance.now(); cancelAnimationFrame(raf.current); raf.current = requestAnimationFrame(loop) }
  const pressed = useRef(0)
  const release = () => { if (!down.current) return; down.current = false; if (performance.now() - pressed.current < 220) auto.current = true }
  const reset = () => { v.current = 0; setHeld(0); setFlat(false); bed.ring(1.6); requestAnimationFrame(paint) }
  const fix = (l: Lost) => { set({ lost: get().lost.filter((x) => x !== l.id) }); sound.done(); toast(l.id === 'notes' ? 'The 4 tabs are saved and in the backup.' : `Backed up and checked: ${l.name}`, { undo: () => set({ lost }) }) }
  return (
    <div className="page" style={{ gridTemplateColumns: 'minmax(0,1.1fr) minmax(0,1fr)' }}>
      <section className="panel" data-well aria-labelledby="page-title"><div className="scroll">
        <header className="head"><button className="crumb" {...link('home')}><Icon n="back" size={13} />Home</button>
          <Title id="page-title">{flat ? (left.length ? 'This is what’s gone.' : ready ? 'And again.' : 'Almost flat.') : ready ? 'Ready to wipe.' : 'Not ready to wipe.'}</Title>
          <p className="lead" role="status">{flat ? (left.length ? `Everything else comes back. ${left.length === 1 ? 'This one wouldn’t' : `These ${left.length} wouldn’t`}.` : ready ? 'Nothing left standing. All of it comes back.' : `Your files come back. ${blockers.length === 1 ? 'One task is' : `${blockers.length} tasks are`} still open, and what they cover doesn’t.`) : 'Press your PC flat and see what’s left standing. It’s only a picture. Nothing on your PC changes.'}</p></header>
        <div className="body">
          <div className="line">{flat ? <Btn icon="retry" onClick={reset}>Raise it again</Btn> : (
            <button ref={btn} type="button" className="hold btn" style={{ ['--held' as string]: held }} data-tip="A quick tap works too" aria-description="Shows what a reset would destroy. Nothing is changed."
              onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); pressed.current = performance.now(); start(false) }} onPointerUp={release} onPointerCancel={release}
              onClick={(e) => { if (e.detail === 0) start(true) }}><span className="face">Press and hold<small>Show me a wipe</small></span></button>)}</div>
          {left.length > 0 && <div><p className="group">What you would lose if you wiped now</p><div className="rows">{left.map((l) => <div className="row" key={l.id}><span className="tile hot"><Icon n={l.icon} /></span><span><b>{l.name}</b><small>{l.where}</small></span><span className="end"><Btn small kind="main" onClick={() => fix(l)}>{l.fix}</Btn><Btn small kind="quiet" tip="It leaves this list, but stays in the report" onClick={() => { set({ lost: lost.filter((x) => x !== l.id) }); toast(`You accepted losing ${l.name}`, { undo: () => set({ lost }) }) }}>I can lose it</Btn></span></div>)}</div></div>}
          {blockers.length > 0 && <div><p className="group">Still open</p><div className="rows">{blockers.map((t) => <button className="row" key={t.id} type="button" {...link(t.page ?? 'home/tasks')}><span className="tile"><Icon n={t.icon} /></span><span><b>{t.title}</b><small>{t.skip}</small></span><Icon n="arrow" /></button>)}</div></div>}
          <div><p className="group">Checked just now</p><div className="rows">{checks.map(([a, b]) => <div className="row" key={a}><Status k="ok"><span className="vh">Passed</span></Status><span><b>{a}</b><small>{b}</small></span><span /></div>)}</div></div>
          <p className="note">Iterum never starts the reset itself. That button is in Windows, and it’s yours.</p>
        </div></div>
        <footer className="foot"><Btn icon="print" kind={ready ? 'main' : 'plain'} onClick={() => toast('The recovery sheet would print. It never contains your passphrase.')}>Print the recovery sheet</Btn><Btn icon="usb" {...link('backups/usb')}>Make a Reset USB</Btn></footer>
      </section>
      <div className="apron"><div className="stage" data-stage /></div>
    </div>
  )
}

export function HomePages({ at }: { at?: string }) {
  return at === 'tasks' ? <Tasks /> : at === 'passwords' ? <Passwords /> : at === 'wipe' ? <Wipe /> : <Home />
}
