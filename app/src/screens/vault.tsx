import { useEffect, useMemo, useRef, useState } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Field, Fold, Page, Path, Pick, Plate, Seg, Select, Status, Tabs } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, fault, pickFile, saveAs, shell } from '../api'
import { Crumb, Empty, Learn, Oops, RowOf, Wait, copy, escape, print, useNewPass, usePlaces } from '../parts'
import { act, bump, confirm, doing, go, link, opened, sentence, toast, unlocked, use, useAsk, useBusy, useParams, useSettings, useUnsaved } from '../store'
import type { Fault, Secret } from '../types'
import { ago, base, list, many, when } from '../words'
import { KeysPage } from './keys'
import { KeyShown } from './place'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Vault" value={at} set={(v) => go(v === 'list' ? 'vault' : 'vault/' + v)} tabs={[{ v: 'list', t: 'Everything' }, { v: 'keys', t: 'Keys' }, { v: 'add', t: 'Add several' }, { v: 'emergency', t: 'For emergencies' }]} />

// ---- kinds of entries --------------------------------------------------------------------------

type FieldOf = [name: string, kind: string]
export const kindOf: Record<string, { t: string; icon: IconName; d: string; f: FieldOf[] }> = {
  login: { t: 'Login', icon: 'key', d: 'An account on a website or in an app', f: [['Username', 'text'], ['Password', 'hidden'], ['Website', 'link'], ['Recovery email', 'email'], ['Recovery phone', 'phone'], ['How I sign in', 'text'], ['Notes', 'text']] },
  recovery_codes: { t: 'Recovery codes', icon: 'code', d: 'Codes for when your phone is gone', f: [['Service', 'text'], ['Codes', 'hidden']] },
  code: { t: 'Secret or code', icon: 'hand', d: 'A PIN, a lock, an alarm, a token', f: [['Value', 'hidden'], ['Notes', 'text']] },
  wifi: { t: 'Wi-Fi', icon: 'wifi', d: 'A network and its password', f: [['Network', 'text'], ['Password', 'hidden'], ['Router address', 'text'], ['Router password', 'hidden']] },
  licence: { t: 'Licence', icon: 'licence', d: 'A key you paid for', f: [['Product', 'text'], ['Key', 'hidden'], ['Account', 'text'], ['Bought on', 'date'], ['Devices', 'number'], ['Notes', 'text']] },
  card: { t: 'Card or ID', icon: 'note', d: 'Only what you choose to write down', f: [['Name on it', 'text'], ['Number', 'hidden'], ['Valid until', 'text'], ['Notes', 'text']] },
  contact: { t: 'Important information', icon: 'info', d: 'People, support numbers, insurance', f: [['Phone', 'phone'], ['Email', 'email'], ['Address', 'text'], ['Notes', 'text']] },
  file: { t: 'Small file', icon: 'file', d: 'A certificate, a key file or a scan, up to 2 MB', f: [] },
  setup_note: { t: 'How I set this up', icon: 'tool', d: 'Steps for an app, a project or a drive', f: [['Text', 'text']] },
  checklist: { t: 'Checklist', icon: 'check', d: 'Things to do before or after the reset', f: [['To do', 'list']] },
  note: { t: 'Note', icon: 'note', d: 'Anything', f: [['Text', 'text']] },
  custom: { t: 'My own', icon: 'star', d: 'Only fields you choose', f: [['', 'text']] },
}
const fieldKinds: [string, string][] = [['text', 'Text'], ['hidden', 'Hidden text'], ['number', 'Number'], ['date', 'Date'], ['link', 'Web link'], ['email', 'Email'], ['phone', 'Phone'], ['yes_no', 'Yes or no'], ['list', 'List'], ['file', 'File']]
const long = (n: string, k: string) => k === 'list' || ['Text', 'Notes', 'Codes'].includes(n)
const colours: [string, string][] = [['', 'No colour'], ['#c4372b', 'Red'], ['#c07a00', 'Amber'], ['#2f7d4f', 'Green'], ['#2f62b5', 'Blue'], ['#7a4bb0', 'Violet']]
/** Used codes and finished steps keep their line and get a mark. */
const DONE = '✓ '

// While something secret can be read on screen, Windows keeps it out of screenshots, where it can.
let shown = 0
function usePrivate(on: boolean) {
  useEffect(() => { if (!on) return; if (!shown++) void shell('set_private', { on: true }); return () => { if (!--shown) void shell('set_private', { on: false }) } }, [on])
}

// ---- make and open -----------------------------------------------------------------------------

function Create() {
  const pass = useNewPass(), [made, setMade] = useState(''), [kept, setKept] = useState(false), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy()
  useUnsaved(!!made && !kept)
  usePrivate(!!made)
  const make = () => wait(async () => { setErr(null); try { const r = await ask<{ recovery: string }>('vault_create', { password: pass.value }); pass.clear(); setMade(r.recovery); sound.done(); bed.ring(3) } catch (e) { setErr(fault(e)); sound.wrong() } })
  if (made) return (
    <Page title="Keep this somewhere else." scene={['vault', { open: true }]} lead="If you forget the password, this recovery key opens the vault and your backups. If you lose both, nobody can. Not us either." foot={<Btn kind="main" after="arrow" off={!kept && 'Tick the box once the key is saved somewhere else'} onClick={() => bump()}>Open the vault</Btn>}>
      <KeyShown value={made} kept={kept} setKept={setKept} /></Page>)
  return (
    <Page title="A place for secrets." scene={['vault', { open: false }]} lead="Passwords, codes, licences and the notes you’d otherwise lose. It is locked on this PC from the first entry and travels with every backup.">
      <form className="box" onSubmit={(e) => { e.preventDefault(); if (!pass.off && !busy) void make() }}>{pass.fields('Vault password')}<p className="note">You can use the passphrase of your backups. <Learn of="passphrase">About passphrases</Learn></p><Oops e={err} />
        <div className="line"><Btn kind="main" icon="vault" type="submit" off={busy ? 'One moment' : pass.off}>{busy ? 'Making it' : 'Make the vault'}</Btn></div></form>
      <p className="note">Is there one in an old backup? <button type="button" className="link" {...link('restore')}>Restore it</button> instead.</p>
    </Page>
  )
}

