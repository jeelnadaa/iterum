import { useEffect, useRef, useState } from 'react'
import { bed } from './bed/bed'
import { entries, found, locations, restoreWords, volumes } from './data'
import { ActivityPages } from './screens/activity'
import { BackupPages } from './screens/backups'
import { HomePages } from './screens/home'
import { PcPages } from './screens/pc'
import { PlacesPages } from './screens/places'
import { RestorePages } from './screens/restore'
import { SettingsPages } from './screens/settings'
import { VaultPages } from './screens/vault'
import { Welcome } from './screens/welcome'
import { dropToast, get, go, link, openDialog, set, setSound, setTheme, toast, use, setLook } from './store'
import { Btn, Dialog, Status, Tips, Title } from './ui/kit'
import { Icon, type IconName } from './ui/icons'
import { sound } from './bed/sound'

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
  const path = use((s) => s.path), open = use((s) => s.tasks.filter((t) => t.state === 'open').length), up = use((s) => s.update)
  const here = path.split('/')[0]
  return (
    <nav className="rail" aria-label="Main">
      <ul>{nav.map((n) => (
        <li key={n.v}><button type="button" className="key" data-well data-tip={n.tip} aria-description={n.tip} aria-current={here === n.v ? 'page' : undefined}
          onPointerEnter={() => sound.hover()} onClick={(e) => { sound.press(); go(n.v, e) }}>
          <Icon n={n.icon} size={20} /><span className="press" data-t={n.t}><span>{n.t}</span></span>
          {n.v === 'home' && open > 0 && <span className="count" aria-label={`${open} tasks`}>{open}</span>}
        </button></li>))}
      </ul>
      {up === 'ready' || up === 'waiting' ? (
        <button type="button" className="key" data-well onClick={() => { sound.press(); openDialog('update') }} data-tip="Iterum 0.7.0 is downloaded and its signature is checked"><Icon n="update" size={18} /><span className="press" data-t="0.7.0 is ready"><span>0.7.0 is ready</span></span></button>
      ) : <button type="button" className="key" data-well onClick={(e) => go('settings/updates', e)} data-tip="Version and update settings"><Icon n="check" size={16} /><span>{up === 'done' ? 'Now 0.7.0' : 'Up to date'}</span></button>}
    </nav>
  )
}

const previews: [string, IconName, () => void][] = [
  ['Full or Minimal look', 'star', () => void setLook(get().drawn === 'full' ? 'minimal' : 'full')],
  ['3D too slow for this PC', 'clock', () => { void setLook('auto').then(() => bed.slow()) }],
  ['First run', 'hand', () => go('welcome')],
  ['Never backed up', 'backups', () => { set({ empty: true }); go('home'); go('backups') }],
  ['Backup running', 'play', () => go('backups/new/run')],
  ['Restore with failures', 'bang', () => go('restore/results')],
  ['Something can’t be removed', 'cross', () => openDialog('message')],
  ['Update ready', 'update', () => { set({ update: 'ready' }); openDialog('update') }],
  ['Update that didn’t verify', 'shield', () => openDialog('badupdate')],
  ['Offline', 'wifi', () => { set({ offline: !get().offline }); toast(get().offline ? 'You’re offline. Everything local still works.' : 'Back online.') }],
  ['Reset this prototype', 'retry', () => { location.hash = ''; location.reload() }],
]

