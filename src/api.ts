// Typed bridge to the Rust backend. Falls back to an in-memory mock in a plain browser
// so the UI can be developed and screenshotted without Tauri.
import type {
  CleanupOptions, CleanupReport, FeatureCollection, ImportResult, LayerSummary, Metrics,
  PdfLayout, ProjectSummary, RouteClass, StylePatch,
} from './types'
import { createMock } from './mock'

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>

let invokeImpl: Invoke
if (isTauri) {
  const { invoke } = await import('@tauri-apps/api/core')
  invokeImpl = (cmd, args) => invoke(cmd, args)
} else {
  invokeImpl = createMock()
}

const call = <T>(cmd: string, args?: Record<string, unknown>) => invokeImpl<T>(cmd, args)

export const api = {
  projectSummary: () => call<ProjectSummary>('project_summary'),
  newProject: (name: string) => call<ProjectSummary>('new_project', { name }),
  importKml: (paths: string[]) => call<ImportResult[]>('import_kml', { paths }),
  layerGeojson: (layerId: number) => call<FeatureCollection>('layer_geojson', { layerId }),
  layerMetrics: (layerId: number) => call<Metrics>('layer_metrics', { layerId }),
  setLayerVisible: (layerId: number, visible: boolean) => call<void>('set_layer_visible', { layerId, visible }),
  renameLayer: (layerId: number, name: string) => call<void>('rename_layer', { layerId, name }),
  removeLayer: (layerId: number) => call<void>('remove_layer', { layerId }),
  cleanupLayer: (layerId: number, options: CleanupOptions) => call<CleanupReport>('cleanup_layer', { layerId, options }),
  reclassify: (layerId: number, rules: { contains: string; class: RouteClass }[], featureIds?: number[], cls?: RouteClass) =>
    call<number>('reclassify', { layerId, rules, featureIds: featureIds ?? null, class: cls ?? null }),
  autoClassify: (layerId: number) => call<number>('auto_classify', { layerId }),
  deleteFeatures: (layerId: number, featureIds: number[]) => call<number>('delete_features', { layerId, featureIds }),
  renameFeatures: (layerId: number, featureIds: number[], name: string) => call<number>('rename_features', { layerId, featureIds, name }),
  styleLayer: (layerId: number, cls: RouteClass | null, patch: StylePatch) => call<number>('style_layer', { layerId, class: cls, patch }),
  footprintLayer: (layerId: number, concavity: number, fill: string) => call<LayerSummary>('footprint_layer', { layerId, concavity, fill }),
  clipLayer: (layerId: number, ring: [number, number][]) => call<number>('clip_layer', { layerId, ring }),
  saveProject: (path?: string) => call<string>('save_project', { path: path ?? null }),
  openProject: (path: string) => call<ProjectSummary>('open_project', { path }),
  exportKmz: (path: string, layerIds?: number[]) => call<void>('export_kmz', { path, layerIds: layerIds ?? null }),
  exportGeojson: (path: string, layerIds?: number[]) => call<void>('export_geojson', { path, layerIds: layerIds ?? null }),
  exportSvg: (path: string, width: number, height: number, layerIds?: number[]) => call<void>('export_svg', { path, width, height, layerIds: layerIds ?? null }),
  exportPdf: (path: string, pngBase64: string, layout: PdfLayout) => call<void>('export_pdf', { path, pngBase64, layout }),
  exportPng: (path: string, pngBase64: string) => call<void>('export_png', { path, pngBase64 }),
}

// ---- file dialogs -------------------------------------------------------

export async function pickImportFiles(): Promise<string[]> {
  if (!isTauri) return ['demo://sample.kmz']
  const { open } = await import('@tauri-apps/plugin-dialog')
  const r = await open({ multiple: true, filters: [{ name: 'KML / KMZ', extensions: ['kmz', 'kml'] }] })
  if (!r) return []
  return Array.isArray(r) ? r : [r]
}

export async function pickProjectFile(): Promise<string | null> {
  if (!isTauri) return null
  const { open } = await import('@tauri-apps/plugin-dialog')
  const r = await open({ multiple: false, filters: [{ name: 'FiberMap project', extensions: ['gpkg'] }] })
  return typeof r === 'string' ? r : null
}

export async function pickSavePath(defaultName: string, ext: string, label: string): Promise<string | null> {
  if (!isTauri) return `demo://${defaultName}.${ext}`
  const { save } = await import('@tauri-apps/plugin-dialog')
  return save({ defaultPath: `${defaultName}.${ext}`, filters: [{ name: label, extensions: [ext] }] })
}

export async function pickBasemap(): Promise<string | null> {
  if (!isTauri) return null
  const { open } = await import('@tauri-apps/plugin-dialog')
  const r = await open({ multiple: false, filters: [{ name: 'PMTiles basemap', extensions: ['pmtiles'] }] })
  if (typeof r !== 'string') return null
  const { convertFileSrc } = await import('@tauri-apps/api/core')
  return convertFileSrc(r)
}

/** Subscribe to OS drag-and-drop of files onto the window. Returns an unsubscribe. */
export async function onFileDrop(cb: (paths: string[]) => void): Promise<() => void> {
  if (!isTauri) return () => {}
  const { getCurrentWebview } = await import('@tauri-apps/api/webview')
  return getCurrentWebview().onDragDropEvent((e) => {
    if (e.payload.type === 'drop') {
      const paths = e.payload.paths.filter((p) => /\.(kmz|kml)$/i.test(p))
      if (paths.length) cb(paths)
    }
  })
}
