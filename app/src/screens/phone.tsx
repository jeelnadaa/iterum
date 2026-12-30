// Messages to a phone when backups stop, and a watchdog for when this PC can't write any more.
import { useEffect, useState } from 'react'
import { sound } from '@/bed/sound'
import { Btn, Dialog, Field, Page, Pick, Plate, Select, Status, Switch } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, fault } from '../api'
import { Learn, Oops, Wait, copy } from '../parts'
import { bump, change, confirm, doing, toast, useAsk, useBusy, useSettings } from '../store'
import type { Fault } from '../types'
import { ago } from '../words'

type Kind = 'ntfy' | 'telegram' | 'email' | 'ping'
interface Channel { id: string; kind: Kind; on: boolean; server: string; port: number; user: string; to: string; added: number; last_try: number; last_good: number; last_error: string }
const kinds: Record<Kind, [string, IconName, string]> = {
  ntfy: ['ntfy', 'hand', 'A free app for your phone. No account'],
  telegram: ['Telegram', 'note', 'Through a bot of your own'],
  email: ['Email', 'file', 'From your own mail account'],
  ping: ['Watchdog', 'eye', 'Notices when this PC goes silent'],
}
const fresh = { kind: 'ntfy' as Kind, server: '', port: '587', user: '', to: '', main: '', token: '' }

function Add({ open, close }: { open: Kind | ''; close: () => void }) {
  const [d, setD] = useState(fresh), [chats, setChats] = useState<{ id: string; name: string }[] | null>(null), [err, setErr] = useState<Fault | null>(null), [busy, wait] = useBusy()
  const put = (w: Partial<typeof fresh>) => setD((x) => ({ ...x, ...w })), k = d.kind
  const kind = (kind: Kind) => { setErr(null); setChats(null); setD({ ...fresh, kind }); if (kind === 'ntfy') void ask<string>('alert_topic').then((main) => put({ main })) }
  useEffect(() => { if (open) kind(open) }, [open]) // eslint-disable-line
  const find = () => wait(async () => { setErr(null); try { const l = await ask<{ id: string; name: string }[]>('alert_chats', { server: d.server, token: d.main.trim() }); setChats(l); if (l.length) put({ to: l[0].id }) } catch (e) { setErr(fault(e)); sound.wrong() } })
  // It is kept only when a first message got through.
  const save = () => wait(async () => {
    setErr(null)
    let id = ''
    try {
      const c = await ask<Channel>('alert_save', { channel: { kind: k, on: true, server: d.server.trim(), port: +d.port || 0, user: d.user.trim(), to: d.to.trim() }, hidden: { main: d.main.trim(), token: d.token.trim() } })
      id = c.id
      await ask('alert_test', { id })
      sound.done(); bump(); close(); toast(k === 'ping' ? 'It answered. From now on it hears about every good backup.' : 'Sent. Look at your phone.')
    } catch (e) { if (id) await ask('alert_remove', { id }).catch(() => {}); setErr(fault(e)); sound.wrong() }
  })
  const off = busy ? 'One moment' : !d.main.trim() ? 'Something is still empty' : k === 'telegram' ? !d.to && 'Find your chat first' : k === 'email' && (!d.server.trim() || !d.user.trim() || !d.to.trim()) && 'Something is still empty'
  return (
    <Dialog open={!!open} close={close} title="Where should it write?" foot={<><Btn kind="quiet" onClick={close}>Cancel</Btn><Btn kind="main" off={off} onClick={() => void save()}>{busy ? 'One moment' : 'Send a test and keep it'}</Btn></>}>
      <Pick label="Way" value={k} set={kind} options={(Object.keys(kinds) as Kind[]).map((v) => ({ v, icon: kinds[v][1], t: kinds[v][0], d: kinds[v][2] }))} />
      {k === 'ntfy' && <><p>Install <b>ntfy</b> on your phone, press the plus and type this topic. Then send the test.</p>
        <Field label="Topic" value={d.main} set={(main) => put({ main })} mono note="Whoever knows it can read these messages. That is why it is hard to guess." />
        <div className="grid-in"><Field label="Another server" value={d.server} set={(server) => put({ server })} placeholder="https://ntfy.sh" mono note="Only if you run your own" /><Field label="Its access token" type="password" value={d.token} set={(token) => put({ token })} note="Only if it asks for a sign-in" /></div></>}
      {k === 'telegram' && <><ol className="ticks"><li><Icon n="arrow" size={11} /><span>In Telegram, write to <b>@BotFather</b>, send <b>/newbot</b> and copy the token it gives you.</span></li><li><Icon n="arrow" size={11} /><span>Open your new bot and write anything to it.</span></li><li><Icon n="arrow" size={11} /><span>Press “Find my chat” here.</span></li></ol>
        <Field label="Token of the bot" type="password" value={d.main} set={(main) => { put({ main, to: '' }); setChats(null) }} />
        <div className="line"><Btn small icon="search" off={busy ? 'One moment' : !d.main.trim() && 'Paste the token first'} onClick={() => void find()}>Find my chat</Btn>{chats && (chats.length ? <Select label="Chat" value={d.to} set={(to) => put({ to })} options={chats.map((c): [string, string] => [c.id, c.name])} /> : <Status k="warn">Nobody wrote to it yet. Write something and try again.</Status>)}</div></>}
      {k === 'email' && <><div className="grid-in"><Field label="Mail server for sending" value={d.server} set={(server) => put({ server })} placeholder="smtp.example.com" mono /><Select label="Encryption" value={d.port} set={(port) => put({ port })} options={[['587', 'STARTTLS, port 587'], ['465', 'TLS, port 465']]} /><Field label="Your address there" value={d.user} set={(user) => put({ user, ...(d.to === d.user ? { to: user } : {}) })} mono /><Field label="Password" type="password" value={d.main} set={(main) => put({ main })} /></div>
        <Field label="Send to" value={d.to} set={(to) => put({ to })} mono /><p className="note">Use an app password if your mail account asks for a code when you log in.</p></>}
      {k === 'ping' && <><p>A PC that is broken, stolen or switched off can’t tell anybody. A watchdog can: Iterum calls an address after every good backup, and the service writes to you when the calls stop.</p>
        <Field label="Address to call" type="password" value={d.main} set={(main) => put({ main })} placeholder="https://hc-ping.com/…" note="From Healthchecks.io, Uptime Kuma or anything alike. There, choose how long silence is fine." /></>}
      <p className="note">Messages never name your files or places. Windows keeps what you type here for your account, and it isn’t part of backups.</p>
      <Oops e={err} />
    </Dialog>
  )
}

