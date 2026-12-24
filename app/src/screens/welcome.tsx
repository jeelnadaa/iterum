import { useEffect, useRef, useState } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Seg, Title } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, fault } from '../api'
import { Learn, Oops, useNewPass } from '../parts'
import { bump, change, go, setLook, setSound, setTheme, use, useBusy, useSettings, useUnsaved } from '../store'
import type { Fault } from '../types'
import { KeyShown } from './place'

const tour: { t: string; d: string; icon: IconName; pose: string; at: string; look: string }[] = [
  { t: 'It looks around.', d: 'Iterum finds your apps, tools, projects and files, and shows what exists only here. You choose what matters. It changes nothing while it looks.', icon: 'pc', pose: 'one', at: 'pc', look: 'Open My PC' },
  { t: 'It keeps a copy.', d: 'Onto a USB drive, a network folder or online storage. Everything is encrypted first, and read back afterwards, because a copy nobody has read is only a hope.', icon: 'backups', pose: 'two', at: 'backups', look: 'Open Backups' },
  { t: 'It tells you when you can.', d: 'Before you reset Windows, press “Is it safe to wipe?”. Iterum looks at everything again and lists what you would lose, by name.', icon: 'hand', pose: 'three', at: 'home/wipe', look: 'Open the check' },
  { t: 'It puts things back.', d: 'On this PC or another one. You read the plan first. What only you can do, such as signing in, becomes a short task with steps.', icon: 'restore', pose: 'four', at: 'restore', look: 'Open Restore' },
  { t: 'It takes things back too.', d: 'Every restore can be undone, all of it or one thing. Nothing is deleted: it waits in quarantine first.', icon: 'undo', pose: 'fist', at: 'activity/undo', look: 'Open Undo' },
]

