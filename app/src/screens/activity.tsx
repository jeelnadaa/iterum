import { useEffect, useMemo, useState } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Fold, Meter, Page, Path, Plate, Select, Status, Tabs, type Mark } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask } from '../api'
import { Crumb, Empty, JobButtons, Learn, Oops, Progress, Wait, copy, live, useJob } from '../parts'
import { act, confirm, doing, go, link, sentence, to, toast, useAsk, useParams, useSteps, working } from '../store'
import type { Run, RunRow, Summary } from '../types'
import { ago, base, category, lasted, list, many, num, parent, size, stepState, when } from '../words'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Activity" value={at} set={(v) => go('activity/' + v)} tabs={[{ v: 'runs', t: 'Runs' }, { v: 'health', t: 'Health' }, { v: 'undo', t: 'Undo' }, { v: 'quarantine', t: 'Quarantine' }]} />

// ---- Runs --------------------------------------------------------------------------------------

const kinds: Record<string, [string, IconName]> = { backup: ['Backup', 'backups'], verify: ['Read back', 'eye'], drill: ['Practised restore', 'restore'], cleanup: ['Clean-up', 'bin'], repair: ['Repair of a place', 'tool'], copy: ['Copy to another place', 'copy'], archive: ['One file', 'file'], usb: ['Reset USB', 'usb'], out: ['Copied out of a backup', 'file'], restore: ['Restore', 'restore'], uninstall: ['Uninstall', 'bin'], install: ['Install', 'app'], health: ['Check of this PC', 'activity'] }
function outcome(r: Run): [Mark, string] {
  const s = r.summary ?? {}
  if (r.kind === 'restore') { const x = s as Summary; return x.overall === 'complete' ? ['ok', 'Complete'] : x.overall === 'undone' ? ['off', 'Undone'] : x.attention ? ['warn', `${x.attention} open`] : ['wait', x.state === 'running' ? 'Running' : 'Not finished'] }
  if (r.state === 'failed') return ['bad', 'Didn’t work']
  if (r.state === 'stopped') return ['off', 'Stopped']
  if (r.state === 'running') return ['wait', 'Running']
  if (r.kind === 'backup') return s.problem_count ? ['warn', `${many(s.problem_count, 'file')} missing`] : s.checked ? ['ok', 'Read back'] : ['warn', 'Not read back']
  if (r.kind === 'drill') return s.bad?.length ? ['bad', `${many(s.bad.length, 'file')} wrong`] : ['ok', `${many(s.files ?? 0, 'file')} came back`]
  if (s.good === false) return ['bad', 'Found damage']
  return ['ok', 'Done']
}
/** A restore is named after the backup it came from, which says nothing to people. */
const nameOf = (r: Run) => (r.kind === 'restore' ? 'Restore' : r.name || kinds[r.kind]?.[0] || r.kind)
const pageOf = (r: Run) => (r.kind === 'restore' ? to('restore/results', { run: r.id }) : r.kind === 'backup' && r.summary?.snapshot && r.summary?.place ? to('backups/inside', { place: r.summary.place, snapshot: r.summary.snapshot }) : '')