function Locked() {
  const v = use((s) => s.e.vault), [p, setP] = useState(''), [way, setWay] = useState<'pass' | 'key' | 'parts'>('pass'), [bad, setBad] = useState(0), [ok, setOk] = useState(false), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy()
  const run = (cmd: string, args: object) => wait(async () => {
    setErr(null)
    try { await ask(cmd, args); setP(''); setOk(true); sound.done(); bed.ring(3) } catch (e) { setErr(fault(e)); setBad((n) => n + 1); sound.wrong() }
  })
  const open = () => { if (!p.trim()) { setErr({ code: 'AUTH_REQUIRED', message: 'type it first' }); setBad(bad + 1); return } void (way === 'pass' ? run('vault_unlock', { password: p }) : run('vault_unlock_recovery', way === 'key' ? { recovery: p } : { parts: p.split(/\n/).map((x) => x.trim()).filter(Boolean) })) }
  const other = (w: typeof way) => { setWay(w); setP(''); setErr(null) }
  return (
    <Page title={ok ? 'There you go.' : 'It’s shut.'} scene={['vault', { open: ok, refuse: bad }]} lead="Passwords, codes, licences and the notes you’d otherwise lose. Nobody else has the key. Not us either.">
      <form onSubmit={(e) => { e.preventDefault(); if (!busy) open() }} className="box" key={bad} data-shake={bad ? '' : undefined}>
        {way === 'parts' ? <div className="field"><label htmlFor="vparts">Parts of the recovery key, one in each line</label><textarea id="vparts" value={p} onChange={(e) => setP(e.target.value)} /></div>
          : <Field key={way} label={way === 'pass' ? 'Vault password' : 'Recovery key'} type={way === 'pass' ? 'password' : 'text'} mono={way === 'key'} value={p} set={setP} auto bad={err?.code === 'AUTH_REQUIRED' ? (p.trim() ? 'That isn’t it. Check Caps Lock and the keyboard language.' : 'Type it first.') : undefined} note={way === 'key' ? 'From the sheet you printed. Spaces and small letters don’t matter.' : undefined} />}
        {err && err.code !== 'AUTH_REQUIRED' && <Oops e={err} />}
        <div className="line"><Btn kind="main" icon="key" type="submit" off={busy && 'It is being checked'}>{busy ? 'Checking' : 'Unlock'}</Btn>{v.hello && way === 'pass' && <Btn icon="hand" onClick={() => void run('vault_unlock_hello', {})}>Use Windows Hello</Btn>}</div>
        <div className="line">{way !== 'pass' && <button type="button" className="link" onClick={() => other('pass')}>I know the password</button>}{way !== 'key' && <button type="button" className="link" onClick={() => other('key')}>Use the recovery key</button>}{way !== 'parts' && <button type="button" className="link" onClick={() => other('parts')}>We have parts of the key</button>}</div>
      </form>
      <p className="note">Without the password, the recovery key or enough of its parts, nobody can open the vault. Better you hear it from us.</p>
    </Page>
  )
}

// ---- one entry ---------------------------------------------------------------------------------

function Value({ e, f }: { e: Secret; f: Secret['fields'][0] }) {
  const [v, setV] = useState<string | null>(f.hidden ? null : f.value), t = useRef(0), lines = f.kind === 'list' || f.name === 'Codes', read = v !== null
  usePrivate(f.hidden && read)
  useEffect(() => { if (!f.hidden) setV(f.value) }, [f.value, f.hidden])
  useEffect(() => () => clearTimeout(t.current), [])
  const show = async () => { sound.press(); clearTimeout(t.current); if (read) return setV(null); const x = await act(() => ask<string>('vault_field', { id: e.id, name: f.name })); if (x !== undefined) { setV(x); t.current = window.setTimeout(() => setV(null), 20000) } }
  const tick = (i: number) => { const l = v!.split('\n'); l[i] = l[i].startsWith(DONE) ? l[i].slice(DONE.length) : DONE + l[i]; const now = l.join('\n'); setV(now); void save(e, { [f.name]: now }) }
  if (!f.filled) return null
  if (f.kind === 'file') return <div><dt>{f.name}</dt><dd>File</dd><button type="button" className="mini" aria-label={`Save ${f.name}`} data-tip="Save a copy" onClick={() => void saveAs('Save a copy', f.name).then((p) => { if (p) void doing('vault_file_save', { id: e.id, name: f.name, to: p }, 'Saved. This copy is readable for everybody who finds it.') })}><Icon n="down" size={13} /></button></div>
  return (
    <div><dt>{f.name}</dt>
      <dd className={f.hidden ? `mono veil ${read ? 'off' : ''}` : ''} data-private={f.hidden || undefined}>{!read ? '•'.repeat(16) : lines ? v.split('\n').filter(Boolean).map((l, i) => <span key={i} style={{ display: 'block' }}><Check on={l.startsWith(DONE)} set={() => tick(i)} label={l.replace(DONE, '')} /></span>)
        : f.kind === 'yes_no' ? (v === 'yes' ? 'Yes' : 'No') : f.kind === 'link' && /^https?:/.test(v) ? <button type="button" className="link" onClick={() => void doing('open', { what: v })}>{v}</button> : <span style={{ whiteSpace: 'pre-wrap' }}>{v}</span>}</dd>
      <span className="line" style={{ gap: 4, flexWrap: 'nowrap' }}>{f.hidden && <button type="button" className="mini" aria-label={`${read ? 'Hide' : 'Show'} ${f.name}`} data-tip={read ? 'Hide' : 'Show for 20 seconds'} onClick={() => void show()}><Icon n="eye" size={13} /></button>}
        <button type="button" className="mini" aria-label={`Copy ${f.name}`} data-tip={f.hidden ? 'Copy, then empty the clipboard soon after' : 'Copy'} onClick={() => (f.hidden ? void act(() => ask<number>('vault_copy', { id: e.id, name: f.name }), (s) => `Copied. The clipboard is emptied in ${s} seconds.`) : copy(f.value))}><Icon n="copy" size={13} /></button></span></div>
  )
}
/** Saves an entry again with a few fields changed. Hidden ones that were not touched keep their value. */
const save = (e: Secret, w: Record<string, string>, more: object = {}) => doing('vault_save', { entry: { id: e.id, kind: e.kind, title: e.title, folder: e.folder, tags: e.tags, favourite: e.favourite, colour: e.colour, about: e.about, ...more, fields: e.fields.map((f) => (f.name in w ? { name: f.name, kind: f.kind, value: w[f.name] } : { name: f.name, kind: f.kind, unchanged: true, value: '' })) } })

