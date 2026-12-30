// Every version of one file that a backup still has.
import { useState } from 'react'
import { Btn, Page, Path, Status } from '@/ui/kit'
import { Icon } from '@/ui/icons'
import { fault, pickFile } from '../api'
import { Empty, Learn, Oops, Wait, usePlaces } from '../parts'
import { doing, go, opened, to, toast, useAsk, useParams, working } from '../store'
import type { Fault } from '../types'
import { ago, base, size, when } from '../words'

interface One { snapshot: string; time: number; modified: number; size: number }
interface OfFile { path: string; now: { size: number; modified: number } | null; found: { place: string; place_name: string; location: string; path: string; versions: One[] }[]; closed: { id: string; name: string }[] }

const clock = ['..#####..', '.#.....#.', '#...o...#', '#...o...#', '#...ooo.#', '#.......#', '.#.....#.', '..#####..']
export function VersionsPage({ tabs }: { tabs: React.ReactNode }) {
  const path = useParams().get('path') ?? '', a = useAsk<OfFile>(path ? 'versions_of' : null, { path }), places = usePlaces(), [err, setErr] = useState<Fault | null>(null)
  const dir = path.replace(/[\\/][^\\/]*$/, '')
  // The same version in two places is shown once.
  const all = (a.v?.found ?? []).flatMap((f) => f.versions.map((v) => ({ ...v, of: f }))).sort((x, y) => y.modified - x.modified || y.time - x.time).filter((v, i, l) => l.findIndex((o) => o.modified === v.modified && o.size === v.size) === i)
  const pick = () => void pickFile('Which file?').then((p) => { if (p) go(to('backups/versions', { path: p })) }).catch((e) => setErr(fault(e)))
  const back = (v: (typeof all)[number]) => void working('look_out', { place: v.of.place, snapshot: v.snapshot, picks: [{ location: v.of.location, path: v.of.path }], to: dir }, (r: any) => { toast(`It is beside the one you have, as ${base(r.first)}.`, { undo: () => void doing('show', { path: r.first }), undoText: 'Show me' }) })
  return (
    <Page title={!path ? 'Which file?' : !a.v ? 'Looking back.' : all.length ? 'It was all of these.' : 'No earlier one.'} scene={['picture', { art: clock }]} tabs={tabs} lead="Saved over something by mistake? Pick the file and see every version your backups still have."
      foot={<Btn kind={path ? 'plain' : 'main'} icon="file" onClick={pick}>{path ? 'Another file' : 'Choose a file'}</Btn>}>
      <Oops e={a.err ?? err} />
      {path && <div className="box"><b>{base(path)}</b><Path>{path}</Path>{a.v && <p className="note">{a.v.now ? `Now: ${size(a.v.now.size)}, changed ${when(a.v.now.modified)}` : 'It isn’t on this PC any more.'}</p>}</div>}
      {path && !a.v && !a.err && <Wait />}
      {all.length > 0 && <div className="rows">{all.map((v) => { const here = a.v!.now?.size === v.size && a.v!.now?.modified === v.modified; return (
        <div className="row" key={v.of.place + v.snapshot}><span className={`tile ${here ? 'hot' : ''}`}><Icon n="clock" /></span><span><b>{when(v.modified)}</b><small>{size(v.size)}, on {v.of.place_name}, saved {ago(v.time)}</small></span>
          <span className="end">{here ? <Status k="ok">The one you have</Status> : <Btn small icon="copy" onClick={() => back(v)} tip="Nothing is overwritten. The copy gets a name of its own">Put it beside mine</Btn>}</span></div>) })}</div>}
      {a.v && !all.length && <Empty icon="clock" title="No backup has this file.">It may be new, or in a folder that you left out. </Empty>}
      {a.v?.closed.map((c) => { const p = places.v?.find((x) => x.id === c.id); return <div className="line" key={c.id}><Status k="off">{c.name} is {p?.connected ? 'locked' : 'not connected'}</Status>{p?.connected && <Btn small icon="key" onClick={() => void opened(p)}>Open it</Btn>}</div> })}
      <p className="note">Iterum keeps a version for every backup in which the file was different. With <Learn of="changes">backups on change</Learn>, that is every few minutes of work.</p>
    </Page>
  )
}
