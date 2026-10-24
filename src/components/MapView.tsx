import * as maplibregl from 'maplibre-gl'
import type { LngLatBoundsLike, Map as MLMap, MapMouseEvent } from 'maplibre-gl'
import 'maplibre-gl/dist/maplibre-gl.css'
import { Protocol } from 'pmtiles'
import { useEffect, useImperativeHandle, useRef, type Ref } from 'react'
import type { FeatureCollection, FeatureProps, LayerSummary } from '../types'

let protocolRegistered = false
function ensureProtocol() {
  if (protocolRegistered) return
  // Worker is served from public/ (see scripts/copy-maplibre-worker.mjs) so it loads the same way in dev, build and Tauri.
  maplibregl.setWorkerUrl('/maplibre/maplibre-gl-worker.mjs')
  maplibregl.addProtocol('pmtiles', new Protocol().tile)
  protocolRegistered = true
}

export interface MapHandle {
  fitBounds(b: [number, number, number, number]): void
  /** Capture the current view as a PNG data URL at the given device pixel ratio. */
  capture(pixelRatio: number): Promise<{ dataUrl: string; width: number; height: number; metersPerPixel: number }>
  setBasemap(url: string | null): void
  getMap(): MLMap | null
}

interface Props {
  ref: Ref<MapHandle>
  layers: LayerSummary[]
  data: Record<number, FeatureCollection>
  selected: { layerId: number; featureId: number } | null
  drawing: boolean
  onSelect(sel: { layerId: number; featureId: number; props: FeatureProps } | null): void
  onDrawFinish(ring: [number, number][]): void
  onViewChange(v: { zoom: number; lat: number; lng: number }): void
}

const EMPTY: GeoJSON.FeatureCollection = { type: 'FeatureCollection', features: [] }
const DATA_PREFIX = 'fm-'