function Item({ e, open, toggle, edit, sel, pick }: { e: Secret; open: boolean; toggle: () => void; edit: () => void; sel: boolean; pick: (v: boolean) => void }) {
  const k = kindOf[e.kind] ?? kindOf.note, [past, setPast] = useState(false), old = useAsk<{ rev: string; time: number; title: string }[]>(past ? 'vault_versions' : null, { id: e.id })
  const drop = async () => { if (await confirm({ title: `Delete “${e.title}”?`, yes: 'Delete it', bad: true, text: <p>It is gone from here on. Older backups still have it until you delete those too.</p> })) void doing('vault_delete', { id: e.id }, 'Deleted.') }
  return (
    <div className={`row entry ${open ? 'sel' : ''}`} style={{ alignItems: 'start' }}>
      <span className={`tile ${open ? 'hot' : ''}`} style={e.colour ? { boxShadow: `inset 0 -4px 0 ${e.colour}` } : undefined}><Icon n={k.icon} /></span>
      <div><button type="button" className="entry-head" aria-expanded={open} onClick={() => { sound.press(); toggle() }}><b>{e.title}</b><small>{k.t}{e.user && `, ${e.user}`}</small></button>
        {open && <><dl className="secret rise">{e.fields.map((f) => <Value key={f.name + e.changed} e={e} f={f} />)}{e.about && !e.about.startsWith('key|') && <div><dt>Belongs to</dt><dd>{e.about}</dd></div>}</dl>
          <div className="line rise"><Btn small icon="note" onClick={edit}>Change</Btn><Btn small kind="quiet" icon="star" pressed={e.favourite} onClick={() => void save(e, {}, { favourite: !e.favourite })}>Favourite</Btn>{e.versions > 0 && <Btn small kind="quiet" icon="clock" pressed={past} onClick={() => setPast(!past)}>{many(e.versions, 'earlier version')}</Btn>}<Btn small kind="quiet" icon="bin" onClick={() => void drop()}>Delete</Btn><Check on={sel} set={pick} label="Print this one" /></div>
          {past && <div className="rows">{old.v?.map((v) => <RowOf key={v.rev} icon="clock" title={v.title} sub={when(v.time)} end={<Btn small onClick={() => void doing('vault_revert', { id: e.id, rev: v.rev }, 'That version is back. The one from before is kept too.')}>Take this one</Btn>} />)}</div>}
          <p className="note">Changed {ago(e.changed)}.</p></>}</div>
      <span className="end">{e.favourite && <Icon n="star" size={14} />}{!e.saved && <Status k="warn" tip="It’s only on this PC. The next backup includes it.">Not in a backup yet</Status>}<span className="note">{[e.folder, ...e.tags].filter(Boolean).join(', ')}</span></span>
    </div>
  )
}

interface Draft { id: string; kind: string; title: string; folder: string; tags: string; favourite: boolean; colour: string; about: string; fields: { key: number; name: string; kind: string; value: string; unchanged: boolean; fixed: boolean }[] }
let key = 0
const draftOf = (kind: string, f = kindOf[kind].f): Draft => ({ id: '', kind, title: '', folder: '', tags: '', favourite: false, colour: '', about: '', fields: f.map(([name, k]) => ({ key: ++key, name, kind: k, value: '', unchanged: false, fixed: !!name })) })
const draftFrom = (e: Secret): Draft => ({ id: e.id, kind: e.kind, title: e.title, folder: e.folder, tags: e.tags.join(', '), favourite: e.favourite, colour: e.colour, about: e.about, fields: e.fields.map((f) => ({ key: ++key, name: f.name, kind: f.kind, value: f.value, unchanged: f.hidden || f.kind === 'file', fixed: true })) })

