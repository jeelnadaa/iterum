import { Component, useEffect, useRef, useState } from 'react'
import { sound } from '@/bed/sound'
import { Btn, Dialog, Fold, Page, Status, Tips, Title, type Mark } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, shell } from './api'
import { help } from './help'
import { Ask, Oops, OpenPlace, Unlock, live, part } from './parts'
import { ActivityPages } from './screens/activity'
import { BackupPages } from './screens/backups'
import { NewBackup } from './screens/create'
import { HomePages } from './screens/home'
import { PcPages } from './screens/pc'
import { PlacesPages } from './screens/places'
import { RestorePages } from './screens/restore'
import { SettingsPages } from './screens/settings'
import { VaultPages } from './screens/vault'
import { Welcome } from './screens/welcome'
import { act, doing, dropToast, get, go, link, openDialog, opened, set, setSound, setTheme, use, useAsk } from './store'
import type { Fault, Place, UpdateState } from './types'
import { base, many, num, size } from './words'

const nav: { v: string; t: string; icon: IconName; tip: string }[] = [
  { v: 'home', t: 'Home', icon: 'home', tip: 'What needs you, and whether it’s safe to wipe' },
  { v: 'backups', t: 'Backups', icon: 'backups', tip: 'Make one, look inside, compare two' },
  { v: 'restore', t: 'Restore', icon: 'restore', tip: 'Bring everything back, on this PC or a new one' },
  { v: 'pc', t: 'My PC', icon: 'pc', tip: 'Everything found on this PC, drives and variables' },
  { v: 'vault', t: 'Notes & Vault', icon: 'vault', tip: 'Passwords, codes, licences and notes' },
  { v: 'places', t: 'Places', icon: 'places', tip: 'Where things go when they come back' },
  { v: 'activity', t: 'Activity', icon: 'activity', tip: 'What Iterum did, and how to undo it' },
  { v: 'settings', t: 'Settings', icon: 'settings', tip: 'Look, storage, security and updates' },
]

function Rail() {
  const path = use((s) => s.path), open = use((s) => s.e.tasks), u = use((s) => s.update), version = use((s) => s.e.version)
  const here = path.split(/[/?]/)[0], shown = u && u.state !== 'none' && u.version
  return (
    <nav className="rail" aria-label="Main">
      <ul>{nav.map((n) => (
        <li key={n.v}><button type="button" className="key" data-well data-tip={n.tip} aria-label={n.v === 'home' && open > 0 ? `${n.t}, ${many(open, 'task')}` : n.t} aria-description={n.tip} aria-current={here === n.v ? 'page' : undefined}
          onPointerEnter={() => sound.hover()} onClick={(e) => { sound.press(); go(n.v, e) }}>
          <Icon n={n.icon} size={20} /><span className="press" data-t={n.t}><span>{n.t}</span></span>
          {n.v === 'home' && open > 0 && <span className="count" aria-hidden="true">{open}</span>}
        </button></li>))}
      </ul>
      {shown ? <button type="button" className="key" data-well aria-label={`Iterum ${u.version}`} onClick={() => { sound.press(); openDialog('update') }} data-tip={u.state === 'ready' ? `Iterum ${u.version} is downloaded and its signature is checked` : `Iterum ${u.version} is out`}><Icon n="update" size={18} /><span className="press" data-t={`${u.version} is ready`}><span>{u.version} {u.state === 'ready' ? 'is ready' : 'is out'}</span></span></button>
        : <button type="button" className="key" data-well aria-label="Version and updates" onClick={(e) => go('settings/updates', e)} data-tip="Version and update settings"><Icon n="check" size={16} /><span>{version}</span></button>}
    </nav>
  )
}

/** Where to look at each kind of work. */
const jobPage: Record<string, string> = { scan: 'backups/new/scan', backup: 'backups/new/run', restore: 'restore/wizard/run', undo: 'activity/undo', usb: 'backups/usb', health: 'activity/health', wipe: 'home/wipe', rescue: 'restore/rescue', verify: 'settings/storage', drill: 'settings/storage', cleanup: 'settings/storage', repair: 'settings/storage', copy: 'settings/storage', archive: 'settings/storage', look: 'restore', out: 'backups/inside' }

