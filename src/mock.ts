// Browser-only mock of the Rust backend with a small synthetic fiber network near Dallas.
import type { FeatureCollection, FeatureProps, LayerSummary, ProjectSummary, RouteClass } from './types'

interface MockFeature {
  id: number; layer_id: number; name: string; folder: string; class: RouteClass
  stroke: string; width: number; fill: string; fill_opacity: number; visible: boolean
  geometry: GeoJSON.Geometry
}
interface MockLayer { id: number; name: string; source: string; visible: boolean; features: MockFeature[] }

function haversineMi(a: number[], b: number[]) {
  const R = 3958.7613, toR = Math.PI / 180
  const dLat = (b[1] - a[1]) * toR, dLon = (b[0] - a[0]) * toR
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(a[1] * toR) * Math.cos(b[1] * toR) * Math.sin(dLon / 2) ** 2
  return 2 * R * Math.asin(Math.sqrt(h))
}

export function createMock() {
  let nextId = 1
  const project: { name: string; layers: MockLayer[]; audit: string[] } = { name: 'Demo deal', layers: [], audit: [] }
  const log = (m: string) => project.audit.unshift(`${new Date().toISOString().slice(0, 19)}Z ${m}`)

  const bounds = (l: MockLayer): LayerSummary['bounds'] => {
    let b: [number, number, number, number] | null = null
    for (const f of l.features) {
      const cs: number[][] = f.geometry.type === 'Point' ? [f.geometry.coordinates]
        : f.geometry.type === 'LineString' ? f.geometry.coordinates
        : f.geometry.type === 'Polygon' ? f.geometry.coordinates.flat() : []
      for (const c of cs) b = b ? [Math.min(b[0], c[0]), Math.min(b[1], c[1]), Math.max(b[2], c[0]), Math.max(b[3], c[1])] : [c[0], c[1], c[0], c[1]]
    }
    return b
  }
  const summary = (l: MockLayer): LayerSummary => ({ id: l.id, name: l.name, source: l.source, visible: l.visible, features: l.features.length, bounds: bounds(l) })
  const psummary = (): ProjectSummary => ({ name: project.name, path: null, layers: project.layers.map(summary), audit: project.audit })
  const layer = (id: number) => { const l = project.layers.find((x) => x.id === id); if (!l) throw new Error(`not found: layer ${id}`); return l }

  function demoLayer(): MockLayer {
    const lid = nextId++
    const feats: MockFeature[] = []
    const mk = (name: string, folder: string, cls: RouteClass, stroke: string, width: number, coords: number[][]) =>
      feats.push({ id: nextId++, layer_id: lid, name, folder, class: cls, stroke, width, fill: stroke, fill_opacity: 0.25, visible: true, geometry: { type: 'LineString', coordinates: coords } })
    // Long haul: Dallas -> Austin, wiggly.
    const lh: number[][] = []
    for (let i = 0; i <= 60; i++) { const t = i / 60; lh.push([-96.80 - 0.95 * t + 0.08 * Math.sin(t * 9), 32.78 - 2.5 * t + 0.05 * Math.cos(t * 7)]) }
    mk('DFW-AUS Backbone', 'Long Haul', 'long_haul', '#d62828', 3, lh)
    // Metro ring around Dallas.
    const ring: number[][] = []
    for (let i = 0; i <= 48; i++) { const a = (i / 48) * Math.PI * 2; ring.push([-96.80 + 0.18 * Math.cos(a), 32.78 + 0.14 * Math.sin(a)]) }
    mk('Dallas Metro Ring', 'Metro', 'metro', '#1d4ed8', 2, ring.slice(0, 25))
    mk('Dallas Metro Ring', 'Metro', 'metro', '#1d4ed8', 2, ring.slice(24))
    // Laterals.
    for (let i = 0; i < 14; i++) {
      const a = (i / 14) * Math.PI * 2
      const s = [-96.80 + 0.18 * Math.cos(a), 32.78 + 0.14 * Math.sin(a)]
      mk(`Lateral ${i + 1}`, 'Laterals', 'lateral', '#059669', 1.5, [s, [s[0] + 0.05 * Math.cos(a), s[1] + 0.04 * Math.sin(a)]])
    }
    mk('Planned Fort Worth Extension', 'Planned', 'planned', '#9333ea', 2, [[-96.98, 32.78], [-97.15, 32.76], [-97.33, 32.75]])
    // Duplicate on purpose so cleanup has work.
    feats.push({ ...feats[3], id: nextId++ })
    return { id: lid, name: 'Sample Provider', source: 'sample.kmz', visible: true, features: feats }
  }

  const toFC = (l: MockLayer): FeatureCollection => ({
    type: 'FeatureCollection',
    features: l.features.map((f) => {
      const { geometry, ...props } = f
      return { type: 'Feature', id: f.id, geometry, properties: props as FeatureProps }
    }),
  })

  const handlers: Record<string, (a: any) => any> = {
    project_summary: () => psummary(),
    new_project: ({ name }) => { project.name = name; project.layers = []; project.audit = []; log('project created'); return psummary() },
    import_kml: ({ paths }) => paths.map(() => { const l = demoLayer(); project.layers.push(l); log(`imported ${l.source} (${l.features.length} features)`)
      return { layer: summary(l), report: { features: l.features.length, dropped: 1, extended_data_stripped: 3, network_links_ignored: ['http://example.com/live.kml'], remote_hrefs_ignored: [], warnings: [] } } }),
    layer_geojson: ({ layerId }) => toFC(layer(layerId)),
    layer_metrics: ({ layerId }) => {
      const l = layer(layerId); const m = { features: l.features.length, vertices: 0, total_miles: 0, miles_by_class: {} as Record<string, number>, miles_by_folder: {} as Record<string, number>, footprint_sqmi: 0, points: 0, lines: 0, polygons: 0 }
      for (const f of l.features) {
        if (f.geometry.type === 'LineString') { m.lines++; let mi = 0; const c = f.geometry.coordinates; m.vertices += c.length
          for (let i = 1; i < c.length; i++) mi += haversineMi(c[i - 1], c[i])
          m.total_miles += mi; m.miles_by_class[f.class] = (m.miles_by_class[f.class] ?? 0) + mi; m.miles_by_folder[f.folder] = (m.miles_by_folder[f.folder] ?? 0) + mi }
        else if (f.geometry.type === 'Polygon') { m.polygons++; m.footprint_sqmi += 412.5 } else m.points++
      }
      return m
    },
    set_layer_visible: ({ layerId, visible }) => { layer(layerId).visible = visible },
    rename_layer: ({ layerId, name }) => { layer(layerId).name = name },
    remove_layer: ({ layerId }) => { project.layers = project.layers.filter((l) => l.id !== layerId) },
    cleanup_layer: ({ layerId }) => {
      const l = layer(layerId); const before = l.features.length
      const seen = new Set<string>(); l.features = l.features.filter((f) => { const k = JSON.stringify(f.geometry); if (seen.has(k)) return false; seen.add(k); return true })
      const dups = before - l.features.length
      // merge the two ring halves
      const halves = l.features.filter((f) => f.name === 'Dallas Metro Ring')
      let merged = 0
      if (halves.length === 2 && halves[0].geometry.type === 'LineString' && halves[1].geometry.type === 'LineString') {
        halves[0].geometry.coordinates = [...halves[0].geometry.coordinates, ...halves[1].geometry.coordinates.slice(1)]
        l.features = l.features.filter((f) => f !== halves[1]); merged = 1
      }
      log(`cleanup '${l.name}'`)
      return { before, after: l.features.length, invalid_fixed: 0, removed_empty: 0, removed_duplicates: dups, merged_segments: merged, stray_points_removed: 0, vertices_before: 0, vertices_after: 0 }
    },
    reclassify: ({ layerId, rules, featureIds, class: cls }) => {
      let n = 0; for (const f of layer(layerId).features) {
        if (featureIds && cls && featureIds.includes(f.id)) { f.class = cls; n++ }
        const hay = `${f.folder} ${f.name}`.toLowerCase()
        const r = rules.find((r: any) => r.contains && hay.includes(r.contains.toLowerCase())); if (r && f.class !== r.class) { f.class = r.class; n++ }
      } return n
    },
    auto_classify: () => 0,
    delete_features: ({ layerId, featureIds }) => { const l = layer(layerId); const n = l.features.length; l.features = l.features.filter((f) => !featureIds.includes(f.id)); return n - l.features.length },
    rename_features: ({ layerId, featureIds, name }) => { let n = 0; for (const f of layer(layerId).features) if (featureIds.includes(f.id)) { f.name = name; n++ } return n },
    style_layer: ({ layerId, class: cls, patch }) => { let n = 0; for (const f of layer(layerId).features) if (!cls || f.class === cls) { Object.assign(f, patch); n++ } return n },
    footprint_layer: ({ layerId, fill }) => {
      const src = layer(layerId); const b = bounds(src)!; const lid = nextId++
      const pad = 0.03; const ring = [[b[0] - pad, b[1] - pad], [b[2] + pad, b[1] - pad], [b[2] + pad, b[3] + pad], [b[0] - pad, b[3] + pad], [b[0] - pad, b[1] - pad]]
      const l: MockLayer = { id: lid, name: `${src.name} footprint`, source: src.name, visible: true, features: [{ id: nextId++, layer_id: lid, name: `${src.name} footprint`, folder: '', class: 'footprint', stroke: fill, width: 1.5, fill, fill_opacity: 0.3, visible: true, geometry: { type: 'Polygon', coordinates: [ring] } }] }
      project.layers.push(l); log(`footprint built from '${src.name}'`); return summary(l)
    },
    clip_layer: ({ layerId }) => { const l = layer(layerId); const n = l.features.length; l.features = l.features.slice(0, Math.max(1, Math.floor(n * 0.6))); return n - l.features.length },
    save_project: ({ path }) => { log('saved (mock)'); return path ?? 'demo://project.gpkg' },
    open_project: () => psummary(),
    export_kmz: () => {}, export_geojson: () => {}, export_svg: () => {}, export_pdf: () => {}, export_png: () => {},
  }

  return async <T,>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
    const h = handlers[cmd]
    if (!h) throw new Error(`mock: unknown command ${cmd}`)
    await new Promise((r) => setTimeout(r, 30))
    return h(args) as T
  }
}
