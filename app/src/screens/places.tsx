// Where things go when they come back: known folders, templates, and a setup for somebody else.
import { useEffect, useMemo, useState } from 'react'
import { sound } from '@/bed/sound'
import { Btn, Check, Dialog, Field, Fold, Page, Path, Plate, Select, Status, Tabs } from '@/ui/kit'
import { Icon, type IconName } from '@/ui/icons'
import { ask, pickFile, pickFolder, saveAs } from '../api'
import { Empty, Learn, Oops, RowOf, Wait } from '../parts'
import { act, change, confirm, go, link, to, toast, useAsk, useSettings } from '../store'
import type { Item, Policy, Settings, Template, Volume } from '../types'
import { base, cap, many, size } from '../words'

const SubTabs = ({ at }: { at: string }) => <Tabs label="Places" value={at} set={(v) => go('places/' + v)} tabs={[{ v: 'locations', t: 'Where things go' }, { v: 'templates', t: 'Templates' }, { v: 'share', t: 'Share my setup' }]} />

const uid = () => crypto.randomUUID().replaceAll('-', '').slice(0, 16)
/** The nameless template holds what was set for every restore on this PC. */
export const always = (s: Settings): Template => s.templates.find((t) => !t.name) ?? { id: 'places', name: '', policies: [], rules: [], mappings: {} }
/** A template on top of what always counts. */
export const merged = (s: Settings, t?: Template): Template => {
  const a = always(s)
  if (!t || !t.name) return a
  return { ...t, policies: [...a.policies.filter((p) => !t.policies.some((x) => x.target === p.target)), ...t.policies], rules: [...t.rules, ...a.rules], mappings: { ...a.mappings, ...t.mappings } }
}
const keep = (s: Settings, t: Template) => change({ templates: [...s.templates.filter((x) => x.id !== t.id), t] })

// ---- the tree of rules -----------------------------------------------------------------------

export const roles: [string, string][] = [['{largest data drive}', 'The data drive with the most room'], ['{windows drive}', 'The Windows drive'], ['{profile}', 'My own folder']]
const levels: { target: string; depth: number; name: string; icon: IconName }[] = [
  { target: 'all', depth: 0, name: 'Everything', icon: 'folder' }, { target: 'kind:project', depth: 1, name: 'Projects', icon: 'code' }, { target: 'kind:folder', depth: 1, name: 'Folders and files', icon: 'folder' }, { target: 'kind:app', depth: 1, name: 'Apps', icon: 'app' }, { target: 'kind:my_app', depth: 1, name: 'My own apps', icon: 'star' }, { target: 'kind:tool', depth: 1, name: 'Developer tools', icon: 'tool' },
]
const modes: [Policy['mode'] | 'inherit', string][] = [['inherit', 'Like the level above'], ['original', 'Where it was'], ['folder', 'In a folder'], ['auto', 'Iterum chooses'], ['ask', 'Ask me']]

