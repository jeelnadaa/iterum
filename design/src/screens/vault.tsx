import { useEffect, useRef, useState } from 'react'
import { bed } from '../bed/bed'
import { sound } from '../bed/sound'
import { entries, type Entry } from '../data'
import { get, go, link, set, toast, use } from '../store'
import { Btn, Check, Field, Page, Plate, Select, Status, Tabs } from '../ui/kit'
import { Icon } from '../ui/icons'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Vault" value={at} set={(v) => go(v === 'list' ? 'vault' : 'vault/' + v)} tabs={[{ v: 'list', t: 'Everything' }, { v: 'add', t: 'Add several' }, { v: 'emergency', t: 'Emergency access' }]} />

function Locked() {
  const [p, setP] = useState(''), [bad, setBad] = useState(0), [ok, setOk] = useState(false)
  const open = () => { setOk(true); sound.done(); bed.ring(3); setTimeout(() => set({ unlocked: true }), bed.still ? 0 : 850) }
  const submit = (e: React.FormEvent) => { e.preventDefault(); if (!p.trim() || p.trim().toLowerCase() === 'no') { setBad(bad + 1); sound.wrong(); return } open() }
  return (
    <Page title={ok ? 'There you go.' : 'It’s shut.'} scene={['vault', { open: ok, refuse: bad }]} lead="Passwords, codes, licences and the notes you’d otherwise lose. Nobody else has the key. Not us either.">
      <form onSubmit={submit} className="box" key={bad} data-shake={bad ? '' : undefined}>
        <Field label="Recovery passphrase" type="password" value={p} set={setP} bad={bad ? (p.trim() ? 'That isn’t it. Check Caps Lock and the keyboard language.' : 'Type your passphrase first.') : undefined} note="In this prototype any words open it. “no” shows the error." />
        <div className="line"><Btn kind="main" icon="key" type="submit">Unlock</Btn><Btn icon="hand" onClick={open}>Use Windows Hello</Btn><Btn kind="quiet" onClick={() => toast('A file window would ask for your recovery file.')}>I have the recovery file</Btn></div>
      </form>
      <p className="note">Forgot it and lost the file? <button className="link" {...link('vault/emergency')}>Emergency access</button> may help. Without that, nobody can open the vault. Better you hear it from us.</p>
    </Page>
  )
}