function Bar() {
  const theme = use((s) => s.theme), snd = use((s) => s.sound), offline = use((s) => s.offline)
  return (
    <header className="bar">
      <button type="button" className="key logo" data-well onClick={(e) => go('home', e)} aria-label="Iterum, go to Home"><span className="dot">i</span>terum</button>
      <button type="button" className="key find" data-well onClick={() => openDialog('find')} data-tip="Find any app, file, folder or page"><Icon n="search" size={15} />Where is it?<kbd>Ctrl K</kbd></button>
      <span className="gap" />
      {offline && <span className="key" data-well><Icon n="wifi" size={14} />Offline</span>}
      <button type="button" className="key" data-well popoverTarget="preview" data-tip="Not part of the app. Jumps to states that are hard to reach."><Icon n="star" size={14} />Preview</button>
      <button type="button" className="key" data-well onClick={() => setSound(!snd)} aria-pressed={snd} aria-label="Sound" data-tip={snd ? 'Turn sound off' : 'Turn sound on'}><Icon n={snd ? 'sound' : 'mute'} size={16} /></button>
      <button type="button" className="key" data-well onClick={(e) => { sound.press(); setTheme(theme === 'day' ? 'night' : 'day', e) }} aria-label={theme === 'day' ? 'Switch to night' : 'Switch to day'} data-tip={theme === 'day' ? 'Night. You carry the lamp.' : 'Day'}><Icon n={theme === 'day' ? 'moon' : 'sun'} size={16} /></button>
      <div className="pop" id="preview" popover="auto"><p className="note">Not part of the app. The data is invented and nothing is backed up.</p>
        {previews.map(([t, i, f]) => <button key={t} type="button" onClick={() => { document.getElementById('preview')?.hidePopover(); f() }}><Icon n={i} size={16} />{t}</button>)}</div>
    </header>
  )
}

interface Hit { id: string; icon: IconName; name: string; sub: string; mark?: ['ok' | 'warn' | 'wait' | 'off' | 'bad', string]; run: () => void }
const all: Hit[] = [
  ...found.map((f): Hit => ({ id: f.id, icon: f.icon, name: f.name, sub: f.sub, mark: f.on ? (f.restore === 'auto' ? ['ok', 'In the backup'] : [restoreWords[f.restore][1], restoreWords[f.restore][0]]) : f.group === 'unsure' ? ['warn', 'Not reviewed'] : ['off', 'Skipped by you, 7 Dec'], run: () => go('pc/found') })),
  { id: 'passes', icon: 'globe', name: 'Edge login sessions', sub: 'Signed-in websites', mark: ['bad', 'Can’t be saved: locked to this PC'], run: () => go('backups/new/limits') },
  ...locations.map((l): Hit => ({ id: l.id, icon: 'places', name: l.name, sub: l.was, mark: l.sure === 'ok' ? ['ok', 'Goes to ' + l.now] : ['warn', 'Needs a decision'], run: () => go('places/locations') })),
  ...volumes.map((v): Hit => ({ id: 'vol' + v.id, icon: 'disk', name: `${v.letter} ${v.name}`, sub: v.kind, run: () => go('pc/drives') })),
  ...nav.map((n): Hit => ({ id: 'nav' + n.v, icon: n.icon, name: n.t, sub: n.tip, run: () => go(n.v) })),
  { id: 'a1', icon: 'hand', name: 'Is it safe to wipe?', sub: 'Shows what you would lose', run: () => go('home/wipe') },
  { id: 'a2', icon: 'backups', name: 'Back up now', sub: 'To BACKUP-2', run: () => go('backups/new/run') },
  { id: 'a4', icon: 'star', name: 'Full or Minimal look', sub: 'Settings, Look and feel. Minimal suits slower PCs', run: () => go('settings/look') },
  { id: 'a3', icon: 'update', name: 'Check for updates', sub: 'Settings, Updates', run: () => go('settings/updates') },
]