/** One rule for a whole branch. Anything below can have its own. */
export function PolicyTree({ policies, set: put, families = [] }: { policies: Policy[]; set: (p: Policy[]) => void; families?: string[] }) {
  const rows = [...levels, ...[...new Set([...families, ...policies.filter((p) => p.target.startsWith('family:')).map((p) => p.target.slice(7))])].filter(Boolean).sort().map((f) => ({ target: 'family:' + f, depth: 2, name: cap(f.replace(/^tool-/, '')), icon: 'link' as IconName }))]
  const own = (t: string) => policies.find((p) => p.target === t)
  const above = (i: number) => { for (let k = i - 1, d = rows[i].depth; k >= 0; k--) if (rows[k].depth < d) { const p = own(rows[k].target); if (p) return { name: rows[k].name, p }; d = rows[k].depth } return null }
  const say = (p: Policy | undefined) => (!p || p.mode === 'original' ? 'where it was' : p.mode === 'ask' ? 'wherever you say then' : p.mode === 'auto' ? 'on a drive with room' : p.path || 'a folder you still have to name')
  const change = (target: string, w: Partial<Policy> | null) => put([...policies.filter((p) => p.target !== target), ...(w ? [{ target, mode: 'folder' as const, path: '', ...own(target), ...w }] : [])])
  return (
    <div className="rows">{rows.map((r, i) => {
      const p = own(r.target), up = above(i)
      return <div className="row pol" key={r.target} style={{ ['--d' as string]: r.depth }}><span className="tile"><Icon n={r.icon} /></span>
        <span><b>{r.name}</b><small>{p ? `Goes ${p.mode === 'folder' ? 'to ' : ''}${say(p)}` : `Like ${up?.name.toLowerCase() ?? 'before'}: ${say(up?.p)}`}</small>{p?.mode === 'folder' && <span className="line" style={{ flexWrap: 'nowrap', paddingTop: 8 }}><FolderIn value={p.path} set={(path) => change(r.target, { path })} label={`Folder for ${r.name}`} /></span>}</span>
        <Select hide label={`Rule for ${r.name}`} value={p?.mode ?? 'inherit'} set={(m) => change(r.target, m === 'inherit' ? null : { mode: m as Policy['mode'], ...(m === 'folder' && !p?.path ? { path: `{largest data drive}\\${r.depth ? r.name : 'Restored'}` } : {}) })} options={r.depth ? modes : modes.slice(1)} /></div>
    })}</div>
  )
}
/** A folder that can begin with a role, so it means the right drive on every PC. */
export function FolderIn({ value, set: put, label }: { value: string; set: (v: string) => void; label: string }) {
  const [text, setText] = useState(value), role = roles.find(([r]) => text.startsWith(r))
  useEffect(() => setText(value), [value])
  const here = useAsk<{ path: string; exists: boolean }>(text.includes('{') ? 'fill' : null, { path: text })
  return <span className="grow" style={{ display: 'grid', gap: 6 }}><span className="line" style={{ flexWrap: 'nowrap' }}><span className="field grow"><input className="mono" value={text} aria-label={label} spellCheck={false} onChange={(e) => setText(e.target.value)} onBlur={() => text !== value && put(text)} onKeyDown={(e) => { if (e.key === 'Enter') put(text) }} /></span>
    <Btn small icon="folder" label={`Choose a folder: ${label}`} tip="Choose a folder" onClick={() => void pickFolder(label).then((p) => { if (p) put(p) })} /></span>
    <small>{here.err ? <><Icon n="bang" size={11} /> {here.err.message}</> : role && here.v ? <>{role[1]}. On this PC: {here.v.path}</> : <>Begin with <code>{roles[0][0]}</code> to mean the right drive on every PC.</>}</small></span>
}

// ---- Where things go ---------------------------------------------------------------------------

const known: Record<string, [string, IconName]> = { desktop: ['Desktop', 'pc'], documents: ['Documents', 'file'], downloads: ['Downloads', 'down'], pictures: ['Pictures', 'star'], music: ['Music', 'play'], videos: ['Videos', 'play'], saved_games: ['Saved Games', 'app'], profile: ['Your own folder', 'home'], favorites: ['Favorites', 'star'], onedrive: ['OneDrive', 'cloud'] }
function Locations() {
  const s = useSettings(), a = useAsk<{ folders: Record<string, string> | [string, string][]; volumes: { volume: Volume }[] }>('folders'), t = always(s), [on, setOn] = useState(''), [add, setAdd] = useState(false), [was, setWas] = useState(''), [now, setNow] = useState('')
  const all = a.v ? (Array.isArray(a.v.folders) ? a.v.folders : Object.entries(a.v.folders)) : [], list = all.filter(([k]) => known[k.toLowerCase().replaceAll(' ', '_')]).map(([k, p]) => ({ id: k, name: known[k.toLowerCase().replaceAll(' ', '_')][0], icon: known[k.toLowerCase().replaceAll(' ', '_')][1], path: p }))
  const maps = Object.entries(t.mappings), pick = list.find((x) => x.id === on) ?? list[0], map = maps.find(([k]) => k === on)
  const [from, goal, name] = map ? [map[0].slice(0, 2), map[1].startsWith('{') ? 'Data' : map[1].slice(0, 2), map[0]] : pick ? [pick.name.slice(0, 3), pick.path.slice(0, 2), pick.name] : ['Old', 'New', '']
  return (
    <Page title="Everything has a place." scene={['route', { from, to: goal }]} tabs={<SubTabs at="locations" />} lead="Drive letters change after a reset. Iterum matches drives by what they are, and folders by what Windows says they are."
      side={name ? <Plate label="Selected place"><p className="big">{base(name)}</p>{map ? <><p className="note"><Path>{map[0]}</Path></p><p className="note"><Path>{map[1]}</Path></p></> : pick && <p className="note"><Path>{pick.path}</Path></p>}</Plate> : undefined}
      foot={<Btn kind="main" icon="plus" onClick={() => { setAdd(true); setWas(''); setNow('') }}>Send a folder somewhere else</Btn>}>
      <Oops e={a.err} />{!a.v && !a.err && <Wait />}
      {maps.length > 0 && <section><p className="group">Set by you <small>These count in every restore</small></p><div className="rows">{maps.map(([k, v]) => <div className={`row ${k === on ? 'sel' : ''}`} key={k} onPointerEnter={() => setOn(k)} onFocus={() => setOn(k)}><span className="tile"><Icon n="arrow" /></span><span><b>{base(k)}</b><small><code>{k}</code> <Icon n="arrow" size={11} /> <code>{v}</code></small></span><Btn small kind="quiet" icon="bin" label={`Remove the place for ${k}`} tip="Remove" onClick={() => { const { [k]: _, ...mappings } = t.mappings; void keep(s, { ...t, mappings }).then(() => toast('It is worked out again next time.', { undo: () => void keep(s, t) })) }} /></div>)}</div></section>}
      <section><p className="group">Known to Windows <small>Files from the same folder on the old PC go here</small></p><div className="rows">{list.map((l) => <div className={`row ${l.id === (map ? '' : pick?.id) ? 'sel' : ''}`} key={l.id} onPointerEnter={() => setOn(l.id)} onFocus={() => setOn(l.id)}><span className="tile"><Icon n={l.icon} /></span><span><b>{l.name}</b><small className="mono">{l.path}</small></span><Status k="ok">Known</Status></div>)}</div></section>
      <Fold title="Rules for kinds of things"><PolicyTree policies={t.policies} set={(policies) => void keep(s, { ...t, policies })} /></Fold>
      <Fold title="Protected: nothing can be placed over these"><p>The Windows folder, <code>Program Files\WindowsApps</code>, the drive your backup is on, and any folder that already has something else in it.</p></Fold>
      <Dialog open={add} close={() => setAdd(false)} title="From here to there" foot={<><Btn kind="quiet" onClick={() => setAdd(false)}>Cancel</Btn><Btn kind="main" off={(!/^([a-z]:|\\\\)/i.test(was) && 'Type the old folder with its drive, such as D:\\Games') || (!now && 'Say where it goes')} onClick={() => { void keep(s, { ...t, mappings: { ...t.mappings, [was.replace(/\\+$/, '')]: now } }); setAdd(false); setOn(was); sound.done() }}>Save</Btn></>}>
        <Field label="It was at" value={was} set={setWas} mono auto placeholder="D:\Games" note="As it was on the old PC. It doesn’t have to exist here." /><div className="field"><span>It goes to</span><FolderIn label="New folder" value={now} set={setNow} /></div></Dialog>
    </Page>
  )
}

