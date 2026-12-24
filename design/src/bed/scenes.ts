// What the pins can become. Each scene writes a height, a colour and an accent for the pins on its stage.
import { lerpPose, poses, sample, sculpt, type Pose, type PoseName } from './hand'

export interface Box { x0: number; y0: number; x1: number; y1: number; cx: number; cy: number; w: number; h: number }

/** What a scene draws on. All positions are in pins, y points up. */
export interface Paper {
  cols: number
  rows: number
  X: Float32Array
  Y: Float32Array
  T: Float32Array   // height
  K: Float32Array   // 0 resting colour, 1 raised colour
  H: Float32Array   // 0 to 1, accent colour
  stage: Box
  time: number      // seconds since the scene began
  dt: number
  pointer: { x: number; y: number; over: boolean; down: boolean }
  calm: boolean     // reduced motion
  flat?: boolean    // printed: height can't be seen, so size has to say it
  text(label: string, w: number, h: number, weight?: number): { d: Float32Array; w: number; h: number }
  each(box: Box, fn: (i: number, x: number, y: number) => void): void
}

export type SceneParams = Record<string, any>
type Memo = Record<string, any>
type Scene = (p: Paper, a: SceneParams, m: Memo) => boolean

const REST_Z = 0.22
const clamp = (v: number, a = 0, b = 1) => (v < a ? a : v > b ? b : v)
const smooth = (a: number, b: number, v: number) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t) }
const wide = (b: Box, by: number): Box => ({ ...b, x0: b.x0 - by, y0: b.y0 - by, x1: b.x1 + by, y1: b.y1 + by })

function placed(name: PoseName, b: Box, a: SceneParams): Pose {
  const s = poses[name], side = name === 'up' || name === 'down' || name === 'point'
  const size = Math.min(b.h / (side ? 2.05 : 2.35), b.w / (side ? 2.2 : 1.75)) * (a.scale ?? 1)
  const up = name === 'up', down = name === 'down'
  return {
    fingers: [...s.fingers], thumb: s.thumb, thumbDir: s.thumbDir, spread: s.spread, rot: s.rot + (a.turn ?? 0),
    x: b.cx + (up ? 0.12 : down ? -0.12 : name === 'point' ? -0.1 : 0) * size + (a.dx ?? 0) * size,
    y: b.cy + (up ? -0.28 : down ? 0.28 : name === 'point' ? 0 : -0.08) * size + (a.dy ?? 0) * size,
    size, lift: a.lift ?? 1,
  }
}