function Editor({ start, close, folders }: { start: Draft | 'new' | null; close: () => void; folders: string[] }) {
  const [d, setD] = useState<Draft | null>(null), [was, setWas] = useState(''), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy(), [gen, setGen] = useState(-1), [len, setLen] = useState(20), [signs, setSigns] = useState(true), [tpl, setTpl] = useState('')
  const own = useAsk<Record<string, FieldOf[]>>(start ? 'vault_templates' : null), found = useAsk<{ items: { name: string }[] }>(d?.kind === 'setup_note' ? 'found' : null)
  const begin = (x: Draft) => { setD(x); setWas(JSON.stringify(x)); setErr(null); setGen(-1); setTpl('') }
  useEffect(() => { if (start && start !== 'new') begin(start); else setD(null) }, [start])
  const dirty = !!d && JSON.stringify(d) !== was
  useUnsaved(!!start && dirty); usePrivate(!!d)
  const field = (k: number, w: Partial<Draft['fields'][0]>) => setD((x) => x && { ...x, fields: x.fields.map((f) => (f.key === k ? { ...f, ...w } : f)) })
  const names = d?.fields.filter((f) => f.value || f.unchanged).map((f) => f.name.trim()) ?? [], off = !d?.title.trim() ? 'Give it a name first' : names.some((n) => !n) ? 'Give every field a name' : new Set(names).size < names.length && 'Two fields have the same name'
  const store = () => wait(async () => {
    setErr(null)
    try { await ask('vault_save', { entry: { ...d, title: d!.title.trim(), tags: d!.tags.split(',').map((t) => t.trim()).filter(Boolean), fields: d!.fields.filter((f) => f.name.trim()).map(({ name, kind, value, unchanged }) => ({ name: name.trim(), kind, value: unchanged ? '' : value, unchanged })) } }); sound.done(); bump(); setD(null); close(); toast('Saved on this PC. The next backup includes it.') } catch (e) { setErr(fault(e)); sound.wrong() }
  })
  const leave = async () => { if (!dirty || (await confirm({ title: 'Close without saving?', yes: 'Close it', no: 'Keep writing', bad: true, text: <p>What you typed is gone then.</p> }))) { setD(null); close() } }
  const attach = () => void pickFile('A small file').then((path) => { if (path) void act(() => ask<{ name: string; value: string }>('vault_file', { path }), (r) => { setD((x) => x && { ...x, title: x.title || r.name, fields: [...x.fields, { key: ++key, name: r.name, kind: 'file', value: r.value, unchanged: false, fixed: true }] }) }) })
  return (
    <Dialog open={!!start} close={() => void leave()} wide title={!d ? 'What do you want to keep?' : d.id ? `Change “${d.title}”` : kindOf[d.kind].t} foot={d ? <><Btn kind="quiet" onClick={() => void leave()}>Cancel</Btn><Btn kind="main" icon="vault" off={busy ? 'One moment' : off} onClick={() => void store()}>Save</Btn></> : <Btn kind="quiet" onClick={close}>Cancel</Btn>}>
      {!d ? <><Pick label="Kind of entry" value="" set={(k) => begin(draftOf(k))} options={Object.entries(kindOf).map(([v, k]) => ({ v, icon: k.icon, t: k.t, d: k.d }))} />
        {!!own.v && Object.keys(own.v).length > 0 && <section><p className="group">My templates</p><div className="rows">{Object.entries(own.v).map(([n, f]) => <RowOf key={n} icon="star" title={n} sub={f.map((x) => x[0]).join(', ')} end={<><Btn small onClick={() => begin(draftOf('custom', f))}>Use it</Btn><button type="button" className="mini" aria-label={`Delete template ${n}`} data-tip="Delete" onClick={() => void doing('vault_template_set', { name: n, fields: [] }, 'The template is gone. Entries made with it stay.')}><Icon n="cross" size={12} /></button></>} />)}</div></section>}</>
        : <form className="body" style={{ gap: 14 }} onSubmit={(e) => { e.preventDefault(); if (!off && !busy) void store() }}>
          <Field label="Name" value={d.title} set={(title) => setD({ ...d, title })} auto placeholder={d.kind === 'wifi' ? 'Home' : d.kind === 'login' ? 'Example.com' : ''} />
          {d.fields.map((f) => <div key={f.key} className="line" style={{ alignItems: 'end', flexWrap: 'nowrap' }}>
            {!f.fixed && <><Field label="Field" value={f.name} set={(name) => field(f.key, { name })} /><Select label="Kind" value={f.kind} set={(kind) => field(f.key, { kind, value: '' })} options={fieldKinds.filter((x) => x[0] !== 'file')} /></>}
            <div className="grow">{f.kind === 'file' ? <p className="line"><Icon n="file" size={14} /><b>{f.name}</b></p>
              : f.kind === 'yes_no' ? <Check on={f.value === 'yes'} set={(v) => field(f.key, { value: v ? 'yes' : 'no' })} label={f.name || 'Yes'} />
              : f.unchanged ? <div className="field"><label>{f.name}</label><p className="line"><span className="mono">{'•'.repeat(12)}</span><button type="button" className="link" onClick={() => field(f.key, { unchanged: false, value: '' })}>Type a new one</button>{long(f.name, f.kind) && <button type="button" className="link" onClick={() => void act(() => ask<string>('vault_field', { id: d.id, name: f.name }), (value) => field(f.key, { unchanged: false, value }))}>Change it</button>}</p></div>
              : long(f.name, f.kind) ? <div className="field"><label htmlFor={`f${f.key}`}>{f.name}{f.kind === 'list' || f.name === 'Codes' ? ', one in each line' : ''}</label><textarea id={`f${f.key}`} className={f.kind === 'hidden' ? 'mono' : ''} rows={5} value={f.value} spellCheck={false} onChange={(e) => field(f.key, { value: e.target.value })} /></div>
              : <Field label={f.fixed ? f.name : 'Value'} type={{ hidden: 'password', number: 'number', date: 'date', link: 'url', email: 'email', phone: 'tel' }[f.kind] ?? 'text'} mono={f.kind === 'hidden'} value={f.value} set={(value) => field(f.key, { value })} />}</div>
            {f.kind === 'hidden' && !f.unchanged && !long(f.name, f.kind) && <Btn small icon="retry" pressed={gen === f.key} onClick={() => setGen(gen === f.key ? -1 : f.key)}>Make one</Btn>}
            <button type="button" className="mini" aria-label={`Remove ${f.name || 'this field'}`} data-tip="Remove this field" onClick={() => setD({ ...d, fields: d.fields.filter((x) => x.key !== f.key) })}><Icon n="cross" size={12} /></button></div>)}
          {gen >= 0 && <div className="box"><div className="line"><Seg label="Length" value={String(len)} set={(v) => setLen(+v)} options={[['12', '12'], ['16', '16'], ['20', '20'], ['32', '32'], ['48', '48']]} /><Check on={signs} set={setSigns} label="With signs, such as # and !" /><Btn small kind="main" onClick={() => void act(() => ask<string>('generate', { length: len, symbols: signs }), (value) => { field(gen, { value }); setGen(-1); return 'A new one is in the field. Save it before you use it anywhere.' })}>Put it in</Btn></div><p className="note">Letters that look alike are left out, because people copy these from paper.</p></div>}
          <div className="line"><Btn small icon="plus" onClick={() => setD({ ...d, fields: [...d.fields, { key: ++key, name: '', kind: 'text', value: '', unchanged: false, fixed: false }] })}>Another field</Btn><Btn small icon="file" onClick={attach}>Attach a small file</Btn></div>
          {d.kind === 'recovery_codes' && <p className="note">Password and codes in one vault is convenient, but one unlock then opens both. You can also keep the codes on paper.</p>}
          {d.kind === 'setup_note' && <Select label="It belongs to" value={d.about} set={(about) => setD({ ...d, about })} options={[['', 'Nothing in particular'], ...[...new Set([d.about, ...(found.v?.items.map((i) => i.name) ?? [])])].filter(Boolean).sort().map((n): [string, string] => [n, n])]} />}
          <Fold title="Folder, labels and colour"><div className="grid-in"><Field label="Folder" value={d.folder} set={(folder) => setD({ ...d, folder })} placeholder={folders[0] ?? 'Home'} /><Field label="Labels, with commas between" value={d.tags} set={(tags) => setD({ ...d, tags })} placeholder="work, old" /><Select label="Colour" value={d.colour} set={(colour) => setD({ ...d, colour })} options={colours} /></div><Check on={d.favourite} set={(favourite) => setD({ ...d, favourite })} label="Favourite, so it stays at the top" /></Fold>
          {d.fields.some((f) => f.name && f.kind !== 'file') && <Fold title="Use these fields again"><p className="note">Saves only the names of the fields as a template of your own.</p><div className="line" style={{ alignItems: 'end' }}><div className="grow"><Field label="Name of the template" value={tpl} set={setTpl} /></div><Btn off={!tpl.trim() && 'Give it a name first'} onClick={() => void doing('vault_template_set', { name: tpl.trim(), fields: d.fields.filter((f) => f.name && f.kind !== 'file').map((f) => [f.name, f.kind]) }, 'Saved as a template.').then(() => setTpl(''))}>Save it</Btn></div></Fold>}
          <Oops e={err} /><input type="submit" hidden /></form>}
    </Dialog>
  )
}