// ---- Templates -------------------------------------------------------------------------------

const starts: { name: string; note: string; policies: Policy[] }[] = [
  { name: 'Developer PC', note: 'Everything for code lives on the data drive', policies: [{ target: 'kind:project', mode: 'folder', path: '{largest data drive}\\Projects' }, { target: 'kind:tool', mode: 'folder', path: '{largest data drive}\\Tools' }] },
  { name: 'Laptop', note: 'One drive, everything on it', policies: [{ target: 'all', mode: 'original', path: '' }, { target: 'kind:project', mode: 'folder', path: '{profile}\\Projects' }] },
  { name: 'Large apps elsewhere', note: 'Apps go to the drive with the most room', policies: [{ target: 'kind:app', mode: 'folder', path: '{largest data drive}\\Apps' }] },
]
export const useFamilies = () => { const f = useAsk<{ items: Item[] }>('found'); return useMemo(() => [...new Set((f.v?.items ?? []).filter((i) => i.kind === 'tool' && i.family).map((i) => i.family))], [f.v]) }

function Templates() {
  const s = useSettings(), list = s.templates.filter((t) => t.name), [at, setAt] = useState(list[0]?.id ?? ''), t = list.find((x) => x.id === at) ?? list[0], families = useFamilies()
  const [rule, setRule] = useState(false), make = (x: Omit<Template, 'id'>) => { const n = { ...x, id: uid() }; setAt(n.id); void keep(s, n) }
  const away = async () => { if (await confirm({ title: `Delete “${t.name}”?`, yes: 'Delete it', bad: true })) void change({ templates: s.templates.filter((x) => x.id !== t.id) }).then(() => toast('Gone.', { undo: () => void keep(s, t) })) }
  const read = async () => { const path = await pickFile('A template from another PC', [{ name: 'Iterum template', extensions: ['json', 'yaml', 'yml'] }]); if (path) void act(async () => { const o = await ask('own_offer', { path }), g = o.groups.find((x: any) => x.id === 'templates'); if (!g || g.broken) throw { code: 'FORMAT_UNSUPPORTED', message: 'There is no template in this file' }; const got = (g.theirs as Template[]).filter((x) => x.name); await change({ templates: [...s.templates.filter((x) => !got.some((y) => y.id === x.id)), ...got] }); return got.length }, (n) => `Added ${many(n, 'template')}.`) }
  return (
    <Page title="Decide once." scene={['route', { from: 'Old', to: t?.policies.find((p) => p.mode === 'folder')?.path.startsWith('{largest') ? 'Data' : 'C:' }]} tabs={<SubTabs at="templates" />} lead="Give programming a place, and everything under it follows. Anything can have its own."
      foot={t ? <><Btn kind="main" icon="restore" {...link(to('restore', { template: t.id }))}>Restore with it</Btn><Btn kind="quiet" icon="open" onClick={() => void saveAs('Save the settings with your templates', 'iterum-settings.json', [{ name: 'JSON', extensions: ['json'] }]).then((x) => { if (x) void act(() => ask('own_export', { to: x }), 'Exported, without passwords or keys.') })}>Export</Btn><span className="gap" /><Btn kind="quiet" icon="bin" onClick={() => void away()}>Delete</Btn></> : undefined}>
      {t ? <>
        <div className="line" style={{ alignItems: 'end' }}><Select label="Template" value={t.id} set={setAt} options={list.map((x) => [x.id, x.name])} /><Field key={t.id} label="Its name" value={t.name} set={(name) => { if (name.trim()) void keep(s, { ...t, name }) }} /></div>
        <PolicyTree key={t.id + 'p'} policies={t.policies} set={(policies) => void keep(s, { ...t, policies })} families={families} />
        <section><p className="group">Exceptions by size or name</p><div className="rows">{t.rules.map((r, i) => <div className="row" key={i}><span className="tile"><Icon n="tool" /></span><span><b>{r.name ? `Called “${r.name}”` : 'Anything'}{r.larger_than ? ` larger than ${size(r.larger_than)}` : ''}</b><small className="mono">{r.path}</small></span><Btn small kind="quiet" icon="bin" label="Remove this exception" onClick={() => void keep(s, { ...t, rules: t.rules.filter((_, k) => k !== i) })} /></div>)}</div><div style={{ paddingTop: 12 }}><Btn small icon="plus" onClick={() => setRule(true)}>Add one</Btn></div></section>
        <NewRule open={rule} close={(r) => { setRule(false); if (r) void keep(s, { ...t, rules: [...t.rules, r] }) }} /></>
        : <Empty icon="places" title="No template yet.">Start from one of these and change what you like.</Empty>}
      <section>{t && <p className="group">Start another</p>}<div className="rows">{starts.map((x) => <RowOf key={x.name} icon="plus" title={x.name} sub={x.note} onClick={() => make({ name: list.some((y) => y.name === x.name) ? x.name + ' 2' : x.name, policies: x.policies, rules: [], mappings: {} })} />)}<RowOf icon="file" title="From a file" sub="Settings that Iterum exported on another PC" onClick={() => void read()} /></div></section>
    </Page>
  )
}
function NewRule({ open, close }: { open: boolean; close: (r?: Template['rules'][number]) => void }) {
  const [name, setName] = useState(''), [gb, setGb] = useState('20'), [path, setPath] = useState('{largest data drive}\\Large')
  return <Dialog open={open} close={() => close()} title="An exception" foot={<><Btn kind="quiet" onClick={() => close()}>Cancel</Btn><Btn kind="main" off={!path && 'Say where it goes'} onClick={() => close({ kind: null as unknown as string, name: name.trim(), larger_than: Math.max(0, Number(gb) || 0) * 2 ** 30, path })}>Add it</Btn></>}>
    <div className="grid-in"><Field label="Larger than (GB)" value={gb} set={setGb} type="number" /><Field label="Name contains" value={name} set={setName} placeholder="any name" /></div><div className="field"><span>Goes to</span><FolderIn label="Folder for the exception" value={path} set={setPath} /></div></Dialog>
}

