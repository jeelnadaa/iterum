// One source of truth for colour. The pins and the interface read the same values.
export type SectionId = 'home' | 'backups' | 'restore' | 'pc' | 'vault' | 'places' | 'activity' | 'settings' | 'blank'

export interface Light {
  pin: string    // resting pins
  raised: string // pins that form a shape
  hot: string    // the one accent inside a shape
  floor: string  // what you see between the pins
  paper: string  // panels
  sunk: string   // fields and wells inside panels
  ink: string
  ink2: string
  act: string
  onAct: string
}

const day: Record<SectionId, Light> = {
  home:     { pin: '#ff93c9', raised: '#d9122f', hot: '#fff3f8', floor: '#4b0717', paper: '#fff2f8', sunk: '#fbdcea', ink: '#3b0613', ink2: '#7a3548', act: '#b50e27', onAct: '#ffffff' },
  backups:  { pin: '#2e5cff', raised: '#cfe6ff', hot: '#ff6b3d', floor: '#08154f', paper: '#eff5ff', sunk: '#d8e5ff', ink: '#081341', ink2: '#3b4a80', act: '#1c3fd0', onAct: '#ffffff' },
  restore:  { pin: '#ff7d1f', raised: '#ffeacb', hot: '#6320d8', floor: '#4f1a00', paper: '#fff5e9', sunk: '#fde2c6', ink: '#371300', ink2: '#7a4722', act: '#a33900', onAct: '#ffffff' },
  pc:       { pin: '#17b5a5', raised: '#d9fff6', hot: '#ff3f62', floor: '#02322f', paper: '#edfbf8', sunk: '#cdefe9', ink: '#032a27', ink2: '#2f5f5a', act: '#08655c', onAct: '#ffffff' },
  vault:    { pin: '#55207c', raised: '#ecd0ff', hot: '#ffb000', floor: '#190528', paper: '#f7effd', sunk: '#e7d6f4', ink: '#250838', ink2: '#5f4274', act: '#5c1f8f', onAct: '#ffffff' },
  places:   { pin: '#c3e436', raised: '#1c4a17', hot: '#ff4f2e', floor: '#293804', paper: '#f8fce6', sunk: '#e4efbd', ink: '#1b2703', ink2: '#4c5c24', act: '#3f5a0c', onAct: '#ffffff' },
  activity: { pin: '#ffd445', raised: '#3a2800', hot: '#e2203a', floor: '#463200', paper: '#fffbea', sunk: '#f8ebb9', ink: '#2b2000', ink2: '#665427', act: '#604700', onAct: '#ffffff' },
  settings: { pin: '#cdc6bc', raised: '#29272b', hot: '#ff5a1f', floor: '#34302b', paper: '#f7f5f1', sunk: '#e6e1d8', ink: '#211e1b', ink2: '#5e574f', act: '#2b2825', onAct: '#ffffff' },
  blank:    { pin: '#eeeae4', raised: '#eeeae4', hot: '#e2142f', floor: '#77706a', paper: '#ffffff', sunk: '#ece8e2', ink: '#1a1817', ink2: '#5a5551', act: '#b50e27', onAct: '#ffffff' },
}

const night: Record<SectionId, Light> = {
  home:     { pin: '#6e1a3e', raised: '#ff5f73', hot: '#ffe9f2', floor: '#17030a', paper: '#28070f', sunk: '#3d0e1c', ink: '#ffe3ee', ink2: '#e0a3b8', act: '#ff93c9', onAct: '#3b0613' },
  backups:  { pin: '#142c8c', raised: '#a9cdff', hot: '#ff7d52', floor: '#030823', paper: '#0a1236', sunk: '#152152', ink: '#e4edff', ink2: '#a9b9ea', act: '#8fb0ff', onAct: '#081341' },
  restore:  { pin: '#8a3602', raised: '#ffd9a1', hot: '#a97aff', floor: '#1b0800', paper: '#271002', sunk: '#3f1d07', ink: '#ffecd8', ink2: '#e2b48f', act: '#ff9d55', onAct: '#371300' },
  pc:       { pin: '#075e57', raised: '#a6f5e6', hot: '#ff6480', floor: '#011514', paper: '#04211f', sunk: '#0b3633', ink: '#dffaf5', ink2: '#94c9c1', act: '#4bdccb', onAct: '#032a27' },
  vault:    { pin: '#341150', raised: '#d9a8ff', hot: '#ffc13a', floor: '#0c0215', paper: '#1c0a2b', sunk: '#301546', ink: '#f5e6ff', ink2: '#c6a4dd', act: '#d3a0ff', onAct: '#250838' },
  places:   { pin: '#52650f', raised: '#d8f56a', hot: '#ff6f52', floor: '#0e1501', paper: '#172104', sunk: '#26350b', ink: '#f1fad0', ink2: '#b7c98a', act: '#c3e436', onAct: '#1b2703' },
  activity: { pin: '#7a5a08', raised: '#ffe07a', hot: '#ff5c6f', floor: '#171000', paper: '#241a02', sunk: '#3a2b08', ink: '#fff3cd', ink2: '#d7bf82', act: '#ffd445', onAct: '#2b2000' },
  settings: { pin: '#4b4641', raised: '#e9e3d9', hot: '#ff7a45', floor: '#0f0e0d', paper: '#1f1d1b', sunk: '#312e2a', ink: '#f3efe9', ink2: '#b9b1a7', act: '#e9e3d9', onAct: '#211e1b' },
  blank:    { pin: '#6d6863', raised: '#6d6863', hot: '#ff4158', floor: '#0d0c0c', paper: '#1c1a19', sunk: '#2e2b29', ink: '#f6f3ef', ink2: '#bab4ae', act: '#ff8a98', onAct: '#26060c' },
}

export type Theme = 'day' | 'night'
export const palettes = { day, night }

export function paint(section: SectionId, theme: Theme) {
  const p = palettes[theme][section]
  const root = document.documentElement
  for (const [k, v] of Object.entries(p)) root.style.setProperty(`--${k}`, v)
  root.dataset.theme = theme
  root.dataset.section = section
  root.style.colorScheme = theme === 'day' ? 'light' : 'dark'
}