// ---- all of them -------------------------------------------------------------------------------

async function paper(l: Secret[]) {
  if (!(await confirm({ title: `Print ${many(l.length, 'entry', 'entries')}?`, yes: 'Print', bad: true, text: <p>They are printed readable. Anyone who finds the paper can use them, and some printers keep a copy.</p> })) || !(await unlocked(true))) return
  await act(async () => {
    const parts: string[] = []
    for (const e of l) {
      const rows: string[] = []
      for (const f of e.fields) if (f.filled && f.kind !== 'file') rows.push(`<tr><th>${escape(f.name)}</th><td>${escape(f.hidden ? await ask<string>('vault_field', { id: e.id, name: f.name }) : f.value)}</td></tr>`)
      parts.push(`<section><h2>${escape(e.title)}</h2><table>${rows.join('')}</table></section>`)
    }
    print(`<!doctype html><html lang="en"><meta charset="utf-8"><title>From the vault</title><style>@page{margin:18mm}body{font:11pt/1.45 'Segoe UI',sans-serif;color:#111}h1{font-size:22pt;margin:0 0 6mm}h2{font-size:13pt;margin:0 0 1mm}section{break-inside:avoid;margin:0 0 6mm;padding-top:3mm;border-top:1px solid #999}th{text-align:left;vertical-align:top;padding-right:6mm;font-weight:400;color:#555;width:42mm}td{font-family:Consolas,monospace;white-space:pre-wrap;overflow-wrap:anywhere}</style><h1>From the vault</h1>${parts.join('')}</html>`)
  })
}

function List() {
  const a = useAsk<Secret[]>('vault_list'), p = useParams(), places = usePlaces(), [q, setQ] = useState(p.get('q') ?? ''), [type, setType] = useState(''), [folder, setFolder] = useState(''), [open, setOpen] = useState(p.get('item') ?? ''), [edit, setEdit] = useState<Draft | 'new' | null>(null), [sel, setSel] = useState<string[]>([])
  const all = a.v ?? [], t = q.trim().toLowerCase(), l = all.filter((e) => (!type || e.kind === type) && (!folder || e.folder === folder || e.tags.includes(folder)) && (!t || `${e.title} ${e.user} ${e.folder} ${e.tags.join(' ')} ${e.about.startsWith('key|') ? '' : e.about}`.toLowerCase().includes(t))), n = all.filter((e) => !e.saved).length, folders = [...new Set(all.map((e) => e.folder).filter(Boolean))].sort(), tags = [...new Set(all.flatMap((e) => e.tags))].sort()
  const place = places.v?.find((x) => x.can_write && x.connected), chosen = all.filter((e) => sel.includes(e.id))
  const only = async () => { if (!(await opened(place))) return; void act(() => ask('backup', { place: place!.id, only: 'vault', name: 'Only the vault', check: 'new' }), () => `The vault is being saved to ${place!.name}.`) }
  return (
    <Page title="Open hand." scene={['vault', { open: true }]} tabs={<SubTabs at="list" />}
      tools={<><Btn icon="vault" onClick={() => void doing('vault_lock', {}, 'Locked.')}>Lock</Btn><Btn kind="main" icon="plus" onClick={() => setEdit('new')}>Add</Btn></>}
      foot={chosen.length ? <><Btn icon="print" onClick={() => void paper(chosen)}>{`Print ${many(chosen.length, 'entry', 'entries')}`}</Btn><Btn kind="quiet" onClick={() => setSel([])}>Untick all</Btn></> : undefined}
      side={n ? <Plate label="Not backed up yet"><Status k="warn">Saved on this PC, not in a backup yet</Status><p className="note" style={{ paddingBlock: 6 }}>{many(n, 'entry', 'entries')} would be lost in a reset.</p>{place ? <Btn small tip={`Takes a second. It goes to ${place.name}`} onClick={() => void only()}>Back up the vault now</Btn> : <Btn small {...link('backups/new')}>Make a backup</Btn>}</Plate> : undefined}>
      <Oops e={a.err} />{!a.v && !a.err && <Wait />}
      {a.v && !all.length ? <Empty icon="vault" title="Empty so far." actions={<><Btn kind="main" icon="plus" onClick={() => setEdit('new')}>Write something down</Btn><Btn {...link('vault/add')}>Add several at once</Btn><Btn {...link('home/passwords')}>Take passwords from a browser</Btn></>}>Start with what would hurt most to lose: your email, your bank, the Wi-Fi.</Empty> : <>
        <div className="filters"><div className="field"><input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search names and labels" aria-label="Search the vault" /></div><Select hide label="Kind" value={type} set={setType} options={[['', 'Every kind'], ...[...new Set(all.map((e) => e.kind))].map((k): [string, string] => [k, kindOf[k]?.t ?? k])]} />{folders.length + tags.length > 0 && <Select hide label="Folder or label" value={folder} set={setFolder} options={[['', 'Every folder'], ...folders.map((f): [string, string] => [f, f]), ...tags.filter((x) => !folders.includes(x)).map((f): [string, string] => [f, `Label: ${f}`])]} />}</div>
        <div className="rows vault-list">{l.map((e) => <Item key={e.id} e={e} open={open === e.id} toggle={() => setOpen(open === e.id ? '' : e.id)} edit={() => setEdit(draftFrom(e))} sel={sel.includes(e.id)} pick={(v) => setSel(v ? [...sel, e.id] : sel.filter((x) => x !== e.id))} />)}</div>
        {a.v && !l.length && <p>Nothing matches. Passwords themselves aren’t searched.</p>}</>}
      <LockNote />
      <Editor start={edit} close={() => setEdit(null)} folders={folders} />
    </Page>
  )
}
function LockNote() {
  const m = useSettings().vault.lock_minutes
  return <p className="note">Locks itself {m ? `after ${many(m, 'minute')}, ` : ''}when Windows locks or sleeps. <button type="button" className="link" {...link('settings/security')}>Change that</button>. Passkeys can’t be kept here: they never leave the device that made them.</p>
}

