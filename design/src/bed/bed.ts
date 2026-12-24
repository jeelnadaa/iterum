// The bed: about ten thousand pins drawn in front of the interface.
//
// Panels marked with [data-well] are pressed into it. Pins under a panel drop away and
// are cut off at the panel's surface, so the HTML shows through, and pins around it stand
// in front of it and cast real shadows on it. When the page changes, pins rise through the
// panel, hide it, and sink again to show the next one.
import * as THREE from 'three'
import { palettes, type Light, type SectionId, type Theme } from './palette'
import { scenes, type SceneName, type SceneParams } from './scenes'
import { sound } from './sound'

const CAP = 19000
const MAX_WELLS = 32
const MAX_RIPPLES = 6
const REST = 0.22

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
  text(label: string, w: number, h: number, weight?: number): { d: Float32Array; w: number; h: number }
  each(box: Box, fn: (i: number, x: number, y: number) => void): void
}

interface Ripple { x: number; y: number; t: number; a: number }

const vertexHead = /* glsl */ `
attribute vec2 aAt; attribute vec4 aPin; attribute float aHole; attribute vec3 aForm;
varying vec3 vForm; varying vec4 vPin; varying float vHole; varying float vZ; varying float vUp; varying vec2 vAt;
`
const vertexBody = /* glsl */ `
#include <begin_vertex>
// a bar only has to reach down past its neighbours, which saves drawing hidden walls
transformed.z = position.z < -1.0 ? min(aPin.x, 0.0) - 2.2 : transformed.z + aPin.x;
transformed.xy += aAt;
vPin = aPin; vHole = aHole; vForm = aForm; vZ = transformed.z; vUp = objectNormal.z; vAt = aAt;
if (aHole > 0.5 && aPin.x < -0.9) transformed = vec3(0.0, 0.0, -4000.0);
`

class Bed {
  canvas: HTMLCanvasElement | null = null
  failed = false
  private gl!: THREE.WebGLRenderer
  private world = new THREE.Scene()
  private cam = new THREE.PerspectiveCamera(34, 1, 1, 600)
  private key = new THREE.DirectionalLight(0xffffff, 2.2)
  private sky = new THREE.HemisphereLight(0xffffff, 0xffffff, 1.15)
  private lamp = new THREE.PointLight(0xffffff, 0, 70, 1.2)
  private catcher!: THREE.Mesh
  private mesh!: THREE.Mesh<THREE.InstancedBufferGeometry>
  private caster!: THREE.Mesh<THREE.InstancedBufferGeometry>
  private uni = {
    pinA: { value: new THREE.Color() }, raisedA: { value: new THREE.Color() }, hotA: { value: new THREE.Color() }, floorA: { value: new THREE.Color() },
    uWell: { value: Array.from({ length: MAX_WELLS }, () => new THREE.Vector4(-9, -9, -9, -9)) }, uWells: { value: 0 },
    pinB: { value: new THREE.Color() }, raisedB: { value: new THREE.Color() }, hotB: { value: new THREE.Color() }, floorB: { value: new THREE.Color() },
  }
  private aAt!: THREE.InstancedBufferAttribute
  private aPin!: THREE.InstancedBufferAttribute
  private aHole!: THREE.InstancedBufferAttribute
  private aForm!: THREE.InstancedBufferAttribute

  private W = 1; private Hpx = 1; pitch = 13
  private cols = 0; private rows = 0; private n = 0
  private X = new Float32Array(CAP); private Y = new Float32Array(CAP)
  private h = new Float32Array(CAP); private v = new Float32Array(CAP)
  private ink = new Float32Array(CAP); private hot = new Float32Array(CAP); private mix = new Float32Array(CAP)
  private T = new Float32Array(CAP); private K = new Float32Array(CAP); private H = new Float32Array(CAP)
  private T0 = new Float32Array(CAP); private K0 = new Float32Array(CAP); private H0 = new Float32Array(CAP)
  private far = new Float32Array(CAP)      // distance from where the page change began
  private hole = new Uint8Array(CAP)
  private nearD = new Float32Array(CAP); private nearW = new Int8Array(CAP)

  private wells: { el: Element; energy: number; want: number }[] = []
  private wellSig = ''
  private stageEl: Element | null = null
  private stage: Box = { x0: 0, y0: 0, x1: 1, y1: 1, cx: 0, cy: 0, w: 1, h: 1 }

