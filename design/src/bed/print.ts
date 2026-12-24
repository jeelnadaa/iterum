// The Minimal look: the same shapes as the pins, printed as dots.
//
// A plain 2D canvas inside the stage, drawn once when the picture changes and never in between.
// There is no WebGL, no loop and no library, so an open window costs nothing.
import type { Engine } from './bed'
import { letters } from './letters'
import { palettes, type Light, type SectionId, type Theme } from './palette'
import { scenes, type Box, type SceneName, type SceneParams } from './scenes'

const PITCH = 11
const REST = 0.22
const clamp = (v: number, a: number, b: number) => (v < a ? a : v > b ? b : v)
const bright = (c: string) => { const n = parseInt(c.slice(1), 16); return (n >> 16) * 0.3 + ((n >> 8) & 255) * 0.59 + (n & 255) * 0.11 }

export class Print implements Engine {
  private cv = document.createElement('canvas')
  private scene: { name: SceneName; params: SceneParams; memo: Record<string, any> } = { name: 'rest', params: {}, memo: {} }
  private light_: Light = palettes.day.home
  private raf = 0
  private size = new ResizeObserver(() => this.wake())
  private ptr = { x: 1e4, y: 1e4, over: false, down: false }
  private X = new Float32Array(0); private Y = this.X; private T = this.X; private K = this.X; private H = this.X
  private cols = 0; private rows = 0
  private frames = 0; private spent = 0

  constructor() { this.cv.setAttribute('aria-hidden', 'true') }

  shape(name: SceneName, params: SceneParams = {}) {
    if (this.scene.name === name) this.scene.params = params
    else this.scene = { name, params, memo: {} }
    this.wake()
  }
  light(section: SectionId, theme: Theme) { this.light_ = palettes[theme][section]; this.wake() }
  go(_x: number, _y: number, swap: () => void) { swap(); this.wake() }
  tap() {}
  ring() {}
  wake() { if (!this.raf) this.raf = requestAnimationFrame(this.draw) }
  stop() { cancelAnimationFrame(this.raf); this.size.disconnect(); this.cv.remove() }
  state() { return { frames: this.frames, awake: !!this.raf, scene: this.scene.name, drawn: this.cols * this.rows, spent: this.spent } }

  /** Bars and blocks answer to the pointer, so those two redraw when it moves over them. */
  private move = (e: PointerEvent) => {
    if (this.scene.name !== 'range' && this.scene.name !== 'city') return
    const r = this.cv.getBoundingClientRect()
    this.ptr.over = e.type !== 'pointerleave'
    this.ptr.x = (e.clientX - r.left) / PITCH - this.cols / 2
    this.ptr.y = this.rows / 2 - (e.clientY - r.top) / PITCH
    this.wake()
  }

  private place(): HTMLElement | null {
    const stage = document.querySelector<HTMLElement>('[data-stage]')
    if (stage && this.cv.parentElement !== stage) {
      this.size.disconnect(); this.size.observe(stage)
      stage.append(this.cv)
      stage.addEventListener('pointermove', this.move, { passive: true }); stage.addEventListener('pointerleave', this.move)
      this.ptr.over = false
    }
    return stage
  }

  private each = (b: Box, fn: (i: number, x: number, y: number) => void) => {
    const { cols, rows } = this, cx = (cols - 1) / 2, cy = (rows - 1) / 2
    const c0 = Math.max(0, Math.ceil(b.x0 + cx)), c1 = Math.min(cols - 1, Math.floor(b.x1 + cx))
    const r0 = Math.max(0, Math.ceil(cy - b.y1)), r1 = Math.min(rows - 1, Math.floor(cy - b.y0))
    for (let r = r0; r <= r1; r++) for (let c = c0; c <= c1; c++) { const i = r * cols + c; fn(i, this.X[i], this.Y[i]) }
  }