/** The hand, holding a pose. gesture adds life: wave, tap, drum, nod. */
const hand: Scene = (p, a, m) => {
  const b = p.stage, want = placed(a.pose ?? 'open', b, a)
  if (!m.at) { m.at = placed(a.from ?? a.pose ?? 'open', b, a); m.at.fingers = [...m.at.fingers]; if (!p.calm) m.at.lift = 0; m.since = p.time; m.idle = 0 }
  if (m.pose !== a.pose) { m.pose = a.pose; m.since = p.time }
  const k = p.calm ? 1 : Math.min(1, p.dt * 7.5)
  const t = p.time - m.since
  let live = false
  if (!p.calm) {
    const g = a.gesture
    if (g === 'wave' && t < 2.6) { want.rot += Math.sin(t * 8.4) * 0.24 * smooth(0, 0.3, t) * (1 - smooth(2, 2.6, t)); live = true }
    if (g === 'nod' && t < 1.3) { want.y += Math.sin(t * 11) * 1.4 * (1 - t / 1.3); live = true }
    if (g === 'tap') { const w = t % 2.6; if (w < 0.7) want.x += Math.sin((w / 0.7) * Math.PI) * 0.16 * want.size; live = t < 5.4 }
    // left alone for a while, it drums its fingers
    m.idle = p.pointer.over || (m.px !== p.pointer.x) ? 0 : m.idle + p.dt
    m.px = p.pointer.x
    const loop = t % 14
    if (g !== 'still' && a.pose === 'open' && t > 9 && loop < 2.2) { for (let i = 0; i < 4; i++) want.fingers[i] = 1 - 0.32 * Math.max(0, Math.sin(loop * 9 + i * 0.9)); live = true }
  }
  lerpPose(m.at, want, k)
  const at = m.at as Pose
  const bars = sculpt(at), s = at.size, c = Math.cos(-at.rot), q = Math.sin(-at.rot)
  const high = (a.height ?? 7.5) * at.lift * Math.min(1.25, s / 13)
  const fill = a.fill as number | undefined // 0 to 1: how much of the impression exists
  if (fill !== undefined) m.fill = m.fill === undefined ? fill : m.fill + (fill - m.fill) * Math.min(1, p.dt * 4)
  const area = a.free ? { ...b, x0: -999, x1: 999, y0: -999, y1: 999 } : { ...wide(b, 5), y0: b.y0 < 6 - p.rows / 2 ? b.y0 - 5 : b.y0 + 1.6 }
  p.each(area, (i, x, y) => {
    const dx = (x - at.x) / s, dy = (y - at.y) / s
    const u = dx * c - dy * q, w = dx * q + dy * c
    if (u < -1.6 || u > 1.6 || w < -1.7 || w > 1.7) return
    const h = sample(bars, u, w)
    if (h.z <= 0) return
    let z = h.z * high, ink = 1
    if (fill !== undefined) {
      const line = b.y0 + b.h * m.fill * 1.08, e = clamp((line - y) / 3 + 0.5)
      if (e < 1) { z = z * e + 0.75 * (1 - e); ink = e * 0.8 + 0.2 }
      if (m.fill < 0.995 && Math.abs(line - y) < 1.2) p.H[i] = 0.9
    }
    p.T[i] = 0.3 + z
    p.K[i] = ink * Math.max(at.lift, a.ghost ?? 0)
    p.H[i] = Math.max(p.H[i], h.cuff || h.nail > 0.5 ? ink * at.lift : 0)
  })
  if (a.scar) for (const [sx, sy] of a.scar as [number, number][]) p.each({ ...b, x0: at.x + sx * s - 2, x1: at.x + sx * s + 2, y0: at.y + sy * s - 2, y1: at.y + sy * s + 2 }, (i) => { p.T[i] = 0.2; p.H[i] = 1 })
  let gap = Math.abs(want.rot - at.rot) + Math.abs(want.lift - at.lift) + Math.abs(want.x - at.x) / s + Math.abs(want.size - at.size) / s
  for (let i = 0; i < 4; i++) gap += Math.abs(want.fingers[i] - at.fingers[i])
  return live || gap > 0.02 || (fill !== undefined && Math.abs(fill - m.fill) > 0.002)
}

/** Big letters. */
const word: Scene = (p, a, m) => {
  const b = p.stage, lines: string[] = Array.isArray(a.text) ? a.text : [a.text]
  const lh = b.h / lines.length, t = p.calm ? 9 : p.time
  if (m.text !== lines.join()) { m.text = lines.join(); m.since = p.calm ? -9 : p.time }
  const age = p.calm ? 9 : t - m.since
  lines.forEach((l, n) => {
    const g = p.text(l, b.w * 0.94, lh * (lines.length > 1 ? 0.9 : 1))
    const ox = Math.round(b.cx - g.w / 2), oy = Math.round(b.y1 - lh * n - (lh - g.h) / 2)
    p.each({ ...b, x0: b.x0 - 1, x1: b.x1 + 1 }, (i, x, y) => {
      const u = Math.round(x - ox), v = Math.round(oy - y)
      if (u < 0 || v < 0 || u >= g.w || v >= g.h) return
      const c = g.d[v * g.w + u]
      if (c < 0.3) return
      const on = smooth(0, 0.3, age * 1.7 - (u / g.w) * 0.7 - n * 0.2)
      p.T[i] = 0.3 + (a.height ?? 4.4) * smooth(0.25, 0.75, c) * on
      p.K[i] = Math.max(p.K[i], smooth(0.3, 0.6, c) * on)
      if (a.hotLine === n) p.H[i] = p.K[i]
    })
  })
  return age < 1.4
}

/** Backups as a range of ridges. a.bars: { v, kind }, a.pick or a.picks */
const range: Scene = (p, a, m) => {
  const b = p.stage, bars = a.bars as { v: number; kind?: string }[], n = bars.length, step = b.w / n
  m.g ??= bars.map(() => 0)
  let live = false
  let over = -1
  if (p.pointer.over && p.pointer.y > b.y0 - 2 && p.pointer.y < b.y1 + 2) over = Math.floor((p.pointer.x - b.x0) / step)
  if (m.over !== over) { m.over = over; a.onHover?.(over >= 0 && over < n ? over : -1) }
  bars.forEach((bar, k) => {
    const to = bar.v * (p.calm ? 1 : smooth(0, 0.5, p.time * 1.5 - (k / n) * 0.7))
    m.g[k] += (to - m.g[k]) * (p.calm ? 1 : Math.min(1, p.dt * 10))
    if (Math.abs(to - m.g[k]) > 0.004) live = true
    const x0 = b.x0 + k * step + step * 0.14, x1 = b.x0 + (k + 1) * step - step * 0.14, top = b.y0 + b.h * m.g[k]
    const on = k === over || k === a.pick || (a.picks as number[] | undefined)?.includes(k)
    p.each({ ...b, x0, x1, y1: top }, (i, x, y) => {
      const e = Math.min(x - x0, x1 - x, top - y) // soft shoulders
      p.T[i] = 0.4 + (on ? 5.6 : 3) * clamp(0.55 + e * 0.35) + ((y - b.y0) / b.h) * 1.8
      p.K[i] = 1
      if (on || (bar.kind === 'bad' && y > top - 2.2)) p.H[i] = 1 // a bad one only wears a cap
    })
  })
  return live || p.time < 1.4
}