function Runs() {
  const a = useAsk<Run[]>('runs', { limit: 200 }), log = useAsk<{ time: number; area: string; message: string; admin: boolean }[]>('log'), l = a.v ?? [], [on, setOn] = useState(''), [text, setText] = useState(''), r = l.find((x) => x.id === on) ?? l[0]
  const took = (x: Run) => (x.ended ? lasted(Math.max(1, x.ended - x.started)) : 'not finished'), top = Math.max(1, ...l.map((x) => (x.ended ?? x.started) - x.started))
  return (
    <Page title="What it did." scene={['trace', { marks: l.length ? l.slice(0, 40).map((x) => 0.2 + 0.8 * Math.sqrt(((x.ended ?? x.started) - x.started) / top)).reverse() : [0.2] }]} tabs={<SubTabs at="runs" />} tools={r && <Btn icon="file" onClick={() => void act(() => ask<string>('run_report', { run: r.id }), (t) => setText(t))}>Make a report</Btn>}
      side={r && <Plate label="Selected"><p className="big">{took(r)}</p><p>{nameOf(r)}</p><p style={{ paddingTop: 6 }}><Status k={outcome(r)[0]}>{outcome(r)[1]}</Status></p></Plate>}>
      <Oops e={a.err} />{!a.v && !a.err && <Wait />}
      {a.v && !l.length && <Empty icon="activity" title="Nothing yet.">Backups, restores and checks leave a line here.</Empty>}
      <div className="rows">{l.map((x) => { const [m, t] = outcome(x), p = pageOf(x); return (
        <div className={`row ${x === r ? 'sel' : ''}`} key={x.id} onPointerEnter={() => setOn(x.id)} onFocus={() => setOn(x.id)}><span className={`tile ${x === r ? 'hot' : ''}`}><Icon n={kinds[x.kind]?.[1] ?? 'clock'} /></span><span><b>{nameOf(x)}</b><small>{kinds[x.kind]?.[0] ?? x.kind}, {when(x.started)}, took {took(x)}</small></span><span className="end"><Status k={m}>{t}</Status>{p && <Btn small {...link(p)}>Look</Btn>}</span></div>) })}</div>
      <Fold title="Log"><pre className="mono preview" tabIndex={0} style={{ margin: 0 }}>{log.v?.map((x) => `${new Date(x.time * 1000).toLocaleString('en-GB')}  ${x.area.padEnd(9)} ${x.admin ? '[administrator] ' : ''}${x.message}`).join('\n') || 'Empty.'}</pre></Fold>
      <p className="note">Kept on this PC. Nothing here is sent anywhere.</p>
      <Dialog open={!!text} close={() => setText('')} title="A report without names or folders" wide foot={<><Btn kind="quiet" onClick={() => setText('')}>Close</Btn><Btn kind="main" icon="copy" autoFocus onClick={() => copy(text)}>Copy it</Btn></>}><p className="note">This is all of it. Read it before you give it to anybody.</p><pre className="box mono lots" style={{ margin: 0 }} tabIndex={0}>{text}</pre></Dialog>
    </Page>
  )
}

// ---- Health ------------------------------------------------------------------------------------

interface HealthCheck { id: string; group: string; name: string; want: string; got: string; state: 'ok' | 'warn' | 'bad' | 'unknown'; fix: any; ignored: boolean }
const groups: Record<string, string> = { tools: 'Developer tools', apps: 'Apps', variables: 'PATH and variables', settings: 'Settings', files: 'Files that came back', drivers: 'Drivers' }
const hmark: Record<string, [Mark, string]> = { ok: ['ok', 'Fine'], warn: ['warn', 'Needs a look'], bad: ['bad', 'Broken'], unknown: ['wait', 'Couldn’t be tried'] }
const height = { ok: 0.35, unknown: 0.5, warn: 0.8, bad: 1 }

