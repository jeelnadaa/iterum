import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { bed } from '../bed/bed'
import { sound } from '../bed/sound'
import type { SceneName, SceneParams } from '../bed/scenes'
import { Icon, type IconName } from './icons'

export type Mark = 'ok' | 'warn' | 'bad' | 'wait' | 'off'

/** Hold the bed in a shape for as long as this is on screen. */
export function useScene(name: SceneName, params: SceneParams = {}) {
  const key = JSON.stringify(params)
  useLayoutEffect(() => { bed.shape(name, params) }, [name, key])
}

/** A headline whose letters are pushed up out of the page, one after another. */
export function Title({ children, id, small, as: Tag = 'h1' }: { children: string; id?: string; small?: boolean; as?: 'h1' | 'h2' }) {
  let n = 0
  return (
    <Tag className={small ? 'title small' : 'title'} id={id} tabIndex={-1} key={children}>
      <span className="vh">{children}</span>
      {children.split(' ').map((w, i) => (
        <span className="word" key={i} aria-hidden="true">{[...w].map((c, k) => <span className="ch" key={k} style={{ ['--i' as string]: n++ }}>{c}</span>)}</span>
      ))}
    </Tag>
  )
}

const marks: Record<Mark, IconName> = { ok: 'check', warn: 'bang', bad: 'cross', wait: 'clock', off: 'minus' }
export const Status = ({ k, children, tip }: { k: Mark; children: ReactNode; tip?: string }) => (
  <span className={`status s-${k}`} data-tip={tip} aria-description={tip}><Icon n={marks[k]} size={12} />{children}</span>
)

interface BtnProps {
  children?: ReactNode; icon?: IconName; after?: IconName; kind?: 'main' | 'plain' | 'quiet' | 'bad'; tip?: string; label?: string
  off?: string | false; small?: boolean; onClick?: (e: React.MouseEvent<HTMLButtonElement>) => void; type?: 'button' | 'submit'
  autoFocus?: boolean; pressed?: boolean; className?: string
}
/** A pin you can push. A disabled one says why. */
export function Btn({ children, icon, after, kind = 'plain', tip, label, off, small, onClick, type = 'button', autoFocus, pressed, className = '' }: BtnProps) {
  const why = off || tip
  return (
    <button type={type} className={`btn ${kind} ${small ? 'small' : ''} ${children ? '' : 'only'} ${className}`} aria-label={label} aria-disabled={off ? true : undefined}
      aria-pressed={pressed} data-tip={why || undefined} data-must={off ? '' : undefined} aria-description={why || undefined} autoFocus={autoFocus}
      onClick={(e) => { if (off) { e.preventDefault(); return } sound.press(); onClick?.(e) }}>
      <span className="face">{icon && <Icon n={icon} size={small ? 13 : 16} />}{children && <span>{children}</span>}{after && <Icon n={after} size={small ? 12 : 14} />}</span>
    </button>
  )
}

export function Check({ on, set, label, hide, mixed }: { on: boolean; set: (v: boolean) => void; label: string; hide?: boolean; mixed?: boolean }) {
  const r = useRef<HTMLInputElement>(null)
  useEffect(() => { if (r.current) r.current.indeterminate = !!mixed }, [mixed])
  return (
    <label className="check">
      <input ref={r} type="checkbox" checked={on} onChange={(e) => { sound.press(); set(e.target.checked) }} aria-label={hide ? label : undefined} />
      {!hide && <span>{label}</span>}
    </label>
  )
}

export function Switch({ on, set, label, note }: { on: boolean; set: (v: boolean) => void; label: string; note?: string }) {
  const id = useId()
  return (
    <div className="switch">
      <label htmlFor={id}><b>{label}</b>{note && <small id={id + 'n'}>{note}</small>}</label>
      <input id={id} type="checkbox" role="switch" checked={on} aria-describedby={note ? id + 'n' : undefined} onChange={(e) => { sound.press(); set(e.target.checked) }} />
    </div>
  )
}

export function Pick<T extends string>({ value, set, options, label }: { value: T; set: (v: T) => void; options: { v: T; t: string; d?: string; icon?: IconName }[]; label: string }) {
  const id = useId()
  return (
    <fieldset className="pick"><legend className="vh">{label}</legend>
      {options.map((o) => (
        <label key={o.v} className="pick-card">
          <input type="radio" name={id} value={o.v} checked={value === o.v} onChange={() => { sound.press(); set(o.v) }} />
          {o.icon && <Icon n={o.icon} size={26} />}<span><b>{o.t}</b>{o.d && <small>{o.d}</small>}</span>
        </label>
      ))}
    </fieldset>
  )
}