export function Phone({ tabs }: { tabs: React.ReactNode }) {
  const a = useAsk<Channel[]>('alerts'), s = useSettings().alerts, [add, setAdd] = useState<Kind | ''>(''), [pc, setPc] = useState(s.pc), l = a.v ?? [], keep = (alerts: Partial<typeof s>) => void change({ alerts }), dog = l.some((c) => c.kind === 'ping' && c.on)
  useEffect(() => setPc(s.pc), [s.pc])
  const topic = async (id: string) => copy(await ask<string>('alert_topic_of', { id }), 'The topic is copied.')
  return (
    <Page title={l.some((c) => c.on) ? 'It will call you.' : 'Silence is the problem.'} scene={['hand', { pose: 'point', gesture: 'tap' }]} tabs={tabs} lead="Most backups don’t break with a bang. They stop, and nobody notices. Iterum can tell your phone."
      foot={<Btn kind={l.length ? 'plain' : 'main'} icon="plus" onClick={() => setAdd('ntfy')}>{l.length ? 'Another way' : 'Tell my phone'}</Btn>}
      side={l.length > 0 && !dog ? <Plate label="When this PC is off"><Status k="warn">A PC that is off can’t write</Status><p className="note" style={{ paddingBlock: 6 }}>If it breaks or is stolen, only a watchdog somewhere else notices.</p><Btn small icon="eye" onClick={() => setAdd('ping')}>Add a watchdog</Btn></Plate> : undefined}>
      <Oops e={a.err} />{!a.v && !a.err && <Wait />}
      {l.map((c) => (
        <div className="box" key={c.id}><Switch on={c.on} set={(on) => void doing('alert_save', { channel: { ...c, on } })} label={kinds[c.kind][0]} note={!c.on ? 'Off' : c.last_good ? `${c.kind === 'ping' ? 'Called' : 'Last message'} ${ago(c.last_good)}` : 'Nothing was sent yet'} />
          {c.kind === 'email' && <p className="note">To <code>{c.to}</code></p>}
          {c.last_error && <Status k="bad">Last time {c.last_error}.</Status>}
          <div className="line">{c.kind !== 'ping' && <Btn small icon="play" onClick={() => void doing('alert_test', { id: c.id }, 'Sent. Look at your phone.')}>Send a test</Btn>}{c.kind === 'ntfy' && <Btn small icon="copy" onClick={() => void topic(c.id)}>Copy the topic</Btn>}
            <Btn small kind="quiet" icon="bin" onClick={() => void confirm({ title: `Stop using ${kinds[c.kind][0]}?`, yes: 'Remove it', bad: true, text: 'Iterum forgets the address and its secret.' }).then((y) => { if (y) void doing('alert_remove', { id: c.id }, 'Removed.') })}>Remove</Btn></div></div>))}
      <section><p className="group">When</p>
        <Select label="Nothing was backed up for" value={String(s.quiet_days)} set={(v) => keep({ quiet_days: +v })} options={[['1', '1 day'], ['3', '3 days'], ['7', '1 week'], ['14', '2 weeks'], ['30', '30 days'], ['0', 'Never tell me']]} />
        <p className="note">You also hear at once when files seem to get encrypted, when a test restore goes wrong, or when a drive reports a problem.</p>
        <Switch label="A word every week that all is well" note="So that you notice when it stops coming." on={s.weekly} set={(weekly) => keep({ weekly })} />
        <div className="line" style={{ alignItems: 'end' }}><Field label="What to call this PC" value={pc} set={setPc} placeholder="Your PC" />{pc.trim() !== s.pc && <Btn small onClick={() => keep({ pc: pc.trim() })}>Save</Btn>}</div></section>
      <p className="note"><Learn of="phone">How this works, and what others see</Learn></p>
      <Add open={add} close={() => setAdd('')} />
    </Page>
  )
}