// ---- many at once ------------------------------------------------------------------------------

interface Line { user: string; password: string; more: string[]; sure: boolean; note: string }
function Add() {
  const [text, setText] = useState(''), [service, setService] = useState(''), [rows, setRows] = useState<Line[]>([]), [cols, setCols] = useState<string[]>(['Used for', 'Recovery email', '2-step']), [seen, setSeen] = useState(false), [csv, setCsv] = useState<{ path: string; from: string; count: number; skipped: [number, string][] } | null>(null), have = useAsk<Secret[]>('vault_list'), [gone, setGone] = useState('')
  useUnsaved(rows.length > 0 || !!text); usePrivate(rows.length > 0)
  const read = () => void act(() => ask<Line[]>('vault_paste_look', { text }), (l) => { setRows(l); setSeen(false) })
  const put = (i: number, w: Partial<Line>) => setRows(rows.map((r, k) => (k === i ? { ...r, ...w, sure: true, note: '' } : r))), good = rows.filter((r) => r.user && r.password && r.sure), un = rows.length - good.length
  const known = useMemo(() => new Set((have.v ?? []).map((e) => e.user.toLowerCase()).filter(Boolean)), [have.v]), twice = good.filter((r) => known.has(r.user.toLowerCase()))
  const keep = () => void act(() => ask<number>('vault_paste', { service: service.trim(), columns: cols, rows: good.map(({ user, password, more }) => ({ user, password, more })) }), (n) => { setRows(rows.filter((r) => !good.includes(r))); setText(''); sound.done(); bed.ring(2); if (!un) go('vault'); return `${many(n, 'account')} added.${un ? ` ${many(un, 'line')} still ${un === 1 ? 'needs' : 'need'} a look.` : ' They’re on this PC, not in a backup yet.'}` })
  const pick = () => void pickFile('Passwords from another program', [{ name: 'Table', extensions: ['csv', 'txt'] }]).then((path) => { if (path) void act(() => ask<any>('vault_csv_look', { path }), (r) => setCsv({ path, ...r })) })
  const wide = Math.max(3, ...rows.map((r) => r.more.length))
  return (
    <Page title="Paste the lot." scene={['vault', { open: true }]} tabs={<SubTabs at="add" />} lead="A text file, a spreadsheet, that note you’re a little ashamed of. Iterum sorts it into entries."
      foot={rows.length ? <><Btn kind="main" icon="vault" off={!good.length && 'Fill in at least one line first'} onClick={keep}>{`Add ${good.length} to the vault`}</Btn><Btn kind="quiet" onClick={() => setRows([])}>Start over</Btn>{un > 0 && <span className="note">{un === 1 ? '1 line needs' : `${un} lines need`} a look</span>}</> : <><Btn kind="main" off={!text.trim() && 'Paste something first'} onClick={read}>Sort it</Btn><Btn kind="quiet" icon="plus" onClick={() => setRows(Array.from({ length: 4 }, () => ({ user: '', password: '', more: [], sure: true, note: '' })))}>Type into a table</Btn><Btn kind="quiet" icon="file" onClick={pick}>A CSV file</Btn></>}>
      <div className="line" style={{ alignItems: 'end' }}><div className="grow"><Field label="What are these accounts for?" value={service} set={setService} placeholder="Gmail" note="It becomes the start of each name and the folder." /></div>{rows.length > 0 && <Check on={seen} set={setSeen} label="Show the passwords" />}</div>
      {!rows.length ? <div className="field"><label htmlFor="paste">Accounts, one on each line</label><textarea id="paste" className="mono" rows={9} value={text} spellCheck={false} autoComplete="off" placeholder={'name@example.com  its password'} onChange={(e) => setText(e.target.value)} /><p className="note">Tabs, commas, colons or spaces between the columns all work. The text isn’t kept.</p></div>
        : <div className="scrolls"><table className="grid"><thead><tr><th>Email or user name</th><th>Password</th>{Array.from({ length: wide }, (_, i) => <th key={i}><input aria-label={`Name of column ${i + 3}`} value={cols[i] ?? ''} placeholder="More" onChange={(e) => { const c = [...cols]; c[i] = e.target.value; setCols(c) }} /></th>)}<th><span className="vh">State</span></th></tr></thead>
          <tbody>{rows.map((r, i) => <tr key={i}><td><input aria-label={`User ${i + 1}`} value={r.user} spellCheck={false} onChange={(e) => put(i, { user: e.target.value })} /></td><td><input aria-label={`Password ${i + 1}`} type={seen || !r.sure ? 'text' : 'password'} autoComplete="off" value={r.password} spellCheck={false} onChange={(e) => put(i, { password: e.target.value })} /></td>{Array.from({ length: wide }, (_, k) => <td key={k}><input aria-label={`${cols[k] || 'More'} ${i + 1}`} value={r.more[k] ?? ''} onChange={(e) => { const m = Array.from({ length: Math.max(k + 1, r.more.length) }, (_, x) => r.more[x] ?? ''); m[k] = e.target.value; put(i, { more: m }) }} /></td>)}
            <td><span className="line" style={{ flexWrap: 'nowrap' }}>{!r.sure ? <><Status k="warn" tip={sentence(r.note || 'Which part is the password?')}>Unclear</Status><button type="button" className="mini" aria-label={`Line ${i + 1} is right`} data-tip="It’s right like this" onClick={() => put(i, {})}><Icon n="check" size={12} /></button></> : r.user && known.has(r.user.toLowerCase()) ? <Status k="wait" tip="An entry with this user name is in the vault. Adding makes a second one.">There already</Status> : r.user && r.password ? <Status k="ok">Understood</Status> : null}<button type="button" className="mini" aria-label={`Remove line ${i + 1}`} data-tip="Remove" onClick={() => setRows(rows.filter((_, k) => k !== i))}><Icon n="cross" size={12} /></button></span></td></tr>)}</tbody></table>
          <div className="line" style={{ paddingTop: 10 }}><Btn small icon="plus" onClick={() => setRows([...rows, { user: '', password: '', more: [], sure: true, note: '' }])}>Another line</Btn></div></div>}
      {twice.length > 0 && <Status k="wait">{list(twice.map((r) => r.user))} {twice.length === 1 ? 'is' : 'are'} in the vault already. Compare before you add them twice.</Status>}
      <RowOf icon="globe" title="Passwords in Chrome, Edge or another browser" sub="Iterum shows you how to take them out, encrypts them and deletes the readable file" onClick={(e) => go('home/passwords', e)} />
      <Dialog open={!!csv} close={() => setCsv(null)} title={`${many(csv?.count ?? 0, 'login')} in this file`} foot={<><Btn kind="quiet" onClick={() => setCsv(null)}>Cancel</Btn><Btn kind="main" icon="vault" off={!csv?.count && 'There is nothing in it to add'} onClick={() => { const c = csv!; setCsv(null); void act(() => ask<any>('vault_csv', { path: c.path, folder: service.trim() }), (r) => { setGone(c.path); sound.done(); return `${many(r.new, 'login')} added.${r.same ? ` ${r.same} were there already.` : ''}${r.differs ? ` ${r.differs} had another password, so both are kept.` : ''}` }) }}>Add them</Btn></>}>
        {csv?.from && <p>It looks like an export from {csv.from}.</p>}<Path>{csv?.path ?? ''}</Path>{!!csv?.skipped.length && <Fold title={`${many(csv.skipped.length, 'line')} left out`}>{csv.skipped.slice(0, 50).map(([n, w]) => <p key={n}>Line {n}: {w}</p>)}</Fold>}</Dialog>
      <Dialog open={!!gone} close={() => setGone('')} title="Delete the readable file now?" foot={<><Btn onClick={() => { setGone(''); go('vault') }}>Keep it</Btn><Btn kind="bad" icon="bin" autoFocus onClick={() => { const path = gone; setGone(''); void act(() => ask('pass_shred', { path }), 'The readable file is deleted.').then(() => go('vault')) }}>Delete it</Btn></>}><p><b>{base(gone)}</b> holds all of these passwords as plain text.</p><p className="note">On an SSD, traces of a deleted file can survive for a while. If OneDrive or a similar program saw it, delete it there too.</p></Dialog>
    </Page>
  )
}