function Health() {
  const a = useAsk<{ time: number; checks: HealthCheck[] } | null>('health'), job = useJob('health'), on = live(job), [at, setAt] = useState<HealthCheck | null>(null), [good, setGood] = useState(false), l = a.v?.checks ?? [], open = l.filter((h) => !h.ignored && (h.state === 'bad' || h.state === 'warn'))
  const shown = l.filter((h) => good || h.state !== 'ok' || h.ignored), run = () => void working('health_check', {}, (r: any) => { bed.ring(2); if (r?.good) sound.done(); return r?.good ? 'Everything that could be tried works.' : undefined })
  const repair = (h: HealthCheck) => {
    setAt(null)
    void act(() => ask('health_fix', { id: h.id }), (r: any) => { if (h.fix.fix === 'variable') { toast('Changed. Now it is checked again.'); run() } else if (r?.kind === 'restore') go('restore/wizard/run') })
  }
  const fix = at?.fix, change = fix?.change
  return (
    <Page title={!a.v ? 'Does it all work?' : open.length ? `${open.length} loose ${open.length === 1 ? 'end' : 'ends'}.` : 'Solid.'} scene={['trace', { marks: l.length ? l.slice(0, 60).map((h) => height[h.state]) : [0.3], busy: on }]} tabs={<SubTabs at="health" />} lead="Tried, not assumed. Each check runs the real thing."
      tools={a.v && <Btn icon="retry" off={on && 'It is checking right now'} onClick={run}>Check again</Btn>} foot={on ? <JobButtons job={job} /> : undefined}>
      <Oops e={a.err ?? (job?.state === 'failed' ? job.error : undefined)} />{on && <Progress job={job} />}
      {a.v === null && !on && <Empty icon="activity" title="Not checked yet." actions={<Btn kind="main" icon="play" onClick={run}>Check this PC</Btn>}>Iterum starts your tools and asks for their version, follows PATH, and compares what a restore put back. It changes nothing.</Empty>}
      {a.v && <><p className="note">Checked {ago(a.v.time)}. {many(l.filter((h) => h.state === 'ok').length, 'check')} passed.</p><Check on={good} set={setGood} label="Show what is fine too" /></>}
      {Object.keys(groups).filter((g) => shown.some((h) => h.group === g)).map((g) => <section key={g}><p className="group">{groups[g]}</p><div className="rows">{shown.filter((h) => h.group === g).map((h) => (
        <div className={`row ${h.ignored ? 'gone' : ''}`} key={h.id}><Status k={h.ignored ? 'off' : hmark[h.state][0]}><span className="vh">{h.ignored ? 'Ignored' : hmark[h.state][1]}</span></Status><span><b>{h.name}</b>{h.want && <small>Expected: {h.want}</small>}<small>Found: {h.got}</small></span><span className="end">{h.fix && h.state !== 'ok' && !h.ignored && <Btn small icon="tool" off={on && 'Wait until the check is over'} onClick={() => setAt(h)}>{h.fix.fix === 'steps' ? 'Show me how' : 'Repair'}</Btn>}{(h.state === 'warn' || h.state === 'bad' || h.ignored) && <Btn small kind="quiet" onClick={() => void doing('health_ignore', { id: h.id, on: !h.ignored })}>{h.ignored ? 'Watch it again' : 'It’s fine'}</Btn>}</span></div>))}</div></section>)}
      {a.v && !on && <div className="line"><Btn small kind="quiet" icon="file" onClick={() => void act(() => ask<string>('health_report'), (t) => { copy(t, 'Copied, without names or folders of yours.') })}>Copy a report</Btn></div>}
      <Dialog open={!!at} close={() => setAt(null)} title={fix?.fix === 'steps' ? at!.name : `Repair ${at?.name ?? ''}`} foot={at && <><Btn onClick={() => setAt(null)}>{fix.fix === 'steps' ? 'Close' : 'Leave it'}</Btn>{(fix.fix !== 'steps' || fix.open) && <Btn kind="main" autoFocus onClick={() => repair(at)}>{fix.fix === 'steps' ? 'Open it' : 'Repair'}</Btn>}</>}>
        {fix?.fix === 'variable' ? <><p>This one line changes. You can undo it in My PC.</p><pre className="box mono" style={{ margin: 0 }}>{['unset', 'remove_path'].includes(change.do) ? <span className="s-bad">− {change.name ?? change.path}</span> : <span className="s-ok">+ {change.name ? `${change.name}=${change.value}` : change.path}</span>}</pre></>
          : fix?.fix === 'file' ? <><p>The file can’t be read. Iterum moves it to quarantine and writes the saved one again.</p><Path>{fix.path}</Path></>
          : fix?.fix === 'again' ? <p>Iterum does this one step of the restore again, from the same backup. The place of the backup has to be connected.</p>
          : <ol className="steps">{fix?.steps?.map((s: string) => <li key={s}><span>{s}</span></li>)}</ol>}
      </Dialog>
    </Page>
  )
}

// ---- Undo --------------------------------------------------------------------------------------

interface UndoRow { step: string; name: string; category: string; level: string; text: string; admin: boolean; used_by: string[] }
interface Trace { kind: string; path: string; grade: 'owned' | 'likely' | 'uncertain'; why: string; bytes: number; personal: boolean }
const grades: Record<string, [Mark, string]> = { owned: ['ok', 'Owned'], likely: ['warn', 'Likely'], uncertain: ['bad', 'Uncertain'] }
const evidence = { owned: 0.45, likely: 0.75, uncertain: 1 }

