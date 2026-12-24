// The drive map: every disk, what is on it, and what happens to it.
import type { SceneName, SceneParams } from '@/bed/scenes'
import { Seg, Select, Status } from '@/ui/kit'
import { Icon } from '@/ui/icons'
import { doing, useAsk } from '../store'
import type { Drive } from '../types'
import { fate, many, size } from '../words'

export const useDrives = () => useAsk<{ drives: Drive[]; confirmed: boolean }>('drives')
const real = (d: Drive) => !['optical', 'network'].includes(d.volume.kind)

/** Each block is a drive letter. The higher it goes, the fuller the drive. The coloured ones go. */
export function cityOf(all: Drive[], pick: string): [SceneName, SceneParams] {
  const l = all.filter(real), disks = [...new Set(l.map((d) => d.volume.disks[0] ?? d.volume.letter))]
  if (!l.length) return ['rest', {}]
  const wide = disks.map((k) => Math.sqrt(l.filter((d) => (d.volume.disks[0] ?? d.volume.letter) === k).reduce((n, d) => n + d.volume.total, 0)) + 1), sum = wide.reduce((a, b) => a + b, 0)
  let x = 0
  const blocks = disks.flatMap((k, i) => {
    const vols = l.filter((d) => (d.volume.disks[0] ?? d.volume.letter) === k), w = Math.max(0.16, wide[i] / sum), tall = vols.map((d) => Math.sqrt(d.volume.total) + 1), all = tall.reduce((a, b) => a + b, 0)
    let y = 0
    const r = vols.map((d, n) => { const h = tall[n] / all, b = { id: d.volume.letter, x, y, w, h, v: d.volume.total ? Math.max(0.08, 1 - d.volume.free / d.volume.total) : 0.1, hot: d.fate !== 'stay' }; y += h; return b })
    x += w
    return r
  }).map((b) => ({ ...b, x: b.x / x, w: b.w / x }))
  return ['city', { blocks, pick }]
}

const kinds: Record<string, string> = { fixed: 'Built in', removable: 'USB stick or card', network: 'Network', optical: 'Disc', memory: 'Memory drive' }
export function DriveList({ drives, onPick, care }: { drives: Drive[]; onPick: (id: string) => void; care?: boolean }) {
  const set = (d: Drive, w: Partial<Drive>) => void doing('drives_set', { drives: [{ identity: d.identity, letter: d.volume.letter, fate: d.fate, care: d.care, ...w }] })
  const by = new Map<string, Drive[]>()
  for (const d of drives) { const k = d.volume.kind === 'network' ? 'Network' : d.volume.disks.length ? `Disk ${d.volume.disks[0]}` : d.volume.letter; by.set(k, [...(by.get(k) ?? []), d]) }
  return <div className="drives">{[...by].sort((a, b) => a[0].localeCompare(b[0])).map(([k, l]) => (
    <section className="disk" key={k}><p><span>{k}{l[0].volume.model && `, ${l[0].volume.model}`}</span><span>{l[0].volume.bus && l[0].volume.bus !== 'unknown' ? l[0].volume.bus.toUpperCase() : kinds[l[0].volume.kind]}{l[0].volume.ssd ? ', SSD' : ''}</span></p>{l.map((d) => {
      const v = d.volume
      return <div className="vol" key={v.letter} onPointerEnter={() => onPick(v.letter)} onFocus={() => onPick(v.letter)}><strong>{v.letter}</strong>
        <span><b>{v.label || (v.is_windows ? 'Windows' : kinds[v.kind])}</b><small> {v.total ? `${size(v.total - v.free)} of ${size(v.total)} used` : 'empty'}{d.things ? `, ${many(d.things, 'thing')} to save (${size(d.bytes)})` : ''}</small></span>
        {v.kind === 'network' ? <Status k="ok" tip="It is on another machine, so a reset here doesn’t touch it.">Elsewhere</Status> : v.kind === 'optical' ? <span /> : <Seg label={`What happens to ${v.letter}`} value={d.fate} set={(f) => set(d, { fate: f })} options={[['erase', 'Erased'], ['stay', 'Staying'], ['unsure', fate.unsure]]} />}
        {d.fate === 'unsure' && real(d) && <span className="warnline"><Icon n="bang" size={11} />Treated as if it gets erased.</span>}
        {d.fate !== 'stay' && d.places.length > 0 && <span className="warnline s-bad"><Icon n="cross" size={11} />It holds your backups ({d.places.join(', ')}). If it’s erased, they go with it.</span>}
        {v.bitlocker === 'locked' && <span className="warnline"><Icon n="key" size={11} />It’s locked, so Iterum can’t see what is on it. Unlock it in Explorer.</span>}
        {v.bitlocker === 'on' && d.fate !== 'erase' && <span className="warnline"><Icon n="key" size={11} />BitLocker is on. Keep its recovery key somewhere else, or a new Windows can’t open it.</span>}
        {care && v.kind !== 'optical' && <span className="warnline" style={{ color: 'inherit', fontWeight: 400 }}><Select label={`What Iterum does with ${v.letter}`} hide value={d.care} set={(x) => set(d, { care: x as Drive['care'] })} options={[['backup', 'Look for things to back up'], ['remember', 'Only remember what is there'], ['ignore', 'Leave it alone']]} /></span>}
      </div>
    })}</section>))}</div>
}
