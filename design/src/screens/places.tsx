import { useState } from 'react'
import { locations, policy, type Pol } from '../data'
import { go, toast } from '../store'
import { Btn, Check, Fold, Page, Path, Plate, Seg, Select, Status, Tabs } from '../ui/kit'
import { Icon } from '../ui/icons'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Places" value={at} set={(v) => go('places/' + v)} tabs={[{ v: 'locations', t: 'Where things go' }, { v: 'templates', t: 'Templates' }, { v: 'share', t: 'Share my setup' }]} />

export function PolicyTree({ rows }: { rows: Pol[] }) {
  const [list, setList] = useState(rows)
  return (
    <div className="rows">{list.map((p, i) => (
      <div className="row pol" key={p.name} style={{ ['--d' as string]: p.depth }}>
        <span className="tile"><Icon n={p.depth === 0 ? 'folder' : p.depth === 1 ? 'tool' : 'link'} /></span>
        <span><b>{p.name}</b><small>{p.mode === 'Ask' ? 'Asked during the restore' : <code>{p.path}</code>}</small></span>
        <Seg label={`Place for ${p.name}`} value={p.mode} options={p.depth ? [['Inherits', 'Inherits'], ['Override', 'Its own'], ['Ask', 'Ask']] : [['Override', 'Set here'], ['Ask', 'Ask']]}
          set={(m) => { setList(list.map((x, k) => (k === i ? { ...x, mode: m, path: m === 'Inherits' ? `${list.slice(0, i).reverse().find((q) => q.depth < p.depth)!.path}\\${p.name}` : rows[i].path } : x))) }} />
      </div>))}</div>
  )
}

function Locations() {
  const [list, setList] = useState(locations), [on, setOn] = useState('l1'), it = list.find((l) => l.id === on)!, open = list.filter((l) => l.sure === 'warn').length
  const choose = (id: string, now: string) => { setList(list.map((l) => (l.id === id ? { ...l, now, sure: 'ok', how: 'Chosen by you', to: now.slice(0, 2) } : l))); toast(`The game library goes to ${now}.`, { undo: () => setList(list) }) }
  return (
    <Page title={open ? 'One thing is unclear.' : 'Everything has a place.'} scene={['route', { from: it.from, to: it.to }]} tabs={<SubTabs at="locations" />} lead="Drive letters change after a reset. These are matched by what they are, not only by their letter."
      side={<Plate label="Selected place"><p className="big">{it.name}</p><p className="note"><Path>{it.was}</Path></p><p className="note">{it.now ? <Path>{it.now}</Path> : 'Not decided'}</p></Plate>}>
      <div className="rows">{list.map((l) => (
        <div className={`row ${l.id === on ? 'sel' : ''}`} key={l.id} onPointerEnter={() => setOn(l.id)} onFocus={() => setOn(l.id)}>
          <span className={`tile ${l.id === on ? 'hot' : ''}`}><Icon n={l.sure === 'warn' ? 'help' : 'folder'} /></span>
          <span><b>{l.name}</b><small><code>{l.was}</code> <Icon n="arrow" size={11} /> {l.now ? <code>{l.now}</code> : <b>undecided</b>}</small><small>{l.how}</small></span>
          {l.sure === 'warn' ? <span className="end"><Btn small onClick={() => choose(l.id, 'D:\\Games')} tip="23 games are in here">D:\Games</Btn><Btn small onClick={() => choose(l.id, 'G:\\Games')} tip="This folder is empty">G:\Games</Btn></span> : <Status k="ok">Known</Status>}
        </div>))}</div>
      <Fold title="Protected: nothing can be placed over these"><p><code>C:\Windows</code>, <code>C:\Program Files\WindowsApps</code>, the backup drive F:, and any folder that already has something else in it.</p></Fold>
    </Page>
  )
}

const temps: [string, string][] = [['Developer PC', 'Everything for code lives on D:'], ['Laptop', 'One drive, everything on C:'], ['Virtual machine', 'Small and disposable']]
function Templates() {
  const [at, setAt] = useState('Developer PC')
  return (
    <Page title="Decide once." scene={['route', { from: 'Dev', to: at === 'Laptop' ? 'C:' : at === 'Virtual machine' ? 'VM' : 'D:' }]} tabs={<SubTabs at="templates" />} lead="Give programming a place, and everything under it follows. Anything can have its own."
      foot={<><Btn kind="main" onClick={() => toast(`“${at}” is saved.`)}>Save template</Btn><Btn kind="quiet" icon="open" onClick={() => toast('Drives are exported as roles such as DEV_DRIVE, not as letters.')}>Export</Btn></>}>
      <div className="line"><Select label="Template" value={at} set={setAt} options={temps.map((t) => t[0])} /><span className="note">{temps.find((t) => t[0] === at)![1]}</span></div>
      <PolicyTree rows={policy} key={at} />
    </Page>
  )
}

const secs = ['Apps and versions', 'Settings', 'Places', 'Fonts', 'PATH'] as const
function Share() {
  const [on, setOn] = useState<string[]>(['Apps and versions', 'Places', 'PATH']), [as, setAs] = useState('One file')
  const lines: [string, string, boolean?][] = [['Apps and versions', 'Visual Studio Code 1.108.2  (WinGet)'], ['Apps and versions', 'Rust stable  (rustup)'], ['Apps and versions', 'Python 3.12.8, 3.10.11'], ['Settings', 'editor.fontFamily = Reddit Mono'], ['Settings', 'git user.name = <removed>', true], ['Places', 'Projects  ->  DEV_DRIVE\\Projects'], ['Places', 'Documents  ->  <your profile>\\Documents', true], ['Fonts', '12 font names. The files aren’t included.'], ['PATH', '<your profile>\\.local\\bin', true], ['PATH', 'SHOP_API_TOKEN  <left out: looks like a secret>', true]]
  const show = lines.filter((l) => on.includes(l[0]))
  return (
    <Page title="Hand it to a friend." scene={['hand', { pose: 'open', gesture: 'wave' }]} tabs={<SubTabs at="share" />} lead="How your PC is set up, without anything that says whose it is."
      foot={<><Btn kind="main" icon="open" off={!on.length && 'Tick at least one part'} onClick={() => toast('A file window would open here. Nothing is uploaded anywhere.')}>Export</Btn><Select hide label="Format" value={as} set={setAs} options={['One file', 'A folder for dotfiles']} /></>}>
      <div className="line">{secs.map((s) => <Check key={s} label={s} on={on.includes(s)} set={(v) => setOn(v ? [...on, s] : on.filter((x) => x !== s))} />)}</div>
      <div className="box mono preview" tabIndex={0} role="region" aria-label="Exactly what will be in the file">{show.map(([, t, cut]) => <p key={t}>{cut ? <mark>{t}</mark> : t}</p>)}{!show.length && <p>An empty file. Very private.</p>}</div>
      <p className="note"><mark>Marked lines</mark> had something personal in them. It was replaced or left out. {show.filter((s) => s[2]).length} in this file.</p>
    </Page>
  )
}

export function PlacesPages({ at }: { at?: string }) { return at === 'templates' ? <Templates /> : at === 'share' ? <Share /> : <Locations /> }
