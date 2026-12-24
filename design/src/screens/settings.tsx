import { useState } from 'react'
import { bed } from '../bed/bed'
import { go, openDialog, set, setCalm, setDetailed, setLook, setSound, setTheme, setTips, toast, use } from '../store'
import { Btn, Dialog, Field, Fold, Meter, Page, Pick, Plate, Seg, Select, Status, Switch, Tabs } from '../ui/kit'
import { Icon, type IconName } from '../ui/icons'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Settings" value={at} set={(v) => go('settings/' + v)} tabs={[{ v: 'look', t: 'Look and feel' }, { v: 'updates', t: 'Updates' }, { v: 'storage', t: 'Storage' }, { v: 'security', t: 'Security' }, { v: 'own', t: 'Iterum itself' }]} />

function Look() {
  const theme = use((s) => s.themeChoice), snd = use((s) => s.sound), calm = use((s) => s.calm), det = use((s) => s.detailed), tips = use((s) => s.tips)
  const look = use((s) => s.look), drawn = use((s) => s.drawn), why = use((s) => s.why), min = drawn === 'minimal'
  return (
    <Page title="Suit yourself." scene={['hand', { pose: 'open', gesture: 'tap' }]} tabs={<SubTabs at="look" />}>
      <Pick label="Look" value={look} set={(v) => void setLook(v)} options={[{ v: 'auto', icon: 'pc', t: 'Automatic', d: look !== 'auto' ? 'Iterum picks what suits this PC.' : min ? `Minimal, because ${why}.` : 'Full, because this PC can draw it.' }, { v: 'full', icon: 'hand', t: 'Full', d: 'Pins in 3D that move.' }, { v: 'minimal', icon: 'file', t: 'Minimal', d: 'The same pages, printed flat. For slower PCs.' }]} />
      {look === 'full' && min && <Status k="warn">3D can’t start on this PC, so you see Minimal.</Status>}
      <div className="line" style={{ justifyContent: 'space-between' }}><b>Light</b><Seg label="Light" value={theme} set={(v) => setTheme(v)} options={[['system', 'Same as Windows'], ['day', 'Day'], ['night', 'Night']]} /></div>
      <div>{!min && <Switch label="Less movement" note="Pages change at once and the pins stay put. Follows Windows until you change it." on={calm} set={setCalm} />}<Switch label="Sound" note={min ? 'Buttons click when you press them. Never while a backup runs.' : 'Pins click when they move. Never while a backup runs.'} on={snd} set={setSound} /><Switch label="Detailed view" note="Adds IDs, hashes and exact times." on={det} set={setDetailed} /><Switch label="Show button tips" note="Tips about safety stay on." on={tips} set={setTips} /></div>
      <div className="cols"><Select label="Language" value="English" set={() => {}} options={['English', 'Deutsch', 'Español', 'हिन्दी', '日本語']} /><Select label="Text size" value="Same as Windows" set={() => {}} options={['Same as Windows', '100%', '125%', '150%', '200%']} /></div>
    </Page>
  )
}