  private draw = () => {
    this.raf = 0
    const began = performance.now(), stage = this.place()
    if (!stage) return
    const w = stage.clientWidth, h = stage.clientHeight, cols = Math.floor(w / PITCH), rows = Math.floor(h / PITCH), n = cols * rows
    if (n < 1) return
    if (cols !== this.cols || rows !== this.rows) {
      this.cols = cols; this.rows = rows
      this.X = new Float32Array(n); this.Y = new Float32Array(n); this.T = new Float32Array(n); this.K = new Float32Array(n); this.H = new Float32Array(n)
      for (let i = 0; i < n; i++) { this.X[i] = (i % cols) - (cols - 1) / 2; this.Y[i] = (rows - 1) / 2 - Math.floor(i / cols) }
      this.scene.memo = {}
    }
    const { T, K, H } = this
    T.fill(REST); K.fill(0); H.fill(0)
    const s = this.scene, x1 = cols / 2, y1 = rows / 2
    // Scenes are told that nothing may move and that all their time has passed.
    scenes[s.name]({
      cols, rows, X: this.X, Y: this.Y, T, K, H, stage: { x0: -x1, y0: -y1, x1, y1, cx: 0, cy: 0, w: cols, h: rows },
      time: 99, dt: 1, pointer: this.ptr, calm: true, flat: true, text: letters, each: this.each,
    }, s.params, s.memo)

    const dpr = Math.min(devicePixelRatio, 2), c = this.cv.getContext('2d')!, p = this.light_
    if (this.cv.width !== Math.round(w * dpr) || this.cv.height !== Math.round(h * dpr)) { this.cv.width = Math.round(w * dpr); this.cv.height = Math.round(h * dpr) }
    c.setTransform(dpr, 0, 0, dpr, 0, 0)
    c.clearRect(0, 0, w, h)
    const ox = (w - cols * PITCH) / 2 + PITCH / 2, oy = (h - rows * PITCH) / 2 + PITCH / 2
    const ink = [new Path2D(), new Path2D(), new Path2D()] // ground, shape, accent
    // Shade prints as more ink. Where the shape is lighter than the ground, light does.
    const flip = [bright(p.raised), bright(p.hot)].map((b) => (b < bright(p.pin) ? -1 : 1))
    for (let i = 0; i < n; i++) {
      const q = i % cols, r = (i / cols) | 0, t = T[i], on = Math.max(K[i], H[i])
      const L = q ? T[i - 1] : t, R = q < cols - 1 ? T[i + 1] : t, U = r ? T[i - cols] : t, D = r < rows - 1 ? T[i + cols] : t
      const gx = clamp((R - L) * 0.36, -1, 1), gy = clamp((U - D) * 0.36, -1, 1), lit = (gx * 0.55 - gy * 0.66 + 0.78) / Math.sqrt(1 + gx * gx + gy * gy) - 0.78
      let size: number, which = 0
      if (on > 0.12) {
        which = H[i] >= K[i] || H[i] > 0.5 ? 2 : 1
        size = clamp(0.41 + lit * 0.3 * flip[which - 1], 0.24, 0.56) * Math.sqrt(on)
      } else {
        // a shape throws its shadow down and to the right
        let shade = 0
        for (let k = 1; k <= 4 && q >= k && r >= k; k++) shade = Math.max(shade, T[i - k * cols - k] - t - k * 1.2)
        size = 0.1 + Math.min(0.32, shade * 0.075) + (t > 0.4 ? clamp(0.06 + t * 0.03 - lit * 0.4, 0, 0.36) : 0)
      }
      const x = ox + q * PITCH, y = oy + r * PITCH, rad = size * PITCH
      ink[which].moveTo(x + rad, y); ink[which].arc(x, y, rad, 0, 6.2832)
    }
    c.globalAlpha = 0.34; c.fillStyle = p.floor; c.fill(ink[0])
    c.globalAlpha = 1; c.fillStyle = p.raised; c.fill(ink[1])
    c.fillStyle = p.hot; c.fill(ink[2])
    this.frames++
    this.spent = performance.now() - began
  }
}
