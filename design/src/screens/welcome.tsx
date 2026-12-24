import { useEffect, useRef, useState } from 'react'
import { bed } from '../bed/bed'
import { sound } from '../bed/sound'
import { go, set, setLook, setSound, setTheme, toast, use } from '../store'
import { Btn, Check, Field, Seg, Title } from '../ui/kit'

const list = 'copper lantern harbor pencil violet anchor mango thunder pocket cedar window otter'.split(' ')

/** First run. You press the bed, and it remembers your hand. That is the whole product in one gesture. */
export function Welcome({ step = 'hand' }: { step?: string }) {
  const [held, setHeld] = useState(0), [done, setDone] = useState(false)
  const v = useRef(0), down = useRef(false), raf = useRef(0), t0 = useRef(0)
  const theme = use((s) => s.themeChoice), snd = use((s) => s.sound), look = use((s) => s.look), min = use((s) => s.drawn) === 'minimal'
  const [pass, setPass] = useState(''), [again, setAgain] = useState(''), [kept, setKept] = useState(false)

  const shape = () => bed.shape('hand', step === 'hand' ? { pose: 'open', lift: done ? 1 : 0.1 + v.current * 0.9, gesture: 'still', scale: 0.93, height: 8, ghost: 0.34 } : step === 'look' ? { pose: 'two', gesture: 'nod' } : step === 'pass' ? { pose: 'fist', gesture: 'still' } : { pose: 'up', gesture: 'nod' })
  useEffect(shape, [step, done]) // eslint-disable-line
  useEffect(() => () => cancelAnimationFrame(raf.current), [])
  const loop = (t: number) => {
    const dt = Math.min(0.05, (t - t0.current) / 1000); t0.current = t
    v.current = Math.max(0, Math.min(1, v.current + (down.current ? dt / 1.3 : -dt / 0.5)))
    setHeld(v.current); shape()
    if (v.current >= 1) { setDone(true); bed.ring(4); sound.done(); return }
    if (v.current > 0 || down.current) raf.current = requestAnimationFrame(loop)
  }
  const press = () => { if (done) return; down.current = true; t0.current = performance.now(); cancelAnimationFrame(raf.current); raf.current = requestAnimationFrame(loop) }
  const lift = () => { down.current = false }
  const weak = pass.length > 0 && pass.length < 14, differs = again.length > 0 && again !== pass
  const next = (s: string) => (e: React.MouseEvent) => { bed.tap(e.clientX, e.clientY, 2); go('welcome/' + s) }

  return (
    <div className="welcome">
      <div className="stage" data-stage role="presentation" style={{ touchAction: 'none' }} onPointerDown={press} onPointerUp={lift} onPointerLeave={lift} />
      <section className="panel card" data-well key={step + done}>
        {step === 'hand' && !done && <><Title>Put your hand here.</Title><p className="lead">{min ? 'Press the dots on the left and hold. Or hold this button.' : 'Press the pins on the left and hold. Or hold this button.'}</p>
          <div className="line"><button type="button" className="hold btn" style={{ ['--held' as string]: held }} onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); press() }} onPointerUp={lift} onKeyDown={(e) => { if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); if (!e.repeat) press() } }} onKeyUp={lift}><span className="face">Hold</span></button><Btn kind="quiet" onClick={() => { v.current = 1; setDone(true) }}>Skip this</Btn></div></>}
        {step === 'hand' && done && <><Title>It remembers.</Title><p className="lead">That’s what Iterum does for your PC. It keeps the shape of it: apps, files, settings, the way you left them. When the PC is wiped, it raises the same shape again.</p>
          <div className="line"><Btn kind="main" after="arrow" onClick={next('look')} autoFocus>Set it up</Btn><Btn onClick={(e) => { go('restore', e) }}>I already have a backup</Btn></div></>}
        {step === 'look' && <><Title>Make it yours.</Title><p className="lead">You can change all of this later.</p>
          <div className="line"><Seg label="Theme" value={theme} set={(t) => setTheme(t)} options={[['system', 'Like Windows'], ['day', 'Day'], ['night', 'Night']]} /></div>
          <div className="line"><Seg label="Look" value={look} set={(v) => void setLook(v)} options={[['auto', 'Automatic'], ['full', 'Full 3D'], ['minimal', 'Minimal']]} /></div>{min && look === 'auto' && <p className="note">Minimal suits this PC better.</p>}<Check on={snd} set={setSound} label={min ? 'Let the buttons make sound' : 'Let the pins make sound'} /><p className="note">No account, no sign-up. Iterum works offline and checks GitHub only for its own updates.</p>
          <div className="line"><Btn kind="main" after="arrow" onClick={next('pass')}>Next</Btn></div></>}
        {step === 'pass' && <><Title>One passphrase.</Title><p className="lead">It locks every backup. A sentence works better than a puzzle.</p>
          <Field label="Passphrase" type="password" value={pass} set={setPass} auto bad={weak ? 'Too short. Use at least 14 characters.' : undefined} note="In this prototype, type anything with 14 characters." /><Field label="Type it again" type="password" value={again} set={setAgain} bad={differs ? 'These two don’t match yet.' : undefined} />
          <div className="line"><Btn kind="main" after="arrow" off={pass.length < 14 ? 'Type a passphrase of at least 14 characters first' : again !== pass ? 'Type the same passphrase twice' : false} onClick={next('key')}>Next</Btn></div></>}
        {step === 'key' && <><Title>Keep this somewhere else.</Title><p className="lead">If you forget the passphrase, these words open your backups. <b>If you lose both, nobody can. Not us either.</b></p>
          <ol className="words">{list.map((w) => <li key={w}>{w}</li>)}</ol><Check on={kept} set={setKept} label="I wrote it down, and not on this PC" />
          <div className="line"><Btn icon="print" onClick={() => toast('Your printer would start now. The page isn’t saved as a file.')}>Print it</Btn><Btn kind="main" after="arrow" off={!kept && 'Tick the box once the words are saved somewhere else'} onClick={(e) => { set({ empty: false }); go('backups/new/situation', e) }}>Make the first backup</Btn></div></>}
      </section>
    </div>
  )
}
