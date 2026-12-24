// The hand. A small sculpture made of round bars, sampled as a height for each pin.
// We see the back of it, so the nails face us.

export interface Pose {
  fingers: [number, number, number, number] // index, middle, ring, little: 0 folded, 1 straight
  thumb: number   // 0 tucked, 1 out
  thumbDir: number // radians away from the palm when out
  spread: number
  rot: number     // radians, counter-clockwise
  x: number       // in hand units
  y: number
  size: number    // pins per hand unit
  lift: number    // 0 flat, 1 full height
}

type V4 = [number, number, number, number]
const f = (a: number, b: number, c: number, d: number): V4 => [a, b, c, d]

export const poses = {
  open:   { fingers: f(1, 1, 1, 1), thumb: 1, thumbDir: 0.95, spread: 1, rot: 0 },
  one:    { fingers: f(1, 0, 0, 0), thumb: 0, thumbDir: 0.9, spread: 0.6, rot: 0 },
  two:    { fingers: f(1, 1, 0, 0), thumb: 0, thumbDir: 0.9, spread: 1.4, rot: 0 },
  three:  { fingers: f(1, 1, 1, 0), thumb: 0, thumbDir: 0.9, spread: 1.1, rot: 0 },
  four:   { fingers: f(1, 1, 1, 1), thumb: 0, thumbDir: 0.9, spread: 1, rot: 0 },
  fist:   { fingers: f(0, 0, 0, 0), thumb: 0, thumbDir: 0.9, spread: 0.2, rot: 0 },
  up:     { fingers: f(0, 0, 0, 0), thumb: 1.25, thumbDir: 1.57, spread: 0.2, rot: -1.57 },
  down:   { fingers: f(0, 0, 0, 0), thumb: 1.25, thumbDir: 1.57, spread: 0.2, rot: 1.57 },
  point:  { fingers: f(1, 0, 0, 0), thumb: 0.5, thumbDir: 0.8, spread: 0, rot: -1.45 },
} satisfies Record<string, Pick<Pose, 'fingers' | 'thumb' | 'thumbDir' | 'spread' | 'rot'>>

export type PoseName = keyof typeof poses
export const countPose = (n: number): PoseName => (['up', 'one', 'two', 'three', 'four', 'open'] as const)[Math.max(0, Math.min(5, n))]

export function lerpPose(a: Pose, b: Pose, k: number) {
  for (let i = 0; i < 4; i++) a.fingers[i] += (b.fingers[i] - a.fingers[i]) * k
  for (const key of ['thumb', 'thumbDir', 'spread', 'rot', 'x', 'y', 'size', 'lift'] as const) a[key] += (b[key] - a[key]) * k
}

const roots = [[-0.33, 0.3], [-0.112, 0.38], [0.108, 0.35], [0.315, 0.24]]
const lengths = [0.72, 0.82, 0.74, 0.56]
const radii = [0.108, 0.115, 0.108, 0.094]

interface Bar { ax: number; ay: number; az: number; dx: number; dy: number; dz: number; l2: number; r0: number; r1: number; nail: number }

export function sculpt(p: Pose) {
  const bars: Bar[] = []
  const add = (ax: number, ay: number, az: number, bx: number, by: number, bz: number, r0: number, r1: number, nail = 0) => {
    const dx = bx - ax, dy = by - ay
    bars.push({ ax, ay, az, dx, dy, dz: bz - az, l2: dx * dx + dy * dy || 1e-6, r0, r1, nail })
  }
  // wrist, then the heel and the back of the hand
  add(0, -0.5, 0, 0.01, -1.7, 0, 0.27, 0.3)
  add(-0.2, -0.34, 0.03, -0.25, 0.22, 0.03, 0.235, 0.2)
  add(0.02, -0.38, 0.05, -0.02, 0.26, 0.04, 0.26, 0.2)
  add(0.2, -0.34, 0.02, 0.24, 0.16, 0.02, 0.23, 0.18)
  for (let i = 0; i < 4; i++) {
    const e = p.fingers[i], [rx, ry] = roots[i]
    const a = (rx * 0.62) * p.spread * (0.35 + 0.65 * e)
    const len = lengths[i] * (0.2 + 0.8 * e)
    const sx = Math.sin(a), sy = Math.cos(a), r = radii[i]
    const kz = 0.09 * (1 - e)
    const mx = rx + sx * len * 0.5, my = ry + sy * len * 0.5
    add(rx, ry - 0.06, 0.1 + kz, rx * 0.72, ry - 0.42, 0.06, r * 1.12, r * 0.7) // knuckle and tendon
    add(rx, ry - 0.1, 0.05 + kz, mx, my, 0.05 + kz, r * 1.08, r)
    add(mx, my, 0.05 + kz, rx + sx * len, ry + sy * len, 0.03 + kz * 0.4, r, r * 0.86, e > 0.55 ? e : 0)
  }
  // thumb
  const t = p.thumb, a = -p.thumbDir * Math.min(1, t) - (1 - Math.min(1, t)) * 0.12
  const bx = -0.33, by = -0.22, l1 = 0.3 + 0.1 * t, l2 = 0.16 + 0.24 * t
  const kx = bx + Math.sin(a) * l1, ky = by + Math.cos(a) * l1
  const a2 = a * (t > 0.7 ? 0.82 : 0.3)
  add(bx, by, 0.02, kx, ky, 0.05, 0.17, 0.128)
  add(kx, ky, 0.05, kx + Math.sin(a2) * l2, ky + Math.cos(a2) * l2, 0.03, 0.125, 0.112, t > 0.55 ? 1 : 0)
  return bars
}

const out = { z: 0, nail: 0, cuff: 0 }
/** Height at a point in hand units. z is 0 outside the hand. */
export function sample(bars: Bar[], x: number, y: number) {
  let z = -1, nail = 0
  for (let i = 0; i < bars.length; i++) {
    const b = bars[i]
    const px = x - b.ax, py = y - b.ay
    let t = (px * b.dx + py * b.dy) / b.l2
    t = t < 0 ? 0 : t > 1 ? 1 : t
    const qx = px - b.dx * t, qy = py - b.dy * t
    const r = b.r0 + (b.r1 - b.r0) * t, d2 = qx * qx + qy * qy
    if (d2 > r * r) continue
    const h = b.az + b.dz * t + Math.sqrt(r * r - d2) * 0.85
    if (h > z) {
      z = h
      nail = 0
      if (b.nail) {
        const len = Math.sqrt(b.l2), ux = b.dx / len, uy = b.dy / len
        const along = (px * ux + py * uy) - len * 0.86
        const across = px * uy - py * ux
        const e = (along * along) / (r * r * 0.72) + (across * across) / (r * r * 0.36)
        if (e < 1) nail = b.nail
      }
    }
  }
  out.z = z < 0 ? 0 : 0.14 + z * 1.55
  out.nail = nail
  out.cuff = y < -0.92 ? 1 : 0
  return out
}