/** Drives as city blocks. a.blocks: { x, y, w, h, v, hot, id } in 0..1 of the stage */
const city: Scene = (p, a, m) => {
  const b = p.stage, blocks = a.blocks as { x: number; y: number; w: number; h: number; v: number; hot?: boolean; id: string }[]
  let over = ''
  blocks.forEach((k, n) => {
    const x0 = b.x0 + k.x * b.w, x1 = b.x0 + (k.x + k.w) * b.w, y1 = b.y1 - k.y * b.h, y0 = b.y1 - (k.y + k.h) * b.h
    const inside = p.pointer.over && p.pointer.x > x0 && p.pointer.x < x1 && p.pointer.y > y0 && p.pointer.y < y1
    if (inside) over = k.id
    const on = inside || a.pick === k.id
    const grow = p.calm ? 1 : smooth(0, 0.45, p.time * 1.3 - n * 0.055)
    p.each({ ...b, x0: x0 + 0.8, x1: x1 - 0.8, y0: y0 + 0.8, y1: y1 - 0.8 }, (i, x, y) => {
      const e = Math.min(x - x0, x1 - x, y - y0, y1 - y)
      p.T[i] = 0.3 + ((0.8 + k.v * 6.5) + (on ? 2.4 : 0)) * grow - (e < 1.8 ? 0.35 : 0)
      p.K[i] = grow
      if (p.flat && y - y0 > (y1 - y0) * k.v) { p.T[i] = 0.5; p.K[i] = k.hot ? 0 : 0.28; p.H[i] = k.hot ? 0.28 : 0; return } // the empty part of the drive
      p.H[i] = k.hot ? grow : on ? 0.0 : 0
    })
  })
  if (m.over !== over) { m.over = over; a.onHover?.(over) }
  return p.time < 1.8
}

/** What would be left standing after a wipe. a.lost: { x, y, size }, a.flat 0..1 */
const wipe: Scene = (p, a, m) => {
  const b = p.stage, lost = a.lost as { x: number; y: number; size: number }[]
  m.f = m.f === undefined ? 0 : m.f + ((a.flat ?? 0) - m.f) * Math.min(1, p.dt * 9)
  if (a.word) return word(p, { text: a.word, height: 5 }, m)
  // the PC as it is: a low crowded skyline that the press pushes down
  if (m.f < 0.995) p.each(b, (i, x, y) => {
    const cx = Math.floor(x / 4), cy = Math.floor(y / 4), r = Math.abs(Math.sin(cx * 127.1 + cy * 311.7) * 43758.5) % 1
    p.T[i] = 0.25 + (0.5 + r * 4.2) * (1 - m.f)
  })
  lost.forEach((l, n) => {
    const cx = b.x0 + l.x * b.w, cy = b.y1 - l.y * b.h, r = l.size
    const shake = p.calm || m.f < 0.6 ? 0 : Math.sin(p.time * 34 + n) * 0.35 * smooth(0.6, 0.95, m.f) * (1 - smooth(0.97, 1, a.flat ?? 0))
    p.each({ ...b, x0: cx - r, x1: cx + r, y0: cy - r, y1: cy + r }, (i, x, y) => {
      const d = Math.pow(Math.abs(x - cx), 4) + Math.pow(Math.abs(y - cy), 4)
      if (d > r ** 4) return
      p.T[i] = 1 + 4.6 * (0.55 + 0.45 * m.f) + shake
      p.H[i] = 1
    })
  })
  return Math.abs((a.flat ?? 0) - m.f) > 0.003 || (m.f > 0.6 && m.f < 0.97)
}