function Updates() {
  const up = use((s) => s.update), off = use((s) => s.offline), [how, setHow] = useState<'auto' | 'ask' | 'never'>('auto'), [ch, setCh] = useState<'stable' | 'preview'>('stable'), [met, setMet] = useState(false), [busy, setBusy] = useState(false)
  const ready = up === 'ready' || up === 'waiting', now = up === 'done' ? '0.7' : '0.6'
  const check = () => { setBusy(true); bed.ring(2); setTimeout(() => { setBusy(false); if (off) toast('No internet, so nothing was checked. The last check was today at 09:12.', { bad: true }); else if (up === 'none') { set({ update: 'ready' }); toast('0.7.0 is downloaded and its signature is checked.') } else toast('Nothing newer.') }, 1300) }
  return (
    <Page title={ready ? 'A new one is in.' : up === 'done' ? 'This is the newest.' : 'It keeps itself fresh.'} scene={['word', { text: ready ? '0.7' : now, height: ready ? 1.1 : 0.7 }]} tabs={<SubTabs at="updates" />}
      lead={ready ? 'Iterum 0.7.0 is downloaded. It installs when nothing is running, or when you say so.' : `You have Iterum ${now}.0. It looks for a newer release on GitHub every day.`}
      foot={<>{ready && <Btn kind="main" icon="update" onClick={() => openDialog('update')}>Restart and update</Btn>}<Btn icon="retry" className={busy ? 'spin' : ''} off={busy && 'Looking right now'} onClick={check}>{busy ? 'Looking' : 'Check now'}</Btn><span className="note" role="status">{off ? 'Offline. ' : ''}Last checked today at 09:12</span></>}>
      <Pick label="How to update" value={how} set={setHow} options={[{ v: 'auto', icon: 'update', t: 'Update by itself', d: 'Downloads quietly and installs when Iterum closes. Never during a backup or restore.' }, { v: 'ask', icon: 'hand', t: 'Download, then ask', d: 'You choose the moment.' }, { v: 'never', icon: 'pause', t: 'Only when I check', d: 'You may miss security fixes. No other version is contacted for you.' }]} />
      <div className="line" style={{ justifyContent: 'space-between' }}><b>Which releases</b><Seg label="Which releases" value={ch} set={(v) => { setCh(v); if (v === 'preview') toast('Previews can have rough edges. Backups you make stay readable by the stable version.') }} options={[['stable', 'Finished ones'], ['preview', 'Previews too']]} /></div>
      <div><Switch label="Download on metered connections" note="Security updates are still announced." on={met} set={setMet} /></div>
      <Fold title="How an update is checked"><ol className="steps"><li><span>Iterum asks GitHub Releases for the newest version number. Nothing about you or your PC is sent.</span></li><li><span>It downloads the installer and checks the project’s signature. A file that doesn’t match is deleted, not opened.</span></li><li><span>It waits until no backup, restore or repair is running.</span></li><li><span>If the new version doesn’t start, the old one is offered again.</span></li></ol></Fold>
      <Fold title="Earlier updates"><div className="rows">{([['0.6.0', '12 Dec', 'Emergency access, faster checks'], ['0.5.2', '20 Nov', 'Fixed a stuck network drive'], ['0.5.0', '2 Nov', 'Compare two backups']] as const).map(([a, b, c]) => <div className="row" key={a}><Status k="ok"><span className="vh">Installed</span></Status><span><b>{a}</b><small>{c}</small></span><span className="note">{b}</span></div>)}</div></Fold>
      <button className="link" onClick={() => openDialog('badupdate')}>See what happens when a signature doesn’t match</button>
    </Page>
  )
}

function Storage() {
  const [add, setAdd] = useState(false), [kind, setKind] = useState('sftp'), [host, setHost] = useState(''), [second, setSecond] = useState(''), [err, setErr] = useState('')
  const save = () => { if (!host.trim()) { setErr('Type an address, such as backup.example.com'); return } setSecond(host); setAdd(false); bed.ring(3); toast('Connected. The first copy starts tonight.') }
  return (
    <Page title={second ? 'Two places. Good.' : 'One place is one accident.'} scene={['hand', { pose: second ? 'two' : 'one', gesture: 'nod' }]} tabs={<SubTabs at="storage" />} side={<Plate label="Check"><Status k="ok">Read back in full, 14 Dec</Status><p className="note" style={{ paddingTop: 6 }}>Next full read: 14 Jan</p></Plate>}>
      <div className="rows"><div className="row"><span className="tile hot"><Icon n="usb" /></span><span><b>BACKUP-2 (F:)</b><small>USB drive, 1.1 of 3.7 TB used</small><Meter v={0.3} label="30 percent full" /></span><Status k="ok">Connected</Status></div>
        {second && <div className="row"><span className="tile hot"><Icon n="cloud" /></span><span><b>{second}</b><small>Encrypted before it leaves this PC</small></span><Btn small kind="quiet" onClick={() => setSecond('')}>Disconnect</Btn></div>}</div>
      {!second && <div className="box"><b>If the PC and the drive are in the same bag, one spilled coffee gets both.</b><p className="note">Add a place somewhere else. It only ever receives encrypted data.</p><div className="line"><Btn kind="main" icon="plus" onClick={() => setAdd(true)}>Add a second place</Btn></div></div>}
      <div className="cols"><Select label="Upload speed" value="No limit" set={() => {}} options={['No limit', '5 MB/s', '1 MB/s']} /><Select label="Read everything back" value="Every month" set={() => {}} options={['Every month', 'Every 3 months', 'Never']} /></div>
      <Dialog open={add} close={() => { setAdd(false); setErr('') }} title="Somewhere else" foot={<><Btn onClick={() => setAdd(false)}>Not now</Btn><Btn kind="main" onClick={save}>Connect</Btn></>}>
        <Pick label="Kind of place" value={kind} set={setKind} options={[{ v: 'sftp', icon: 'pc', t: 'My own server', d: 'SFTP or rclone' }, { v: 's3', icon: 'cloud', t: 'S3 storage', d: 'Any provider' }, { v: 'nas', icon: 'wifi', t: 'Network drive', d: 'A NAS in another room' }]} />
        <Field label="Address" value={host} set={(v) => { setHost(v); setErr('') }} placeholder="backup.example.com" bad={err} mono note="Its password goes in Windows’ protected storage, not in a settings file." /></Dialog>
    </Page>
  )
}