export function Seg<T extends string>({ value, set, options, label }: { value: T; set: (v: T, e: React.ChangeEvent) => void; options: [T, string][]; label: string }) {
  const id = useId()
  return (
    <fieldset className="seg"><legend className="vh">{label}</legend>
      {options.map(([v, t]) => <label key={v}><input type="radio" name={id} checked={v === value} onChange={(e) => { sound.press(); set(v, e) }} /><span>{t}</span></label>)}
    </fieldset>
  )
}

export function Select({ value, set, options, label, hide }: { value: string; set: (v: string) => void; options: (string | [value: string, text: string])[]; label: string; hide?: boolean }) {
  return (
    <label className="field select">{!hide && <span>{label}</span>}
      <select value={value} aria-label={hide ? label : undefined} onChange={(e) => { sound.press(); set(e.target.value) }}>{options.map((o) => { const [v, t] = typeof o === 'string' ? [o, o] : o; return <option key={v} value={v}>{t}</option> })}</select>
    </label>
  )
}

export function Field({ label, value, set, type = 'text', placeholder, note, bad, auto, mono }: {
  label: string; value: string; set: (v: string) => void; type?: string; placeholder?: string; note?: string; bad?: string; auto?: boolean; mono?: boolean
}) {
  const id = useId()
  return (
    <div className={`field ${bad ? 'is-bad' : ''}`}><label htmlFor={id}>{label}</label>
      <input id={id} type={type} value={value} placeholder={placeholder} autoFocus={auto} className={mono ? 'mono' : ''} spellCheck={false} autoComplete="off"
        aria-invalid={!!bad} aria-describedby={note || bad ? id + 'n' : undefined} onChange={(e) => set(e.target.value)} />
      {(bad || note) && <small id={id + 'n'}>{bad ? <><Icon n="bang" size={11} /> {bad}</> : note}</small>}
    </div>
  )
}

export function Tabs({ tabs, value, set, label }: { tabs: { v: string; t: string; n?: number }[]; value: string; set: (v: string) => void; label: string }) {
  const key = (e: React.KeyboardEvent) => {
    const i = tabs.findIndex((t) => t.v === value)
    const to = ({ ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 } as Record<string, number>)[e.key]
    if (to === undefined) return
    e.preventDefault()
    const n = (to + tabs.length) % tabs.length
    set(tabs[n].v)
    // the page may have been swapped, so find the tab again
    requestAnimationFrame(() => [...document.querySelectorAll<HTMLElement>('[role=tablist]')].find((l) => l.getAttribute('aria-label') === label)?.querySelector<HTMLElement>('[aria-selected=true]')?.focus())
  }
  const row = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const r = row.current, on = r?.querySelector<HTMLElement>('[aria-selected=true]')
    if (r && on) r.scrollLeft = Math.max(Math.min(r.scrollLeft, on.offsetLeft - 44), on.offsetLeft + on.offsetWidth + 44 - r.clientWidth)
  }, [value])
  return (
    <div ref={row} className="tabs" role="tablist" aria-label={label} onKeyDown={key}>
      {tabs.map((t) => (
        <button key={t.v} role="tab" type="button" aria-selected={t.v === value} tabIndex={t.v === value ? 0 : -1} onClick={() => { sound.press(); set(t.v) }}>
          <span className="press" data-t={t.t}><span>{t.t}</span></span>{t.n !== undefined && <i>{t.n}</i>}
        </button>
      ))}
    </div>
  )
}

/** Counts up to a number, once. */
export function Num({ to, dp = 0 }: { to: number; dp?: number }) {
  const [v, set] = useState(bed.still ? to : 0), from = useRef(0)
  useEffect(() => {
    if (bed.still) { set(to); return }
    const a = from.current, t0 = performance.now()
    let r = 0
    const step = (t: number) => {
      const u = Math.min(1, (t - t0) / 700)
      from.current = a + (to - a) * (1 - (1 - u) ** 4)
      set(from.current)
      if (u < 1) r = requestAnimationFrame(step)
    }
    r = requestAnimationFrame(step)
    return () => cancelAnimationFrame(r)
  }, [to])
  return <span className="num">{v.toLocaleString('en-GB', { minimumFractionDigits: dp, maximumFractionDigits: dp })}</span>
}

