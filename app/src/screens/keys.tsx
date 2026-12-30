// Private keys: what each one is for, where it is safe, and the way into the vault and back.
import { useMemo, useState } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Fold, Page, Path, Plate, Status, type Mark } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, fault, pickFolder } from '../api'
import { Empty, Learn, Oops, Wait, usePlaces } from '../parts'
import { act, bump, doing, go, link, opened, toast, unlocked, use, useAsk, useBusy } from '../store'
import type { Fault } from '../types'
import { ago, list, many } from '../words'

type State = 'safe' | 'vault' | 'changed' | 'file' | 'stuck' | 'nowhere'
type Weight = 'never' | 'hard' | 'easy'
interface Key { sort: string; weight: Weight; what: string; loss: string; print: string; protected: boolean | null; hardware: boolean; uses: string[]; root: string; files: string[]; copies: string[]; beside: string[]; thumb: string; stuck: string; advice: string[] }
interface Here { id: string; name: string; at: string; bytes: number; changed: number | null; why: string[]; key: Key; state: State }
interface Back { entry: string; key: string; title: string; what: string; sort: string; weight: Weight; from: string; print: string; to: string; files: string[]; state: 'missing' | 'here' | 'differs'; differs: string[]; notes: string[] }
interface Keys { scanned: number | null; here: Here[]; back: Back[] | null }

const icons: Record<string, IconName> = { signing: 'code', encryption: 'shield', wallet: 'licence', ssh: 'key', gpg: 'key', certificate: 'licence', codes: 'code', vpn: 'globe', token: 'app' }
const states: Record<State, [string, Mark, string]> = {
  nowhere: ['Only here', 'bad', 'No backup and no vault has it.'],
  changed: ['Changed since', 'warn', 'The vault has an older one.'],
  vault: ['In your vault', 'warn', 'The vault itself is not in a backup yet.'],
  safe: ['Safe', 'ok', 'In your vault, and that is in a backup.'],
  file: ['In a backup', 'ok', 'Saved as an ordinary file of its folder.'],
  stuck: ['Can’t move', 'off', 'Windows or a chip never gives it out.'],
}
const weights: Record<Weight, string> = { never: 'Can’t be made again', hard: 'Hard to replace', easy: 'Easy to replace' }

function Line({ k, on, set, open, toggle }: { k: Here; on?: boolean; set?: (v: boolean) => void; open: boolean; toggle: () => void }) {
  const x = k.key, [t, mark, tip] = states[k.state]
  return (
    <div className={`row ${set ? 'pickable' : ''}`} style={{ alignItems: 'start' }}>
      {set && <Check on={!!on} set={set} label={k.name} hide />}
      <span className={`tile ${k.state === 'nowhere' && x.weight !== 'easy' ? 'hot' : ''}`}><Icon n={icons[x.sort] ?? 'key'} /></span>
      <button type="button" className="plain" onClick={toggle} aria-expanded={open} data-tip={open ? 'Close' : 'Show the details'}><b>{k.name}</b> <span className="note">{x.what}</span>
        <small>{x.uses.length ? `For ${list(x.uses)}. ` : ''}{x.loss}</small>
        {x.stuck ? <span className="warnline"><Icon n="bang" size={11} />{x.stuck}</span> : x.advice[0] && <span className="warnline"><Icon n="bang" size={11} />{x.advice[0]}</span>}</button>
      <span className="end"><Status k={x.weight === 'easy' && k.state === 'nowhere' ? 'off' : mark} tip={tip}>{t}</Status></span>
      {open && <div className="under rise">
        <p className="note">{[weights[x.weight], x.protected === true ? 'asks for its own password' : x.protected === false ? 'has no password' : '', k.changed ? `last changed ${ago(k.changed)}` : ''].filter(Boolean).join(', ')}</p>
        {k.at && <Path>{k.at}</Path>}
        {x.files.length > 1 && <p className="note"><b>Goes with it</b> {list(x.files.slice(1), 8)}</p>}
        {x.copies.length > 0 && <p className="note"><b>The same key again in</b> {list(x.copies, 6)}</p>}
        {x.print && <p className="note"><b>Fingerprint</b> <code>{x.print}</code></p>}
        {x.advice.slice(1).map((a) => <span className="warnline" key={a}><Icon n="bang" size={11} />{a}</span>)}
        {k.at && <div className="line"><Btn small kind="quiet" icon="open" onClick={() => void doing('show', { path: k.at })}>Show in Explorer</Btn></div>}
      </div>}
    </div>
  )
}