function Bar() {
  const theme = use((s) => s.theme), snd = use((s) => s.e.settings.look.sound), offline = use((s) => s.offline), job = use((s) => s.job), path = use((s) => s.path)
  const p = part(job), page = job ? jobPage[job.kind] ?? 'activity' : ''
  return (
    <header className="bar">
      <button type="button" className="key logo" data-well onClick={(e) => go('home', e)} aria-label="Iterum, go to Home"><span className="dot">i</span>terum</button>
      <button type="button" className="key find" data-well onClick={() => openDialog('find')} aria-label="Where is it?" data-tip="Find any app, file, folder or page"><Icon n="search" size={15} /><span>Where is it?</span><kbd>Ctrl K</kbd></button>
      <span className="gap" />
      {live(job) && !path.startsWith(page) && <button type="button" className="key busy spin" data-well onClick={(e) => go(page, e)} data-tip="Show me"><Icon n={job.state === 'paused' ? 'pause' : 'retry'} size={14} /><span>{job.name}{p !== null ? `, ${Math.floor(p * 100)}%` : ''}</span></button>}
      {offline && <span className="key" data-well data-tip="Everything on this PC still works. Downloads wait." tabIndex={0}><Icon n="wifi" size={14} /><span>Offline</span></span>}
      <button type="button" className="key" data-well onClick={() => openDialog('help')} aria-label="Help" data-tip="What words mean, and a short tour (F1)"><Icon n="help" size={16} /></button>
      <button type="button" className="key" data-well onClick={() => setSound(!snd)} aria-pressed={snd} aria-label="Sound" data-tip={snd ? 'Turn sound off' : 'Turn sound on'}><Icon n={snd ? 'sound' : 'mute'} size={16} /></button>
      <button type="button" className="key" data-well onClick={(e) => { sound.press(); setTheme(theme === 'day' ? 'night' : 'day', e) }} aria-label={theme === 'day' ? 'Switch to night' : 'Switch to day'} data-tip={theme === 'day' ? 'Night. You carry the lamp.' : 'Day'}><Icon n={theme === 'day' ? 'moon' : 'sun'} size={16} /></button>
    </header>
  )
}

interface Hit { id: string; icon: IconName; name: string; sub: string; mark?: [Mark, string]; run: () => void }
interface Trace { name: string; state: string; text: string; path: string; time: number | null; place: string; snapshot: string; location: string; rel: string; item: string }
const pages: Hit[] = [
  { id: 'a1', icon: 'hand', name: 'Is it safe to wipe?', sub: 'Shows what you would lose', run: () => go('home/wipe') },
  { id: 'a2', icon: 'backups', name: 'Back up now', sub: 'Saves what changed', run: () => go('backups/new/run') },
  { id: 'a3', icon: 'update', name: 'Check for updates', sub: 'Settings, Updates', run: () => go('settings/updates') },
  { id: 'a4', icon: 'star', name: 'Full or Minimal look', sub: 'Settings, Look and feel. Minimal suits slower PCs', run: () => go('settings/look') },
  { id: 'a5', icon: 'usb', name: 'Make a Reset USB', sub: 'Iterum, the backup and the instructions on one stick', run: () => go('backups/usb') },
  { id: 'a6', icon: 'retry', name: 'Get files off an old Windows drive', sub: 'Restore, Rescue', run: () => go('restore/rescue') },
  { id: 'a7', icon: 'undo', name: 'Undo a restore', sub: 'Activity, Undo', run: () => go('activity/undo') },
  { id: 'a8p', icon: 'hand', name: 'Tell my phone when backups stop', sub: 'Settings, Phone', run: () => go('settings/phone') },
  { id: 'a8v', icon: 'clock', name: 'Earlier versions of a file', sub: 'Backups, One file', run: () => go('backups/versions') },
  { id: 'a8d', icon: 'restore', name: 'Practise a restore', sub: 'Settings, Storage', run: () => go('settings/storage') },
  { id: 'a8k', icon: 'key', name: 'Private keys', sub: 'Notes & Vault, Keys', run: () => go('vault/keys') },
  { id: 'a8', icon: 'key', name: 'Recovery key and people you trust', sub: 'Notes & Vault, For emergencies', run: () => go('vault/emergency') },
  { id: 'a9', icon: 'eye', name: 'Find where an app keeps its settings', sub: 'My PC, Watch mode', run: () => go('pc/watch') },
  ...nav.map((n): Hit => ({ id: 'nav' + n.v, icon: n.icon, name: n.t, sub: n.tip, run: () => go(n.v) })),
]
const traceMark: Record<string, [Mark, string, IconName]> = { here: ['ok', 'On this PC', 'pc'], restored: ['ok', 'Restored', 'restore'], backup: ['ok', 'In a backup', 'backups'], skipped: ['off', 'Skipped by you', 'minus'], impossible: ['bad', 'Can’t be saved', 'cross'] }