/** A row of pins. Raised ones are the amount. */
export function Meter({ v, label, n = 28 }: { v: number; label: string; n?: number }) {
  return <span className="meter" role="img" aria-label={label}>{Array.from({ length: n }, (_, i) => <i key={i} className={i < Math.round(v * n) ? 'on' : ''} style={{ ['--i' as string]: i }} />)}</span>
}

export function Path({ children: said }: { children: string }) {
  const children = /^[a-z]:|^\\\\/i.test(said) ? said.replaceAll('/', '\\') : said
  const [ok, set] = useState(false)
  return (
    <span className="path"><code>{children}</code>
      <button type="button" className="mini" aria-label={ok ? 'Copied' : `Copy ${children}`} data-tip={ok ? 'Copied' : 'Copy the full path'}
        onClick={() => { sound.press(); void navigator.clipboard?.writeText(children).catch(() => {}); set(true); setTimeout(() => set(false), 1400) }}>
        <Icon n={ok ? 'check' : 'copy'} size={13} />
      </button>
    </span>
  )
}

export const Fold = ({ title, children, open }: { title: ReactNode; children: ReactNode; open?: boolean }) => (
  <details className="fold" open={open}><summary><Icon n="right" size={12} /><span>{title}</span></summary><div>{children}</div></details>
)

/** One page: a panel pressed into the bed, and a stage where the pins perform. */
export function Page({ title, lead, children, scene, foot, tabs, side, wide, tools, kicker }: {
  title: string; lead?: ReactNode; children?: ReactNode; scene: [SceneName, SceneParams?]; foot?: ReactNode; tabs?: ReactNode
  side?: ReactNode; wide?: boolean; tools?: ReactNode; kicker?: ReactNode
}) {
  useScene(scene[0], scene[1] ?? {})
  return (
    <div className={`page ${wide ? 'wide' : ''}`}>
      <section className="panel" data-well aria-labelledby="page-title">
        <div className="scroll">
          <header className="head">
            {kicker}
            <div className="headline"><Title id="page-title">{title}</Title>{tools && <div className="tools">{tools}</div>}</div>
            {lead && <p className="lead">{lead}</p>}
            {tabs}
          </header>
          <div className="body rise">{children}</div>
        </div>
        {foot && <footer className="foot">{foot}</footer>}
      </section>
      <div className="apron">
        <div className="stage" data-stage />
        {side && <div className="sides">{side}</div>}
      </div>
    </div>
  )
}

export const Plate = ({ children, className = '', label }: { children: ReactNode; className?: string; label?: string }) => (
  <aside className={`plate ${className}`} data-well aria-label={label}><div className="rise">{children}</div></aside>
)

/** `stay` says why it can’t be closed yet, such as a key that nobody has written down. */
export function Dialog({ open, close, title, children, wide, foot, stay }: { open: boolean; close: () => void; title: string; children: ReactNode; wide?: boolean; foot?: ReactNode; stay?: string | false }) {
  const r = useRef<HTMLDialogElement>(null), id = useId()
  useEffect(() => {
    const d = r.current!
    if (open && !d.open) d.showModal()
    if (!open && d.open) d.close()
  }, [open])
  // Enter in a field does what the main button does.
  const enter = (e: React.KeyboardEvent) => {
    const t = e.target as HTMLInputElement
    if (e.key !== 'Enter' || t.tagName !== 'INPUT' || t.form || ['checkbox', 'radio', 'search'].includes(t.type)) return
    e.preventDefault()
    r.current!.querySelector<HTMLButtonElement>('footer .btn.main:not([aria-disabled=true])')?.click()
  }
  return (
    <dialog ref={r} className={wide ? 'wide' : ''} aria-labelledby={id} onClose={close} onKeyDown={enter} {...{ closedby: stay ? 'none' : 'any' }}>
      {open && <>
        <header><h2 id={id} className="title small">{title}</h2>
          {!stay && <button type="button" className="mini" aria-label="Close" data-tip="Close (Esc)" onClick={() => r.current?.close()}><Icon n="cross" size={14} /></button>}</header>
        <div className="dialog-body">{children}</div>
        {foot && <footer>{foot}</footer>}
      </>}
    </dialog>
  )
}

