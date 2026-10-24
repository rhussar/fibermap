import type { LayerSummary } from './types'

export function unionBounds(layers: LayerSummary[]): [number, number, number, number] | null {
  let b: [number, number, number, number] | null = null
  for (const l of layers) {
    if (!l.bounds) continue
    b = b ? [Math.min(b[0], l.bounds[0]), Math.min(b[1], l.bounds[1]), Math.max(b[2], l.bounds[2]), Math.max(b[3], l.bounds[3])] : [...l.bounds]
  }
  return b
}

/** Ground meters per CSS pixel at this zoom and latitude (Web Mercator, 512px tiles as MapLibre uses). */
export function metersPerPixel(lat: number, zoom: number): number {
  return (40075016.686 * Math.cos((lat * Math.PI) / 180)) / (512 * 2 ** zoom)
}

export function fmtMiles(mi: number): string {
  return mi >= 100 ? mi.toLocaleString(undefined, { maximumFractionDigits: 0 }) : mi.toLocaleString(undefined, { maximumFractionDigits: 1 })
}

export const PAGE_SIZES: Record<'slide' | 'letter', { w: number; h: number; label: string }> = {
  slide: { w: 1920, h: 1080, label: '16:9 slide' },
  letter: { w: 1650, h: 1275, label: 'Letter landscape' },
}