function Find({ open }: { open: boolean }) {
  const [q, setQ] = useState(''), [slow, setSlow] = useState(''), [at, setAt] = useState(0), r = useRef<HTMLDialogElement>(null)
  useEffect(() => { const d = r.current!; if (open && !d.open) { setQ(''); setSlow(''); setAt(0); d.showModal() } if (!open && d.open) d.close() }, [open])
  useEffect(() => { const t = setTimeout(() => setSlow(q.trim()), 180); return () => clearTimeout(t) }, [q])
  const a = useAsk<{ found: Trace[]; looked: string[]; closed: string[] }>(open && slow.length > 1 ? 'find' : null, { text: slow })
  const t = q.trim().toLowerCase(), own = t ? pages.filter((h) => (h.name + ' ' + h.sub).toLowerCase().includes(t)) : pages.slice(0, 7)
  const traces = (t.length > 1 ? a.v?.found ?? [] : []).slice(0, 40).map((x, i): Hit => {
    const m = traceMark[x.state] ?? traceMark.here
    return { id: 't' + i, icon: m[2], name: x.name, sub: x.path || x.text, mark: [m[0], m[1]], run: () => {
      if (x.snapshot && x.location) go('backups/inside?' + new URLSearchParams({ place: x.place, snapshot: x.snapshot, location: x.location, path: x.rel.replace(/[\\/]?[^\\/]*$/, '') }))
      else if (x.state === 'here' && x.path) void doing('show', { path: x.path })
      else if (x.snapshot) go('backups/inside?' + new URLSearchParams({ place: x.place, snapshot: x.snapshot }))
      else go('pc/found?q=' + encodeURIComponent(x.name))
    } }
  })
  const hits = [...traces, ...own], pick = (h?: Hit) => { if (!h) return; r.current?.close(); sound.press(); h.run() }
  useEffect(() => { document.getElementById('hit' + at)?.scrollIntoView({ block: 'nearest' }) }, [at])
  return (
    <dialog ref={r} className="palette" aria-label="Where is it?" onClose={() => { if (get().dialog === 'find') openDialog(null) }} {...{ closedby: 'any' }}>
      <div className="find-box"><Icon n="search" size={24} />
        <input autoFocus value={q} placeholder="Where is it?" aria-label="App, file, folder or page" role="combobox" aria-expanded="true" aria-controls="hits" aria-activedescendant={hits[at] ? 'hit' + at : undefined} spellCheck={false}
          onChange={(e) => { setQ(e.target.value); setAt(0) }} onKeyDown={(e) => {
            if (e.key === 'ArrowDown') { e.preventDefault(); setAt((at + 1) % Math.max(1, hits.length)) }
            if (e.key === 'ArrowUp') { e.preventDefault(); setAt((at - 1 + hits.length) % Math.max(1, hits.length)) }
            if (e.key === 'Enter') pick(hits[at])
          }} /><kbd>Esc</kbd></div>
      <ul id="hits" role="listbox" aria-label="Results">
        {hits.map((h, i) => <li key={h.id} id={'hit' + i} role="option" aria-selected={i === at} onPointerMove={() => i !== at && setAt(i)} onClick={() => pick(h)}><span className="tile"><Icon n={h.icon} /></span><span><b>{h.name}</b><small>{h.sub}</small></span>{h.mark && <Status k={h.mark[0]}>{h.mark[1]}</Status>}</li>)}
        {!hits.length && (a.wait || slow !== q.trim() ? <li role="option" aria-selected="false" aria-disabled="true"><span className="tile"><Icon n="clock" /></span><span><b>Looking</b></span></li>
          : <li role="option" aria-selected="false" aria-disabled="true"><span className="tile"><Icon n="help" /></span><span><b>Never seen “{q}”</b><small>It isn’t in {a.v?.looked.length ? a.v.looked.join(', ') : 'any scan or backup'}. Try another drive, another backup or the old PC.</small></span></li>)}
      </ul>
      {!!t && !!a.v?.closed.length && <p className="note" style={{ padding: '0 24px 18px' }}>Not searched, because {a.v.closed.length === 1 ? 'it is' : 'they are'} locked: {a.v.closed.join(', ')}.</p>}
    </dialog>
  )
}

