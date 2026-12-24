// Turns a short label into a grid of ink, so pins and dots can spell it.
export interface Letters { d: Float32Array; w: number; h: number }
const kept = new Map<string, Letters>()
const canvas = document.createElement('canvas')

export function letters(label: string, w: number, h: number, weight = 900): Letters {
  w = Math.max(4, Math.round(w)); h = Math.max(4, Math.round(h))
  const id = `${label}|${w}|${h}|${weight}`
  let hit = kept.get(id)
  if (hit) return hit
  const S = 6, c = canvas.getContext('2d', { willReadFrequently: true })!
  canvas.width = w * S; canvas.height = h * S
  let size = h * S * 1.32
  c.font = `${weight} ${size}px "Science Gothic"`
  const m = c.measureText(label)
  size *= Math.min(1, (w * S * 0.98) / (m.actualBoundingBoxLeft + m.actualBoundingBoxRight), (h * S * 0.98) / (m.actualBoundingBoxAscent + m.actualBoundingBoxDescent))
  c.font = `${weight} ${size}px "Science Gothic"`
  const q = c.measureText(label)
  c.fillStyle = '#fff'
  c.fillText(label, (w * S - q.actualBoundingBoxRight + q.actualBoundingBoxLeft) / 2, (h * S + q.actualBoundingBoxAscent - q.actualBoundingBoxDescent) / 2)
  const px = c.getImageData(0, 0, w * S, h * S).data, d = new Float32Array(w * h)
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    let s = 0
    for (let j = 0; j < S; j++) for (let i = 0; i < S; i++) s += px[((y * S + j) * w * S + x * S + i) * 4 + 3]
    d[y * w + x] = s / (S * S * 255)
  }
  hit = { d, w, h }
  if (document.fonts.check('900 20px "Science Gothic"')) kept.set(id, hit)
  return hit
}