/** Old place to new place. a.from, a.to are short labels such as E: */
const route: Scene = (p, a, m) => {
  const b = p.stage, tall = b.h > b.w * 0.9
  const A: Box = tall ? { ...b, y0: b.y0 + b.h * 0.6, h: b.h * 0.4 } : { ...b, x1: b.x0 + b.w * 0.38, w: b.w * 0.38 }
  const B: Box = tall ? { ...b, y1: b.y0 + b.h * 0.4, h: b.h * 0.4 } : { ...b, x0: b.x1 - b.w * 0.38, w: b.w * 0.38 }
  if (m.key !== a.from + a.to) { m.key = a.from + a.to; m.since = p.time }
  const t = p.calm ? 9 : p.time - m.since
  const put = (x: Box, s: string, hi: number, hot: boolean, d: number) => {
    const g = p.text(s, (x.x1 - x.x0) * 0.9, x.y1 - x.y0, 640), on = smooth(0, 0.35, t - d)
    const ox = Math.round((x.x0 + x.x1) / 2 - g.w / 2), oy = Math.round((x.y0 + x.y1) / 2 + g.h / 2)
    p.each(x, (i, X, Y) => {
      const u = Math.round(X - ox), v = Math.round(oy - Y)
      if (u < 0 || v < 0 || u >= g.w || v >= g.h) return
      const c = g.d[v * g.w + u]
      if (c < 0.2) return
      p.T[i] = 0.3 + hi * on * (0.6 + 0.4 * smooth(0.2, 0.6, c)); p.K[i] = on; if (hot) p.H[i] = on
    })
  }
  put(A, a.from, 1.7, false, 0)
  put(B, a.to, 6, true, 0.45)
  // beads travel from one to the other
  const run = p.calm ? 0.5 : t * 0.9
  for (let k = 0; k < 5; k++) {
    const u = (run + k / 5) % 1
    const x = tall ? b.cx : b.x0 + b.w * (0.4 + 0.2 * u), y = tall ? b.y0 + b.h * (0.59 - 0.18 * u) : b.cy
    p.each({ ...b, x0: x - 2, x1: x + 2, y0: y - 2, y1: y + 2 }, (i, X, Y) => {
      const d = Math.hypot(X - x, Y - y); if (d > 1.9) return
      p.T[i] = Math.max(p.T[i], 0.3 + 3.2 * Math.sin(Math.PI * u) * (1 - d / 2.6)); p.K[i] = Math.max(p.K[i], Math.sin(Math.PI * u))
    })
  }
  return !p.calm && t < 6
}

/** The record of what Iterum did, drawn by a needle. a.marks: 0..1 heights, a.back runs it backwards */
const trace: Scene = (p, a, m) => {
  const b = p.stage, marks = a.marks as number[]
  const speed = a.back ? -1 : 1, beats = Math.max(2, Math.min(marks.length, Math.round(b.w / 11)))
  const amp = Math.min(b.h * 0.46, b.w * 0.36)
  // standing still, it shows the stretch with the most trouble in the middle
  m.s = p.calm ? marks.indexOf(Math.max(...marks)) - Math.floor(beats / 2) : (m.s ?? 0) + (p.dt * speed * 0.5 * Math.max(0, 1 - p.time / (a.busy ? 12 : 5)))
  // one heartbeat for each mark: a small rise, a tall spike, a dip, then quiet
  const at = (x: number) => {
    const u = ((x - b.x0) / b.w) * beats + m.s, k = Math.floor(u), f = u - k
    const v = marks[((k % marks.length) + marks.length) % marks.length]
    const bump = (c: number, w: number) => Math.exp(-(((f - c) / w) ** 2))
    return [v * (0.16 * bump(0.2, 0.07) - 0.24 * bump(0.38, 0.05) + bump(0.5, 0.065) - 0.5 * bump(0.63, 0.06) + 0.2 * bump(0.83, 0.07)), v]
  }
  const grow = p.calm ? 1 : smooth(0, 0.8, p.time - 0.1), head = b.x0 + b.w * grow
  p.each({ ...b, x1: Math.min(b.x1, head) }, (i, x, y) => {
    let lo = 9, hi = -9, v = 0
    for (let s = -0.75; s <= 0.76; s += 0.25) { const [w, q] = at(x + s); if (w < lo) lo = w; if (w > hi) hi = w; v = q }
    const y0 = b.cy + lo * amp - 1.1, y1 = b.cy + hi * amp + 1.1
    if (y < y0 || y > y1) return
    const e = clamp(Math.min(y - y0, y1 - y) / 1.2 + 0.45)
    p.T[i] = 0.4 + (2 + 4.4 * clamp((hi - lo) * 1.6)) * e; p.K[i] = 1
    if ((v > 0.9 && hi > 0.35) || (grow < 1 && x > head - 1.5)) p.H[i] = 1
  })
  return !p.calm && p.time < (a.busy ? 12 : 5)
}