const plain = (l: string) => l.replace(/\*\*|`/g, '')
export const Notes = ({ text }: { text: string }) => <div className="notes">{text.split('\n').filter((l) => l.trim()).map((l, i) => (/^#/.test(l) ? <b key={i}>{l.replace(/^#+\s*/, '')}</b> : /^\s*[-*]\s/.test(l) ? <p key={i} className="line" style={{ flexWrap: 'nowrap', alignItems: 'baseline' }}><Icon n="plus" size={11} /><span>{plain(l.replace(/^\s*[-*]\s/, ''))}</span></p> : <p key={i}>{plain(l)}</p>))}</div>

function Updates({ which }: { which: string | null }) {
  const u = use((s) => s.update), busy = u?.state === 'installing', news = u?.news
  useEffect(() => { if (news && !get().dialog && !get().path.startsWith('welcome')) openDialog('news') }, [news])
  if (!u) return null
  const install = (close: boolean) => void act(() => shell<UpdateState>('update_install', { close }), () => { openDialog(null); return close ? 'It installs when you close Iterum.' : undefined })
  const seen = () => { openDialog(null); void shell('update_seen').then(() => shell<UpdateState>('update_state')).then((update) => set({ update })) }
  return (<>
    <Dialog open={which === 'update'} close={() => openDialog(null)} title={u.state === 'ready' || busy ? `Iterum ${u.version} is ready` : `Iterum ${u.version} is out`} foot={busy ? undefined : <>
      <Btn kind="quiet" onClick={() => { openDialog(null); void act(() => shell('update_skip', { version: u.version }), `Skipped ${u.version}. The next version is offered as usual.`) }}>Skip this version</Btn>
      {u.state === 'ready' && <Btn onClick={() => install(true)}>When I close Iterum</Btn>}
      {u.state === 'ready' ? <Btn kind="main" icon="update" onClick={() => install(false)} autoFocus tip={u.waits || 'Iterum closes, installs it and opens again'}>Restart and update</Btn>
        : <Btn kind="main" icon="update" off={u.state === 'loading' && 'It is being downloaded'} onClick={() => void act(() => shell('update_check', { fetch: true }))}>Download it</Btn>}</>}>
      {busy ? <div className="line spin" role="status"><Icon n="retry" size={24} /><b>Installing. Iterum closes for a moment and opens again.</b></div> : <>
        {u.preview && <Status k="warn">A preview. It is experimental and less tested.</Status>}
        {u.notes ? <Notes text={u.notes} /> : <p>No notes came with this version.</p>}
        {u.state === 'loading' && u.size > 0 && <div className="track" role="progressbar" aria-label="Download" aria-valuenow={Math.round((u.got / u.size) * 100)}><i style={{ transform: `scaleX(${u.got / u.size})` }} /></div>}
        <div className="line">{u.state === 'ready' && <Status k="ok">Signature checked</Status>}<Status k="ok">From GitHub Releases</Status>{u.size > 0 && <span className="note">{size(u.size)}{u.state === 'ready' && ', already downloaded'}</span>}</div>
        {u.waits && <Status k="wait">{u.waits}</Status>}
        <Oops e={u.error} title={u.error?.code === 'UPDATE_UNVERIFIED' ? 'That download wasn’t ours.' : undefined} />
        <p className="note">Windows may ask you to approve the installation. Backups are never changed by an update, and {u.current} is kept until the new version has started.</p></>}
    </Dialog>
    <Dialog open={which === 'news'} close={seen} title={`This is ${news?.to ?? ''} now.`} foot={<Btn kind="main" onClick={seen} autoFocus>Good</Btn>}>{news?.notes ? <Notes text={news.notes} /> : <p>Everything is where you left it.</p>}</Dialog>
  </>)
}

function Help({ which }: { which: string | null }) {
  const of = which?.startsWith('help:') ? which.slice(5) : null
  return (
    <Dialog open={which === 'help' || !!of} close={() => openDialog(null)} title={of ? help[of]?.[0] ?? 'Help' : 'What does that mean?'} wide={!of}
      foot={of ? <><Btn kind="quiet" onClick={() => openDialog('help')}>All words</Btn><Btn kind="main" onClick={() => openDialog(null)} autoFocus>Got it</Btn></> : <><Btn kind="quiet" onClick={() => void doing('open', { what: 'https://github.com/jeelnadaa/iterum' })}>The project on GitHub</Btn><Btn icon="play" onClick={() => { openDialog(null); go('welcome/tour') }}>Show me the tour</Btn></>}>
      {of ? help[of]?.[1].map((p) => <p key={p}>{p}</p>) : <div>{Object.entries(help).map(([k, [t, p]]) => <Fold key={k} title={t}>{p.map((x) => <p key={x}>{x}</p>)}</Fold>)}</div>}
    </Dialog>
  )
}

function Closing({ open }: { open: boolean }) {
  const job = use((s) => s.job), busy = live(job)
  const then: Record<string, string> = { restore: 'If you close Iterum now, it goes on from the same place next time.', backup: 'If you close Iterum now, there is no new backup. The next one starts where this one stopped.' }
  return (
    <Dialog open={open} close={() => openDialog(null)} title={busy ? 'Something is still running.' : 'You have unsaved text.'} foot={<>
      <Btn kind="quiet" onClick={() => openDialog(null)} autoFocus>Stay here</Btn><Btn kind="bad" onClick={() => void shell('quit', { anyway: true })}>{busy ? 'Stop it and close' : 'Close without saving'}</Btn></>}>
      {busy ? <p><b>{job.name}</b> isn’t finished. {then[job.kind] ?? 'If you close Iterum now, it stops cleanly.'}</p> : <p>If you close Iterum now, the text you typed is gone.</p>}
    </Dialog>
  )
}

/** Files that came from Explorer. */
function Added({ open }: { open: boolean }) {
  const files = use((s) => s.dropped), [err, setErr] = useState<Fault | null>(null)
  useEffect(() => { if (open) setErr(null) }, [open])
  const add = async () => {
    try { for (const path of files) await ask('add_item', { path }) } catch (e) { setErr(e as Fault); return }
    openDialog(null)
    void act(async () => {}, `${many(files.length, 'thing')} will be in the next backup.`)
  }
  return (
    <Dialog open={open} close={() => openDialog(null)} title={files.length === 1 ? `Add “${base(files[0])}”?` : `Add ${files.length} things?`} foot={<><Btn kind="quiet" onClick={() => openDialog(null)}>Cancel</Btn><Btn kind="main" icon="plus" autoFocus onClick={() => void add()}>Add to my backups</Btn></>}>
      <ul className="ticks lots">{files.slice(0, 30).map((f) => <li key={f}><Icon n="file" size={12} /><code>{f}</code></li>)}{files.length > 30 && <li>and {num(files.length - 30)} more</li>}</ul>
      <p className="note">They are part of every backup from now on. You can take them out again in My PC.</p>
      <Oops e={err}>{err?.code === 'NEVER_SEEN' && <Btn small onClick={() => { openDialog(null); go('pc/found') }}>Look at this PC first</Btn>}</Oops>
    </Dialog>
  )
}

/** A backup in one file was double-clicked. */
function OpenFile({ open }: { open: boolean }) {
  const file = use((s) => s.dropped[0]) ?? ''
  useEffect(() => {
    if (!open) return
    openDialog(null)
    void opened({ id: '', name: base(file), at: { kind: 'file', path: file }, open: false } as unknown as Place).then((ok) => { if (ok) go('backups') })
  }, [open, file])
  return null
}

function Toasts() {
  const list = use((s) => s.toasts), r = useRef<HTMLDivElement>(null)
  useEffect(() => { const d = r.current!; if (list.length) { if (d.matches(':popover-open')) d.hidePopover(); d.showPopover() } else if (d.matches(':popover-open')) d.hidePopover() }, [list])
  return <div ref={r} className="toasts" popover="manual" role="status">{list.map((t) => <div className="toast" key={t.id}>{t.bad && <Icon n="bang" size={16} />}<span>{t.text}</span>{t.undo && <button className="link" onClick={() => { t.undo!(); dropToast(t.id) }}>{t.undoText ?? 'Undo'}</button>}<button className="mini" aria-label="Dismiss" onClick={() => dropToast(t.id)}><Icon n="cross" size={11} /></button></div>)}</div>
}

function Lost() { return <div className="page"><section className="panel" data-well><div className="scroll"><Title>Nothing lives here.</Title><p className="lead">That page doesn’t exist.</p><Btn kind="main" {...link('home')}>Go Home</Btn></div></section></div> }

/** One page that breaks must not take the window with it, least of all while something is running. */
class Safe extends Component<{ children: React.ReactNode }, { e: Error | null }> {
  state = { e: null as Error | null }
  static getDerivedStateFromError(e: Error) { return { e } }
  render() {
    const { e } = this.state
    return e ? <Page title="This page broke." scene={['hand', { pose: 'fist', gesture: 'still' }]} lead="That is a mistake in Iterum. Your backups and whatever is running go on." foot={<><Btn kind="main" icon="retry" onClick={() => this.setState({ e: null })}>Try again</Btn><Btn {...link('home')}>Go Home</Btn></>}><p className="note"><code>{e.message}</code></p></Page> : this.props.children
  }
}

export function App() {
  const path = use((s) => s.path), dialog = use((s) => s.dialog), tips = use((s) => s.e.settings.look.tips)
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const free = !get().path.startsWith('welcome'), k = e.key.toLowerCase()
      if (e.ctrlKey && (k === 'k' || k === 'f') && free) { e.preventDefault(); openDialog('find') }
      if (e.altKey && /^[1-8]$/.test(k) && free) { e.preventDefault(); go(nav[+k - 1].v) }
      if (k === 'f1') { e.preventDefault(); openDialog('help') }
      // It is an app, not a web page.
      if (k === 'f5' || (e.ctrlKey && /^[rpgjfs]$/.test(k))) e.preventDefault()
    }
    const menu = (e: MouseEvent) => { if (!(e.target as Element).closest('input, textarea, code')) e.preventDefault() }
    addEventListener('keydown', key); addEventListener('contextmenu', menu)
    return () => { removeEventListener('keydown', key); removeEventListener('contextmenu', menu) }
  }, [])
  const page = path.split('?')[0], [a, b, c] = page.split('/')
  const screens: Record<string, React.ReactNode> = {
    home: <HomePages at={b} />, backups: b === 'new' ? <NewBackup step={c} /> : <BackupPages at={b} />, restore: <RestorePages at={b} step={c} />, pc: <PcPages at={b} />,
    vault: <VaultPages at={b} />, places: <PlacesPages at={b} />, activity: <ActivityPages at={b} />, settings: <SettingsPages at={b} />,
  }
  return (<>
    {a === 'welcome' ? <Welcome step={b} /> : <div className="app"><Bar /><Rail /><main key={page.startsWith('backups/new') || page.startsWith('restore/wizard') ? page : a + (b ?? '')}><Safe key={page}>{screens[a] ?? <Lost />}</Safe></main></div>}
    <Find open={dialog === 'find'} /><Updates which={dialog} /><Help which={dialog} /><Closing open={dialog === 'closing'} /><Added open={dialog === 'added'} /><OpenFile open={dialog === 'openfile'} />
    <OpenPlace /><Unlock /><Ask /><Toasts /><Tips on={tips} />
  </>)
}