export default function MapView({ ref, layers, data, selected, drawing, onSelect, onDrawFinish, onViewChange }: Props) {
  const container = useRef<HTMLDivElement>(null)
  const mapRef = useRef<MLMap | null>(null)
  const popup = useRef<maplibregl.Popup | null>(null)
  const drawPts = useRef<[number, number][]>([])
  const drawingRef = useRef(drawing)
  drawingRef.current = drawing
  const cb = useRef({ onSelect, onDrawFinish, onViewChange })
  cb.current = { onSelect, onDrawFinish, onViewChange }

  // Create map once.
  useEffect(() => {
    ensureProtocol()
    const map = new maplibregl.Map({
      container: container.current!,
      style: {
        version: 8,
        sources: {},
        layers: [{ id: 'bg', type: 'background', paint: { 'background-color': '#eef1f5' } }],
      },
      center: [-96.8, 32.8],
      zoom: 6,
      attributionControl: false,
      canvasContextAttributes: { preserveDrawingBuffer: true, antialias: true },
      doubleClickZoom: false,
      maxPitch: 0,
      dragRotate: false,
    })
    if (import.meta.env.DEV) (window as unknown as { __fmMap?: MLMap }).__fmMap = map
    map.addControl(new maplibregl.NavigationControl({ showCompass: false }), 'top-left')
    map.addControl(new maplibregl.ScaleControl({ unit: 'imperial' }), 'bottom-right')
    map.on('load', () => {
      map.addSource('sel', { type: 'geojson', data: EMPTY })
      map.addLayer({ id: 'sel-line', type: 'line', source: 'sel', paint: { 'line-color': '#111827', 'line-width': 7, 'line-opacity': 0.35 } })
      map.addLayer({ id: 'sel-pt', type: 'circle', source: 'sel', filter: ['==', ['geometry-type'], 'Point'], paint: { 'circle-radius': 9, 'circle-color': '#111827', 'circle-opacity': 0.35 } })
      map.addSource('draw', { type: 'geojson', data: EMPTY })
      map.addLayer({ id: 'draw-fill', type: 'fill', source: 'draw', filter: ['==', ['geometry-type'], 'Polygon'], paint: { 'fill-color': '#0f5fd7', 'fill-opacity': 0.12 } })
      map.addLayer({ id: 'draw-line', type: 'line', source: 'draw', paint: { 'line-color': '#0f5fd7', 'line-width': 2, 'line-dasharray': [2, 1.5] } })
      map.addLayer({ id: 'draw-pt', type: 'circle', source: 'draw', filter: ['==', ['geometry-type'], 'Point'], paint: { 'circle-radius': 4, 'circle-color': '#fff', 'circle-stroke-color': '#0f5fd7', 'circle-stroke-width': 2 } })
      mapRef.current = map
      setMapReady(true)
    })
    const emitView = () => { const c = map.getCenter(); cb.current.onViewChange({ zoom: map.getZoom(), lat: c.lat, lng: c.lng }) }
    map.on('moveend', emitView)
    map.on('click', (e: MapMouseEvent) => {
      if (drawingRef.current) {
        drawPts.current.push([e.lngLat.lng, e.lngLat.lat])
        renderDraw(map, drawPts.current)
        return
      }
      const ids = map.getStyle().layers.filter((l) => l.id.startsWith(DATA_PREFIX)).map((l) => l.id)
      const hits = map.queryRenderedFeatures(e.point, { layers: ids })
      if (!hits.length) {
        cb.current.onSelect(null)
        popup.current?.remove()
        return
      }
      // Prefer lines and points over polygons so a footprint never swallows clicks on routes.
      const f = hits.find((h) => h.geometry.type !== 'Polygon') ?? hits[0]
      const p = f.properties as unknown as FeatureProps
      cb.current.onSelect({ layerId: Number(p.layer_id), featureId: Number(p.id), props: p })
      popup.current?.remove()
      popup.current = new maplibregl.Popup({ closeButton: false, maxWidth: '260px' })
        .setLngLat(e.lngLat)
        .setHTML(`<div class="popup"><b>${esc(p.name || '(unnamed)')}</b>${esc(p.folder || '')}<br/><span style="color:#6b7280">${esc(String(p.class).replace('_', ' '))}</span></div>`)
        .addTo(map)
    })
    map.on('dblclick', (e) => {
      if (!drawingRef.current) return
      e.preventDefault()
      const ring = drawPts.current.slice()
      drawPts.current = []
      renderDraw(map, [])
      if (ring.length >= 3) cb.current.onDrawFinish([...ring, ring[0]])
    })
    map.on('mousemove', () => { map.getCanvas().style.cursor = drawingRef.current ? 'crosshair' : '' })
    return () => { map.remove(); mapRef.current = null }
  }, [])

  const readyRef = useRef(false)
  const setMapReady = (v: boolean) => { readyRef.current = v; sync() }

  // Sync data layers whenever layers/data change.
  const sync = () => {
    const map = mapRef.current
    if (!map || !readyRef.current) return
    const wanted = new Set(layers.map((l) => `${DATA_PREFIX}${l.id}`))
    // Remove stale.
    for (const l of map.getStyle().layers) {
      if (l.id.startsWith(DATA_PREFIX) && !wanted.has(l.id.replace(/-(fill|outline|line|pt)$/, ''))) map.removeLayer(l.id)
    }
    for (const sid of Object.keys(map.getStyle().sources)) {
      if (sid.startsWith(DATA_PREFIX) && !wanted.has(sid)) map.removeSource(sid)
    }
    for (const l of layers) {
      const sid = `${DATA_PREFIX}${l.id}`
      const fc = data[l.id] ?? EMPTY
      const src = map.getSource(sid) as maplibregl.GeoJSONSource | undefined
      if (!src) {
        map.addSource(sid, { type: 'geojson', data: fc, tolerance: 0.375, buffer: 64 })
        map.addLayer({ id: `${sid}-fill`, type: 'fill', source: sid, filter: ['==', ['geometry-type'], 'Polygon'], paint: { 'fill-color': ['get', 'fill'], 'fill-opacity': ['get', 'fill_opacity'] } }, 'sel-line')
        map.addLayer({ id: `${sid}-outline`, type: 'line', source: sid, filter: ['==', ['geometry-type'], 'Polygon'], paint: { 'line-color': ['get', 'stroke'], 'line-width': ['get', 'width'] } }, 'sel-line')
        map.addLayer({ id: `${sid}-line`, type: 'line', source: sid, filter: ['==', ['geometry-type'], 'LineString'], layout: { 'line-cap': 'round', 'line-join': 'round' }, paint: { 'line-color': ['get', 'stroke'], 'line-width': ['get', 'width'] } }, 'sel-line')
        map.addLayer({ id: `${sid}-pt`, type: 'circle', source: sid, filter: ['==', ['geometry-type'], 'Point'], paint: { 'circle-radius': 4, 'circle-color': ['get', 'stroke'], 'circle-stroke-color': '#fff', 'circle-stroke-width': 1 } }, 'sel-line')
      } else {
        src.setData(fc)
      }
      for (const suffix of ['fill', 'outline', 'line', 'pt']) {
        map.setLayoutProperty(`${sid}-${suffix}`, 'visibility', l.visible ? 'visible' : 'none')
      }
    }
    // Order: later layers on top.
    for (const l of layers) for (const suffix of ['fill', 'outline', 'line', 'pt']) map.moveLayer(`${DATA_PREFIX}${l.id}-${suffix}`, 'sel-line')
  }
  useEffect(sync, [layers, data])

  // Selection highlight.
  useEffect(() => {
    const map = mapRef.current
    if (!map || !readyRef.current) return
    const src = map.getSource('sel') as maplibregl.GeoJSONSource | undefined
    if (!src) return
    if (!selected) { src.setData(EMPTY); popup.current?.remove(); return }
    const f = data[selected.layerId]?.features.find((x) => Number(x.properties?.id) === selected.featureId)
    src.setData(f ? { type: 'FeatureCollection', features: [f] } : EMPTY)
  }, [selected, data])

  useEffect(() => {
    if (!drawing && mapRef.current) { drawPts.current = []; renderDraw(mapRef.current, []) }
  }, [drawing])

  useImperativeHandle(ref, () => ({
    fitBounds(b) {
      mapRef.current?.fitBounds(b as LngLatBoundsLike, { padding: 40, duration: 500, maxZoom: 15 })
    },
    async capture(pixelRatio) {
      const map = mapRef.current!
      const prev = map.getPixelRatio()
      popup.current?.remove()
      map.setPixelRatio(pixelRatio)
      await new Promise<void>((r) => map.once('idle', () => r()))
      const canvas = map.getCanvas()
      const dataUrl = canvas.toDataURL('image/png')
      const out = { dataUrl, width: canvas.width, height: canvas.height, metersPerPixel: metersPerPixelAt(map) / pixelRatio }
      map.setPixelRatio(prev)
      return out
    },
    setBasemap(url) {
      const map = mapRef.current
      if (!map) return
      for (const id of BASEMAP_LAYERS.map((l) => l.id)) if (map.getLayer(id)) map.removeLayer(id)
      if (map.getSource('basemap')) map.removeSource('basemap')
      if (!url) return
      map.addSource('basemap', { type: 'vector', url: `pmtiles://${url}`, attribution: '© OpenStreetMap contributors, Protomaps' })
      const firstData = map.getStyle().layers.find((l) => l.id.startsWith(DATA_PREFIX) || l.id === 'sel-line')?.id
      for (const l of BASEMAP_LAYERS) map.addLayer(l as maplibregl.LayerSpecification, firstData)
    },
    getMap: () => mapRef.current,
  }))

  return <div ref={container} className="map" />
}

