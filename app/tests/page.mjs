// Starts the real Iterum on a PC that exists only in a folder, and drives its window.
import { spawn, execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, existsSync, mkdirSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { chromium } from 'playwright-core'

const root = resolve(import.meta.dirname, '../..')
const exe = process.env.ITERUM_EXE ?? join(root, 'target/debug/iterum.exe')
const maker = process.env.ITERUM_MADE_UP ?? join(root, 'target/debug/examples/made_up.exe')
const shots = process.env.ITERUM_SHOTS
if (shots) mkdirSync(shots, { recursive: true })

/** Two made-up PCs: `old.json` is full of things, `new.json` is fresh. */
export function madeUp() {
  for (const f of [exe, maker]) if (!existsSync(f)) throw new Error(`${f} is missing. Build it first, see docs/TESTING.md`)
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'iterum-window-')))
  execFileSync(maker, ['make', dir])
  return { dir, clear: () => { execFileSync(maker, ['clear', dir]); rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 }) } }
}

/** Windows ignores the variable for programs that run as administrator, as everything does on GitHub. There, check.yml sets the same as a policy. */
export async function start(dir, pc, args = []) {
  const p = spawn(exe, args, { env: { ...process.env, ITERUM_MACHINE: join(dir, pc + '.json'), ITERUM_DATA: join(dir, pc + '-data'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=0` }, stdio: ['ignore', 'ignore', 'pipe'] })
  const app = new App(p, pc, join(dir, pc + '-data/window/EBWebView/DevToolsActivePort'))
  p.stderr.on('data', (x) => (app.said += x))
  p.on('exit', (code, signal) => app.tell(`Iterum ended with ${code ?? signal}`))
  await app.connect()
  return app
}

class App {
  wrong = []
  said = ''
  constructor(process, name, port) { Object.assign(this, { process, name, port }); rmSync(port, { force: true }) }
  /** When something dies, say what. Everything after it fails for the same reason. */
  tell(what) { if (!this.closing) console.log(`!! ${new Date().toISOString()} ${this.name}: ${what}. ${this.said.slice(-2000)}`) }
  /** Finds the window, also a second time when it had to be made anew. */
  async connect() {
    const p = this.process, where = this.port
    let browser
    for (let i = 0; !browser; i++) {
      if (p.exitCode !== null || i > 120) { p.kill(); throw new Error(`Iterum did not open its window${existsSync(where) ? '' : ', or it can’t be reached'}. ${this.said}`) }
      await sleep(500)
      let port = 0
      try { port = +readFileSync(where, 'utf8').split('\n')[0] } catch { continue }
      browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 15000 }).catch(() => null)
      if (browser && !browser.contexts()[0]?.pages()[0]) { await browser.close(); browser = null }
    }
    const page = browser.contexts()[0].pages()[0]
    page.setDefaultTimeout(30000)
    Object.assign(this, { page, browser })
    page.on('crash', () => this.tell('the page crashed')); page.on('close', () => this.tell('the page closed')); browser.on('disconnected', () => this.tell('the browser part is gone'))
    page.on('pageerror', (e) => this.wrong.push(`${page.url()}: ${e.stack ?? e}`))
    page.on('console', (m) => { if (m.type() === 'error') this.wrong.push(`${page.url()}: ${m.text()}`) })
    // `ITERUM_SLOW=6` makes the page six times slower, much like the machines of GitHub.
    if (process.env.ITERUM_SLOW) await (await page.context().newCDPSession(page)).send('Emulation.setCPUThrottlingRate', { rate: +process.env.ITERUM_SLOW })
    await page.locator('h1').first().waitFor()
  }
  /** Gives back what ends the browser part of this window, and of no other, as if it had crashed. */
  breaker() {
    const list = JSON.parse(execFileSync('powershell', ['-NoProfile', '-Command', `ConvertTo-Json @(Get-CimInstance Win32_Process -Filter "ParentProcessId=${this.process.pid} and Name='msedgewebview2.exe'" | ForEach-Object ProcessId)`], { encoding: 'utf8' }))
    if (!list.length) throw new Error('There is no browser part')
    return () => { for (const id of list) process.kill(id) }
  }
  get dialog() { return this.page.locator('dialog[open]').last() }
  title() { return this.page.locator('main h1 .vh, .welcome h1 .vh').first().textContent() }
  async titled(what) { for (let i = 0; i < 240; i++) { const t = await this.title().catch(() => ''); if (what instanceof RegExp ? what.test(t) : t?.includes(what)) return t; await sleep(250) } throw new Error(`The page says “${await this.title()}”, not “${what}”. ${(await this.page.locator('body').innerText()).slice(0, 1500)}`) }
  press(name, where = this.page) { return where.getByRole('button', { name }).first().click() }
  /** What a person would choose in the next file dialogs of Windows. */
  answer(...paths) { return this.page.evaluate((p) => window.answers.push(...p), paths) }
  ask(cmd, args = {}) { return this.page.evaluate(([cmd, args]) => window.__TAURI_INTERNALS__.invoke('call', { cmd, args }), [cmd, args]) }
  /** Does something that starts work, and waits for the end of that work. */
  async work(kind, start) {
    const was = (await this.ask('job'))?.id
    await start()
    for (let i = 0; i < 1200; i++) { const j = await this.ask('job'); if (j && j.id !== was && j.kind === kind && j.ended) return j; await sleep(200) }
    throw new Error(`“${kind}” never ended. ${JSON.stringify(await this.ask('job'))}`)
  }
  async go(path, wait = 0) { await this.page.evaluate((h) => { location.hash = '#/' + h }, path); if (wait) await sleep(wait) }
  async shot(name) { if (shots) await this.page.screenshot({ path: join(shots, `${name}.png`), scale: 'css' }) }
  size(width, height) { return this.page.setViewportSize({ width, height }) }
  async close() { this.closing = true; await this.browser.close().catch(() => {}); this.process.kill(); await Promise.race([new Promise((r) => (this.process.exitCode !== null ? r() : this.process.once('exit', r))), sleep(5000)]) }
}

/** What can be wrong with any page, whatever is on it. */
export const look = (page) => page.evaluate(async () => {
  // Colours that are still fading say nothing. What moves for ever, or with the scrollbar, is not waited for.
  for (const end = performance.now() + 3000; performance.now() < end && document.getAnimations().some((a) => a.playState === 'running' && a.timeline instanceof DocumentTimeline && a.effect?.getComputedTiming().endTime !== Infinity);) await new Promise((r) => setTimeout(r, 50))
  // Every colour of the design has a value in the built program too.
  const out = ['--ok', '--warn', '--bad', '--wait'].flatMap((v) => { const e = document.body.appendChild(document.createElement('i')); e.style.cssText = `color:red;background:var(${v})`; const c = getComputedStyle(e).backgroundColor; e.remove(); return c === 'rgba(0, 0, 0, 0)' ? [`${v} has no colour`] : [] }), cv = document.createElement('canvas').getContext('2d', { willReadFrequently: true }), seen = (e) => e.checkVisibility({ opacityProperty: true })
  const rgb = (c) => { cv.clearRect(0, 0, 1, 1); cv.fillStyle = c; cv.fillRect(0, 0, 1, 1); const d = cv.getImageData(0, 0, 1, 1).data; return [d[0], d[1], d[2], d[3] / 255] }
  const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4 }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]) }
  const over = (a, b) => [0, 1, 2].map((i) => a[i] * a[3] + b[i] * (1 - a[3])).concat(1)
  const top = document.querySelector('dialog[open]') ?? document
  for (const e of top.querySelectorAll('.bar *, .rail *, main *, .welcome *, dialog[open] *')) {
    if (e.closest('.vh, [aria-hidden=true].ico, option, .pop') || !seen(e)) continue
    if (![...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim()) && !e.placeholder) continue
    const s = getComputedStyle(e), under = []
    let o = 1
    for (let p = e; p; p = p.parentElement) { const c = getComputedStyle(p); o *= +c.opacity; under.push(rgb(c.backgroundColor)); if (under.at(-1)[3] === 1) break }
    let b = [255, 255, 255, 1]
    for (const x of under.reverse()) b = over(x, b)
    const f = rgb(s.color); f[3] *= o
    const [x, y] = [lum(over(f, b)), lum(b)], k = (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05), px = parseFloat(s.fontSize), big = px >= 24 || (px >= 18.66 && +s.fontWeight >= 700)
    // What is turned off may be paler.
    if (k < (big ? 3 : 4.5) && !e.closest('[aria-disabled=true], :disabled')) out.push(`contrast ${k.toFixed(2)}: ${(e.textContent || e.placeholder).slice(0, 40)}`)
  }
  for (const e of top.querySelectorAll('button, a, input, select, textarea, summary')) if (seen(e) && !(e.getAttribute('aria-label') || e.getAttribute('aria-labelledby') || e.textContent.trim() || [...(e.labels ?? [])].some((l) => l.textContent.trim()))) out.push(`no name: ${e.outerHTML.slice(0, 120)}`)
  const ids = [...document.querySelectorAll('[id]')].map((e) => e.id)
  for (const x of new Set(ids.filter((x, i) => ids.indexOf(x) !== i))) out.push(`two of #${x}`)
  for (const e of top.querySelectorAll('main button, main select, .bar button, dialog[open] button')) { const r = e.getBoundingClientRect(); if (seen(e) && !e.matches('.link, .term') && r.width > 2 && (r.width < 24 || r.height < 24)) out.push(`too small to hit: ${Math.round(r.width)}×${Math.round(r.height)} ${e.getAttribute('aria-label') ?? e.textContent.slice(0, 30)}`) }
  if (document.querySelectorAll('h1').length !== 1) out.push(`${document.querySelectorAll('h1').length} main titles`)
  if (document.documentElement.scrollWidth > innerWidth) out.push('the window scrolls sideways')
  for (const m of document.querySelectorAll('.scroll, dialog[open], .dialog-body, .panel')) if (/auto|scroll/.test(getComputedStyle(m).overflowX) && m.scrollWidth > m.clientWidth + 1) { const r = m.getBoundingClientRect().left + m.clientLeft + m.clientWidth; out.push(`too wide: ${[...m.querySelectorAll('*')].filter((e) => e.getBoundingClientRect().right > r + 1 && !e.closest('.tabs')).at(-1)?.outerHTML.slice(0, 160)}`) }
  for (const e of document.querySelectorAll('main .btn .face, .rail .key > span, .foot .btn')) if (seen(e) && e.scrollWidth > e.clientWidth + 2) out.push(`cut off: ${e.textContent.slice(0, 40)}`)
  const foot = document.querySelector('.foot')?.getBoundingClientRect()
  if (foot && foot.bottom > innerHeight + 1) out.push('the buttons are below the window')
  return [...new Set(out)]
})

export const pages = 'home home/wipe home/tasks home/lost home/passwords backups backups/inside backups/versions backups/compare backups/usb backups/schedule backups/new/situation backups/new/drives backups/new/scan backups/new/review backups/new/missed backups/new/limits backups/new/run restore restore/wizard/choose restore/results restore/rescue restore/profiles pc/found pc/drives pc/env pc/watch vault vault/keys vault/add vault/emergency places/locations places/templates places/share activity/runs activity/health activity/undo activity/quarantine settings/look settings/updates settings/storage settings/phone settings/security settings/own welcome/tour nothing/here'.split(' ')