/** First run. You press the bed, and it remembers your hand. That is the whole product in one gesture. */
export function Welcome({ step = 'hand' }: { step?: string }) {
  const [held, setHeld] = useState(0), [done, setDone] = useState(false), [at, setAt] = useState(0)
  const v = useRef(0), down = useRef(false), raf = useRef(0), t0 = useRef(0)
  const s = useSettings().look, vault = use((x) => x.e.vault), min = use((x) => x.drawn) === 'minimal'
  const pass = useNewPass(), [key, setKey] = useState(''), [kept, setKept] = useState(false), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy()
  useUnsaved(!!key && !kept)

  const shape = () => bed.shape('hand', step === 'hand' ? { pose: 'open', lift: done ? 1 : 0.1 + v.current * 0.9, gesture: 'still', scale: 0.93, height: 8, ghost: 0.34 } : { pose: step === 'look' ? 'two' : step === 'pass' ? 'fist' : step === 'tour' ? tour[at].pose : 'up', gesture: step === 'pass' ? 'still' : 'nod' } as never)
  useEffect(shape, [step, done, at]) // eslint-disable-line
  useEffect(() => () => cancelAnimationFrame(raf.current), [])
  const loop = (t: number) => {
    const dt = Math.min(0.05, (t - t0.current) / 1000); t0.current = t
    v.current = Math.max(0, Math.min(1, v.current + (down.current ? dt / 1.3 : -dt / 0.5)))
    setHeld(v.current); shape()
    if (v.current >= 1) { setDone(true); bed.ring(4); sound.done(); return }
    if (v.current > 0 || down.current) raf.current = requestAnimationFrame(loop)
  }
  const press = () => { if (done || step !== 'hand') return; down.current = true; t0.current = performance.now(); cancelAnimationFrame(raf.current); raf.current = requestAnimationFrame(loop) }
  const lift = () => { down.current = false }
  const next = (to: string) => (e: React.MouseEvent) => { bed.tap(e.clientX, e.clientY, 2); go('welcome/' + to) }
  /** Leaves for good. From now on Iterum opens on Home. */
  const leave = (to: string) => (e: React.MouseEvent) => { const from = { clientX: e.clientX, clientY: e.clientY }; void change({ look: { welcomed: true } }).then(() => go(to, from)) }
  const make = () => wait(async () => { setErr(null); try { const r = await ask<{ recovery: string }>('vault_create', { password: pass.value }); pass.clear(); setKey(r.recovery); bump(); sound.done(); go('welcome/key') } catch (e) { setErr(fault(e)); sound.wrong() } })
  const t = tour[at]

  return (
    <div className="welcome">
      <div className="stage" data-stage role="presentation" style={{ touchAction: 'none' }} onPointerDown={press} onPointerUp={lift} onPointerLeave={lift} />
      <section className="panel card" data-well key={step + done + at}>
        {step === 'hand' && !done && <><Title>Put your hand here.</Title><p className="lead">{min ? 'Press the dots on the left and hold. Or hold this button.' : 'Press the pins on the left and hold. Or hold this button.'}</p>
          <div className="line"><button type="button" className="hold btn" style={{ ['--held' as string]: held }} onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); press() }} onPointerUp={lift} onKeyDown={(e) => { if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); if (!e.repeat) press() } }} onKeyUp={lift}><span className="face">Hold</span></button><Btn kind="quiet" onClick={() => { v.current = 1; setDone(true) }}>Skip this</Btn></div></>}
        {step === 'hand' && done && <><Title>It remembers.</Title><p className="lead">That’s what Iterum does for your PC. It keeps the shape of it: apps, files, settings, the way you left them. When the PC is wiped, it raises the same shape again.</p>
          <div className="line"><Btn kind="main" after="arrow" onClick={next('look')} autoFocus>Set it up</Btn><Btn onClick={leave('restore')}>I already have a backup</Btn></div></>}
        {step === 'look' && <><Title>Make it yours.</Title><p className="lead">You can change all of this later.</p>
          <div className="line"><Seg label="Theme" value={s.theme} set={(x) => setTheme(x)} options={[['auto', 'Like Windows'], ['day', 'Day'], ['night', 'Night']]} /></div>
          <div className="line"><Seg label="Look" value={s.mode} set={(x) => void setLook(x)} options={[['auto', 'Automatic'], ['full', 'Full 3D'], ['minimal', 'Minimal']]} /></div>{min && s.mode === 'auto' && <p className="note">Minimal suits this PC better.</p>}<Check on={s.sound} set={setSound} label={min ? 'Let the buttons make sound' : 'Let the pins make sound'} /><p className="note">No account, no sign-up. Iterum works offline and asks GitHub only for its own updates.</p>
          <div className="line"><Btn kind="main" after="arrow" onClick={next(vault.exists ? 'tour' : 'pass')}>Next</Btn><Btn kind="quiet" onClick={leave('home')}>Skip the rest</Btn></div></>}
        {step === 'pass' && <><Title>One passphrase.</Title><p className="lead">It locks your <Learn of="recovery key">recovery key</Learn> and your notes. A sentence works better than a puzzle.</p>
          <form className="body" style={{ gap: 14 }} onSubmit={(e) => { e.preventDefault(); if (!pass.off && !busy) void make() }}>{pass.fields('Passphrase')}<Oops e={err} />
            <div className="line"><Btn kind="main" after="arrow" type="submit" off={busy ? 'One moment' : pass.off}>{busy ? 'One moment' : 'Next'}</Btn><Btn kind="quiet" onClick={leave('home')}>Later</Btn></div></form><p className="note">Nothing of it leaves this PC. You can use the same one for your backups.</p></>}
        {step === 'key' && (key ? <><Title>Keep this somewhere else.</Title><p className="lead">If you forget the passphrase, this key opens everything. <b>If you lose both, nobody can. Not us either.</b></p>
          <KeyShown value={key} kept={kept} setKept={setKept} />
          <div className="line"><Btn kind="main" after="arrow" off={!kept && 'Tick the box once the key is saved somewhere else'} onClick={leave('backups/new/situation')}>Make the first backup</Btn><Btn off={!kept && 'Tick the box once the key is saved somewhere else'} onClick={next('tour')}>Show me around first</Btn></div></>
          : <><Title>The key is made.</Title><p className="lead">You can see it again in Notes & Vault, under “For emergencies”.</p><div className="line"><Btn kind="main" onClick={leave('home')}>Go Home</Btn></div></>)}
        {step === 'tour' && <><p className="note num">{at + 1} of {tour.length}</p><Title>{t.t}</Title><p className="lead">{t.d}</p>
          <div className="line">{at > 0 && <Btn icon="back" onClick={() => setAt(at - 1)}>Back</Btn>}{at < tour.length - 1 ? <Btn kind="main" after="arrow" autoFocus onClick={() => setAt(at + 1)}>Next</Btn> : <Btn kind="main" icon="home" autoFocus onClick={leave('home')}>That’s it</Btn>}<Btn kind="quiet" icon={t.icon} onClick={leave(t.at)}>{t.look}</Btn>{at < tour.length - 1 && <Btn kind="quiet" onClick={leave('home')}>End the tour</Btn>}</div>
          {at === tour.length - 1 && <p className="note"><Icon n="help" size={12} /> Press F1 at any time for what words mean, and Ctrl K to find anything.</p>}</>}
      </section>
    </div>
  )
}