export function KeysPage({ tabs }: { tabs: React.ReactNode }) {
  const v = use((s) => s.e.vault), a = useAsk<Keys>('keys'), places = usePlaces(), [off, setOff] = useState<Record<string, boolean>>({}), [open, setOpen] = useState(''), [busy, wait] = useBusy(), [err, setErr] = useState<Fault | null>(null), [clash, setClash] = useState<Back | null>(null)
  const here = useMemo(() => a.v?.here ?? [], [a.v]), needs = here.filter((k) => k.state === 'nowhere' || k.state === 'changed')
  const alone = needs.filter((k) => k.key.weight !== 'easy'), again = here.filter((k) => k.key.weight === 'easy' && needs.includes(k)), stuck = here.filter((k) => k.state === 'stuck'), safe = here.filter((k) => !needs.includes(k) && k.state !== 'stuck')
  // What matters is ticked from the start. Sign-ins that are made again in a minute are not.
  const on = (k: Here) => !(off[k.id] ?? k.key.weight === 'easy'), picked = needs.filter(on)
  const back = a.v?.back?.filter((b) => b.state !== 'here') ?? [], ready = back.filter((b) => b.state === 'missing' && (b.to || b.key.startsWith('key:cert-')))
  const place = places.v?.find((x) => x.can_write && x.connected)
  const keep = () => wait(async () => {
    setErr(null)
    if (!v.exists) return go('vault')
    if (!(await unlocked())) return
    try {
      const r = await ask<{ kept: number; failed: { name: string; error: Fault }[] }>('keys_keep', { ids: picked.map((k) => k.id) })
      bump()
      if (r.kept) { sound.done(); bed.ring(2.4); toast(`${many(r.kept, 'key is', 'keys are')} in your vault.`) }
      if (r.failed.length) setErr({ code: r.failed[0].error.code, message: `${list(r.failed.map((f) => f.name))} could not go in: ${r.failed[0].error.message}` })
    } catch (e) { setErr(fault(e)); sound.wrong() }
  })
  const put = (l: Back[], how = 'ask', to?: string) => wait(async () => {
    setErr(null)
    let n = 0
    const notes: string[] = []
    try {
      for (const b of l) {
        const r = await ask<Back>('keys_back', { entry: b.entry, how, ...(to ? { to } : {}) })
        if (r.state === 'differs') { setClash({ ...r, to: to ?? r.to }); continue }
        n++
        notes.push(...r.notes)
      }
    } catch (e) { setErr(fault(e)); sound.wrong() }
    if (n) { sound.done(); bed.ring(2); toast([`${many(n, 'key is', 'keys are')} back.`, ...notes].join(' ')) }
    bump()
  })
  const backup = async () => { if (await opened(place)) void act(() => ask('backup', { place: place!.id, only: 'vault', name: 'Only the vault', check: 'new' }), () => `The vault is being saved to ${place!.name}.`) }
  const line = (k: Here, tick = false) => <Line key={k.id} k={k} on={on(k)} set={tick ? (x) => setOff({ ...off, [k.id]: !x }) : undefined} open={open === k.id} toggle={() => setOpen(open === k.id ? '' : k.id)} />
  const elsewhere = (b: Back) => void pickFolder(`Where ${b.title} goes`).then((to) => { if (to) void put([b], 'ask', to) })
  return (
    <Page title={!a.v ? 'Trying every lock.' : back.length ? 'Welcome back.' : alone.length ? 'One of a kind.' : here.length ? 'Every key has a spare.' : 'No keys here.'} scene={['vault', { open: v.open }]} tabs={tabs}
      lead={back.length ? 'These keys are in your vault, but not on this PC. Each one goes back to its old folder, readable only for you.' : 'Keys that sign your work, open your backups and let you into servers. Iterum knows them by what is inside, not by their names.'}
      foot={back.length && !picked.length ? <Btn kind="main" icon="key" off={busy ? 'One moment' : !ready.length && 'Each of these needs a decision from you'} onClick={() => void put(ready)}>{`Put ${many(ready.length, 'key', 'keys')} back`}</Btn>
        : picked.length ? <Btn kind="main" icon="vault" off={busy && 'One moment'} onClick={() => void keep()}>{`Put ${many(picked.length, 'key', 'keys')} into the vault`}</Btn> : undefined}
      side={v.exists && !v.saved ? <Plate label="Not backed up yet"><Status k="warn">Your vault is only on this PC</Status><p className="note" style={{ paddingBlock: 6 }}>A key in it survives a reset only when the vault is in a backup.</p>{place ? <Btn small onClick={() => void backup()} tip={`Takes a second. It goes to ${place.name}`}>Back up the vault now</Btn> : <Btn small {...link('backups/new')}>Make a backup</Btn>}</Plate> : undefined}>
      <Oops e={a.err ?? err} />
      {!a.v && !a.err && <Wait />}
      {back.length > 0 && <section><p className="group">In your vault, not on this PC</p><div className="rows">{back.map((b) => (
        <div className="row" key={b.entry} style={{ alignItems: 'start' }}><span className="tile hot"><Icon n={icons[b.sort] ?? 'key'} /></span>
          <span><b>{b.title}</b> <span className="note">{b.what}{b.from ? `, from ${b.from}` : ''}</span><small className="mono">{b.key.startsWith('key:cert-') ? 'Goes into Windows, under your certificates' : b.to || 'Its old folder doesn’t exist here'}</small>
            {b.state === 'differs' && <span className="warnline"><Icon n="bang" size={11} />{list(b.differs)} on this PC {b.differs.length === 1 ? 'is' : 'are'} different.</span>}</span>
          <span className="end">{b.to || b.key.startsWith('key:cert-') ? <Btn small off={busy && 'One moment'} onClick={() => (b.state === 'differs' ? setClash(b) : void put([b]))}>Put it back</Btn> : <Btn small icon="folder" onClick={() => elsewhere(b)}>Choose a folder</Btn>}</span></div>))}</div></section>}
      {a.v && v.exists && !v.open && <div className="box"><b>Your vault may hold keys too.</b><p className="note">Open it to see whether one of them is missing on this PC.</p><div className="line"><Btn small icon="vault" onClick={() => void unlocked()}>Open the vault</Btn></div></div>}
      {a.v && !a.v.scanned && <Empty icon="search" title="This PC wasn’t looked at yet." actions={<Btn kind="main" {...link('backups/new/scan')}>Look around</Btn>}>A scan opens small files that may be keys and notes only what they are for. No key leaves its place.</Empty>}
      {alone.length > 0 && <section><p className="group">Only on this PC <small>Nobody can make the same ones again</small></p><div className="rows">{alone.map((k) => line(k, true))}</div></section>}
      {stuck.length > 0 && <section><p className="group">Can’t be taken along <small>Make a second way in before you reset</small></p><div className="rows">{stuck.map((k) => line(k))}</div></section>}
      {safe.length > 0 && <section><p className="group">Safe</p><div className="rows">{safe.map((k) => line(k))}</div></section>}
      {again.length > 0 && <Fold title={`${many(again.length, 'sign-in')} you can make again`} open={!alone.length && !safe.length}><p className="note">Tools keep these so you don’t have to log in each time. After a reset you sign in once more. Tick one if you want it along anyway.</p><div className="rows">{again.map((k) => line(k, true))}</div></Fold>}
      {a.v?.scanned && !here.length && <p className="note">The last scan found no private keys. If you know of one, <button type="button" className="link" {...link('vault')}>add its file to the vault</button> yourself.</p>}
      <p className="note">A key never goes into the vault or out of it without you. <Learn of="keys">About keys</Learn></p>
      <Dialog open={!!clash} close={() => setClash(null)} title="There is another one here." foot={<><Btn kind="quiet" onClick={() => setClash(null)}>Leave it as it is</Btn><Btn onClick={() => { const c = clash!; setClash(null); void put([c], 'replace', c.to) }} tip="The one that is here now moves to the quarantine">Replace it</Btn><Btn kind="main" onClick={() => { const c = clash!; setClash(null); void put([c], 'both', c.to) }}>Keep both</Btn></>}>
        <p><b>{clash?.title}</b> from your vault has the same name as a file on this PC, but is a different key.</p><p className="note">{list(clash?.differs ?? [], 6)} in {clash?.to}</p><p>If you keep both, the one from the vault gets the name of its old PC. Then you may have to name it in the settings of the program that uses it.</p></Dialog>
    </Page>
  )
}
