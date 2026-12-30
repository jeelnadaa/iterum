// Adding a place for backups: a drive, a folder, a network share, a synced folder or online storage.
import { useEffect, useState } from 'react'
import { bed } from '@/bed/bed'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Field, Fold, Pick, Status } from '@/ui/kit'
import { Icon } from '@/ui/icons'
import { ask, fault } from '../api'
import { FolderField, Learn, Oops, print, useNewPass, online } from '../parts'
import { act, bump, opened, unlocked, use, useAsk, useBusy, useUnsaved } from '../store'
import type { At, Drive, Fault, Place } from '../types'
import { size } from '../words'

interface Seen { exists: boolean; target: string; at: At; name: string; cloud: string; known: string | null; free: number | null; windows: boolean; erased: boolean; same_disk: boolean; warnings: string[] }

/** The recovery key on paper. Nothing of it is written to a file. */
export const keySheet = (key: string, computer: string) => `<!doctype html><html lang="en"><meta charset="utf-8"><title>Iterum recovery key</title><style>@page{margin:20mm}body{font:12pt/1.5 'Segoe UI',sans-serif;color:#111}h1{font-size:26pt;margin:0 0 4mm}code{display:block;font:15pt/1.9 Consolas,monospace;border:1.5px solid #111;padding:5mm;margin:6mm 0;word-spacing:3mm}</style><h1>Recovery key</h1><p>For the backups and the vault of ${computer}. Printed on ${new Date().toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })}.</p><code>${key}</code><p>It opens every backup when the passphrase is forgotten. Anyone who has this paper can read them, so keep it like a passport, and not next to the PC.</p><p>To use it: open Iterum, choose the backup, then “Use the recovery key”.</p></html>`

export function KeyShown({ value, kept, setKept }: { value: string; kept: boolean; setKept: (v: boolean) => void }) {
  const pc = use((s) => s.e.computer)
  return (<>
    <div className="box"><p className="code" aria-label="Recovery key">{value}</p><div className="line"><Btn small icon="print" onClick={() => print(keySheet(value, pc))}>Print it</Btn><Btn small icon="copy" onClick={() => void act(() => ask('copy_secret', { text: value }), 'Copied. The clipboard is emptied again in a moment.')}>Copy</Btn></div></div>
    <Check on={kept} set={setKept} label="I have it on paper or in another safe place, and not on this PC" />
  </>)
}

