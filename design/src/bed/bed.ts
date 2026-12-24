// What the interface talks to. Behind it is one of two looks that show the same shapes:
//   full     pins.ts, about 14,000 pins in 3D. three.js is only downloaded for this one.
//   minimal  print.ts, the same shapes printed as dots, drawn once.
import type { SectionId, Theme } from './palette'
import { Print } from './print'
import type { SceneName, SceneParams } from './scenes'

export type Look = 'full' | 'minimal'
export interface Engine {
  shape(name: SceneName, params?: SceneParams): void
  light(section: SectionId, theme: Theme, now?: boolean): void
  /** Change the page. swap puts the new one in place. */
  go(x: number, y: number, swap: () => void, quick?: boolean): void
  tap(x: number, y: number, a?: number): void
  ring(a?: number): void
  wake(seconds?: number): void
  stop(): void
  state(): Record<string, unknown>
}

const reduce = matchMedia('(prefers-reduced-motion: reduce)')

/** Can this PC draw 3D? strict also says no when Windows would do it without a graphics card. */
function canDraw(strict: boolean) {
  const gl = document.createElement('canvas').getContext('webgl2', { failIfMajorPerformanceCaveat: strict })
  if (!gl) return false
  const info = gl.getExtension('WEBGL_debug_renderer_info'), card = info ? String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL)) : ''
  gl.getExtension('WEBGL_lose_context')?.loseContext()
  return !(strict && /swiftshader|basic render|llvmpipe|software/i.test(card))
}

class Bed {
  look: Look = 'full'
  forceCalm = false
  /** Called when 3D turns out to be too slow for this PC. */
  slow = () => {}
  private engine: Engine | null = null
  private turn = 0
  private last: { shape: [SceneName, SceneParams]; light: [SectionId, Theme] } = { shape: ['rest', {}], light: ['home', 'day'] }

  /** Nothing should travel: reduced motion, or a look that stands still. */
  get still() { return this.calm || this.look === 'minimal' }
  get calm() { return reduce.matches || this.forceCalm }

  /** Change the look. Gives back the one that is really in use. */
  async use(want: Look, strict = false): Promise<Look> {
    const turn = ++this.turn
    let next: Engine | null = null
    if (want === 'full' && canDraw(strict)) {
      try {
        const { Pins } = await import('./pins')
        if (turn !== this.turn) return this.look
        next = new Pins(() => this.calm, () => this.slow())
      } catch { next = null }
    }
    this.engine?.stop()
    this.look = next ? 'full' : 'minimal'
    document.documentElement.dataset.look = this.look
    this.engine = next ?? new Print()
    this.engine.light(...this.last.light, true)
    this.engine.shape(...this.last.shape)
    return this.look
  }

  shape(name: SceneName, params: SceneParams = {}) { this.last.shape = [name, params]; this.engine?.shape(name, params) }
  light(section: SectionId, theme: Theme, now = false) { this.last.light = [section, theme]; this.engine?.light(section, theme, now) }
  go(x: number, y: number, swap: () => void, quick = false) { this.engine ? this.engine.go(x, y, swap, quick) : swap() }
  tap(x: number, y: number, a = 1) { this.engine?.tap(x, y, a) }
  ring(a = 3) { this.engine?.ring(a) }
  wake(seconds = 0.6) { this.engine?.wake(seconds) }
  state() { return { look: this.look, ...this.engine?.state() } }
}

export const bed = new Bed()
if (import.meta.env.DEV) Object.assign(window, { __bed: bed })