/** A small picture from rows of characters. # raised, o accent, . nothing */
const picture: Scene = (p, a, m) => {
  const b = p.stage, rows = a.art as string[], gh = rows.length, gw = Math.max(...rows.map((r) => r.length))
  const k = Math.floor(Math.min(b.w / gw, b.h / gh) * (a.scale ?? 1)), s = Math.max(1, k)
  const ox = Math.round(b.cx - (gw * s) / 2), oy = Math.round(b.cy + (gh * s) / 2)
  if (m.art !== a.art) { m.art = a.art; m.since = p.time }
  const t = p.calm ? 9 : p.time - m.since
  p.each(b, (i, x, y) => {
    const u = Math.floor((x - ox) / s), v = Math.floor((oy - y) / s)
    const ch = rows[v]?.[u]
    if (!ch || ch === '.' || ch === ' ') return
    const on = smooth(0, 0.3, t * 1.5 - (u + v) / (gw + gh) * 0.6)
    const lift = a.bob && !p.calm ? Math.sin(p.time * 2.4 + v * 0.35) * 0.6 : 0
    p.T[i] = 0.3 + ((ch === 'o' ? 6.2 : ch === '-' ? 1.6 : 4) + lift) * on
    p.K[i] = on; if (ch === 'o') p.H[i] = on
  })
  return t < 1.2 || (!!a.bob && !p.calm && p.time < 8)
}

/** The vault: a fist that will not open, or an open hand holding the key. */
const vault: Scene = (p, a, m) => {
  const b = p.stage
  m.o = m.o === undefined ? (a.open ? 1 : 0) : m.o + ((a.open ? 1 : 0) - m.o) * (p.calm ? 1 : Math.min(1, p.dt * 5))
  m.hand ??= {}
  const live = hand(p, { ...a, pose: a.open ? 'open' : 'fist', gesture: a.refuse ? undefined : 'still', dy: a.open ? -0.05 : 0.18, scale: a.open ? 0.9 : 1.05 }, m.hand)
  let shaking = false
  if (a.refuse && m.refused !== a.refuse) { m.refused = a.refuse; m.shake = p.time }
  if (m.shake !== undefined && !p.calm) { const t = p.time - m.shake; if (t < 0.7) { m.hand.at.x += Math.sin(t * 46) * 1.7 * (1 - t / 0.7); shaking = true } }
  // the dial of the vault door turns around the fist, and sinks away when it opens
  const at = m.hand.at as Pose, spin = p.calm ? 0 : p.time * 0.12 + m.o * 3, shut = 1 - m.o
  const R = Math.min(b.w, b.h) * 0.485
  if (shut > 0.02) p.each(wide(b, 2), (i, x, y) => {
    if (p.T[i] > 1) return
    const dx = x - b.cx, dy = y - b.cy, off = Math.abs(Math.hypot(dx, dy) - R)
    if (off > 1.5) return
    const notch = Math.sin(Math.atan2(dy, dx) * 14 + spin * 3) > 0.1
    p.T[i] = REST_Z + (notch ? 3.6 : 1.5) * shut * (off > 1 ? 0.8 : 1); p.K[i] = (notch ? 0.95 : 0.6) * shut
  })
  if (m.o > 0.35) {
    // the key, lying across the palm
    const s = at.size, kx = at.x, ky = at.y - 0.12 * s, on = smooth(0.35, 0.95, m.o)
    p.each({ ...b, x0: kx - s, x1: kx + s, y0: ky - s, y1: ky + s }, (i, x, y) => {
      const u = ((x - kx) * 0.86 + (y - ky) * 0.5) / s, v = (-(x - kx) * 0.5 + (y - ky) * 0.86) / s
      const bow = Math.hypot(u + 0.34, v), stem = Math.abs(v) < 0.055 && u > -0.16 && u < 0.5
      const bit = (u > 0.26 && u < 0.33 || u > 0.41 && u < 0.5) && v < 0 && v > -0.2
      if ((bow < 0.21 && bow > 0.085) || stem || bit) { p.T[i] = Math.max(p.T[i], p.T[i] * (1 - on) + 9.6 * on); p.H[i] = on; p.K[i] = 1 }
    })
  }
  return live || shaking || Math.abs((a.open ? 1 : 0) - m.o) > 0.004 || (!p.calm && p.time < 4)
}

const rest: Scene = () => false

export const scenes = { rest, hand, word, range, city, wipe, route, trace, picture, vault }
export type SceneName = keyof typeof scenes
