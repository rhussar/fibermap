export type RouteClass = 'long_haul' | 'metro' | 'lateral' | 'planned' | 'footprint' | 'unclassified'

export const ROUTE_CLASSES: { id: RouteClass; label: string; color: string; width: number }[] = [
  { id: 'long_haul', label: 'Long haul', color: '#d62828', width: 3 },
  { id: 'metro', label: 'Metro', color: '#1d4ed8', width: 2 },
  { id: 'lateral', label: 'Lateral', color: '#059669', width: 1.5 },
  { id: 'planned', label: 'Planned', color: '#9333ea', width: 2 },
  { id: 'footprint', label: 'Footprint', color: '#f59e0b', width: 1.5 },
  { id: 'unclassified', label: 'Unclassified', color: '#6b7280', width: 1.5 },
]

export interface LayerSummary {
  id: number
  name: string
  source: string
  visible: boolean
  features: number
  bounds: [number, number, number, number] | null
}

export interface ProjectSummary {
  name: string
  path: string | null
  layers: LayerSummary[]
  audit: string[]
}

export interface ImportReport {
  features: number
  dropped: number
  extended_data_stripped: number
  network_links_ignored: string[]
  remote_hrefs_ignored: string[]
  warnings: string[]
}

export interface ImportResult {
  layer: LayerSummary
  report: ImportReport
}

export interface CleanupOptions {
  repair: boolean
  dedupe: boolean
  merge_touching: boolean
  snap_tolerance_m: number
  drop_stray_points: boolean
  simplify_m: number
}

export interface CleanupReport {
  before: number
  after: number
  invalid_fixed: number
  removed_empty: number
  removed_duplicates: number
  merged_segments: number
  stray_points_removed: number
  vertices_before: number
  vertices_after: number
}

export interface Metrics {
  features: number
  vertices: number
  total_miles: number
  miles_by_class: Record<string, number>
  miles_by_folder: Record<string, number>
  footprint_sqmi: number
  points: number
  lines: number
  polygons: number
}

export interface LegendEntry {
  label: string
  color: string
  width: number
  is_fill: boolean
}

export interface PdfLayout {
  title: string
  subtitle: string
  source_note: string
  page: 'slide' | 'letter'
  legend: LegendEntry[]
  meters_per_pixel: number
  png_width_px: number
  png_height_px: number
}

export interface StylePatch {
  stroke?: string
  width?: number
  fill?: string
  fill_opacity?: number
}

export type FeatureCollection = GeoJSON.FeatureCollection<GeoJSON.Geometry, FeatureProps>

export interface FeatureProps {
  id: number
  layer_id: number
  name: string
  folder: string
  class: RouteClass
  stroke: string
  width: number
  fill: string
  fill_opacity: number
  visible: boolean
}