// ---- when the password is gone, or you are -----------------------------------------------------

const partSheet = (p: { number: number; text: string }, needed: number, of: number) => `<section><h1>Part ${p.number} of ${of}</h1><p>This is one part of a key. <b>Any ${needed} of the ${of} parts together</b> open a backup made with Iterum. This one alone says nothing.</p><code>${escape(p.text)}</code><h2>What to do with it</h2><ol><li>Keep it somewhere safe. Don’t photograph it or type it into a website.</li><li>If you are asked to help, make sure it is really the person who gave it to you, or somebody you both trust.</li><li>Get Iterum from github.com/jeelnadaa/iterum. Open the backup and choose “We have parts of the key”.</li><li>Type ${needed} parts, one in each line.</li></ol><p>Made on ${new Date().toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })}.</p></section>`
const sheets = (l: { number: number; text: string }[], needed: number, of: number) => `<!doctype html><html lang="en"><meta charset="utf-8"><title>Parts of a recovery key</title><style>@page{margin:20mm}body{font:12pt/1.5 'Segoe UI',sans-serif;color:#111}section{break-after:page}h1{font-size:26pt;margin:0 0 4mm}h2{font-size:14pt}code{display:block;font:14pt/1.8 Consolas,monospace;border:1.5px solid #111;padding:5mm;margin:6mm 0;overflow-wrap:anywhere}</style>${l.map((p) => partSheet(p, needed, of)).join('')}</html>`