function metersPerPixelAt(map: MLMap) {
  const lat = map.getCenter().lat
  return (40075016.686 * Math.cos((lat * Math.PI) / 180)) / (512 * 2 ** map.getZoom())
}

function renderDraw(map: MLMap, pts: [number, number][]) {
  const src = map.getSource('draw') as maplibregl.GeoJSONSource | undefined
  if (!src) return
  const features: GeoJSON.Feature[] = pts.map((p) => ({ type: 'Feature', geometry: { type: 'Point', coordinates: p }, properties: {} }))
  if (pts.length >= 2) features.push({ type: 'Feature', geometry: { type: 'LineString', coordinates: pts }, properties: {} })
  if (pts.length >= 3) features.push({ type: 'Feature', geometry: { type: 'Polygon', coordinates: [[...pts, pts[0]]] }, properties: {} })
  src.setData({ type: 'FeatureCollection', features })
}

function esc(s: string) {
  return s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!)
}

// Minimal, label-free Protomaps basemap styling (no glyphs needed, works fully offline).
const BASEMAP_LAYERS = [
  { id: 'bm-earth', type: 'fill', source: 'basemap', 'source-layer': 'earth', paint: { 'fill-color': '#f4f4f1' } },
  { id: 'bm-landuse', type: 'fill', source: 'basemap', 'source-layer': 'landuse', paint: { 'fill-color': '#e8ebe4', 'fill-opacity': 0.6 } },
  { id: 'bm-water', type: 'fill', source: 'basemap', 'source-layer': 'water', paint: { 'fill-color': '#cfe0f0' } },
  { id: 'bm-roads-minor', type: 'line', source: 'basemap', 'source-layer': 'roads', filter: ['in', ['get', 'kind'], ['literal', ['minor_road', 'other', 'path']]], minzoom: 11, paint: { 'line-color': '#e2e2de', 'line-width': ['interpolate', ['linear'], ['zoom'], 11, 0.4, 16, 2.5] } },
  { id: 'bm-roads-major', type: 'line', source: 'basemap', 'source-layer': 'roads', filter: ['in', ['get', 'kind'], ['literal', ['major_road', 'medium_road']]], minzoom: 7, paint: { 'line-color': '#d6d6d1', 'line-width': ['interpolate', ['linear'], ['zoom'], 7, 0.4, 16, 4] } },
  { id: 'bm-highways', type: 'line', source: 'basemap', 'source-layer': 'roads', filter: ['==', ['get', 'kind'], 'highway'], paint: { 'line-color': '#c9c6bf', 'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.5, 16, 6] } },
  { id: 'bm-boundaries', type: 'line', source: 'basemap', 'source-layer': 'boundaries', paint: { 'line-color': '#9aa0a6', 'line-width': 0.8, 'line-dasharray': [3, 2] } },
]
