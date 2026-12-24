import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

export default defineConfig({
  base: './',
  plugins: [react()],
  build: { cssTarget: ['chrome130', 'edge130', 'firefox130', 'safari18'], chunkSizeWarningLimit: 900 },
})
