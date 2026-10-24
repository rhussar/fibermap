import { useState } from 'react'
import { api, pickSavePath } from '../api'
import { PAGE_SIZES } from '../geo'
import { ROUTE_CLASSES, type LayerSummary, type LegendEntry, type PdfLayout } from '../types'
import type { MapHandle } from './MapView'

interface Props {
  projectName: string
  layers: LayerSummary[]
  usedClasses: Set<string>
  map: React.RefObject<MapHandle | null>
  notify(msg: string, kind?: 'ok' | 'err' | 'warn'): void
}

export default function ExportPanel({ projectName, layers, usedClasses, map, notify }: Props) {
  const [title, setTitle] = useState(projectName)
  const [subtitle, setSubtitle] = useState('Fiber network overview')
  const [source, setSource] = useState('Source: Company KMZ files; FiberMap. Basemap © OpenStreetMap contributors.')
  const [page, setPage] = useState<'slide' | 'letter'>('slide')
  const [scale, setScale] = useState(3)
  const [busy, setBusy] = useState<string | null>(null)

  const legend = (): LegendEntry[] => {
    const entries: LegendEntry[] = ROUTE_CLASSES.filter((c) => usedClasses.has(c.id)).map((c) => ({ label: c.label, color: c.color, width: c.width, is_fill: c.id === 'footprint' }))
    return entries
  }

  const guard = async (what: string, fn: () => Promise<void>) => {
    setBusy(what)
    try { await fn(); notify(`${what} exported`, 'ok') } catch (e) { notify(`${what} failed: ${e}`, 'err') } finally { setBusy(null) }
  }
  const visibleIds = layers.filter((l) => l.visible).map((l) => l.id)
  const base = (projectName || 'map').replace(/[^\w.-]+/g, '_')

  const png = () => guard('PNG', async () => {
    const path = await pickSavePath(base, 'png', 'PNG image'); if (!path) return
    const cap = await map.current!.capture(scale)
    await api.exportPng(path, cap.dataUrl)
  })
  const pdf = () => guard('PDF', async () => {
    const path = await pickSavePath(base, 'pdf', 'PDF'); if (!path) return
    const cap = await map.current!.capture(scale)
    const layout: PdfLayout = { title, subtitle, source_note: source, page, legend: legend(), meters_per_pixel: cap.metersPerPixel, png_width_px: cap.width, png_height_px: cap.height }
    await api.exportPdf(path, cap.dataUrl, layout)
  })
  const svg = () => guard('SVG', async () => {
    const path = await pickSavePath(base, 'svg', 'SVG'); if (!path) return
    const sz = PAGE_SIZES[page]
    await api.exportSvg(path, sz.w, sz.h, visibleIds)
  })
  const kmz = () => guard('KMZ', async () => {
    const path = await pickSavePath(base + '_clean', 'kmz', 'KMZ'); if (!path) return
    await api.exportKmz(path, visibleIds)
  })
  const geojson = () => guard('GeoJSON', async () => {
    const path = await pickSavePath(base, 'geojson', 'GeoJSON'); if (!path) return
    await api.exportGeojson(path, visibleIds)
  })

  return (
    <div className="panel">
      <h2>CIM layout</h2>
      <div className="row"><input type="text" value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Map title" /></div>
      <div className="row"><input type="text" value={subtitle} onChange={(e) => setSubtitle(e.target.value)} placeholder="Subtitle" /></div>
      <div className="row"><input type="text" value={source} onChange={(e) => setSource(e.target.value)} placeholder="Source note" /></div>
      <div className="row">
        <span className="muted">Page</span>
        <select value={page} onChange={(e) => setPage(e.target.value as 'slide' | 'letter')}>
          {Object.entries(PAGE_SIZES).map(([k, v]) => <option key={k} value={k}>{v.label}</option>)}
        </select>
        <span className="muted">Resolution</span>
        <select value={scale} onChange={(e) => setScale(Number(e.target.value))}>
          <option value={1}>1× (screen)</option>
          <option value={2}>2×</option>
          <option value={3}>3× (print)</option>
          <option value={4}>4×</option>
        </select>
      </div>
      <p className="muted" style={{ margin: '0 0 8px' }}>The export captures the current map view. Pan and zoom until the frame looks right, then export.</p>

      <h2>Presentation</h2>
      <div className="row">
        <button className="primary grow" disabled={!!busy} onClick={pdf}>PDF (title, legend, scale bar)</button>
      </div>
      <div className="row">
        <button className="grow" disabled={!!busy} onClick={png}>PNG</button>
        <button className="grow" disabled={!!busy} onClick={svg}>SVG (routes only)</button>
      </div>

      <h2>Data</h2>
      <div className="row">
        <button className="grow" disabled={!!busy} onClick={kmz}>Cleaned KMZ</button>
        <button className="grow" disabled={!!busy} onClick={geojson}>GeoJSON</button>
      </div>
      <div className="note ok">Exports contain only names, folders, classes, styles and geometry. ExtendedData, file paths, author and document metadata are stripped.</div>

      <h2>Legend preview</h2>
      {legend().length === 0 ? <p className="muted">No classified routes yet.</p> : legend().map((e) => (
        <div key={e.label} className="row"><i className={`swatch ${e.is_fill ? 'fill' : ''}`} style={{ background: e.color, height: e.is_fill ? 10 : Math.max(2, e.width) }} /> {e.label}</div>
      ))}
      {busy && <div className="note">Exporting {busy}…</div>}
    </div>
  )
}
