import { useState } from 'react'
import { api } from '../api'
import { ROUTE_CLASSES, type CleanupOptions, type CleanupReport, type FeatureProps, type LayerSummary, type RouteClass } from '../types'

interface Props {
  layer: LayerSummary | null
  selected: { layerId: number; featureId: number; props: FeatureProps } | null
  drawing: boolean
  onDrawingChange(v: boolean): void
  onChanged(): void
  notify(msg: string, kind?: 'ok' | 'err' | 'warn'): void
}

const DEFAULTS: CleanupOptions = { repair: true, dedupe: true, merge_touching: true, snap_tolerance_m: 1, drop_stray_points: false, simplify_m: 0 }

export default function CleanupPanel({ layer, selected, drawing, onDrawingChange, onChanged, notify }: Props) {
  const [opts, setOpts] = useState<CleanupOptions>(DEFAULTS)
  const [report, setReport] = useState<CleanupReport | null>(null)
  const [busy, setBusy] = useState(false)
  const [ruleText, setRuleText] = useState('')
  const [ruleClass, setRuleClass] = useState<RouteClass>('metro')
  const [concavity, setConcavity] = useState(2)
  const [fpColor, setFpColor] = useState('#f59e0b')
  const [newName, setNewName] = useState('')

  if (!layer) return <div className="panel"><p className="muted">Select a layer in the Layers tab first.</p></div>
  const set = <K extends keyof CleanupOptions>(k: K, v: CleanupOptions[K]) => setOpts({ ...opts, [k]: v })

  const run = async () => {
    setBusy(true)
    try { const r = await api.cleanupLayer(layer.id, opts); setReport(r); onChanged(); notify(`Cleanup done: ${r.before} → ${r.after} features`, 'ok') }
    catch (e) { notify(String(e), 'err') } finally { setBusy(false) }
  }
  const addRule = async () => {
    if (!ruleText.trim()) return
    const n = await api.reclassify(layer.id, [{ contains: ruleText.trim(), class: ruleClass }])
    setRuleText(''); onChanged(); notify(`Reclassified ${n} features`, 'ok')
  }
  const auto = async () => { const n = await api.autoClassify(layer.id); onChanged(); notify(`Auto-classified ${n} features by folder and name keywords`, 'ok') }
  const applyTemplate = async () => {
    for (const c of ROUTE_CLASSES) await api.styleLayer(layer.id, c.id, { stroke: c.color, width: c.width, fill: c.color })
    onChanged(); notify('CIM palette applied by class', 'ok')
  }
  const footprint = async () => {
    try { await api.footprintLayer(layer.id, concavity, fpColor); onChanged(); notify('Footprint layer created', 'ok') }
    catch (e) { notify(String(e), 'err') }
  }
  const sel = selected && selected.layerId === layer.id ? selected : null
  const delSel = async () => { if (!sel) return; await api.deleteFeatures(layer.id, [sel.featureId]); onChanged(); notify('Feature deleted', 'ok') }
  const delSameName = async () => {
    if (!sel) return
    const fc = await api.layerGeojson(layer.id)
    const ids = fc.features.filter((f) => f.properties.name === sel.props.name).map((f) => f.properties.id)
    if (confirm(`Delete ${ids.length} features named "${sel.props.name}"?`)) { await api.deleteFeatures(layer.id, ids); onChanged() }
  }
  const renameSel = async () => { if (!sel || !newName.trim()) return; await api.renameFeatures(layer.id, [sel.featureId], newName.trim()); setNewName(''); onChanged() }
  const classSel = async (c: RouteClass) => { if (!sel) return; await api.reclassify(layer.id, [], [sel.featureId], c); onChanged() }

  return (
    <div className="panel">
      <h2>Fix geometry · {layer.name}</h2>
      <label><input type="checkbox" checked={opts.repair} onChange={(e) => set('repair', e.target.checked)} /> Repair invalid geometry (close rings, drop zero-length)</label>
      <label><input type="checkbox" checked={opts.dedupe} onChange={(e) => set('dedupe', e.target.checked)} /> Remove duplicate segments</label>
      <label><input type="checkbox" checked={opts.merge_touching} onChange={(e) => set('merge_touching', e.target.checked)} /> Snap and merge touching segments</label>
      <div className="row" style={{ paddingLeft: 22 }}>
        <span className="muted">Snap tolerance</span>
        <input type="number" min={0} step={0.5} value={opts.snap_tolerance_m} onChange={(e) => set('snap_tolerance_m', Number(e.target.value))} style={{ width: 70 }} />
        <span className="muted">m</span>
      </div>
      <label><input type="checkbox" checked={opts.drop_stray_points} onChange={(e) => set('drop_stray_points', e.target.checked)} /> Drop stray points</label>
      <div className="row">
        <span className="muted">Simplify</span>
        <input type="number" min={0} step={1} value={opts.simplify_m} onChange={(e) => set('simplify_m', Number(e.target.value))} style={{ width: 70 }} />
        <span className="muted">m (0 = off)</span>
      </div>
      <div className="row"><button className="primary grow" disabled={busy} onClick={run}>{busy ? 'Working…' : 'Run cleanup'}</button></div>
      {report && (
        <div className="kv card">
          <span>Features</span><span className="v">{report.before} → {report.after}</span>
          <span>Vertices</span><span className="v">{report.vertices_before.toLocaleString()} → {report.vertices_after.toLocaleString()}</span>
          <span>Invalid fixed</span><span className="v">{report.invalid_fixed}</span>
          <span>Empty removed</span><span className="v">{report.removed_empty}</span>
          <span>Duplicates removed</span><span className="v">{report.removed_duplicates}</span>
          <span>Segments merged</span><span className="v">{report.merged_segments}</span>
          <span>Stray points removed</span><span className="v">{report.stray_points_removed}</span>
        </div>
      )}

      <h2>Classify</h2>
      <div className="row"><button className="grow" onClick={auto}>Auto-classify by folder / name</button></div>
      <div className="row">
        <input type="text" placeholder="name or folder contains…" value={ruleText} onChange={(e) => setRuleText(e.target.value)} />
        <select value={ruleClass} onChange={(e) => setRuleClass(e.target.value as RouteClass)} style={{ width: 120 }}>
          {ROUTE_CLASSES.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
        </select>
        <button onClick={addRule}>Apply</button>
      </div>

      <h2>Style</h2>
      <div className="row"><button className="grow" onClick={applyTemplate}>Apply CIM palette by class</button></div>
      <div className="muted" style={{ fontSize: 12 }}>
        {ROUTE_CLASSES.map((c) => <span key={c.id} style={{ marginRight: 10 }}><i className="swatch" style={{ background: c.color }} /> {c.label}</span>)}
      </div>

      <h2>Footprint from routes</h2>
      <div className="row">
        <span className="muted">Tightness</span>
        <input type="range" min={0.5} max={6} step={0.5} value={concavity} onChange={(e) => setConcavity(Number(e.target.value))} className="grow" />
        <input type="color" value={fpColor} onChange={(e) => setFpColor(e.target.value)} />
        <button onClick={footprint}>Build</button>
      </div>
      <p className="muted" style={{ margin: 0 }}>Builds a concave hull around every route vertex as a new polygon layer. Lower tightness hugs the routes.</p>

      <h2>Clip to market</h2>
      <div className="row">
        <button className={`grow ${drawing ? 'primary' : ''}`} onClick={() => onDrawingChange(!drawing)}>{drawing ? 'Cancel drawing' : 'Draw market polygon'}</button>
      </div>
      <p className="muted" style={{ margin: 0 }}>Click to add vertices, double-click to finish. Features outside are removed; lines are cut at the boundary.</p>

      <h2>Selected feature</h2>
      {!sel ? <p className="muted">Click a feature on the map.</p> : (
        <div className="card">
          <div className="title">{sel.props.name || '(unnamed)'}</div>
          <div className="meta">{sel.props.folder || 'no folder'}</div>
          <div className="row" style={{ marginTop: 6 }}>
            <select value={sel.props.class} onChange={(e) => classSel(e.target.value as RouteClass)}>
              {ROUTE_CLASSES.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
            </select>
          </div>
          <div className="row">
            <input type="text" placeholder="rename…" value={newName} onChange={(e) => setNewName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && renameSel()} />
            <button onClick={renameSel}>Rename</button>
          </div>
          <div className="row">
            <button className="danger" onClick={delSel}>Delete</button>
            <button className="danger" onClick={delSameName}>Delete all with this name</button>
          </div>
        </div>
      )}
    </div>
  )
}