  private scene: { name: SceneName; params: SceneParams; memo: Record<string, any>; t0: number } = { name: 'rest', params: {}, memo: {}, t0: 0 }
  private pending: { name: SceneName; params: SceneParams } | null = null
  private section: SectionId = 'home'; private theme: Theme = 'day'

  private change: { x: number; y: number; t: number; swapped: boolean; swap: () => void; reach: number; dur: number } | null = null
  private ripples: Ripple[] = []
  private ptr = { x: 0, y: 0, px: -1e4, py: -1e4, over: false, down: false, dome: 0, press: 0, tx: 0, ty: 0 }
  private tilt = 0; private lean = 0
  private squash = 0; squashWant = 0
  private last = 0; private awake = 0; private raf = 0
  calm = matchMedia('(prefers-reduced-motion: reduce)').matches
  forceCalm = false
  private texts = new Map<string, { d: Float32Array; w: number; h: number }>()
  private textCanvas = document.createElement('canvas')
  frames = 0

  get still() { return this.calm || this.forceCalm }

  mount(canvas: HTMLCanvasElement) {
    this.canvas = canvas
    try {
      this.gl = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: 'high-performance' })
    } catch {
      this.failed = true
      document.documentElement.dataset.flat = 'true'
      return
    }
    const gl = this.gl
    gl.setClearColor(0, 0)
    gl.toneMapping = THREE.NoToneMapping
    gl.shadowMap.enabled = true
    gl.shadowMap.type = THREE.PCFShadowMap

    this.build()
    this.key.position.set(-46, 62, 74)
    this.key.castShadow = true
    this.key.shadow.mapSize.set(2048, 2048)
    this.key.shadow.bias = -0.0006
    this.key.shadow.normalBias = 0.06
    this.key.shadow.radius = 3
    this.world.add(this.key, this.key.target, this.sky, this.lamp, this.catcher, this.mesh, this.caster)

    addEventListener('resize', () => { this.resize(); this.wake() })
    addEventListener('pointermove', (e) => { this.ptr.px = e.clientX; this.ptr.py = e.clientY; this.wake(1.2) }, { passive: true })
    document.addEventListener('pointerleave', () => { this.ptr.px = -1e4; this.wake() })
    addEventListener('pointerdown', (e) => { this.ptr.down = true; this.tap(e.clientX, e.clientY, (e.target as Element)?.closest?.('button,a,[role=option],label') ? 1 : 0.7) })
    addEventListener('pointerup', () => { this.ptr.down = false; this.wake() })
    addEventListener('scroll', () => this.wake(), { capture: true, passive: true })
    matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change', (e) => { this.calm = e.matches })
    new MutationObserver(() => this.wake()).observe(document.getElementById('root')!, { childList: true, subtree: true })
    document.addEventListener('visibilitychange', () => { if (!document.hidden) this.wake() })
    this.resize()
    this.recolour(true)
    this.wake(2)
  }

  private build() {
    // one pin: a squircle bar with a soft lip, top at z = 0
    const N = 12, half = 0.474, deep = 9, e = 3.6
    const rings: [number, number][] = [[1, -deep], [1, -0.17], [0.82, 0]]
    const pos: number[] = [], nor: number[] = [], idx: number[] = []
    const up = [0, 0.12, 1]
    rings.forEach(([s, z], r) => {
      for (let i = 0; i < N; i++) {
        const a = ((i + 0.5) / N) * Math.PI * 2, c = Math.cos(a), q = Math.sin(a)
        const k = Math.pow(Math.abs(c) ** e + Math.abs(q) ** e, -1 / e)
        pos.push(c * k * half * s, q * k * half * s, z)
        const nx = Math.sign(c) * Math.abs(c * k) ** (e - 1), ny = Math.sign(q) * Math.abs(q * k) ** (e - 1), l = Math.hypot(nx, ny), f = Math.sqrt(1 - up[r] ** 2)
        nor.push((nx / l) * f, (ny / l) * f, up[r])
      }
    })
    for (let r = 0; r < rings.length - 1; r++) for (let i = 0; i < N; i++) {
      const a = r * N + i, b = r * N + ((i + 1) % N), c = a + N, d = b + N
      idx.push(a, b, c, b, d, c)
    }
    pos.push(0, 0, 0.012); nor.push(0, 0, 1)
    const top = (rings.length - 1) * N, mid = rings.length * N
    for (let i = 0; i < N; i++) idx.push(top + i, top + ((i + 1) % N), mid)
    const g = new THREE.InstancedBufferGeometry()
    g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3))
    g.setAttribute('normal', new THREE.Float32BufferAttribute(nor, 3))
    g.setIndex(idx)
    this.aAt = new THREE.InstancedBufferAttribute(new Float32Array(CAP * 2), 2)
    this.aAt.setUsage(THREE.DynamicDrawUsage)
    this.aPin = new THREE.InstancedBufferAttribute(new Float32Array(CAP * 4), 4)
    this.aHole = new THREE.InstancedBufferAttribute(new Float32Array(CAP), 1)
    this.aForm = new THREE.InstancedBufferAttribute(new Float32Array(CAP * 3), 3)
    this.aForm.setUsage(THREE.DynamicDrawUsage)
    g.setAttribute('aForm', this.aForm)
    this.aPin.setUsage(THREE.DynamicDrawUsage); this.aHole.setUsage(THREE.DynamicDrawUsage)
    g.setAttribute('aAt', this.aAt); g.setAttribute('aPin', this.aPin); g.setAttribute('aHole', this.aHole)

    const mat = new THREE.MeshPhongMaterial({ specular: 0x2a2a2a, shininess: 26 })
    mat.onBeforeCompile = (s) => {
      Object.assign(s.uniforms, this.uni)
      s.vertexShader = vertexHead + s.vertexShader.replace('#include <begin_vertex>', vertexBody)
      s.fragmentShader = /* glsl */ `
        varying vec3 vForm; varying vec4 vPin; varying float vHole; varying float vZ; varying float vUp; varying vec2 vAt;
        uniform vec4 uWell[${MAX_WELLS}]; uniform int uWells;
        uniform vec3 pinA, raisedA, hotA, floorA, pinB, raisedB, hotB, floorB;
      ` + s.fragmentShader
        .replace('#include <clipping_planes_fragment>', `#include <clipping_planes_fragment>
          if (vZ < 0.0) {
            if (vHole > 0.5 || vPin.x < 0.0) discard;
            // a pin beside a panel is cut off where the panel begins
            for (int i = 0; i < uWells; i++) { vec4 w = uWell[i]; vec2 p = gl_FragCoord.xy; if (p.x > w.x && p.y > w.y && p.x < w.z && p.y < w.w) discard; }
          }`)
        .replace('#include <normal_fragment_maps>', `#include <normal_fragment_maps>
          normal = normalize(normal + (viewMatrix * vec4(-vForm.xy * 0.2, 0.0, 0.0)).xyz * smoothstep(0.3, 0.9, vUp));`)
        .replace('#include <color_fragment>', `
          vec3 pinC = mix(pinA, pinB, vPin.w), raC = mix(raisedA, raisedB, vPin.w), hoC = mix(hotA, hotB, vPin.w), flC = mix(floorA, floorB, vPin.w);
          vec3 topC = mix(mix(pinC, raC, vPin.y), hoC, vPin.z);
          // each pin is moulded slightly differently
          float grain = fract(sin(dot(vAt, vec2(12.9898, 78.233))) * 43758.5453);
          topC *= 0.965 + 0.07 * grain;
          // light the whole relief, not only single pins, so shapes look sculpted
          vec3 rn = normalize(vec3(-vForm.xy * 0.42, 1.0)); vec3 rl = normalize(vec3(-0.55, 0.66, 0.78));
          topC *= clamp(1.0 + (dot(rn, rl) - rl.z) * 0.95, 0.5, 1.34);
          topC *= 1.0 / (1.0 + vForm.z * 0.2);
          // light dies between the bars
          float deep = smoothstep(-2.6, 0.5, vZ - vPin.x * 0.35);
          vec3 sideC = mix(flC, topC * 0.86, deep * 0.92);
          diffuseColor.rgb = mix(sideC, topC, smoothstep(0.25, 0.8, vUp));
        `)
    }
    this.mesh = new THREE.Mesh(g, mat)
    this.mesh.frustumCulled = false
    this.mesh.receiveShadow = true
    const depth = new THREE.MeshDepthMaterial({ depthPacking: THREE.RGBADepthPacking })
    depth.onBeforeCompile = (s) => {
      s.vertexShader = 'attribute vec2 aAt; attribute vec4 aPin;\n' + s.vertexShader.replace('#include <begin_vertex>', '#include <begin_vertex>\ntransformed.z += aPin.x; transformed.xy += aAt;')
    }
    // Shadows come from plain four-sided bars, which cost a sixth of the real pins.
    const q = 0.445, box = new THREE.InstancedBufferGeometry()
    box.setAttribute('position', new THREE.Float32BufferAttribute([-q, -q, 0, q, -q, 0, q, q, 0, -q, q, 0, -q, -q, -deep, q, -q, -deep, q, q, -deep, -q, q, -deep], 3))
    box.setIndex([0, 1, 2, 0, 2, 3, 4, 5, 1, 4, 1, 0, 5, 6, 2, 5, 2, 1, 6, 7, 3, 6, 3, 2, 7, 4, 0, 7, 0, 3])
    box.setAttribute('aAt', this.aAt); box.setAttribute('aPin', this.aPin)
    const none = new THREE.MeshBasicMaterial({ colorWrite: false, depthWrite: false, depthTest: false })
    none.onBeforeCompile = (s) => { s.vertexShader = s.vertexShader.replace('#include <project_vertex>', '#include <project_vertex>\ngl_Position = vec4(2.0, 2.0, 2.0, 1.0);') }
    this.caster = new THREE.Mesh(box, none)
    this.caster.frustumCulled = false
    this.caster.castShadow = true
    this.caster.customDepthMaterial = depth

    // Catches the pins' shadows on the panels. Everything else about it is invisible.
    this.catcher = new THREE.Mesh(new THREE.PlaneGeometry(400, 400), new THREE.ShadowMaterial({ opacity: 0.2 }))
    this.catcher.receiveShadow = true
    this.catcher.position.z = 0.01
  }

  private resize() {
    this.W = innerWidth; this.Hpx = innerHeight
    this.gl.setPixelRatio(Math.min(devicePixelRatio, [1.5, 1.15, 0.9][this.level]))
    this.gl.setSize(this.W, this.Hpx, false)
    this.pitch = Math.max(10.5, Math.sqrt((this.W * this.Hpx * 1.24) / (CAP * 0.95)))
    const seenH = this.Hpx / this.pitch
    this.cam.aspect = this.W / this.Hpx
    this.cam.position.set(0, 0, seenH / 2 / Math.tan((this.cam.fov * Math.PI) / 360))
    this.cam.updateProjectionMatrix()
    const cols = Math.min(Math.ceil(this.W / this.pitch) + 10, 300)
    const rows = Math.min(Math.ceil(seenH) + 12, Math.floor(CAP / cols))
    if (cols !== this.cols || rows !== this.rows) {
      this.cols = cols; this.rows = rows; this.n = cols * rows
      for (let r = 0, i = 0; r < rows; r++) for (let c = 0; c < cols; c++, i++) {
        this.X[i] = c - (cols - 1) / 2
        this.Y[i] = (rows - 1) / 2 - r
        this.h[i] = 0; this.v[i] = 0
      }
    }
    const s = this.key.shadow.camera, w = cols / 2 + 6, hh = rows / 2 + 10
    s.left = -w; s.right = w; s.top = hh; s.bottom = -hh; s.near = 1; s.far = 260
    s.updateProjectionMatrix()
    this.wellSig = ''
  }

  /** Screen pixels to pins, on the surface of the bed. */
  toPins(px: number, py: number): [number, number] {
    const v = new THREE.Vector3((px / this.W) * 2 - 1, 1 - (py / this.Hpx) * 2, 0.5).unproject(this.cam)
    const p = this.cam.position, k = -p.z / (v.z - p.z)
    return [p.x + (v.x - p.x) * k, p.y + (v.y - p.y) * k]
  }

  private box(el: Element): Box {
    const r = el.getBoundingClientRect()
    const [x0, y1] = this.toPins(r.left, r.top), [x1, y0] = this.toPins(r.right, r.bottom)
    return { x0, y0, x1, y1, cx: (x0 + x1) / 2, cy: (y0 + y1) / 2, w: x1 - x0, h: y1 - y0 }
  }

  /** Which pins are under a panel, and how far the others are from one. */
  private survey() {
    const els = [...document.querySelectorAll('[data-well]')].filter((e) => (e as HTMLElement).checkVisibility?.() ?? true)
    let sig = this.tilt.toFixed(3) + this.lean.toFixed(3)
    const rects = els.map((e) => { const r = e.getBoundingClientRect(); sig += `|${r.left | 0},${r.top | 0},${r.right | 0},${r.bottom | 0}`; return r })
    this.stageEl = document.querySelector('[data-stage]')
    if (this.stageEl) this.stage = this.box(this.stageEl)
    const old = this.wells
    this.wells = els.map((el) => old.find((w) => w.el === el) ?? { el, energy: 0, want: 0 })
    if (sig === this.wellSig) return
    this.wellSig = sig
    const dpr = this.gl.getPixelRatio(), u = this.uni.uWell.value
    rects.slice(0, MAX_WELLS).forEach((r, i) => u[i].set(r.left * dpr, (this.Hpx - r.bottom) * dpr, r.right * dpr, (this.Hpx - r.top) * dpr))
    this.uni.uWells.value = Math.min(MAX_WELLS, rects.length)
    const m = new THREE.Matrix4().multiplyMatrices(this.cam.projectionMatrix, this.cam.matrixWorldInverse).elements
    const hw = this.W / 2, hh = this.Hpx / 2, half = this.pitch * 0.06, near = this.pitch * 3.2
    for (let i = 0; i < this.n; i++) {
      const x = this.X[i], y = this.Y[i], w = m[3] * x + m[7] * y + m[15]
      const sx = hw + ((m[0] * x + m[4] * y + m[12]) / w) * hw, sy = hh - ((m[1] * x + m[5] * y + m[13]) / w) * hh
      let hole = 0, d = 1e4, which = -1
      for (let k = 0; k < rects.length; k++) {
        const r = rects[k]
        const dx = Math.max(r.left - sx, sx - r.right), dy = Math.max(r.top - sy, sy - r.bottom)
        if (dx < half && dy < half) { hole = 1; d = 0; which = k; break }
        const q = Math.hypot(Math.max(dx, 0), Math.max(dy, 0))
        if (q < d) { d = q; which = k }
      }
      this.hole[i] = hole
      this.nearD[i] = d < near ? d / this.pitch : 99
      this.nearW[i] = which
    }
  }

  private text(label: string, w: number, h: number, weight = 900) {
    w = Math.max(4, Math.round(w)); h = Math.max(4, Math.round(h))
    const id = `${label}|${w}|${h}|${weight}`
    let hit = this.texts.get(id)
    if (hit) return hit
    const S = 6, cv = this.textCanvas, c = cv.getContext('2d', { willReadFrequently: true })!
    cv.width = w * S; cv.height = h * S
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
    if (document.fonts.check('900 20px "Science Gothic"')) this.texts.set(id, hit)
    return hit
  }

  private each(b: Box, fn: (i: number, x: number, y: number) => void) {
    const cx = (this.cols - 1) / 2, cy = (this.rows - 1) / 2
    const c0 = Math.max(0, Math.ceil(b.x0 + cx)), c1 = Math.min(this.cols - 1, Math.floor(b.x1 + cx))
    const r0 = Math.max(0, Math.ceil(cy - b.y1)), r1 = Math.min(this.rows - 1, Math.floor(cy - b.y0))
    for (let r = r0; r <= r1; r++) for (let c = c0; c <= c1; c++) { const i = r * this.cols + c; fn(i, this.X[i], this.Y[i]) }
  }

  private draw(now: number, dt: number) {
    const { T, K, H, n } = this
    T.fill(REST, 0, n); K.fill(0, 0, n); H.fill(0, 0, n)
    const s = this.scene
    return scenes[s.name]({
      cols: this.cols, rows: this.rows, X: this.X, Y: this.Y, T, K, H, stage: this.stage, time: now - s.t0, dt,
      pointer: { x: this.ptr.x, y: this.ptr.y, over: this.ptr.over, down: this.ptr.down }, calm: this.still,
      text: (a, b, c, d) => this.text(a, b, c, d), each: (b, f) => this.each(b, f),
    }, s.params, s.memo)
  }

  // ---- what the interface calls -------------------------------------------------

  /** Shape the bed. The same name keeps its memory, so poses blend from where they are. */
  shape(name: SceneName, params: SceneParams = {}) {
    if (this.change && !this.change.swapped) { this.pending = { name, params }; return }
    if (this.scene.name === name) this.scene.params = params
    else this.scene = { name, params, memo: {}, t0: this.last || performance.now() / 1000 }
    this.wake(2)
  }

  light(section: SectionId, theme: Theme, now = false) {
    this.section = section; this.theme = theme
    this.recolour(now)
  }

  private recolour(now: boolean) {
    const p: Light = palettes[this.theme][this.section], u = this.uni
    if (this.failed || !this.gl) return
    // The colour being replaced becomes A, the new one is B, and each pin turns over on its own.
    u.pinA.value.copy(u.pinB.value); u.raisedA.value.copy(u.raisedB.value); u.hotA.value.copy(u.hotB.value); u.floorA.value.copy(u.floorB.value)
    u.pinB.value.set(p.pin); u.raisedB.value.set(p.raised); u.hotB.value.set(p.hot); u.floorB.value.set(p.floor)
    this.mix.fill(now ? 1 : 0)
    this.wake(1.5)
  }

  /** Wipe the bed flat from a point, run swap, then raise the new page. */
  go(px: number, py: number, swap: () => void, quick = false) {
    if (this.failed || !this.gl || this.still || document.hidden) { swap(); this.mix.fill(1); this.wake(); return }
    if (this.change && !this.change.swapped) { this.change.swapped = true; this.change.swap() }
    const [x, y] = this.toPins(px, py)
    let reach = 0
    for (let i = 0; i < this.n; i++) { const d = Math.hypot(this.X[i] - x, this.Y[i] - y); this.far[i] = d; if (d > reach) reach = d }
    this.T0.set(this.T); this.K0.set(this.K); this.H0.set(this.H)
    this.change = { x, y, t: 0, swapped: false, swap, reach, dur: quick ? 0.27 : 0.36 }
    sound.wave(quick ? 0.6 : 0.8)
    this.wake(2)
  }

  tap(px: number, py: number, a = 1) {
    if (this.failed || !this.gl) return
    const [x, y] = this.toPins(px, py)
    this.ripples.push({ x, y, t: 0, a })
    if (this.ripples.length > MAX_RIPPLES) this.ripples.shift()
    this.wake(1.6)
  }

  /** A celebration: one big ring from the middle of the stage. */
  ring(a = 3) { this.ripples.push({ x: this.stage.cx, y: this.stage.cy, t: 0, a }); this.wake(2) }

  wake(seconds = 0.6) {
    if (this.failed || !this.gl) return
    this.awake = Math.max(this.awake, performance.now() / 1000 + seconds)
    if (!this.raf) { this.last = performance.now() / 1000; this.raf = requestAnimationFrame(this.frame) }
  }

  // ---- one frame ----------------------------------------------------------------

  /** On a slow graphics card, draw fewer pixels and refresh shadows less often. Pins stay in step. */
  private pace(gap: number) {
    if (gap > 0.2 || gap <= 0) return
    this.gap += (gap - this.gap) * 0.06
    if (this.gap > 0.024 && this.level < 2 && this.frames - this.changed > 50) { this.level++; this.changed = this.frames; this.gap = 0.0167; this.resize() }
  }
  private gap = 0.0167; private level = 0; private changed = 0

  private frame = (ms: number) => {
    this.pace(ms / 1000 - this.last)
    const now = ms / 1000, dt = Math.min(1 / 30, Math.max(1 / 240, now - this.last))
    this.last = now
    this.raf = 0
    const still = this.still, p = this.ptr, ch = this.change

    // page change
    let f1 = 1e9, f2 = 1e9, cover = false, bend = 0
    if (ch) {
      ch.t += dt
      const u1 = ch.t / ch.dur, hold = ch.dur * 1.06
      f1 = ch.reach * Math.min(1.1, u1 * (0.55 + 0.55 * u1)) + 2
      if (!ch.swapped && ch.t > hold) {
        ch.swapped = true
        ch.swap()
        if (this.pending) { const q = this.pending; this.pending = null; this.shape(q.name, q.params) }
        this.wellSig = ''
      }
      f2 = ch.swapped ? ch.reach * Math.min(1.1, ((ch.t - hold - 0.05) / ch.dur) * 1.05) : -1
      cover = true
      bend = Math.sin(Math.PI * Math.min(1, ch.t / (ch.dur * 2.3)))
      if (ch.t > ch.dur * 2.5) { this.change = null; cover = false; f1 = f2 = 1e9; bend = 0 }
      this.awake = Math.max(this.awake, now + 0.8)
    }

    // camera: leans over the bed while it re-forms, and follows the pointer a little
    const inside = p.px > -1e3
    const tx = inside && !still ? (p.px / this.W - 0.5) : 0, ty = inside && !still ? (p.py / this.Hpx - 0.5) : 0
    p.tx += (tx - p.tx) * Math.min(1, dt * 3); p.ty += (ty - p.ty) * Math.min(1, dt * 3)
    this.tilt = 0.075 + p.ty * 0.022 + bend * 0.2
    this.lean = p.tx * -0.03
    const D = (this.Hpx / this.pitch / 2 / Math.tan((this.cam.fov * Math.PI) / 360)) * (1 - bend * 0.07)
    this.cam.position.set(Math.sin(this.lean) * D, -Math.sin(this.tilt) * D, Math.cos(this.tilt) * Math.cos(this.lean) * D)
    this.cam.lookAt(0, 0, 0)
    this.cam.updateMatrixWorld()
    this.survey()

    // pointer on the bed
    const [mx, my] = inside ? this.toPins(p.px, p.py) : [1e4, 1e4]
    p.x = mx; p.y = my
    const under = inside ? document.elementFromPoint(p.px, p.py) : null
    p.over = !!under && !under.closest('[data-well],dialog,[popover]')
    p.dome += ((p.over && !still ? 1 : 0) - p.dome) * Math.min(1, dt * 9)
    p.press += ((p.down && p.over ? 1 : 0) - p.press) * Math.min(1, dt * 22)
    const hovered = under?.closest('[data-well]'), focused = document.activeElement?.matches(':focus-visible') ? document.activeElement.closest('[data-well]') : null
    let lively = false
    for (const w of this.wells) {
      w.want = (w.el === hovered || w.el === focused) && !still ? 1 : 0
      w.energy += (w.want - w.energy) * Math.min(1, dt * 11)
      if (Math.abs(w.want - w.energy) > 0.01) lively = true
    }
    for (const r of this.ripples) r.t += dt
    this.ripples = this.ripples.filter((r) => r.t < 1.7)
    this.squash += (this.squashWant - this.squash) * Math.min(1, dt * 10)

    const moving = this.draw(now, dt)

    // every pin is a small spring
    const { X, Y, h, v, T, K, H, T0, K0, H0, ink, hot, mix, far, hole, nearD, nearW } = this
    const k = 230, c = 19, fast = Math.min(1, dt * 13), turn = Math.min(1, dt * 11), rs = this.ripples, big = this.squash
    let energy = 0
    for (let i = 0; i < this.n; i++) {
      const x = X[i], y = Y[i]
      let t: number, ki: number, hi: number
      const cov = cover && far[i] < f1 && far[i] >= f2
      const fresh = !cover || far[i] < f2
      if (fresh) { t = T[i]; ki = K[i]; hi = H[i] } else { t = T0[i]; ki = K0[i]; hi = H0[i] }
      if (hole[i]) t = -4
      else {
        if (nearD[i] < 3) { const w = this.wells[nearW[i]]; if (w && w.energy > 0.01) t += w.energy * 1.5 * (1 - nearD[i] / 3) }
        if (p.dome > 0.01) { const dx = x - mx, dy = y - my, d2 = dx * dx + dy * dy; if (d2 < 90) t += (1.15 * p.dome - 3.4 * p.press) * Math.exp(-d2 / 15) }
      }
      if (big > 0.002) { t = t * (1 - big) + (hole[i] ? 0.9 : REST) * big; ki *= 1 - big * (1 - hi); }
      if (cov) { if (hole[i] && h[i] < -0.4) { h[i] = -0.4; v[i] = 0 } t = 1.05; ki = 0; hi = 0; const e = f1 - far[i]; if (e < 10) t += 2 * (1 - e / 10) }
      else if (cover && fresh) { const e = f2 - far[i]; if (e < 7 && !hole[i]) t += 1.7 * (1 - e / 7) }
      for (let q = 0; q < rs.length; q++) {
        const r = rs[q], dx = x - r.x, dy = y - r.y, d = Math.sqrt(dx * dx + dy * dy), e = (d - r.t * 52) / 3.1
        if (e > -2.6 && e < 2.6 && !hole[i]) t += r.a * 2 * Math.exp(-e * e - r.t * 2.3 - d * 0.012)
      }
      if (still) { h[i] = t; v[i] = 0 } else { v[i] += ((t - h[i]) * k - v[i] * c) * dt; h[i] += v[i] * dt }
      ink[i] += (ki - ink[i]) * fast; hot[i] += (hi - hot[i]) * fast
      if (mix[i] < 1 && (!cover || far[i] < f1)) mix[i] = Math.min(1, mix[i] + turn * (1.02 - mix[i]) + 0.004)
      energy += Math.abs(v[i])
    }
    // Only pins you can see are sent to the graphics card. Under a panel that is none of them.
    const a = this.aPin.array as Float32Array, ho = this.aHole.array as Float32Array, at = this.aAt.array as Float32Array
    const fo = this.aForm.array as Float32Array, C = this.cols, last = this.n - C
    let m = 0
    for (let i = 0; i < this.n; i++) {
      if (hole[i] && h[i] < 0) continue
      const o = m * 4
      a[o] = h[i]; a[o + 1] = ink[i]; a[o + 2] = hot[i]; a[o + 3] = mix[i]
      at[m * 2] = X[i]; at[m * 2 + 1] = Y[i]; ho[m] = hole[i]
      const j = m++ * 3
      if (i < C || i >= last) { fo[j] = fo[j + 1] = fo[j + 2] = 0; continue }
      const l = h[i - 1], r = h[i + 1], up = h[i - C], dn = h[i + C], me = h[i]
      const L = l < 0 ? me : l, R = r < 0 ? me : r, U = up < 0 ? me : up, B = dn < 0 ? me : dn
      const gx = (R - L) * 0.5, gy = (U - B) * 0.5, oc = (L + R + U + B) * 0.25 - me
      fo[j] = gx > 2.4 ? 2.4 : gx < -2.4 ? -2.4 : gx; fo[j + 1] = gy > 2.4 ? 2.4 : gy < -2.4 ? -2.4 : gy; fo[j + 2] = oc > 0 ? oc : 0
    }
    this.mesh.geometry.instanceCount = this.caster.geometry.instanceCount = m
    for (const b of [this.aForm, this.aPin, this.aHole, this.aAt]) { b.addUpdateRange(0, m * b.itemSize); b.needsUpdate = true }

    // light: low sun by day, by night the pointer carries a lamp
    const nightly = this.theme === 'night'
    this.key.intensity += ((nightly ? 1.7 : 2.0) - this.key.intensity) * turn
    this.sky.intensity += ((nightly ? 0.95 : 1.55) - this.sky.intensity) * turn
    this.lamp.intensity += ((inside ? (nightly ? 260 : 60) : 0) - this.lamp.intensity) * turn
    if (inside) this.lamp.position.lerp(new THREE.Vector3(mx, my, 9), Math.min(1, dt * 14))
    ;(this.catcher.material as THREE.ShadowMaterial).opacity = nightly ? 0.42 : 0.2

    if (moving || lively || energy > this.n * 0.012 || rs.length || Math.abs(this.squashWant - this.squash) > 0.004) this.awake = Math.max(this.awake, now + 0.25)
    const more = now < this.awake && !document.hidden
    // the last frame before sleep always gets fresh shadows
    this.gl.shadowMap.autoUpdate = false
    this.gl.shadowMap.needsUpdate = this.level < 2 || !more || this.frames % 2 === 0
    this.gl.render(this.world, this.cam)
    this.frames++
    if (more) this.raf = requestAnimationFrame(this.frame)
  }

  state() { return { cols: this.cols, rows: this.rows, pitch: this.pitch, wells: this.wells.length, frames: this.frames, awake: !!this.raf, level: this.level, drawn: this.mesh?.geometry.instanceCount, scene: this.scene.name, hands: this.stage } }
}

export const bed = new Bed()
;(window as any).__bed = bed
