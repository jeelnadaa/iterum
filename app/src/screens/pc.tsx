import { useState } from 'react'
import { Btn, Dialog, Field, Fold, Num, Page, Path, Plate, Seg, Status, Tabs, type Mark } from '@/ui/kit'
import { Icon } from '@/ui/icons'
import { ask } from '../api'
import { Empty, Learn, Oops, Progress, RowOf, Wait, live, useJob } from '../parts'
import { act, confirm, doing, go, link, toast, unlocked, useAsk } from '../store'
import { ago, day, many, num, when, size } from '../words'
import { cityOf, DriveList, useDrives } from './drives'
import { Review, useFound } from './review'

const SubTabs = ({ at }: { at: string }) => <Tabs label="My PC" value={at} set={(v) => go('pc/' + v)} tabs={[{ v: 'found', t: 'Found' }, { v: 'drives', t: 'Drives' }, { v: 'env', t: 'PATH and variables' }]} />
const pcArt = ['#########', '#.......#', '#.o.....#', '#..o....#', '#.o.oo..#', '#.......#', '#########', '...###...', '.#######.']

function Found() {
  const r = useFound(), job = useJob('scan')
  const scan = () => void doing('scan')
  if (!r.v) return (
    <Page title={r.err ? 'Not looked at yet.' : 'Everything in here.'} scene={['picture', { art: pcArt, bob: true }]} tabs={<SubTabs at="found" />}>
      {live(job) ? <Progress job={job} /> : r.err?.code === 'NEVER_SEEN' ? <Empty icon="search" title="Iterum hasn’t looked at this PC yet." actions={<Btn kind="main" icon="search" onClick={scan}>Look now</Btn>}>It takes a few minutes, changes nothing and sends nothing.</Empty> : r.err ? <Oops e={r.err} /> : <Wait />}
    </Page>)
  const f = r.v
  return (
    <Page title="Everything in here." scene={['picture', { art: pcArt, bob: true }]} tabs={<SubTabs at="found" />} lead={`${many(f.items.length, 'thing')}, from the look ${ago(f.time)}.${f.new.length ? ` New since the last backup: ${f.new.length}.` : ''}`}
      tools={<Btn icon="search" off={live(job) && 'It is looking right now'} onClick={scan}>Look again</Btn>} side={<Plate label="Total"><p className="big">{r.bytes < 2 ** 30 ? size(r.bytes) : <><Num to={r.bytes / 2 ** 30} dp={1} /> GB</>}</p><p className="note">{many(r.things, 'thing')} ticked for the next backup</p></Plate>}>
      {live(job) && <Progress job={job} />}
      {f.no_history && <p className="note">Your activity history was off, so “last used” may be missing. You can turn it on in <button type="button" className="link" {...link('settings/security')}>Settings, Security</button>.</p>}
      {f.notes.map((n) => <Status k="wait" key={n.text}>{n.text}</Status>)}
      <Review r={r} compact />
    </Page>
  )
}

const counted = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine']
function Drives() {
  const d = useDrives(), [pick, setPick] = useState(''), all = d.v?.drives ?? [], disks = new Set(all.filter((x) => !['network', 'optical'].includes(x.volume.kind)).map((x) => x.volume.disks[0] ?? x.volume.letter)).size
  return (
    <Page title={d.v ? `${counted[disks] ?? num(disks)} ${disks === 1 ? 'disk' : 'disks'}.` : 'Your disks.'} scene={cityOf(all, pick)} tabs={<SubTabs at="drives" />} lead="Each block is a drive letter. The higher it goes, the fuller the drive. The coloured ones go when you reset.">
      <Oops e={d.err} />{!d.v && !d.err && <Wait />}
      <DriveList drives={all} onPick={setPick} care />
      <Fold title="What the choices mean"><p><b>Look for things to back up</b> searches the drive and offers what it finds. <b>Only remember what is there</b> writes down names and sizes, so you can later see what was on it. <b>Leave it alone</b> never opens it.</p><p>Your answers count the next time Iterum looks. Hidden partitions of Windows are not listed. They come back with Windows.</p></Fold>
      <div className="line"><Btn icon="search" onClick={() => void doing('scan')}>Look again with these answers</Btn></div>
    </Page>
  )
}

interface Variable { name: string; value: string; scope: 'user' | 'machine'; expands: boolean; owner: string; secret: boolean; state: string; note: string }
interface Entry { path: string; scope: 'user' | 'machine'; owner: string; state: string; note: string }
interface Changed { id: string; time: number; change: any; undone: boolean }
const marks: Record<string, [Mark, string, number]> = { ok: ['ok', 'Fine', 0.45], shadowed: ['warn', 'Competes', 0.75], duplicate: ['warn', 'Twice', 0.7], relative: ['warn', 'Unclear', 0.8], missing: ['bad', 'Missing', 1], secret: ['bad', 'Secret', 1] }
const told = (c: any) => (c.do === 'add_path' ? `PATH got ${c.path}` : c.do === 'remove_path' ? `PATH lost ${c.path}` : c.do === 'unset' ? `${c.name} was removed` : `${c.name} was set`)