/** With `find` it looks for a backup that is there already, otherwise for room for a new one. */
export function NewPlace({ open, close, start, find }: { open: boolean; close: (p?: Place) => void; start?: string; find?: boolean }) {
  const vault = use((s) => s.e.vault)
  const drives = useAsk<{ drives: Drive[] }>(open ? 'drives' : null)
  const [kind, setKind] = useState<'folder' | 's3' | 'dav'>('folder'), [path, setPath] = useState(''), [name, setName] = useState(''), [seen, setSeen] = useState<Seen | null>(null), [err, setErr] = useState<Fault | null>(null)
  const [s3, setS3] = useState({ endpoint: '', region: '', bucket: '', prefix: '', key_id: '', secret: '' }), [dav, setDav] = useState({ url: '', user: '', password: '' }), [remember, setRemember] = useState(true)
  const [made, setMade] = useState<{ place: Place; recovery: string | null } | null>(null), [kept, setKept] = useState(false), [busy, wait] = useBusy(), pass = useNewPass()
  useEffect(() => { if (open) { setSeen(null); setErr(null); setPath(start ?? ''); setName(''); setMade(null); setKept(false); pass.clear(); setKind('folder') } }, [open]) // eslint-disable-line
  useUnsaved(open && !!made?.recovery && !kept)
  const at = () => (kind === 'folder' ? { kind, path } : kind === 'dav' ? { kind, url: dav.url.trim(), user: dav.user.trim() } : { kind, endpoint: s3.endpoint, region: s3.region, bucket: s3.bucket, prefix: s3.prefix, key_id: s3.key_id }), secret = kind === 's3' ? { secret: s3.secret } : kind === 'dav' ? { secret: dav.password } : {}
  const run = (f: () => Promise<void>) => wait(async () => { setErr(null); try { await f() } catch (e) { setErr(fault(e)); sound.wrong() } })
  const look = (p?: string) => run(async () => { if (p) setPath(p); const v = await ask<Seen>('place_look', { at: p ? { kind: 'folder', path: p } : at(), ...secret }); 
    if (v.exists) {
      const ok = await opened({ id: v.known ?? '', at: v.at, name: v.name || 'Backup', remembered: true, ...secret, needs_secret: false } as unknown as Place)
      if (ok) { bump(); close((await ask<Place[]>('places')).find((x) => x.id === v.known || x.path === v.target || (x.at.kind === 's3' && v.at.kind === 's3' && x.at.bucket === v.at.bucket && x.at.prefix === v.at.prefix && x.at.endpoint === v.at.endpoint) || (x.at.kind === 'dav' && v.at.kind === 'dav' && x.at.url === v.at.url))) }
    } else if (find) throw { code: 'PLAIN', message: 'There is no backup of Iterum in it. It may be in a folder further inside, or on another drive.' }
    else { setSeen(v); setName(v.name) }
  })
  const make = () => run(async () => {
    if (vault.exists && !(await unlocked())) return
    const r = await ask<{ place: Place; recovery: string | null }>('place_new', { at: seen!.at, name, passphrase: pass.value, remember, ...secret })
    bump(); sound.done(); bed.ring(2.4); pass.clear()
    if (r.recovery) setMade(r); else close(r.place)
  })
  const done = made && kept, can = kind === 'folder' ? !path && 'Choose a folder first' : kind === 'dav' ? (!dav.url.trim() || !dav.user.trim() || !dav.password) && 'Fill in the address, your name and the password first' : (!s3.bucket || !s3.key_id || !s3.secret) && 'Fill in the bucket, the key and its secret first'
  const good = drives.v?.drives.filter((d) => !d.volume.is_windows && !['optical', 'memory'].includes(d.volume.kind) && d.volume.bitlocker !== 'locked') ?? []
  return (
    <Dialog open={open} stay={!!made?.recovery && !kept && 'Tick the box once the key is saved somewhere else'} close={() => { if (!made?.recovery || kept) close(made?.place) }} title={made ? 'Keep this somewhere else.' : seen ? 'One passphrase.' : find ? 'Where is the backup?' : 'Where should backups go?'} foot={
      made ? <Btn kind="main" off={!done && 'Tick the box once the key is saved somewhere else'} onClick={() => close(made.place)}>Done</Btn>
        : seen ? <><Btn kind="quiet" icon="back" onClick={() => { setSeen(null); setErr(null) }}>Back</Btn><Btn kind="main" icon="plus" off={busy ? 'One moment' : pass.off} onClick={() => void make()}>{busy ? 'One moment' : 'Make this place'}</Btn></>
          : <><Btn kind="quiet" onClick={() => close()}>Cancel</Btn><Btn kind="main" after="arrow" off={busy ? 'It is being looked at' : can} onClick={() => void look()}>Next</Btn></>}>
      {made ? <><p>If you forget the passphrase, this <Learn of="recovery key">recovery key</Learn> opens your backups. <b>If you lose both, nobody can. Not us either.</b></p><KeyShown value={made.recovery!} kept={kept} setKept={setKept} /></>
        : seen ? <>
          <p className="line"><Icon n={online(seen) ? 'cloud' : 'folder'} /><code>{seen.target}</code>{seen.free !== null && <span className="note">{size(seen.free)} free</span>}</p>
          {seen.erased && <Status k="bad">You said this drive gets erased. A backup on it would go too.</Status>}
          {seen.same_disk && !seen.erased && <Status k="bad">It is the same disk Windows is on. If that disk breaks, both are gone.</Status>}
          {seen.cloud && <Status k="wait">{seen.cloud} uploads what is saved here. It is encrypted before that.</Status>}
          {seen.warnings.map((w) => <span className="warnline" key={w}><Icon n="bang" size={11} />{w}</span>)}
          <Field label="What to call it" value={name} set={setName} />
          {pass.fields('Passphrase')}<p className="note">It locks everything in this place. You can use the same one as elsewhere. <Learn of="passphrase">About passphrases</Learn></p>
          <Check on={remember} set={setRemember} label="Let Windows keep the key, so backups can run by themselves" /></>
          : <>
            <Pick label="Kind of place" value={kind} set={setKind} options={[{ v: 'folder', icon: 'usb', t: 'A drive or folder', d: 'USB drive, second disk, network folder, or OneDrive and the like' }, { v: 's3', icon: 'cloud', t: 'Online storage', d: 'Any company that speaks S3' }, { v: 'dav', icon: 'globe', t: 'Online folder', d: 'Nextcloud, a home server, or anything else with WebDAV' }]} />
            {kind === 'folder' ? <>
              <div className="rows">{good.map((d) => <button type="button" className="row" key={d.identity + d.volume.letter} onClick={() => void look(d.volume.letter + '\\')}><span className="tile"><Icon n={d.volume.kind === 'removable' ? 'usb' : 'disk'} /></span><span><b>{d.volume.letter} {d.volume.label}</b><small>{size(d.volume.free)} free of {size(d.volume.total)}{d.fate === 'erase' ? '. You said it gets erased' : ''}{d.places.length ? `. Holds ${d.places.join(', ')}` : ''}</small></span><Icon n="arrow" /></button>)}</div>
              {drives.v && !good.length && <Status k="warn">{find ? 'Only the Windows drive is here. Plug in the drive with the backup, or choose its folder.' : 'Only the Windows drive is here. Plug in a USB drive, or choose a network folder.'}</Status>}
              <FolderField label="Or another folder" value={path} set={setPath} title={find ? 'Where is the backup?' : 'Where should backups go?'} note="A network folder looks like \\name\folder." /></>
              : kind === 'dav' ? <><Field label="Address" value={dav.url} set={(url) => setDav({ ...dav, url })} placeholder="https://cloud.example.com/remote.php/dav/files/sam/Backup" note="In Nextcloud it is under Files, Settings, WebDAV. Add a folder at the end." mono /><div className="grid-in"><Field label="Your name there" value={dav.user} set={(user) => setDav({ ...dav, user })} mono /><Field label="Password" type="password" value={dav.password} set={(password) => setDav({ ...dav, password })} /></div>
                <p className="note">If you log in with a code as well, make an app password there and use that. Windows keeps it for your account. <Learn of="webdav">About online folders</Learn></p></>
              : <div className="grid-in"><Field label="Bucket" value={s3.bucket} set={(bucket) => setS3({ ...s3, bucket })} mono /><Field label="Address" value={s3.endpoint} set={(endpoint) => setS3({ ...s3, endpoint })} placeholder="https://s3.example.com" mono /><Field label="Region" value={s3.region} set={(region) => setS3({ ...s3, region })} placeholder="eu-central-1" mono /><Field label="Folder in it" value={s3.prefix} set={(prefix) => setS3({ ...s3, prefix })} placeholder="iterum" mono /><Field label="Access key" value={s3.key_id} set={(key_id) => setS3({ ...s3, key_id })} mono /><Field label="Secret key" type="password" value={s3.secret} set={(v) => setS3({ ...s3, secret: v })} /></div>}
            {kind === 's3' && <Fold title="What this costs and who can read it"><p>The company may charge for storage and for downloads. Everything is encrypted on this PC first, so it sees only sizes and times. Windows keeps the secret key for your account; Iterum never puts it into a backup.</p></Fold>}</>}
      <Oops e={err} />
    </Dialog>
  )
}
