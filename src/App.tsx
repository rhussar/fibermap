import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { api, isTauri, onFileDrop, pickBasemap, pickImportFiles, pickProjectFile, pickSavePath } from './api'
import CleanupPanel from './components/CleanupPanel'
import ExportPanel from './components/ExportPanel'
import LayerPanel from './components/LayerPanel'
import MapView, { type MapHandle } from './components/MapView'
import { fmtMiles, unionBounds } from './geo'
import type { FeatureCollection, FeatureProps, ImportResult, ProjectSummary } from './types'

type Tab = 'layers' | 'cleanup' | 'export'
type Notice = { msg: string; kind: 'ok' | 'err' | 'warn' } | null

export default function App() {
  const [project, setProject] = useState<ProjectSummary>({ name: 'Untitled deal', path: null, layers: [], audit: [] })
  const [data, setData] = useState<Record<number, FeatureCollection>>({})
  const [tab, setTab] = useState<Tab>('layers')
  const [activeId, setActiveId] = useState<number | null>(null)
  const [selected, setSelected] = useState<{ layerId: number; featureId: number; props: FeatureProps } | null>(null)
  const [drawing, setDrawing] = useState(false)
  const [notice, setNotice] = useState<Notice>(null)
  const [view, setView] = useState({ zoom: 6, lat: 32.8, lng: -96.8 })
  const [lastImport, setLastImport] = useState<ImportResult[] | null>(null)
  const [basemap, setBasemap] = useState<string | null>(null)
  const [totalMiles, setTotalMiles] = useState(0)
  const map = useRef<MapHandle | null>(null)
  const dataRef = useRef(data)
  dataRef.current = data

  const notify = useCallback((msg: string, kind: 'ok' | 'err' | 'warn' = 'warn') => {
    setNotice({ msg, kind })
    window.setTimeout(() => setNotice((n) => (n?.msg === msg ? null : n)), 6000)
  }, [])

  /** Reload the project summary and the GeoJSON of every layer (cheap for Phase 1 sizes; diffing comes later). */
  const refresh = useCallback(async (onlyLayer?: number) => {
    const p = await api.projectSummary()
    setProject(p)
    const next: Record<number, FeatureCollection> = {}
    let miles = 0
    for (const l of p.layers) {
      next[l.id] = onlyLayer !== undefined && onlyLayer !== l.id && dataRef.current[l.id] ? dataRef.current[l.id] : await api.layerGeojson(l.id)
      const m = await api.layerMetrics(l.id)
      miles += m.total_miles
    }
    setData(next)
    setTotalMiles(miles)
    setSelected(null)
    if (activeId !== null && !p.layers.some((l) => l.id === activeId)) setActiveId(p.layers[0]?.id ?? null)
    return p
  }, [activeId])

  useEffect(() => { refresh().catch((e) => notify(String(e), 'err')) }, []) // eslint-disable-line react-hooks/exhaustive-deps

  const importPaths = useCallback(async (paths: string[]) => {
    if (!paths.length) return
    notify(`Importing ${paths.length} file${paths.length > 1 ? 's' : ''}…`, 'ok')
    try {
      const results = await api.importKml(paths)
      setLastImport(results)
      const p = await refresh()
      const imported = p.layers.filter((l) => results.some((r) => r.layer.id === l.id))
      const b = unionBounds(imported)
      if (b) map.current?.fitBounds(b)
      setActiveId(results[results.length - 1]?.layer.id ?? null)
      const total = results.reduce((n, r) => n + r.report.features, 0)
      const nl = results.reduce((n, r) => n + r.report.network_links_ignored.length + r.report.remote_hrefs_ignored.length, 0)
      notify(`Imported ${total.toLocaleString()} features${nl ? ` · ${nl} network link${nl > 1 ? 's' : ''} ignored` : ''}`, nl ? 'warn' : 'ok')
    } catch (e) {
      notify(`Import failed: ${e}`, 'err')
    }
  }, [notify, refresh])

  useEffect(() => {
    let off = () => {}
    onFileDrop((paths) => importPaths(paths)).then((u) => { off = u })
    return () => off()
  }, [importPaths])

  const doImport = () => pickImportFiles().then(importPaths)
  const doNew = async () => {
    if (project.layers.length && !confirm('Start a new project? Unsaved changes will be lost.')) return
    const name = prompt('Project name', 'New deal') ?? 'New deal'
    await api.newProject(name); await refresh()
  }
  const doOpen = async () => {
    const path = await pickProjectFile(); if (!path) return
    try { await api.openProject(path); const p = await refresh(); const b = unionBounds(p.layers); if (b) map.current?.fitBounds(b); notify('Project opened', 'ok') }
    catch (e) { notify(`Open failed: ${e}`, 'err') }
  }
  const doSave = async (as = false) => {
    let path: string | undefined
    if (as || !project.path) { const p = await pickSavePath(project.name.replace(/[^\w.-]+/g, '_') || 'deal', 'gpkg', 'FiberMap project'); if (!p) return; path = p }
    try { const saved = await api.saveProject(path); await refresh(); notify(`Saved ${saved.split(/[\\/]/).pop()}`, 'ok') }
    catch (e) { notify(`Save failed: ${e}`, 'err') }
  }
  const doBasemap = async () => {
    const url = await pickBasemap()
    if (!url) { if (!isTauri) notify('Basemap loading needs the desktop app', 'warn'); return }
    setBasemap(url); map.current?.setBasemap(url); notify('Offline basemap loaded', 'ok')
  }
  const clearBasemap = () => { setBasemap(null); map.current?.setBasemap(null) }

  const onDrawFinish = async (ring: [number, number][]) => {
    setDrawing(false)
    if (activeId === null) return
    try { const n = await api.clipLayer(activeId, ring); await refresh(activeId); notify(`Clipped: ${n} features removed`, 'ok') }
    catch (e) { notify(String(e), 'err') }
  }

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey
      if (mod && e.key === 'o') { e.preventDefault(); doOpen() }
      if (mod && e.key === 's') { e.preventDefault(); doSave(e.shiftKey) }
      if (mod && e.key === 'i') { e.preventDefault(); doImport() }
      if (e.key === 'Escape') setDrawing(false)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const activeLayer = project.layers.find((l) => l.id === activeId) ?? null
  const usedClasses = useMemo(() => {
    const s = new Set<string>()
    for (const l of project.layers) if (l.visible) for (const f of data[l.id]?.features ?? []) s.add(f.properties.class)
    return s
  }, [project.layers, data])
  const vertexCount = useMemo(() => Object.values(data).reduce((n, fc) => n + fc.features.reduce((m, f) => m + coordCount(f.geometry), 0), 0), [data])

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">Fiber<span>Map</span></div>
        <div className="project" title={project.path ?? 'unsaved'}>{project.name}{project.path ? ` — ${project.path}` : ' — unsaved'}</div>
        <button onClick={doNew}>New</button>
        <button onClick={doOpen}>Open…</button>
        <button onClick={() => doSave(false)}>Save</button>
        <button onClick={() => doSave(true)}>Save As…</button>
        {basemap ? <button onClick={clearBasemap}>Remove basemap</button> : <button onClick={doBasemap}>Basemap…</button>}
        <span className="offline" title="No network access: CSP blocks remote resources and no HTTP plugin is enabled">● Offline</span>
      </header>

      <aside className="sidebar">
        <nav className="tabs">
          {(['layers', 'cleanup', 'export'] as Tab[]).map((t) => (
            <button key={t} className={tab === t ? 'active' : ''} onClick={() => setTab(t)}>{t[0].toUpperCase() + t.slice(1)}</button>
          ))}
        </nav>
        {notice && <div className={`note ${notice.kind}`} style={{ margin: '8px 12px 0' }}>{notice.msg}</div>}
        {tab === 'layers' && (
          <>
            <LayerPanel layers={project.layers} activeId={activeId} onActivate={setActiveId} onChanged={() => refresh()} onZoom={(l) => l.bounds && map.current?.fitBounds(l.bounds)} onImport={doImport} />
            {lastImport && lastImport.some((r) => r.report.network_links_ignored.length || r.report.remote_hrefs_ignored.length || r.report.extended_data_stripped || r.report.dropped) && (
              <div style={{ padding: '0 12px 12px' }}>
                <h2>Last import</h2>
                {lastImport.map((r) => (
                  <div key={r.layer.id} className="card">
                    <div className="title">{r.layer.name}</div>
                    <div className="kv">
                      <span>Features</span><span className="v">{r.report.features}</span>
                      <span>Dropped (invalid)</span><span className="v">{r.report.dropped}</span>
                      <span>ExtendedData stripped</span><span className="v">{r.report.extended_data_stripped}</span>
                      <span>Network links ignored</span><span className="v">{r.report.network_links_ignored.length + r.report.remote_hrefs_ignored.length}</span>
                    </div>
                    {r.report.network_links_ignored.map((u) => <div key={u} className="muted" style={{ fontSize: 11, wordBreak: 'break-all' }}>⛔ {u}</div>)}
                  </div>
                ))}
              </div>
            )}
          </>
        )}
        {tab === 'cleanup' && <CleanupPanel layer={activeLayer} selected={selected} drawing={drawing} onDrawingChange={setDrawing} onChanged={() => refresh(activeId ?? undefined)} notify={notify} />}
        {tab === 'export' && <ExportPanel projectName={project.name} layers={project.layers} usedClasses={usedClasses} map={map} notify={notify} />}
        {tab === 'layers' && project.audit.length > 0 && (
          <div style={{ padding: '0 12px 12px' }}>
            <h2>Audit log</h2>
            <div className="audit">{project.audit.slice(0, 30).join('\n')}</div>
          </div>
        )}
      </aside>

      <main className="map-wrap">
        <MapView ref={map} layers={project.layers} data={data} selected={selected} drawing={drawing} onSelect={(s) => { setSelected(s); if (s) setActiveId(s.layerId) }} onDrawFinish={onDrawFinish} onViewChange={setView} />
        {drawing && <div className="drawhint">Click to add vertices · double-click to finish · Esc to cancel</div>}
        {project.layers.length === 0 && (
          <div className="empty"><div>
            <div style={{ fontWeight: 600, marginBottom: 6 }}>Drop KMZ or KML files here</div>
            <div className="muted">or use Import in the Layers tab</div>
          </div></div>
        )}
        {usedClasses.size > 0 && (
          <div className="legend">
            <div className="t">{project.name}</div>
            {Array.from(usedClasses).map((c) => {
              const spec = { long_haul: ['Long haul', '#d62828'], metro: ['Metro', '#1d4ed8'], lateral: ['Lateral', '#059669'], planned: ['Planned', '#9333ea'], footprint: ['Footprint', '#f59e0b'], unclassified: ['Unclassified', '#6b7280'] }[c] ?? [c, '#999']
              return <div key={c} className="e"><i className={`swatch ${c === 'footprint' ? 'fill' : ''}`} style={{ background: spec[1] }} /> {spec[0]}</div>
            })}
          </div>
        )}
      </main>

      <footer className="statusbar">
        <span>{project.layers.length} layer{project.layers.length === 1 ? '' : 's'}</span>
        <span>{vertexCount.toLocaleString()} vertices</span>
        <span>{fmtMiles(totalMiles)} route mi</span>
        <span className="spacer" />
        <span>z {view.zoom.toFixed(2)} · {view.lat.toFixed(4)}, {view.lng.toFixed(4)}</span>
        {!isTauri && <span style={{ color: '#b45309' }}>browser preview (mock backend)</span>}
      </footer>
    </div>
  )
}

function coordCount(g: GeoJSON.Geometry): number {
  switch (g.type) {
    case 'Point': return 1
    case 'LineString': return g.coordinates.length
    case 'Polygon': return g.coordinates.reduce((n, r) => n + r.length, 0)
    default: return 0
  }
}