function Security() {
  const [helper, setHelper] = useState(true)
  return (
    <Page title="Who has the key?" scene={['vault', { open: false }]} tabs={<SubTabs at="security" />} lead="You do. There’s no account, no reset link and no copy with us.">
      <div className="rows">{([['key', 'Recovery passphrase', 'Six words. Last tested 2 November.', 'Test it'], ['file', 'Recovery file', 'On a USB stick, saved 2 November.', 'Make another'], ['hand', 'Emergency access', '1 of 3 pieces made. It needs 2.', 'Finish it'], ['clock', 'Scheduled backups', 'Use a key that Windows protects for your account.', 'Remove']] as [IconName, string, string, string][]).map(([i, a, b, c]) => <div className="row" key={a}><span className="tile"><Icon n={i} /></span><span><b>{a}</b><small>{b}</small></span><Btn small onClick={() => (i === 'hand' ? go('vault/emergency') : toast(i === 'key' ? 'A quiz with 2 of your 6 words would open here.' : 'This would open its own window.'))}>{c}</Btn></div>)}</div>
      <div><Switch label="Ask Windows for administrator rights once per job" note="A small helper does only the steps in the plan, then closes." on={helper} set={setHelper} /></div>
      <Fold title="What leaves this PC"><p>Update checks, and downloads you approve. Nothing about you, your files or how you use Iterum. There’s no switch because there’s nothing to switch off.</p></Fold>
    </Page>
  )
}

function Own() {
  const [ask, setAsk] = useState(false)
  return (
    <Page title="Iterum’s own settings." scene={['hand', { pose: 'point', gesture: 'nod' }]} tabs={<SubTabs at="own" />} lead="Theme, storage, schedules and profiles of Iterum itself. Not the settings of Windows or your apps.">
      <div className="line"><Btn icon="open" onClick={() => toast('Exported without passwords or keys.')}>Export settings</Btn><Btn icon="file" onClick={() => setAsk(true)}>Import settings</Btn></div>
      <Fold title="Apps you marked “Trusted by me”" open><div className="rows">{['cat-feeder', 'pixel-snap', 'label-printer.exe'].map((a) => <div className="row" key={a}><span className="tile"><Icon n="shield" /></span><span><b>{a}</b><small>Only this exact file. A changed one asks again.</small></span><Btn small onClick={() => toast(`${a} will ask again before it runs.`)}>Forget</Btn></div>)}</div></Fold>
      <Fold title="About"><p>Iterum is free and open source. The hand is not based on anyone’s hand.</p><p><button className="link" onClick={() => toast('The list of licences would open here.')}>Licences of the parts it uses</button></p></Fold>
      <Dialog open={ask} close={() => setAsk(false)} title="Import previous Iterum settings?" foot={<><Btn onClick={() => setAsk(false)}>No, use current settings</Btn><Btn kind="main" autoFocus onClick={() => { setAsk(false); toast('Imported. Schedules are paused until you look at them.', { undo: () => {} }) }}>Yes, import previous settings</Btn></>}>
        <p>Your backup contains settings from a previous installation of Iterum. Would you like to restore those settings?</p><p className="note">Schedules arrive paused, and storage asks for its password again.</p></Dialog>
    </Page>
  )
}

export function SettingsPages({ at }: { at?: string }) { return at === 'updates' ? <Updates /> : at === 'storage' ? <Storage /> : at === 'security' ? <Security /> : at === 'own' ? <Own /> : <Look /> }