function Undo() {
  const p = useParams(), runs = useAsk<Run[]>('runs', { limit: 200 }), all = (runs.v ?? []).filter((r) => r.kind === 'restore'), able = all.filter((r) => r.summary?.overall !== 'undone'), run = p.get('run') ?? able[0]?.id ?? all[0]?.id ?? '', r = all.find((x) => x.id === run), job = useJob('undo'), on = live(job) && job.about === run
  const pre = useAsk<UndoRow[]>(run ? 'undo_preview' : null, { run }), rows = useAsk<{ rows: RunRow[] }>(run ? 'restore_rows' : null, { run }), [off, setOff] = useState<string[]>([]), [also, setAlso] = useState<string[]>([]), [now, setNow] = useState('')
  useSteps((x) => { if (x.run === run) setNow(x.step) })
  useEffect(() => { setOff([]); setAlso([]) }, [run])
  const l = pre.v ?? [], sel = l.filter((x) => !off.includes(x.step)), cats = [...new Set(l.map((x) => x.category))], names = new Set(sel.map((x) => x.name)), hurt = [...new Set(sel.flatMap((x) => x.used_by))].filter((n) => !names.has(n))
  const mine = (rows.v?.rows ?? []).filter((x) => x.state === 'undo_stuck'), left = (rows.v?.rows ?? []).filter((x) => x.result?.left?.length), changed = mine.flatMap((x) => (x.result?.undo ?? []) as { path: string; message: string }[]).filter((x) => !x.message.includes('did not put there')), done = r?.summary?.overall === 'undone'
  const start = async () => {
    const whole = sel.length === l.length
    if (!(await confirm({ title: whole ? 'Take the whole restore back?' : `Take ${many(sel.length, 'thing')} back?`, bad: true, yes: 'Take it back', list: sel.slice(0, 200).map((x) => `${x.name}. ${sentence(x.text)}`), text: <p>{hurt.length > 0 && <><b>{list(hurt)}</b> {hurt.length === 1 ? 'needs' : 'need'} something you take back, and may stop working. </>}Files you changed since the restore stay, and nothing is deleted for good.</p> }))) return
    void working('undo', { run, ...(whole ? {} : { only: sel.map((x) => x.step) }), also }, (s: Summary) => { if (s.overall === 'undone') { sound.done(); bed.ring(3) } return s.overall === 'undone' ? 'Taken back.' : 'Taken back, as far as it goes by itself.' })
  }
  if (!runs.v) return <Page title="Take it back." scene={['trace', { marks: [0.3], back: true }]} tabs={<SubTabs at="undo" />}>{runs.err ? <Oops e={runs.err} /> : <Wait />}</Page>
  if (!run) return <Page title="Nothing to undo." scene={['trace', { marks: [0.3], back: true }]} tabs={<SubTabs at="undo" />}><Empty icon="undo" title="There was no restore on this PC." actions={<Btn small {...link('pc/env')}>Changes to variables</Btn>}>When there is one, you can take back all of it or single things. Changes to variables are undone in My PC.</Empty></Page>
  if (left.length && !on && !p.has('list')) return <Leftovers run={run} rows={left} />
  return (
    <Page title={on ? 'Going backwards.' : done ? 'Taken back.' : l.length ? 'Take it back.' : 'Nothing left to undo.'} scene={['trace', { marks: l.length ? l.slice(0, 60).map((x, i) => (off.includes(x.step) ? 0.15 : 0.5 + 0.4 * Math.sin(i * 2.4) ** 2)) : [0.3], back: true, busy: on }]} tabs={<SubTabs at="undo" />}
      kicker={all.length > 1 ? <Select hide label="Which restore" value={run} set={(v) => go(to('activity/undo', { run: v }))} options={all.map((x): [string, string] => [x.id, `Restore, ${when(x.started)}`])} /> : undefined} lead={r && `The restore from ${when(r.started)}. The last thing goes first.`}
      foot={on ? <JobButtons job={job} /> : l.length ? <><Btn kind="bad" icon="undo" off={!sel.length && 'Tick something first'} onClick={() => void start()}>{sel.length === l.length ? 'Take everything back' : `Take ${many(sel.length, 'thing')} back`}</Btn><span className="note">You see the list once more.</span></> : undefined}>
      <Oops e={pre.err ?? (job?.state === 'failed' ? job.error : undefined)} />
      {on && <p className="line spin wait" role="status"><Icon n="retry" size={18} />{rows.v?.rows.find((x) => x.step.id === now)?.step.name ?? 'One moment'}</p>}
      {mine.length > 0 && !on && <section><p className="group">These need you</p><div className="rows">{mine.map((x) => <div className="row" key={x.step.id}><Status k="warn"><span className="vh">{stepState.undo_stuck[0]}</span></Status><span><b>{x.step.name}</b><small>{sentence(x.message)}</small></span><Btn small onClick={() => void doing('check_again', { run, step: x.step.id })}>Check again</Btn></div>)}</div>
        {changed.length > 0 && <div className="box"><b>You changed these after the restore</b><p className="note">Iterum left them alone. Tick the ones that should go back anyway. Your version waits in quarantine.</p><div className="lots">{changed.slice(0, 300).map((x) => <div key={x.path}><Check on={also.includes(x.path)} set={(v) => setAlso(v ? [...also, x.path] : also.filter((y) => y !== x.path))} label={x.path} /></div>)}</div></div>}</section>}
      {!pre.v && !pre.err && <Wait />}
      {cats.length > 1 && !on && <div className="line">{cats.map((c) => { const ids = l.filter((x) => x.category === c).map((x) => x.step), n = ids.filter((i) => !off.includes(i)).length; return <Check key={c} on={n === ids.length} mixed={n > 0 && n < ids.length} set={(v) => setOff(v ? off.filter((i) => !ids.includes(i)) : [...off, ...ids])} label={`${category[c] ?? c} (${ids.length})`} /> })}</div>}
      <div className="rows">{l.slice(0, 500).map((x) => { const need = x.used_by.filter((n) => !names.has(n)); return <div className={`row ${off.includes(x.step) ? 'gone' : ''}`} key={x.step}><Check hide on={!off.includes(x.step)} set={(v) => setOff(v ? off.filter((i) => i !== x.step) : [...off, x.step])} label={x.name} /><span><b>{x.name}</b><small>{sentence(x.text)}</small>{need.length > 0 && <small>{list(need)} may need it.</small>}</span><span className="note">{x.admin && 'Administrator'}</span></div> })}</div>
      {done && <p>Everything from this restore is as it was before. Restored files wait in <button type="button" className="link" {...link('activity/quarantine')}>quarantine</button>.</p>}
      {left.length > 0 && <div className="line"><Btn {...link(to('activity/undo', { run }))}>See what stayed behind</Btn></div>}
    </Page>
  )
}

