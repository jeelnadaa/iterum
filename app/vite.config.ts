import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

const design = fileURLToPath(new URL('../design', import.meta.url))

export default defineConfig({
  plugins: [react()],
  // The look comes from the approved design: the bed, the building blocks, the styles and the fonts.
  resolve: { alias: { '@': design + '/src' } },
  publicDir: design + '/public',
  server: { port: 4190, strictPort: true, fs: { allow: ['..'] } },
  // An older target makes the minifier rewrite light-dark(), and then the status colours are gone.
  build: { target: 'edge130', cssTarget: 'edge130', chunkSizeWarningLimit: 900 },
})
