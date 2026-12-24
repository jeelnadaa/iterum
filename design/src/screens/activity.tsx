import { useState } from 'react'
import { bed } from '../bed/bed'
import { sound } from '../bed/sound'
import { health, leftovers, quarantine, runs } from '../data'
import { go, link, toast } from '../store'
import { Btn, Check, Dialog, Fold, Meter, Page, Path, Plate, Status, Tabs } from '../ui/kit'
import { Icon } from '../ui/icons'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Activity" value={at} set={(v) => go('activity/' + v)} tabs={[{ v: 'runs', t: 'Runs' }, { v: 'health', t: 'Health' }, { v: 'undo', t: 'Undo' }, { v: 'quarantine', t: 'Quarantine' }]} />

function Runs() {
  const [on, setOn] = useState(runs[0].id), r = runs.find((x) => x.id === on)!
  return (
    <Page title="What it did." scene={['trace', { marks: runs.map((x) => x.bar).reverse() }]} tabs={<SubTabs at="runs" />} tools={<Btn icon="file" onClick={() => toast('A report without names or passwords would be saved. You see it first.')}>Make a report</Btn>}
      side={<Plate label="Selected run"><p className="big">{r.took}</p><p>{r.name}</p><p style={{ paddingTop: 6 }}><Status k={r.s}>{r.res}</Status></p></Plate>}>
      <div className="rows">{runs.map((x) => <div className={`row ${x.id === on ? 'sel' : ''}`} key={x.id} onPointerEnter={() => setOn(x.id)} onFocus={() => setOn(x.id)}><span className={`tile ${x.id === on ? 'hot' : ''}`}><Icon n={x.icon} /></span><span><b>{x.name}</b><small>{x.when}, took {x.took}</small></span><span className="end"><Status k={x.s}>{x.res}</Status>{x.go && <Btn small {...link(x.go)}>Look</Btn>}</span></div>)}</div>
      <Fold title="Log of the last backup"><pre className="mono preview" tabIndex={0} style={{ margin: 0 }}>{'20:14:02  Read the list of files\n20:14:19  Froze open files with a Windows snapshot\n20:14:20  Copied 1.8 GB of changes, skipped 84.2 GB already saved\n20:24:40  Read it back and compared\n20:25:06  Complete'}</pre></Fold>
      <p className="note">Kept for 90 days on this PC. Nothing here is sent anywhere.</p>
    </Page>
  )
}

function Health() {
  const [fixed, setFixed] = useState<string[]>([]), [at, setAt] = useState(''), it = health.find((h) => h.name === at), bad = health.filter((h) => h.s !== 'ok' && !fixed.includes(h.name)).length
  return (
    <Page title={bad ? `${bad} loose ends.` : 'Solid.'} scene={['trace', { marks: health.map((h) => (h.s === 'ok' || fixed.includes(h.name) ? 0.4 : 0.95)), busy: true }]} tabs={<SubTabs at="health" />} lead="Tried, not assumed. Each check ran the real thing."
      tools={<Btn icon="retry" onClick={() => { bed.ring(2); toast('Checked again. Same answer.') }}>Check again</Btn>}>
      <div className="rows">{health.map((h) => { const ok = h.s === 'ok' || fixed.includes(h.name); return <div className="row" key={h.name}><Status k={ok ? 'ok' : h.s}><span className="vh">{ok ? 'Fine' : 'Needs attention'}</span></Status><span><b>{h.name}</b><small>Expected: {h.want}</small><small>Found: {ok && h.fix ? 'What was expected' : h.got}</small></span>{h.fix && !ok ? <Btn small icon="tool" onClick={() => setAt(h.name)}>Repair</Btn> : <span />}</div> })}</div>
      <Dialog open={!!it} close={() => setAt('')} title={`Repair ${at}`} foot={<><Btn onClick={() => setAt('')}>Leave it</Btn><Btn kind="main" autoFocus onClick={() => { setFixed([...fixed, at]); setAt(''); sound.done(); bed.ring(2); toast('Repaired and checked again.', { undo: () => setFixed(fixed) }) }}>Repair</Btn></>}>
        {at === 'Gradle' ? <><p>One line changes in a settings file. A copy is kept.</p><pre className="box mono" style={{ margin: 0 }}><span className="s-bad">− org.gradle.java.home=C:\Java\jdk-17</span>{'\n'}<span className="s-ok">+ org.gradle.java.home=C:\Program Files\Java\jdk-21</span></pre></> : <><p>The variable points to a folder that isn’t there. Iterum would remove the variable.</p><pre className="box mono" style={{ margin: 0 }}><span className="s-bad">− ANDROID_HOME=C:\Android\Sdk</span></pre></>}
      </Dialog>
    </Page>
  )
}