function Leftovers({ run, rows }: { run: string; rows: RunRow[] }) {
  const all = useMemo(() => rows.flatMap((r) => (r.result.left as Trace[]).map((t) => ({ ...t, step: r.step.id, app: r.step.name }))), [rows]), can = all.filter((t) => t.kind !== 'entry'), [on, setOn] = useState(() => can.filter((t) => t.grade === 'owned' && !t.personal).map((t) => t.path)), [sure, setSure] = useState(false)
  const sel = can.filter((t) => on.includes(t.path)), risky = sel.filter((t) => t.grade === 'uncertain' || t.personal), n = all.length, apps = [...new Set(all.map((t) => t.app))]
  const move = () => {
    setSure(false)
    void act(async () => {
      const bad: string[] = []
      for (const r of rows) {
        const paths = sel.filter((t) => t.step === r.step.id).map((t) => t.path)
        if (paths.length) bad.push(...(await ask<[string, any][]>('clear_left', { run, step: r.step.id, paths })).filter((x) => x[1]).map((x) => `${base(x[0])}: ${x[1].message}`))
      }
      if (!bad.length) sound.done()
      return bad
    }, (bad) => (bad.length ? `${bad.length} could not be moved. ${sentence(bad[0])}` : 'Put aside. They wait in quarantine for 30 days.'))
  }
  return (
    <Page title={`${n === 1 ? 'One thing' : `${num(n)} things`} stayed behind.`} scene={['trace', { marks: all.slice(0, 40).map((t) => evidence[t.grade]), back: true }]} kicker={<Crumb to={to('activity/undo', { run, list: '1' })}>Undo</Crumb>} lead={`${list(apps)} ${apps.length === 1 ? 'was' : 'were'} uninstalled, but this is still here. A close name isn’t proof, so Iterum says how sure it is.`}
      foot={<><Btn kind="main" icon="bin" off={!sel.length && 'Tick at least one'} onClick={() => (risky.length ? setSure(true) : move())}>{`Move ${sel.length} to quarantine`}</Btn><Btn kind="quiet" onClick={() => go(to('activity/undo', { run, list: '1' }))}>Keep all</Btn></>}>
      <div className="rows">{all.map((l) => <div className={`row ${on.includes(l.path) ? '' : 'gone'}`} key={l.step + l.path} style={{ alignItems: 'start' }}>{l.kind === 'entry' ? <span style={{ width: 23 }} /> : <Check hide label={l.path} on={on.includes(l.path)} set={(v) => setOn(v ? [...on, l.path] : on.filter((x) => x !== l.path))} />}<span><Path>{l.path}</Path><small>{sentence(l.why)}</small>{l.personal && <small>It may hold things you made or set.</small>}</span><span className="end" style={{ flexDirection: 'column', alignItems: 'flex-end', gap: 4 }}><Status k={grades[l.grade][0]}>{grades[l.grade][1]}</Status><span className="num note">{l.bytes ? size(l.bytes) : ''}</span></span></div>)}</div>
      <Dialog open={sure} close={() => setSure(false)} title="This may belong to something else" foot={<><Btn autoFocus onClick={() => setSure(false)}>Go back</Btn><Btn kind="bad" onClick={move}>Move it anyway</Btn></>}><ul className="ticks lots">{risky.map((t) => <li key={t.path}><Icon n="bang" size={12} /><span><code>{t.path}</code><br /><small>{sentence(t.why)}</small></span></li>)}</ul><p>If something stops working, bring it back from quarantine.</p></Dialog>
    </Page>
  )
}