function Emergency() {
  const v = use((s) => s.e.vault), [needed, setNeeded] = useState(v.shares?.[0] ?? 2), [of, setOf] = useState(v.shares?.[1] ?? 3), [parts, setParts] = useState<{ number: number; text: string }[]>([]), [printed, setPrinted] = useState<number[]>([]), [rk, setRk] = useState(''), [test, setTest] = useState<'key' | 'parts' | null>(null), [typed, setTyped] = useState(''), [err, setErr] = useState<Fault | null>(null), [fresh, setFresh] = useState<{ recovery: string; changed: string[]; left: string[] } | null>(null), [kept, setKept] = useState(false)
  const words = ['', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine'], [n, m] = v.shares ?? [needed, of]
  usePrivate(!!rk || parts.length > 0 || !!fresh); useUnsaved(!!fresh && !kept)
  const make = async () => {
    if (v.shares && !(await confirm({ title: 'Make a new set?', yes: 'Make new ones', text: <p>The parts you gave away before still open the vault and old backups. Parts of the old set and the new set can’t be mixed. To make the old ones worthless for new backups, make a new recovery key first.</p> }))) return
    if (await unlocked(true)) void act(() => ask<typeof parts>('shares_make', { needed, of }), (p) => { setParts(p); setPrinted([]) })
  }
  const check = () => act(async () => { try { await ask('recovery_check', test === 'key' ? { recovery: typed } : { parts: typed.split('\n').map((x) => x.trim()).filter(Boolean) }); setTest(null); setTyped(''); sound.done(); bed.ring(3); toast(test === 'key' ? 'That is the right key. Put the paper back.' : 'These parts work.') } catch (e) { setErr(fault(e)); sound.wrong() } })
  const renew = async () => {
    if (!(await confirm({ title: 'Make a new recovery key?', bad: true, yes: 'Make a new one', text: <p>The key on your paper stops working for the vault and for places that are open now. Backups copied elsewhere before still open with the old one. Parts you gave away stop working too.</p> })) || !(await unlocked(true))) return
    void act(() => ask<NonNullable<typeof fresh>>('recovery_new'), (r) => { setFresh(r); setKept(false) })
  }
  return (
    <Page title={v.shares ? `${words[n]} of ${words[m].toLowerCase()}.` : 'If you can’t.'} scene={['hand', { pose: (['one', 'one', 'two', 'three', 'four', 'open'] as const)[Math.min(5, n)], gesture: 'still' }]} tabs={v.open ? <SubTabs at="emergency" /> : undefined} kicker={v.open ? undefined : <Crumb to="vault">Vault</Crumb>}
      lead="You can cut your recovery key into parts and give them to people you trust. Enough of them together open the vault and your backups. One alone tells its holder nothing.">
      <section><p className="group">The recovery key</p><div className="rows">
        <RowOf icon="key" title="Try the key you wrote down" sub="Type it once, so you know the paper is right" end={<Btn small onClick={() => { setTest('key'); setErr(null); setTyped('') }}>Test it</Btn>} />
        <RowOf icon="eye" title="Show it again" sub={v.recovery ? 'To print another copy. Asks for your password' : 'This PC doesn’t know it. Make a new one'} end={<Btn small off={!v.recovery && 'This PC doesn’t know it. Make a new one instead'} onClick={() => void unlocked(true).then((ok) => { if (ok) void act(() => ask<{ recovery: string }>('recovery_show'), (r) => setRk(r.recovery)) })}>Show it</Btn>} />
        <RowOf icon="retry" title="Make a new one" sub="If somebody saw the old one, or the paper is gone" end={<Btn small onClick={() => void renew()}>Make a new one</Btn>} /></div></section>
      <section><p className="group">People you trust</p>
        {parts.length ? <><p>Print each part and give it to one person. When you close this page, they are gone from here.</p><div className="rows">{parts.map((p) => <RowOf key={p.number} icon={printed.includes(p.number) ? 'check' : 'key'} hot={printed.includes(p.number)} title={`Part ${p.number}`} sub={printed.includes(p.number) ? 'Sent to the printer' : 'Not printed yet'} end={<><Btn small icon="print" onClick={() => { print(sheets([p], needed, of)); setPrinted([...new Set([...printed, p.number])]) }}>Print it</Btn><Btn small kind="quiet" icon="copy" onClick={() => void act(() => ask('copy_secret', { text: p.text }), () => { setPrinted([...new Set([...printed, p.number])]); return 'Copied. The clipboard is emptied again in a moment.' })}>Copy</Btn></>} />)}</div>
          <div className="line"><Btn icon="print" onClick={() => { print(sheets(parts, needed, of)); setPrinted(parts.map((p) => p.number)) }}>Print all</Btn><Btn kind="main" off={printed.length < needed && `Print at least ${needed} of them first`} onClick={() => { setParts([]); bump(); setTest('parts'); setErr(null); setTyped('') }}>Done, now test them</Btn></div></>
          : <div className="box"><div className="line" style={{ alignItems: 'end' }}><Select label="How many parts" value={String(of)} set={(x) => { setOf(+x); setNeeded(Math.min(needed, +x)) }} options={['2', '3', '4', '5', '6', '7']} /><Select label="How many are needed" value={String(needed)} set={(x) => setNeeded(+x)} options={Array.from({ length: of - 1 }, (_, i) => String(i + 2))} /><Btn kind={v.shares ? 'plain' : 'main'} icon="hand" onClick={() => void make()}>{v.shares ? 'Make a new set' : 'Cut the key'}</Btn></div>
            {needed === of && <div className="warnline"><Icon n="bang" size={12} />If one of them loses their part, nobody gets in. One spare is wiser.</div>}{v.shares && <div className="line"><Status k="ok">{`A set exists: any ${n} of ${m}`}</Status><Btn small onClick={() => { setTest('parts'); setErr(null); setTyped('') }}>Test the parts</Btn></div>}</div>}</section>
      <p className="note">Iterum works offline, so it can’t tell you when parts are used, and a part can’t be cancelled at a distance. They open the vault and the backups both, because one key opens both. Iterum doesn’t write down who has which part.</p>
      <Dialog open={!!rk} close={() => setRk('')} title="Your recovery key" foot={<Btn kind="main" onClick={() => setRk('')}>Done</Btn>}><KeyShown value={rk} kept={kept} setKept={setKept} /></Dialog>
      <Dialog open={!!fresh} stay={!kept && 'It is not saved yet'} close={() => { if (kept) { setFresh(null); setParts([]) } }} title="Your new recovery key" foot={<Btn kind="main" off={!kept && 'Tick the box once the key is saved somewhere else'} onClick={() => setFresh(null)}>Done</Btn>}>{fresh && <><KeyShown value={fresh.recovery} kept={kept} setKept={setKept} />{fresh.changed.length > 0 && <Status k="ok">It opens the vault and {list(fresh.changed)}.</Status>}{fresh.left.length > 0 && <Status k="warn">{list(fresh.left)} still {fresh.left.length === 1 ? 'opens' : 'open'} with the old key. Connect {fresh.left.length === 1 ? 'it' : 'them'} and make a new one again, or keep the old paper.</Status>}</>}</Dialog>
      <Dialog open={!!test} close={() => setTest(null)} title={test === 'key' ? 'Type it from the paper.' : `Type ${v.shares?.[0] ?? needed} of the parts.`} foot={<><Btn kind="quiet" onClick={() => setTest(null)}>Not now</Btn><Btn kind="main" off={!typed.trim() && 'Type it first'} onClick={() => void check()}>Test</Btn></>}>
        {test === 'key' ? <Field label="Recovery key" value={typed} set={setTyped} mono auto /> : <div className="field"><label htmlFor="tparts">Parts, one in each line</label><textarea id="tparts" className="mono" value={typed} spellCheck={false} onChange={(e) => setTyped(e.target.value)} /></div>}<Oops e={err} title={err ? 'That doesn’t fit.' : undefined} /></Dialog>
    </Page>
  )
}

export function VaultPages({ at }: { at?: string }) {
  const v = use((s) => s.e.vault)
  // What keys there are is no secret, so this page works with a closed vault, or none.
  if (at === 'keys') return <KeysPage tabs={<SubTabs at="keys" />} />
  if (!v.exists) return <Create />
  if (!v.open) return <Locked />
  return at === 'add' ? <Add /> : at === 'emergency' ? <Emergency /> : <List />
}
