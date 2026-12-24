// Every sound is made here from noise and two oscillators. Off until the user turns it on.
let ctx: AudioContext | null = null
let master: GainNode | null = null
let noise: AudioBuffer | null = null
let on = localStorage.getItem('iterum.sound') === 'on'

function ready() {
  if (!on) return null
  if (!ctx) {
    ctx = new AudioContext()
    const squeeze = ctx.createDynamicsCompressor()
    squeeze.threshold.value = -18
    master = ctx.createGain()
    master.gain.value = 0.32
    master.connect(squeeze).connect(ctx.destination)
    noise = ctx.createBuffer(1, ctx.sampleRate, ctx.sampleRate)
    const d = noise.getChannelData(0)
    for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1
  }
  if (ctx.state === 'suspended') void ctx.resume()
  return ctx
}

function tick(at: number, freq: number, gain: number, len = 0.02) {
  const c = ctx!, s = c.createBufferSource(), b = c.createBiquadFilter(), g = c.createGain()
  s.buffer = noise
  b.type = 'bandpass'; b.frequency.value = freq; b.Q.value = 5
  g.gain.setValueAtTime(gain, at)
  g.gain.exponentialRampToValueAtTime(0.0001, at + len)
  s.connect(b).connect(g).connect(master!)
  s.start(at, Math.random() * 0.8, len + 0.02)
}

function thud(at: number, from: number, to: number, gain: number, len = 0.14) {
  const c = ctx!, o = c.createOscillator(), g = c.createGain()
  o.frequency.setValueAtTime(from, at)
  o.frequency.exponentialRampToValueAtTime(to, at + len)
  g.gain.setValueAtTime(gain, at)
  g.gain.exponentialRampToValueAtTime(0.0001, at + len)
  o.connect(g).connect(master!)
  o.start(at); o.stop(at + len + 0.02)
}

export const sound = {
  get on() { return on },
  set(v: boolean) { on = v; localStorage.setItem('iterum.sound', v ? 'on' : 'off'); if (v) this.press() },
  hover() { const c = ready(); if (c) tick(c.currentTime, 4200, 0.12, 0.012) },
  press() { const c = ready(); if (!c) return; const t = c.currentTime; thud(t, 190, 70, 0.5, 0.09); tick(t, 1900, 0.5, 0.025) },
  // a few hundred pins falling over each other: ticks that get denser, then thin out
  wave(len = 0.7) {
    const c = ready(); if (!c) return
    const t = c.currentTime
    for (let i = 0; i < 90; i++) {
      const u = Math.random(), at = t + (u * 0.5 + Math.random() * 0.5) * len
      tick(at, 1400 + u * 4200, 0.05 + 0.13 * Math.sin(Math.PI * (at - t) / len), 0.014)
    }
    thud(t + len * 0.45, 120, 48, 0.35, 0.22)
  },
  done() { const c = ready(); if (!c) return; const t = c.currentTime; [392, 523, 784].forEach((f, i) => { thud(t + i * 0.09, f, f * 0.995, 0.16, 0.42); tick(t + i * 0.09, 2600, 0.3) }) },
  wrong() { const c = ready(); if (!c) return; const t = c.currentTime; thud(t, 150, 96, 0.4, 0.16); thud(t + 0.13, 120, 70, 0.4, 0.2) },
}
