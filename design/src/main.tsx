import { createRoot } from 'react-dom/client'
import { App } from './app'
import { bed } from './bed/bed'
import { paint } from './bed/palette'
import './css/app.css'
import { get, sectionOf, setCalm } from './store'

const s = get()
paint(sectionOf(s.path), s.theme)
if (s.calm) setCalm(true)
// The letters on the bed are drawn with the display font, so it has to be here first.
await Promise.all([document.fonts.load('900 20px "Science Gothic"'), document.fonts.load('400 16px "Radio Canada Big"')])
bed.mount(document.getElementById('bed') as HTMLCanvasElement)
bed.light(sectionOf(s.path), s.theme, true)
createRoot(document.getElementById('root')!).render(<App />)