function Env() {
  const a = useAsk<{ environment: { variables: Variable[]; path: Entry[]; notes: string[] }; changes: Changed[] }>('environment'), [scope, setScope] = useState<'user' | 'machine'>('user'), [fix, setFix] = useState(false), [edit, setEdit] = useState<{ name: string; value: string; is: boolean } | null>(null), [add, setAdd] = useState<string | null>(null), [cmd, setCmd] = useState('')
  const runs = useAsk<string[]>(cmd.trim() ? 'what_runs' : null, { name: cmd.trim() }), e = a.v?.environment, path = e?.path ?? [], mine = path.filter((p) => p.scope === scope), vars = e?.variables.filter((v) => v.scope === scope && v.name.toLowerCase() !== 'path') ?? []
  const gone = mine.filter((p) => ['missing', 'duplicate'].includes(p.state))
  const undo = (n: number) => void act(async () => { const l = (await ask<{ changes: Changed[] }>('environment')).changes.filter((c) => !c.undone).slice(-n).reverse(); for (const c of l) await ask('environment_undo', { id: c.id }) }, 'As it was before.')
  const alter = (changes: object[], said: string) => act(() => ask('environment_change', { changes }), () => { toast(said, { undo: () => undo(changes.length) }) })
  const move = (i: number, d: number) => { const p = mine[i].path, before = mine[d < 0 ? i - 1 : i + 2]?.path ?? null; void alter([{ do: 'remove_path', scope, path: p }, { do: 'add_path', scope, path: p, before }], 'Moved.') }
  const drop = async (v: Variable) => {
    if (await confirm({ title: `Remove ${v.name}?`, text: <><pre className="box mono" style={{ margin: 0 }}><span className="s-bad">− {v.name}={v.secret ? '••••••••' : v.value}</span></pre><p className="note">{v.owner ? `It belongs to ${v.owner}.` : 'No app claims it.'} The value is kept, so you can undo this.</p></>, yes: 'Remove it' })) void alter([{ do: 'unset', scope, name: v.name }], `${v.name} is gone.`)
  }
  // The secret goes into the vault first. Only when it is in there, the readable one goes.
  const shelter = async (v: Variable) => {
    if (!(await unlocked())) return
    const ok = await act(async () => { await ask('vault_save', { entry: { kind: 'code', title: v.name, fields: [{ name: 'Value', kind: 'hidden', value: v.value }], about: `Was an environment variable on ${day(Date.now() / 1000)}` } }); return true }, 'It is in the vault now.')
    if (ok && await confirm({ title: `Remove the readable ${v.name}?`, text: <p>Every program can read variables. If something still needs it, it stops working until you set it again.</p>, yes: 'Remove it', no: 'Leave it too' })) void alter([{ do: 'unset', scope, name: v.name }], `${v.name} is only in the vault now.`)
  }
  return (
    <Page title="Who runs first?" scene={['trace', { marks: path.length ? path.map((p) => marks[p.state]?.[2] ?? 0.45) : [0.3] }]} tabs={<SubTabs at="env" />} lead="Windows walks down this list and takes the first match. Order matters."
      foot={gone.length ? <><Btn kind="main" onClick={() => setFix(true)}>{`Clean up ${many(gone.length, 'entry', 'entries')}`}</Btn><span className="note">You see the change first.</span></> : undefined}>
      <Oops e={a.err} />{!e && !a.err && <Wait />}
      {e && <>
        <div className="line" style={{ justifyContent: 'space-between' }}><Seg label="Whose list" value={scope} set={setScope} options={[['user', 'My account'], ['machine', 'This whole PC']]} /><Learn of="path">What is PATH?</Learn></div>
        {scope === 'machine' && <p className="note">Windows reads this list first. Changing it needs an administrator, so Windows asks you.</p>}{e.notes.map((n) => <Status k="warn" key={n}>{n}</Status>)}
        <div><p className="group">PATH <small>{many(mine.length, 'folder')}</small></p><ol className="rows">{mine.map((p, i) => { const m = marks[p.state] ?? marks.ok; return (
          <li className="row" key={p.path + i}><span className="num note" style={{ minWidth: 20 }}>{i + 1}</span><span><Path>{p.path}</Path><small>{[p.owner, p.note].filter(Boolean).join('. ')}</small></span><span className="end"><Status k={m[0]}>{m[1]}</Status>
            <button className="mini" type="button" disabled={i === 0} aria-label={`Move ${p.path} up`} data-tip="Earlier" onClick={() => move(i, -1)}><Icon n="down" className="flip" size={13} /></button><button className="mini" type="button" disabled={i === mine.length - 1} aria-label={`Move ${p.path} down`} data-tip="Later" onClick={() => move(i, 1)}><Icon n="down" size={13} /></button>
            <button className="mini" type="button" aria-label={`Remove ${p.path}`} data-tip="Remove" onClick={() => void alter([{ do: 'remove_path', scope, path: p.path }], 'PATH has one folder less.')}><Icon n="cross" size={12} /></button></span></li>) })}</ol>
          {!mine.length && <p className="note">Empty.</p>}<div className="line" style={{ paddingTop: 10 }}><Btn small icon="plus" onClick={() => setAdd('')}>Add a folder</Btn></div></div>
        <div className="box"><b>What starts when I type a name?</b><div className="field"><input value={cmd} onChange={(x) => setCmd(x.target.value)} placeholder="python" aria-label="Name of a command" className="mono" spellCheck={false} /></div>
          {!!cmd.trim() && runs.v && (runs.v.length ? <ol className="steps">{runs.v.map((p, i) => <li key={p}><span><Path>{p}</Path><small>{i === 0 ? ' This one starts.' : ' Never reached.'}</small></span></li>)}</ol> : <p>Nothing with this name is in PATH.</p>)}</div>
        <div><p className="group">Variables <small>{many(vars.length, 'variable')}</small></p><div className="rows">{vars.map((v) => { const m = marks[v.state] ?? marks.ok; return (
          <div className="row" key={v.name}><Status k={m[0]}><span className="vh">{m[1]}</span></Status><span><b className="mono">{v.name}</b><small className="mono">{v.secret ? '•'.repeat(12) : v.value}</small><small>{v.owner ? `Belongs to ${v.owner}` : 'No app claims it'}. {v.note}</small></span><span className="end">{v.secret && <Btn small icon="vault" onClick={() => void shelter(v)}>Move to the vault</Btn>}<button className="mini" type="button" aria-label={`Change ${v.name}`} data-tip="Change" onClick={() => setEdit({ name: v.name, value: v.value, is: true })}><Icon n="note" size={13} /></button><button className="mini" type="button" aria-label={`Remove ${v.name}`} data-tip="Remove" onClick={() => void drop(v)}><Icon n="cross" size={12} /></button></span></div>) })}</div>
          <div className="line" style={{ paddingTop: 10 }}><Btn small icon="plus" onClick={() => setEdit({ name: '', value: '', is: false })}>Add a variable</Btn></div></div>
        {!!a.v?.changes.length && <Fold title={`Changes made here (${a.v.changes.length})`}><div className="rows">{[...a.v.changes].reverse().slice(0, 50).map((c) => <RowOf key={c.id} icon="undo" gone={c.undone} title={told(c.change)} sub={`${when(c.time)}, ${c.change.scope === 'machine' ? 'this whole PC' : 'your account'}`} end={c.undone ? <Status k="off">Undone</Status> : <Btn small onClick={() => void doing('environment_undo', { id: c.id }, 'As it was before.')}>Undo</Btn>} />)}</div></Fold>}</>}
      <Dialog open={fix} close={() => setFix(false)} title="This changes PATH" foot={<><Btn onClick={() => setFix(false)}>Leave it</Btn><Btn kind="main" autoFocus onClick={() => { setFix(false); void alter([...gone].reverse().map((p) => ({ do: 'remove_path', scope, path: p.path })), `PATH has ${many(gone.length, 'entry', 'entries')} less.`) }}>{`Remove ${many(gone.length, 'entry', 'entries')}`}</Btn></>}>
        <pre className="box mono lots" style={{ margin: 0 }} tabIndex={0}>{mine.map((p, i) => <span key={i} className={gone.includes(p) ? 's-bad' : ''}>{gone.includes(p) ? '− ' : '  '}{p.path}{'\n'}</span>)}</pre><p className="note">These folders don’t exist any more or are listed twice, so nothing starts from them. The current value is kept.</p></Dialog>
      <Dialog open={!!edit} close={() => setEdit(null)} title={edit?.is ? `Change ${edit.name}` : 'A new variable'} foot={<><Btn kind="quiet" onClick={() => setEdit(null)}>Cancel</Btn><Btn kind="main" off={!edit?.name.trim() ? 'Give it a name first' : !edit.value && 'Give it a value first'} onClick={() => { const x = edit!; setEdit(null); void alter([{ do: 'set', scope, name: x.name.trim(), value: x.value }], `${x.name.trim()} is set. Programs see it when they start again.`) }}>Save</Btn></>}>
        {!edit?.is && <Field label="Name" value={edit?.name ?? ''} set={(name) => setEdit({ ...edit!, name })} mono auto placeholder="JAVA_HOME" />}<Field label="Value" value={edit?.value ?? ''} set={(value) => setEdit({ ...edit!, value })} mono note="Passwords don’t belong here. Every program can read it." /></Dialog>
      <Dialog open={add !== null} close={() => setAdd(null)} title="Add a folder to PATH" foot={<><Btn kind="quiet" onClick={() => setAdd(null)}>Cancel</Btn><Btn kind="main" off={!add?.trim() && 'Type a folder first'} onClick={() => { const p = add!.trim(); setAdd(null); void alter([{ do: 'add_path', scope, path: p, before: null }], 'Added at the end of the list.') }}>Add it</Btn></>}>
        <Field label="Folder" value={add ?? ''} set={setAdd} mono auto placeholder="C:\Tools\bin" note="It goes to the end, so nothing that works now changes." /></Dialog>
    </Page>
  )
}

export function PcPages({ at }: { at?: string }) { return at === 'drives' ? <Drives /> : at === 'env' ? <Env /> : <Found /> }
