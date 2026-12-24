import { useMemo, useState } from 'react'
import { found, groupWords, pythons, restoreWords, type FoundTab, type Group } from '../data'
import { toast } from '../store'
import { Btn, Check, Fold, Select, Status, Tabs } from '../ui/kit'
import { Icon } from '../ui/icons'

const mb = (s: string) => { const m = /([\d.]+) (GB|MB)/.exec(s); return m ? +m[1] * (m[2] === 'GB' ? 1 : 0.001) : 0 }
const order: Group[] = ['only', 'hard', 'again', 'junk', 'unsure']
const hints: Record<Group, string> = { only: 'Couldn’t get it back', hard: 'Would take a day to redo', again: 'Only the list is saved', junk: 'Comes back by itself', unsure: 'Your call' }

export function useReview() {
  const [on, setOn] = useState(() => new Set(found.filter((f) => f.on).map((f) => f.id)))
  const [py, setPy] = useState(() => pythons.map((p) => p.on))
  const total = useMemo(() => 63.7 + found.filter((f) => on.has(f.id) && f.id !== 'games').reduce((s, f) => s + mb(f.size), 0), [on])
  return { on, setOn, py, setPy, total }
}

export function Review({ r, compact }: { r: ReturnType<typeof useReview>; compact?: boolean }) {
  const [tab, setTab] = useState('all'), [q, setQ] = useState(''), [sort, setSort] = useState('Most precious first')
  const { on, setOn, py, setPy } = r
  const toggle = (id: string, v: boolean) => { const n = new Set(on); if (v) n.add(id); else n.delete(id); setOn(n) }
  const tabs: [string, string][] = [['all', 'Suggested'], ['apps', 'Apps'], ['mine', 'My apps'], ['dev', 'Developer tools'], ['files', 'Files and folders'], ['unsure', 'Not sure'], ['off', 'Skipped']]
  const of = (t: string) => found.filter((f) => (t === 'all' ? true : t === 'off' ? !on.has(f.id) && f.group !== 'unsure' : f.tab === (t as FoundTab)))
  const named = (v: string) => `${tabs.find((t) => t[0] === v)![1]} (${of(v).length})`
  let list = of(tab).filter((f) => (f.name + f.sub).toLowerCase().includes(q.toLowerCase()))
  if (sort === 'Largest first') list = [...list].sort((a, b) => mb(b.size) - mb(a.size))
  const groups = sort === 'Largest first' ? [null] : order.filter((g) => list.some((f) => f.group === g))
  return (<>
    {!compact && <Tabs label="What was found" value={tab} set={setTab} tabs={tabs.map(([v, t]) => ({ v, t, n: of(v).length }))} />}
    <div className="line">{compact && <Select label="Show" hide value={named(tab)} set={(t) => setTab(tabs.find(([v]) => named(v) === t)![0])} options={tabs.map(([v]) => named(v))} />}<div className="field grow"><input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Find in this list" aria-label="Find in this list" /></div><Select label="Order" hide value={sort} set={setSort} options={['Most precious first', 'Largest first']} />{!compact && <Btn icon="plus" onClick={() => toast('A file window would open here. You can also drop things on this page.')}>Add</Btn>}</div>
    {(tab === 'all' || tab === 'dev') && !q && <div className="box">
      <div className="line"><Check on={py.every(Boolean)} mixed={py.some(Boolean) && !py.every(Boolean)} set={(v) => setPy(py.map(() => v))} label="Every Python" hide /><b className="grow">Python <span className="note">{py.filter(Boolean).length} of 3 versions selected</span></b><Status k="ok" tip={restoreWords.auto[2]}>{restoreWords.auto[0]}</Status></div>
      <div className="rows">{pythons.map((p, i) => <div className="row" key={p.v}><Check on={py[i]} set={(v) => { setPy(py.map((x, k) => (k === i ? v : x))); if (!v && i < 2) toast(i === 0 ? '4 projects need Python 3.12.8. They won’t start without it.' : 'old-scraper needs Python 3.10.11. It won’t start without it.', { undo: () => setPy(py), bad: true }) }} label={`Python ${p.v}`} hide /><span><b>{p.v}</b> <span className="note">{p.arch}</span><small>{p.why} <code>{p.path}</code></small></span><span /></div>)}</div></div>}
    {groups.map((g) => (
      <section key={g ?? 'all'}>{g && <p className="group">{groupWords[g]} <small>{hints[g]}</small></p>}
        <div className="rows">{list.filter((f) => !g || f.group === g).map((f) => {
          const w = restoreWords[f.restore]
          return (
            <div className={`row ${on.has(f.id) ? '' : 'gone'}`} key={f.id}>
              <span className="line" style={{ flexWrap: 'nowrap' }}><Check on={on.has(f.id)} set={(v) => toggle(f.id, v)} label={f.name} hide /><span className="tile"><Icon n={f.icon} /></span></span>
              <span><b>{f.name}</b><small>{f.why}</small><small className="mono">{f.sub}</small>{f.warn && <span className="warnline"><Icon n="bang" size={11} />{f.warn}</span>}</span>
              <span className="end" style={{ flexDirection: 'column', alignItems: 'flex-end', gap: 4 }}><span className="num">{f.size}</span><Status k={w[1]} tip={w[2]}>{w[0]}</Status></span>
            </div>)
        })}</div></section>))}
    {!list.length && <div className="box"><p className="big">{q ? `Nothing here is called “${q}”.` : 'Nothing here.'}</p><p>{q ? 'If it should be, add it yourself or scan with administrator rights.' : tab === 'off' ? 'You haven’t skipped anything.' : 'Nothing was found for this list.'}</p></div>}
    <Fold title="How sure is this list?">Windows’ recent-use history was on, so “last opened” is fairly good. 3 folders needed administrator rights and weren’t checked: <code>C:\PerfLogs</code>, <code>C:\Recovery</code> and one other account.</Fold>
  </>)
}