/** Where a tip goes: the first side with room where it covers nothing to press. “Tick the box first” must
    not lie on that box. Without such a side it covers the least, and lets clicks through. */
function spot(el: Element, w: number, h: number): [left: number, top: number, side: string, covers: number] {
  const b = el.getBoundingClientRect(), within = (v: number, size: number, all: number) => Math.max(8, Math.min(all - size - 8, v))
  const x = within(b.left + b.width / 2 - w / 2, w, innerWidth), y = within(b.top + b.height / 2 - h / 2, h, innerHeight)
  const sides: [number, number, string][] = [[x, b.top - h - 9, 'up'], [x, b.bottom + 9, 'down'], [b.right + 9, y, 'right'], [b.left - w - 9, y, 'left']]
  const fits = sides.filter(([l, t]) => l >= 6 && t >= 6 && l + w <= innerWidth - 6 && t + h <= innerHeight - 6)
  const others = [...(el.closest('dialog') ?? document).querySelectorAll('button, a[href], input, select, textarea, summary, label')].filter((o) => o !== el && !o.contains(el) && !el.contains(o)).map((o) => o.getBoundingClientRect()).filter((r) => r.width > 0)
  let best: [number, number, string, number] | undefined
  for (const [l, t, side] of fits.length ? fits : sides.slice(0, 2)) {
    const n = others.filter((r) => r.left < l + w && r.right > l && r.top < t + h && r.bottom > t).length
    if (!best || n < best[3]) best = [l, t, side, n]
  }
  return best!
}

/** One tooltip for everything with data-tip. Safety tips (data-must) stay on when tips are off. */
export function Tips({ on }: { on: boolean }) {
  const r = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const tip = r.current!
    let timer = 0, warm = 0
    let at: Element | null = null
    // “One moment” goes away together with the wait.
    const said = new MutationObserver(() => { const t = at?.getAttribute('data-tip'); if (t) tip.textContent = t; else hide() })
    const hide = () => { clearTimeout(timer); said.disconnect(); if (tip.matches(':popover-open')) { tip.hidePopover(); warm = performance.now() } at = null }
    const show = (el: Element, delay: number) => {
      if (el === at) { clearTimeout(timer); if (tip.matches(':popover-open')) return }
      const text = el.getAttribute('data-tip')
      hide()
      if (!text || (!on && !el.hasAttribute('data-must') && !el.hasAttribute('aria-label'))) return
      at = el
      timer = window.setTimeout(() => {
        if (!el.isConnected) return
        // a modal dialog is in the top layer, so the tip has to be shown after it
        tip.textContent = text
        tip.showPopover()
        said.observe(el, { attributes: true, attributeFilter: ['data-tip'] })
        // Pages slide in, so for a moment the tip has to follow what it belongs to.
        const until = performance.now() + 700
        const place = () => {
          if (at !== el || !tip.matches(':popover-open')) return
          const [left, top, side, covers] = spot(el, tip.offsetWidth, tip.offsetHeight)
          tip.style.left = left + 'px'; tip.style.top = top + 'px'; tip.dataset.side = side
          tip.style.pointerEvents = covers ? 'none' : ''
          if (performance.now() < until) requestAnimationFrame(place)
        }
        place()
      }, performance.now() - warm < 300 ? 0 : delay)
    }
    const over = (e: Event) => {
      const t = e.target as Element
      if (tip.contains(t)) { clearTimeout(timer); return }
      const el = t.closest?.('[data-tip]')
      if (el) show(el, 420)
      else if (at) { clearTimeout(timer); timer = window.setTimeout(hide, 140) }
    }
    const focus = (e: Event) => { const t = e.target as Element, el = t.closest?.('[data-tip]'); if (el && t.matches(':focus-visible')) show(el, 200) }
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') hide() }
    const on2 = (type: string, f: (e: any) => void, o?: boolean) => { document.addEventListener(type, f, o); return () => document.removeEventListener(type, f, o) }
    const offs = [on2('pointerover', over), on2('focusin', focus), on2('focusout', hide), on2('keydown', key), on2('pointerdown', hide), on2('scroll', hide, true)]
    return () => offs.forEach((f) => f())
  }, [on])
  return <div ref={r} className="tip" popover="manual" role="tooltip" />
}