// ---- Share -----------------------------------------------------------------------------------

function Share() {
  const [without, setWithout] = useState<string[]>([]), [name, setName] = useState('My setup'), [as, setAs] = useState<'yaml' | 'winget'>('yaml'), [mine, setMine] = useState<string | null>(null), [ok, setOk] = useState<string[]>([])
  const d = useAsk<{ setup: { apps: { id: string; name: string }[]; tools: { id: string; name: string }[]; settings: any[]; templates: any[]; repositories: string[] }; text: string; findings: { line: number; text: string; why: string }[]; private: number }>('share_draft', { name, without })
  const base_ = useAsk<any>('share_draft', { name }), text = mine ?? d.v?.text ?? '', seen = useAsk<{ line: number; text: string; why: string }[]>(mine !== null ? 'share_look' : null, { text: mine })
  const found = (mine !== null ? seen.v : d.v?.findings) ?? [], open = found.filter((f) => !ok.includes(f.text)), lines = text.split('\n'), marked = new Set(found.map((f) => f.line))
  const all = [...(base_.v?.setup.apps ?? []), ...(base_.v?.setup.tools ?? [])] as { id: string; name: string }[]
  const save = async () => { const target = await saveAs('Save the setup', `${name || 'setup'}.${as === 'yaml' ? 'iterum-setup.yaml' : 'winget'}`, [as === 'yaml' ? { name: 'Iterum setup', extensions: ['yaml'] } : { name: 'WinGet configuration', extensions: ['winget'] }]); if (target) void act(() => ask('share_save', { text, to: target, allowed: ok, winget: as === 'winget' }), 'Saved. Nothing was uploaded.') }
  const look = async () => { const path = await pickFile('A setup from somebody else', [{ name: 'Iterum setup', extensions: ['yaml', 'yml'] }]); if (path) void act(() => ask('share_open', { path }), (r) => go(to('restore/wizard/choose', { place: r.place, snapshot: r.snapshot }))) }
  return (
    <Page title="Hand it to a friend." scene={['hand', { pose: 'open', gesture: 'wave' }]} tabs={<SubTabs at="share" />} lead="How your PC is set up, without anything that says whose it is."
      foot={<><Btn kind="main" icon="open" off={!text ? 'One moment' : mine !== null && seen.err ? 'The text is not a setup any more. Take your change back' : open.length > 0 && 'Decide about the marked lines first'} onClick={() => void save()}>Save the file</Btn><Select hide label="Format" value={as} set={(v) => setAs(v as 'yaml')} options={[['yaml', 'For Iterum'], ['winget', 'For WinGet, without Iterum']]} /><span className="gap" /><Btn kind="quiet" icon="file" onClick={() => void look()}>Open one from a friend</Btn></>}>
      {d.err ? <Oops e={d.err}><Btn small {...link('backups/new/scan')}>Look around</Btn></Oops> : !d.v ? <Wait>Checking which projects are public.</Wait> : <>
        <Field label="Its name" value={name} set={setName} note="Only this name is in the file, not yours." />
        <Fold title={`${many(all.length - without.length, 'app or tool', 'apps and tools')} in it`}><div className="lots">{all.map((x) => <div key={x.id}><Check on={!without.includes(x.id)} set={(v) => { setMine(null); setWithout(v ? without.filter((y) => y !== x.id) : [...without, x.id]) }} label={x.name} /></div>)}</div></Fold>
        {d.v.private > 0 && <Status k="ok">{many(d.v.private, 'private project')} left out</Status>}
        {open.length > 0 && <div className="box"><Status k="warn">{open.length === 1 ? 'One line looks personal' : `${open.length} lines look personal`}</Status><div className="rows">{open.map((f) => <div className="row" key={f.line + f.text}><span className="num note">{f.line}</span><span><code>{f.text}</code><small>{f.why}</small></span><Btn small onClick={() => setOk([...ok, f.text])}>It’s fine</Btn></div>)}</div><p className="note">To take a line out, delete it in the text below.</p></div>}
        {mine === null ? <div className="box mono preview" tabIndex={0} role="region" aria-label="Exactly what will be in the file">{lines.map((l, i) => <p key={i}>{marked.has(i + 1) ? <mark>{l}</mark> : l || ' '}</p>)}</div>
          : <div className="field"><textarea className="mono" rows={18} aria-label="What will be in the file" value={mine} spellCheck={false} onChange={(e) => setMine(e.target.value)} /></div>}
        <div className="line">{mine === null ? <Btn small icon="note" onClick={() => setMine(text)}>Change the text</Btn> : <Btn small icon="undo" onClick={() => setMine(null)}>Take my changes back</Btn>}<Btn small icon="copy" off={open.length > 0 && 'Decide about the marked lines first'} onClick={() => void navigator.clipboard.writeText(text).then(() => toast('Copied.'))}>Copy</Btn></div>
        <Oops e={mine !== null ? seen.err : undefined} />
        <p className="note">Names, folders, addresses and anything like a password are replaced or left out before you see it. Nothing is uploaded. <Learn of="setup file">What a friend can do with it</Learn></p></>}
    </Page>
  )
}

export function PlacesPages({ at }: { at?: string }) { return at === 'templates' ? <Templates /> : at === 'share' ? <Share /> : <Locations /> }
