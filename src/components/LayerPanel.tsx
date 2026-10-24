import { useEffect, useState } from 'react'
import { api } from '../api'
import { fmtMiles } from '../geo'
import { ROUTE_CLASSES, type LayerSummary, type Metrics } from '../types'

interface Props {
  layers: LayerSummary[]
  activeId: number | null
  onActivate(id: number): void
  onChanged(): void
  onZoom(l: LayerSummary): void
  onImport(): void
}

export default function LayerPanel({ layers, activeId, onActivate, onChanged, onZoom, onImport }: Props) {
  return (
    <div className="panel">
      <div className="row">
        <button className="primary grow" onClick={onImport}>Import KMZ / KML…</button>
      </div>
      <p className="muted" style={{ margin: '4px 0 10px' }}>Or drag files onto the map. Nothing is uploaded; all parsing runs locally.</p>
      {layers.length === 0 && <p className="muted">No layers yet.</p>}
      {layers.map((l) => (
        <LayerCard key={l.id} layer={l} active={l.id === activeId} onActivate={() => onActivate(l.id)} onChanged={onChanged} onZoom={() => onZoom(l)} />
      ))}
    </div>
  )
}

function LayerCard({ layer, active, onActivate, onChanged, onZoom }: { layer: LayerSummary; active: boolean; onActivate(): void; onChanged(): void; onZoom(): void }) {
  const [metrics, setMetrics] = useState<Metrics | null>(null)
  const [editing, setEditing] = useState(false)
  const [name, setName] = useState(layer.name)

  useEffect(() => {
    let live = true
    api.layerMetrics(layer.id).then((m) => live && setMetrics(m)).catch(() => {})
    return () => { live = false }
  }, [layer.id, layer.features])

  const toggle = async (e: React.ChangeEvent<HTMLInputElement>) => { await api.setLayerVisible(layer.id, e.target.checked); onChanged() }
  const rename = async () => { setEditing(false); if (name.trim() && name !== layer.name) { await api.renameLayer(layer.id, name.trim()); onChanged() } }
  const remove = async () => { if (confirm(`Remove layer "${layer.name}"?`)) { await api.removeLayer(layer.id); onChanged() } }

  return (
    <div className={`card ${active ? 'selected' : ''}`} onClick={onActivate}>
      <div className="title">
        <input type="checkbox" checked={layer.visible} onChange={toggle} onClick={(e) => e.stopPropagation()} title="Show on map" />
        {editing ? (
          <input type="text" value={name} autoFocus onChange={(e) => setName(e.target.value)} onBlur={rename} onKeyDown={(e) => e.key === 'Enter' && rename()} onClick={(e) => e.stopPropagation()} />
        ) : (
          <span className="grow" onDoubleClick={() => setEditing(true)} style={{ flex: 1 }}>{layer.name}</span>
        )}
        <button className="icon" title="Zoom to layer" onClick={(e) => { e.stopPropagation(); onZoom() }}>⌖</button>
        <button className="icon danger" title="Remove layer" onClick={(e) => { e.stopPropagation(); remove() }}>×</button>
      </div>
      <div className="meta">{layer.source} · {layer.features.toLocaleString()} features{metrics ? ` · ${metrics.vertices.toLocaleString()} vertices` : ''}</div>
      {metrics && (
        <div className="kv" style={{ marginTop: 6 }}>
          {metrics.total_miles > 0 && (<><span>Route miles</span><span className="v">{fmtMiles(metrics.total_miles)}</span></>)}
          {ROUTE_CLASSES.filter((c) => metrics.miles_by_class[c.id]).map((c) => (
            <span key={c.id} style={{ display: 'contents' }}>
              <span style={{ paddingLeft: 10 }}><i className="swatch" style={{ background: c.color }} /> {c.label}</span>
              <span className="v">{fmtMiles(metrics.miles_by_class[c.id])}</span>
            </span>
          ))}
          {metrics.footprint_sqmi > 0 && (<><span>Footprint area</span><span className="v">{Math.round(metrics.footprint_sqmi).toLocaleString()} sq mi</span></>)}
        </div>
      )}
    </div>
  )
}
