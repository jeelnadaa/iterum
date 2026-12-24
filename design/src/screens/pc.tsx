import { useState } from 'react'
import { env, pathEntries, volumes } from '../data'
import { go, link, toast } from '../store'
import { Btn, Dialog, Fold, Num, Page, Path, Plate, Status, Tabs } from '../ui/kit'
import { Icon } from '../ui/icons'
import { cityOf, DriveList } from './backups'
import { Review, useReview } from './review'

const SubTabs = ({ at }: { at: string }) => <Tabs label="My PC" value={at} set={(v) => go('pc/' + v)} tabs={[{ v: 'found', t: 'Found' }, { v: 'drives', t: 'Drives' }, { v: 'env', t: 'PATH and variables' }]} />
const pcArt = ['#########', '#.......#', '#.o.....#', '#..o....#', '#.o.oo..#', '#.......#', '#########', '...###...', '.#######.']

function Found() {
  const r = useReview()
  return (
    <Page title="Everything in here." scene={['picture', { art: pcArt, bob: true }]} tabs={<SubTabs at="found" />} lead="From the scan on 21 December. New things since then: 3."
      tools={<Btn icon="search" {...link('backups/new/scan')}>Scan again</Btn>} side={<Plate label="Total"><p className="big"><Num to={r.total} dp={1} /> GB</p><p className="note">ticked for the next backup</p></Plate>}>
      <Review r={r} compact />
    </Page>
  )
}

function Drives() {
  const [vols, setVols] = useState(volumes), [pick, setPick] = useState('')
  return (
    <Page title="Three disks." scene={cityOf(vols, pick)} tabs={<SubTabs at="drives" />} lead="Each block is a drive letter. The higher it goes, the fuller the drive. The coloured ones go when you reset.">
      <DriveList vols={vols} setVols={setVols} onPick={setPick} />
      <Fold title="Not looked at"><p>Two hidden partitions and a network drive, <code>\\nas\media</code>. It’s on another machine, so a reset won’t touch it.</p></Fold>
    </Page>
  )
}

function Env() {
  const [paths, setPaths] = useState(pathEntries), [fix, setFix] = useState(false), bad = paths.filter((p) => p.s === 'bad').length
  const move = (i: number, d: number) => { const n = [...paths], [x] = n.splice(i, 1); n.splice(i + d, 0, x); setPaths(n) }
  const clean = () => { const was = paths; setPaths(paths.filter((p) => p.s !== 'bad')); setFix(false); toast('PATH has 1 entry less. The old one is saved.', { undo: () => setPaths(was) }) }
  return (
    <Page title="Who runs first?" scene={['trace', { marks: paths.map((p) => ({ ok: 0.55, warn: 0.8, bad: 1, wait: 0.4, off: 0.2 })[p.s]) }]} tabs={<SubTabs at="env" />} lead="Windows walks down this list and takes the first match. Order matters."
      foot={bad ? <><Btn kind="main" onClick={() => setFix(true)}>Clean up {String(bad)} entry</Btn><span className="note">You see the change first.</span></> : undefined}>
      <div><p className="group">PATH, for your account</p><ol className="rows">{paths.map((p, i) => <li className="row" key={p.p}><span className="num note" style={{ minWidth: 20 }}>{i + 1}</span><span><Path>{p.p}</Path><small>{p.own}{p.note && `. ${p.note}`}</small></span><span className="end"><Status k={p.s}>{{ ok: 'Fine', warn: 'Competes', bad: 'Missing' }[p.s as 'ok']}</Status>
        <button className="mini" type="button" disabled={i === 0} aria-label={`Move ${p.p} up`} onClick={() => move(i, -1)}><Icon n="down" className="flip" size={13} /></button><button className="mini" type="button" disabled={i === paths.length - 1} aria-label={`Move ${p.p} down`} onClick={() => move(i, 1)}><Icon n="down" size={13} /></button></span></li>)}</ol></div>
      <div><p className="group">Variables</p><div className="rows">{env.map((v) => <div className="row" key={v.k}><Status k={v.s}><span className="vh">{v.s}</span></Status><span><b className="mono">{v.k}</b><small className="mono">{v.v}</small><small>{v.own === 'Nothing' ? 'No app claims it' : `Belongs to ${v.own}`}. {v.note}</small></span>{v.k === 'SHOP_API_TOKEN' ? <Btn small icon="vault" {...link('vault')}>Move to the vault</Btn> : v.s === 'warn' ? <Btn small onClick={() => toast('ANDROID_HOME would be removed. You can undo it in Activity.')}>Remove</Btn> : <span />}</div>)}</div></div>
      <Dialog open={fix} close={() => setFix(false)} title="This changes PATH" foot={<><Btn onClick={() => setFix(false)}>Leave it</Btn><Btn kind="main" autoFocus onClick={clean}>Remove 1 entry</Btn></>}>
        <pre className="box mono" style={{ margin: 0 }}>  C:\Python310\{'\n'}<span className="s-bad">− C:\OldTools\bin</span>{'\n'}  %USERPROFILE%\.local\bin</pre><p className="note">The folder doesn’t exist any more, so nothing can be running from it. The current value is saved first.</p></Dialog>
    </Page>
  )
}

export function PcPages({ at }: { at?: string }) { return at === 'drives' ? <Drives /> : at === 'env' ? <Env /> : <Found /> }