function Find({ open }: { open: boolean }) {
  const [q, setQ] = useState(''), [at, setAt] = useState(0)
  const r = useRef<HTMLDialogElement>(null), locked = !use((s) => s.unlocked)
  useEffect(() => { const d = r.current!; if (open && !d.open) { setQ(''); setAt(0); d.showModal() } if (!open && d.open) d.close() }, [open])
  const t = q.trim().toLowerCase()
  const secret = t && entries.some((e) => (e.name + (e.user ?? '')).toLowerCase().includes(t))
  const hits = (t ? all.filter((h) => (h.name + ' ' + h.sub).toLowerCase().includes(t)) : all.filter((h) => /^(a\d|raw|thesis|zz)/.test(h.id))).slice(0, 9)
  const pick = (h?: Hit) => { if (!h) return; r.current?.close(); sound.press(); h.run() }
  return (
    <dialog ref={r} className="palette" aria-label="Where is it?" onClose={() => openDialog(null)} {...{ closedby: 'any' }}>
      <div className="find-box"><Icon n="search" size={24} />
        <input autoFocus value={q} placeholder="Where is it?" aria-label="App, file, folder or page" role="combobox" aria-expanded="true" aria-controls="hits" aria-activedescendant={hits[at] ? 'hit' + at : undefined}
          onChange={(e) => { setQ(e.target.value); setAt(0) }} onKeyDown={(e) => {
            if (e.key === 'ArrowDown') { e.preventDefault(); setAt((at + 1) % Math.max(1, hits.length)) }
            if (e.key === 'ArrowUp') { e.preventDefault(); setAt((at - 1 + hits.length) % Math.max(1, hits.length)) }
            if (e.key === 'Enter') pick(hits[at])
          }} /><kbd>Esc</kbd></div>
      <ul id="hits" role="listbox" aria-label="Results">
        {hits.map((h, i) => <li key={h.id} id={'hit' + i} role="option" aria-selected={i === at} onPointerMove={() => i !== at && setAt(i)} onClick={() => pick(h)}><span className="tile"><Icon n={h.icon} /></span><span><b>{h.name}</b><small>{h.sub}</small></span>{h.mark && <Status k={h.mark[0]}>{h.mark[1]}</Status>}</li>)}
        {!hits.length && <li role="option" aria-selected="false" aria-disabled="true"><span className="tile"><Icon n="help" /></span><span><b>Never seen “{q}”</b><small>It isn’t in any scan or backup. Try another drive, or the old PC.</small></span></li>}
      </ul>
      {secret && <p className="note" style={{ padding: '0 24px 18px' }}>{locked ? 'The vault may have more. It’s locked, so it isn’t searched.' : <button className="link" onClick={() => { r.current?.close(); go('vault') }}>There’s a match in the vault</button>}</p>}
    </dialog>
  )
}

function Updates({ which }: { which: string | null }) {
  const state = use((s) => s.update), running = use((s) => s.path === 'backups/new/run')
  const install = () => {
    if (running) { set({ update: 'waiting' }); openDialog(null); toast('The backup goes first. I’ll update when it’s finished.'); return }
    set({ update: 'installing' })
    setTimeout(() => { set({ update: 'done' }); openDialog(null); bed.ring(3); sound.done(); toast('This is 0.7.0. Everything is where you left it.') }, 2600)
  }
  return (<>
    <Dialog open={which === 'update'} close={() => openDialog(null)} title="Iterum 0.7.0 is ready" foot={state === 'installing' ? undefined : <>
      <Btn kind="quiet" onClick={() => { set({ update: 'none' }); openDialog(null); toast('Skipped 0.7.0. The next version will be offered as usual.', { undo: () => set({ update: 'ready' }) }) }}>Skip this version</Btn>
      <Btn onClick={() => { openDialog(null); toast('It installs when you close Iterum.') }}>When I close Iterum</Btn>
      <Btn kind="main" icon="update" onClick={install} autoFocus>Restart and update</Btn></>}>
      {state === 'installing' ? <div className="line spin" role="status"><Icon n="retry" size={24} /><b>Installing. Iterum closes for a moment and opens again right here.</b></div> : <>
        <ul className="ticks"><li><Icon n="plus" size={12} />Compare two backups side by side.</li><li><Icon n="plus" size={12} />Scans of large project folders finish sooner.</li><li><Icon n="tool" size={12} />Fixed: a paused backup could forget its place after sleep.</li></ul>
        <div className="line"><Status k="ok">Signature checked</Status><Status k="ok">From GitHub Releases</Status><span className="note">38 MB, already downloaded</span></div>
        <p className="note">Windows may ask you to approve the installation. Backups are never changed by an update, and 0.6.0 is kept until the new version has started.</p></>}
    </Dialog>
    <Dialog open={which === 'badupdate'} close={() => openDialog(null)} title="That update wasn’t ours" foot={<><Btn onClick={() => openDialog(null)}>Keep 0.6.0</Btn><Btn kind="main" icon="retry" onClick={() => { openDialog(null); toast('Downloading it again.') }}>Download again</Btn></>}>
      <p>The downloaded file didn’t match the project’s signature, so it was deleted and never opened. You’re still on 0.6.0 and nothing changed.</p>
      <p className="note">This is usually a broken download. If it happens twice, something may be changing your downloads. <code>UPDATE_UNVERIFIED</code></p>
    </Dialog>
    <Dialog open={which === 'message'} close={() => openDialog(null)} title="Python 3.11 couldn’t be removed automatically" foot={<>
      <Btn kind="quiet" onClick={() => { openDialog(null); go('activity/undo') }}>Show me the steps</Btn><Btn icon="retry" onClick={() => { openDialog(null); toast('Repairing Python 3.11, then trying again.') }}>Repair and retry</Btn><Btn kind="main" icon="folder" onClick={() => { openDialog(null); go('activity/undo') }}>Review folders</Btn></>}>
      <p>Its uninstaller is missing from <code>E:\Languages\Python311</code>. Your projects are not affected.</p>
      <p>You can let Iterum move the remaining 2 folders to quarantine, repair Python and try again, or remove it yourself.</p>
    </Dialog>
  </>)
}