function Item({ e, open, toggle }: { e: Entry; open: boolean; toggle: () => void }) {
  const [show, setShow] = useState(false), t = useRef(0)
  useEffect(() => { if (!open) setShow(false); return () => clearTimeout(t.current) }, [open])
  const copy = (v: string, what: string) => { void navigator.clipboard?.writeText(v).catch(() => {}); toast(`${what} copied. The clipboard is cleared in 30 seconds.`) }
  return (
    <div className={`row entry ${open ? 'sel' : ''}`} style={{ alignItems: 'start' }}>
      <span className={`tile ${open ? 'hot' : ''}`}><Icon n={e.icon} /></span>
      <div><button type="button" className="entry-head" aria-expanded={open} onClick={() => { sound.press(); toggle() }}><b>{e.name}</b><small>{e.type}{e.user && `, ${e.user}`}</small></button>
        {open && <dl className="secret rise">{e.user && <div><dt>{e.type === 'Wi-Fi' ? 'Network' : 'User name'}</dt><dd>{e.user}</dd><button className="mini" aria-label="Copy user name" data-tip="Copy" onClick={() => copy(e.user!, 'User name')}><Icon n="copy" size={13} /></button></div>}
          {e.secret && <div><dt>{e.type === 'Recovery codes' ? 'Codes' : e.type === 'Licence' ? 'Key' : 'Password'}</dt><dd className={`mono veil ${show ? 'off' : ''}`} data-private>{show ? e.secret : '•'.repeat(16)}</dd><span className="line" style={{ gap: 4, flexWrap: 'nowrap' }}><button className="mini" aria-label={show ? 'Hide' : 'Show'} data-tip={show ? 'Hide' : 'Show for 20 seconds'} onClick={() => { sound.press(); setShow(!show); clearTimeout(t.current); if (!show) t.current = window.setTimeout(() => setShow(false), 20000) }}><Icon n="eye" size={13} /></button><button className="mini" aria-label="Copy it" data-tip="Copy, then clear after 30 seconds" onClick={() => copy(e.secret!, e.name)}><Icon n="copy" size={13} /></button></span></div>}
          {e.extra.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>}</div>
      <span className="end">{!e.saved && <Status k="warn" tip="It’s only on this PC. The next backup includes it.">Not in a backup yet</Status>}<span className="note">{e.tag}</span></span>
    </div>
  )
}

function List() {
  const saved = use((s) => s.vaultSaved), [q, setQ] = useState(''), [type, setType] = useState('Every type'), [open, setOpen] = useState('v1')
  const all = entries.map((e) => ({ ...e, saved: e.saved || saved })), list = all.filter((e) => (type === 'Every type' || e.type === type) && (e.name + (e.user ?? '') + e.tag).toLowerCase().includes(q.toLowerCase())), n = all.filter((e) => !e.saved).length
  return (
    <Page title="Open hand." scene={['vault', { open: true }]} tabs={<SubTabs at="list" />}
      tools={<><Btn icon="vault" onClick={() => { set({ unlocked: false }); toast('Locked.') }}>Lock</Btn><Btn kind="main" icon="plus" {...link('vault/add')}>Add</Btn></>}
      side={n ? <Plate label="Not backed up yet"><Status k="warn">Saved on this PC, not in a backup yet</Status><p className="note" style={{ paddingBlock: 6 }}>{n} entries would be lost in a reset.</p><Btn small {...link('backups/new/run')}>Back up now</Btn></Plate> : undefined}>
      <div className="line"><div className="field grow"><input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search names and labels" aria-label="Search the vault" /></div><Select hide label="Type" value={type} set={setType} options={['Every type', ...new Set(entries.map((e) => e.type))]} /></div>
      <div className="rows vault-list">{list.map((e) => <Item key={e.id} e={e} open={open === e.id} toggle={() => setOpen(open === e.id ? '' : e.id)} />)}</div>
      {!list.length && <p>Nothing matches. Passwords themselves aren’t searched.</p>}
      <p className="note">Locks itself after 5 minutes, or when Windows does. Passkeys can’t be kept here: they never leave the device that made them.</p>
    </Page>
  )
}

const sample = 'second@example.com\tpine-Rocket-19\nshop@example.com  correct-horse-9\nold mail tuesday garden\nteam@example.com\tLamp-over-7-bridges'
function Add() {
  const [text, setText] = useState(sample), [kind, setKind] = useState('Mail account')
  const rows = text.split('\n').filter((l) => l.trim()).map((l) => { const [a, ...b] = l.trim().split(/\t| {2,}|,/); return { raw: l, user: a, pass: b.join(' ').trim(), ok: /@/.test(a) && !!b.length } }), good = rows.filter((r) => r.ok).length, un = rows.length - good
  return (
    <Page title="Paste the lot." scene={['vault', { open: true }]} tabs={<SubTabs at="add" />} lead="A text file, a spreadsheet, that note you’re a little ashamed of. Iterum sorts it into entries."
      foot={<><Btn kind="main" icon="vault" off={!good && 'Paste at least one account first'} onClick={(e) => { set({ vaultSaved: false }); go('vault', e); toast(`${good} added.${un ? ` ${un} line was left out.` : ''} They’re on this PC, not in a backup yet.`) }}>{`Add ${good} to the vault`}</Btn>{un > 0 && <span className="note">{un === 1 ? '1 line needs' : `${un} lines need`} a look</span>}</>}>
      <div className="cols"><div className="field"><label htmlFor="paste">Accounts, one on each line</label><textarea id="paste" className="mono" rows={8} value={text} spellCheck={false} onChange={(e) => setText(e.target.value)} /></div>
        <div><Select label="Save as" value={kind} set={setKind} options={['Mail account', 'Login', 'Licence']} /><p className="note" style={{ paddingTop: 12 }}>Works with tabs, commas or two spaces between the columns, or a CSV file from a password manager. The pasted text isn’t kept.</p></div></div>
      <div className="rows">{rows.map((r, i) => <div className="row" key={i}><Status k={r.ok ? 'ok' : 'warn'}><span className="vh">{r.ok ? 'Understood' : 'Unclear'}</span></Status><span><b>{r.ok ? r.user : r.raw}</b><small>{r.ok ? <span className="mono">{'•'.repeat(12)}</span> : 'Which part is the password? Put a comma before it.'}</small></span><small>{r.ok ? kind : 'Unclear'}</small></div>)}</div>
    </Page>
  )
}

function Emergency() {
  const [have, setHave] = useState(1)
  return (
    <Page title="Two of three." scene={['hand', { pose: have >= 3 ? 'three' : have === 2 ? 'two' : 'one', gesture: 'still' }]} tabs={get().unlocked ? <SubTabs at="emergency" /> : undefined} kicker={get().unlocked ? undefined : <button className="crumb" {...link('vault')}><Icon n="back" size={13} />Vault</button>}
      lead="The key is cut into three pieces. Any two open the vault. One alone tells its holder nothing.">
      <div className="rows">{['A drawer at home', 'Alex', 'Robin'].map((n, i) => <div className="row" key={n}><span className={`tile ${i < have ? 'hot' : ''}`}><Icon n={i < have ? 'check' : 'key'} /></span><span><b>Piece {i + 1}: {n}</b><small>{i < have ? 'Handed over and marked safe' : 'Not made yet'}</small></span>{i < have ? <Status k="ok">Safe</Status> : <Btn small icon="print" off={i > have && 'Make the piece before it first'} onClick={() => { setHave(i + 1); sound.done(); toast(`Piece ${i + 1} is ready to print. Give it to ${n}, and don’t keep a copy.`) }}>Make it</Btn>}</div>)}</div>
      {have < 2 ? <div className="warnline"><Icon n="bang" size={12} />One piece doesn’t open anything. Make at least one more.</div> : <Status k="ok">This works now. Any two people can open it together.</Status>}
      <div className="box"><b>Who gets what</b><Todo t="Two pieces open the whole vault" on /><Todo t="Leave out entries tagged “Work”" /><p className="note">Iterum can’t tell who is using the pieces, and a piece can’t be cancelled at a distance. To replace them, make a new set and a new backup.</p></div>
    </Page>
  )
}
function Todo({ t, on: first = false }: { t: string; on?: boolean }) { const [on, setOn] = useState(first); return <Check on={on} set={setOn} label={t} /> }

export function VaultPages({ at }: { at?: string }) {
  const un = use((s) => s.unlocked)
  if (at === 'emergency') return <Emergency />
  return !un ? <Locked /> : at === 'add' ? <Add /> : <List />
}
