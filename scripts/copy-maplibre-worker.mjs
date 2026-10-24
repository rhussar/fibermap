// Copy MapLibre's worker (and its shared chunk) into public/ so the app can load it from a
// stable same-origin URL in dev, in the Vite production build, and inside Tauri.
import { copyFileSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = dirname(dirname(fileURLToPath(import.meta.url)))
const src = join(root, 'node_modules', 'maplibre-gl', 'dist')
const dst = join(root, 'public', 'maplibre')
mkdirSync(dst, { recursive: true })
for (const f of ['maplibre-gl-worker.mjs', 'maplibre-gl-shared.mjs']) copyFileSync(join(src, f), join(dst, f))
console.log('maplibre worker copied to public/maplibre')
