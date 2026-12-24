import { createRoot } from 'react-dom/client'
import { bed } from '@/bed/bed'
import { paint } from '@/bed/palette'
import '@/css/app.css'
import './app.css'
import { fault, shell } from './api'
import { App } from './app'
import { begin, get, sectionOf, startLook } from './store'

try {
  await begin()
  const s = get()
  paint(sectionOf(s.path), s.theme)
  // The letters in the pictures are drawn with the display font, so it has to be here first.
  await Promise.all([document.fonts.load('900 20px "Science Gothic"'), document.fonts.load('400 16px "Radio Canada Big"')])
  bed.light(sectionOf(s.path), s.theme, true)
  await startLook()
  createRoot(document.getElementById('root')!).render(<App />)
} catch (e) {
  const p = document.createElement('p')
  p.className = 'broken'
  p.textContent = `Iterum could not start its window. ${fault(e).message}`
  document.body.append(p)
}
void shell('shown')