function Toasts() {
  const list = use((s) => s.toasts), r = useRef<HTMLDivElement>(null)
  useEffect(() => { const d = r.current!; if (list.length) { if (d.matches(':popover-open')) d.hidePopover(); d.showPopover() } else if (d.matches(':popover-open')) d.hidePopover() }, [list])
  return <div ref={r} className="toasts" popover="manual" role="status">{list.map((t) => <div className="toast" key={t.id}>{t.bad && <Icon n="bang" size={16} />}<span>{t.text}</span>{t.undo && <button className="link" onClick={() => { t.undo!(); dropToast(t.id) }}>Undo</button>}<button className="mini" aria-label="Dismiss" onClick={() => dropToast(t.id)}><Icon n="cross" size={11} /></button></div>)}</div>
}

function Lost() { return <div className="page"><section className="panel" data-well><div className="scroll"><Title>Nothing lives here.</Title><p className="lead">That page doesn’t exist.</p><Btn kind="main" {...link('home')}>Go Home</Btn></div></section></div> }

export function App() {
  const path = use((s) => s.path), dialog = use((s) => s.dialog)
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openDialog('find') }
      if (e.altKey && /^[1-8]$/.test(e.key) && !get().path.startsWith('welcome')) { e.preventDefault(); go(nav[+e.key - 1].v) }
    }
    addEventListener('keydown', key)
    return () => removeEventListener('keydown', key)
  }, [])
  const [a, b, c] = path.split('/')
  const screens: Record<string, React.ReactNode> = {
    home: <HomePages at={b} />, backups: <BackupPages at={b} step={c} />, restore: <RestorePages at={b} />, pc: <PcPages at={b} />,
    vault: <VaultPages at={b} />, places: <PlacesPages at={b} />, activity: <ActivityPages at={b} />, settings: <SettingsPages at={b} />,
  }
  return (<>
    {a === 'welcome' ? <Welcome step={b} /> : <div className="app"><Bar /><Rail /><main key={path.startsWith('backups/new') || path.startsWith('restore/wizard') ? path : a + (b ?? '')}>{screens[a] ?? <Lost />}</main></div>}
    <Find open={dialog === 'find'} /><Updates which={dialog} /><Toasts /><Tips on={use((s) => s.tips)} />
  </>)
}