const grades = { Owned: 'ok', Likely: 'warn', Uncertain: 'bad' } as const
function Undo() {
  const [on, setOn] = useState(leftovers.filter((l) => l.on).map((l) => l.path)), [sure, setSure] = useState(false), [done, setDone] = useState(false)
  const risky = leftovers.some((l) => on.includes(l.path) && l.grade === 'Uncertain')
  return (
    <Page title={done ? 'Put aside.' : 'Three things stayed behind.'} scene={['trace', { marks: done ? [0.3, 0.3, 0.3] : [0.5, 0.75, 1], back: true }]} tabs={<SubTabs at="undo" />} lead={done ? 'They’re in quarantine for 30 days. Nothing was deleted.' : 'Docker Desktop was uninstalled, but its uninstaller left these. A close name isn’t proof, so Iterum says how sure it is.'}
      foot={done ? <Btn {...link('activity/quarantine')}>Open quarantine</Btn> : <><Btn kind="main" icon="bin" off={!on.length && 'Tick at least one folder'} onClick={() => (risky ? setSure(true) : (setDone(true), sound.done()))}>{`Move ${on.length} to quarantine`}</Btn><Btn kind="quiet" onClick={() => toast('Left where they are. They stay in the report.')}>Keep all</Btn></>}>
      {!done && <div className="rows">{leftovers.map((l) => <div className={`row ${on.includes(l.path) ? '' : 'gone'}`} key={l.path} style={{ alignItems: 'start' }}><Check hide label={l.path} on={on.includes(l.path)} set={(v) => setOn(v ? [...on, l.path] : on.filter((x) => x !== l.path))} /><span><Path>{l.path}</Path><small>{l.why}</small></span><span className="end" style={{ flexDirection: 'column', alignItems: 'flex-end', gap: 4 }}><Status k={grades[l.grade as keyof typeof grades]}>{l.grade}</Status><span className="num note">{l.size}</span></span></div>)}</div>}
      <Fold title="Already put back"><p>The app was uninstalled, 2 PATH entries were removed, and the WSL feature stays on because Ubuntu uses it.</p></Fold>
      <Dialog open={sure} close={() => setSure(false)} title="This may belong to something else" foot={<><Btn autoFocus onClick={() => setSure(false)}>Go back</Btn><Btn kind="bad" onClick={() => { setSure(false); setDone(true) }}>Move it anyway</Btn></>}><p><code>C:\ProgramData\SharedNet</code> showed up at the same time as Docker, but nothing proves it’s Docker’s. If something stops working, bring it back from quarantine.</p></Dialog>
    </Page>
  )
}

function Quarantine() {
  const [list, setList] = useState(quarantine)
  return (
    <Page title={list.length ? 'Not gone yet.' : 'Nothing in here.'} scene={['picture', { art: binArt, bob: true }]} tabs={<SubTabs at="quarantine" />} lead={list.length ? 'Things wait here for 30 days, in case you were wrong. Or we were.' : 'When you remove something, it waits here for 30 days first.'}>
      <div className="rows">{list.map((q) => <div className="row" key={q.name}><span className="tile"><Icon n="folder" /></span><span><b>{q.name}</b><small><code>{q.from}</code>, {q.size}</small><Meter v={q.left / 30} n={30} label={`${q.left} of 30 days left`} /><small>{q.left} days left</small></span><Btn small icon="undo" onClick={() => { const was = list; setList(list.filter((x) => x !== q)); toast(`Put back in ${q.from}.`, { undo: () => setList(was) }) }}>Put it back</Btn></div>)}</div>
      <p className="note">Quarantine is on C:. It would be erased with C:, and that’s usually fine.</p>
    </Page>
  )
}
const binArt = ['...###...', '.#######.', '.........', '.#######.', '.#o#o#o#.', '.#o#o#o#.', '.#o#o#o#.', '.#o#o#o#.', '..#####..']

export function ActivityPages({ at }: { at?: string }) { return at === 'health' ? <Health /> : at === 'undo' ? <Undo /> : at === 'quarantine' ? <Quarantine /> : <Runs /> }