// ---- Quarantine --------------------------------------------------------------------------------

interface Held { id: string; original: string; stored: string; kind: string; size: number; time: number; reason: string }
const heldIcon: Record<string, IconName> = { folder: 'folder', file: 'file', path: 'settings', registry: 'settings', startup: 'clock' }
const binArt = ['...###...', '.#######.', '.........', '.#######.', '.#o#o#o#.', '.#o#o#o#.', '.#o#o#o#.', '.#o#o#o#.', '..#####..']
function Quarantine() {
  const a = useAsk<Held[]>('quarantine'), l = [...(a.v ?? [])].sort((x, y) => y.time - x.time), [on, setOn] = useState<string[]>([]), sel = l.filter((q) => on.includes(q.id)), left = (q: Held) => Math.max(0, 30 - Math.floor((Date.now() / 1000 - q.time) / 86400))
  const purge = async () => {
    if (await confirm({ title: `Delete ${many(sel.length, 'thing')} for good?`, yes: 'Delete for good', no: 'Keep them', bad: true, list: sel.map((q) => `${q.original}${q.size ? `, ${size(q.size)}` : ''}`), text: <p>This can’t be undone. They don’t go to the Recycle Bin.</p> })) { await doing('quarantine_delete', { ids: sel.map((q) => q.id) }, 'Deleted for good.'); setOn([]) }
  }
  return (
    <Page title={l.length ? 'Not gone yet.' : 'Nothing in here.'} scene={['picture', { art: binArt, bob: true }]} tabs={<SubTabs at="quarantine" />} lead={l.length ? 'Things wait here for at least 30 days, in case you were wrong. Or we were.' : 'When you remove something, it waits here for at least 30 days first.'}
      foot={sel.length ? <Btn kind="bad" icon="bin" onClick={() => void purge()}>{`Delete ${sel.length} for good`}</Btn> : undefined} side={l.length ? <Plate label="Room it takes"><p className="big">{size(l.reduce((n, q) => n + q.size, 0))}</p><p className="note"><Learn of="quarantine">What is this?</Learn></p></Plate> : undefined}>
      <Oops e={a.err} />{!a.v && !a.err && <Wait />}
      <div className="rows">{l.slice(0, 500).map((q) => <div className="row pickable" key={q.id}><Check hide on={on.includes(q.id)} set={(v) => setOn(v ? [...on, q.id] : on.filter((x) => x !== q.id))} label={`Select ${base(q.original)}`} /><span className="tile"><Icon n={heldIcon[q.kind] ?? 'file'} /></span><span><b>{base(q.original)}</b><small><code>{parent(q.original)}</code>{q.size > 0 && `, ${size(q.size)}`}</small><small>{sentence(q.reason)} {ago(q.time)}.</small>{left(q) > 0 ? <><Meter v={left(q) / 30} n={30} label={`${left(q)} of 30 days left`} /><small>{many(left(q), 'day')} left</small></> : <small>Past 30 days. You can delete it when you’re sure.</small>}</span><Btn small icon="undo" onClick={() => void doing('quarantine_back', { id: q.id }, `${base(q.original)} is back.`)}>Put it back</Btn></div>)}</div>
      {l.length > 0 && <p className="note">Each drive keeps its own quarantine. If the drive gets erased, it goes too, and that’s usually fine. Nothing leaves by itself.</p>}
    </Page>
  )
}

export function ActivityPages({ at }: { at?: string }) { return at === 'health' ? <Health /> : at === 'undo' ? <Undo /> : at === 'quarantine' ? <Quarantine /> : <Runs /> }
