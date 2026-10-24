# FiberMap

Fast, fully offline fiber-provider mapping for CIMs. Replaces the one QGIS workflow a banking
analyst actually needs: import a provider's KMZ/KML files, clean them up, style them, measure
route miles, and export presentation-ready PNG / PDF / SVG plus a cleaned KMZ or GeoPackage.

Mac is the development platform; Windows (signed MSI/NSIS) is the ship target. One codebase.

## Stack

| Layer | Choice |
|---|---|
| Shell | Tauri 2 (Rust + system WebView2 / WKWebView), ~10 MB installer |
| Map | MapLibre GL JS (WebGL). GeoJSON sources are tiled and simplified per zoom in a worker. |
| UI | React 19 + TypeScript + Vite |
| Core | Rust: `quick-xml` (KML), `zip` (KMZ), `geo` + `rstar` (cleanup, hull, index), `rusqlite` (GeoPackage), `printpdf` |
| Project file | GeoPackage `.gpkg` (QGIS can open it) |
| Basemap | Optional local Protomaps PMTiles file, loaded via the Tauri asset protocol. No network. |

## Run

```bash
npm install
npm run tauri dev      # desktop app (needs Rust: https://rustup.rs)
npm run dev            # browser-only UI preview with a mock backend
npm test               # frontend unit tests
cargo test --manifest-path src-tauri/Cargo.toml --all-targets   # Rust tests incl. fixture end-to-end
npm run tauri build    # local installer for the current OS
```

CI (`.github/workflows/build.yml`) tests on macOS and Windows, builds DMG + MSI/NSIS, runs
`cargo audit`, `cargo deny`, `npm audit`, and attaches CycloneDX SBOMs.

## Security model (bank IT review)

- **No network.** No HTTP plugin, no updater, no shell plugin (`deny.toml` bans them from the
  dependency tree). CSP is `default-src 'self'`; the only extra origins are Tauri's own `ipc:` and
  `asset:` schemes for the local basemap file.
- **Hostile KML/KMZ.** DOCTYPE/entities rejected (no XXE). `NetworkLink` and remote `href`s are
  reported in the import summary and never fetched. KMZ limits: 2,000 entries, 2 GiB total,
  200:1 ratio, no path traversal. 512 MiB cap on any KML document.
- **Export hygiene.** Exports carry only name, folder, class, style, geometry. `ExtendedData`,
  descriptions, source paths, author and document metadata are stripped. PNGs are re-encoded in
  Rust so browser metadata chunks never survive. Only file *names* (never paths) are stored.
- **Least privilege.** Per-user install, reads only user-picked files, writes only where the user
  chooses. Every edit is appended to an audit log stored in the project file.

## Layout

```
src-tauri/src/
  kml/        parser + KMZ reader + sanitizer
  geom/       repair, dedupe, merge, simplify, footprint, clip, metrics, Albers (EPSG:5070)
  store/      GeoPackage read/write, WKB codec
  export/     KMZ, GeoJSON, SVG, PDF
  lib.rs      Tauri commands and app state
src/          React UI (MapView, LayerPanel, CleanupPanel, ExportPanel)
fixtures/     synthetic sample_fiber.kmz used by the end-to-end test
```

## Roadmap (from the plan)

- Phase 1 (this): CIM workflow. **Done:** import, cleanup, classify, style, footprint, clip,
  metrics, GeoPackage, PNG/PDF/SVG/KMZ/GeoJSON export, offline basemap hook, CI matrix.
  **Open:** fuzz target in CI, TIGER boundaries + per-state/county miles, labels (needs local
  glyphs), Authenticode certificate, acceptance targets measured on real provider files.
- Phase 2: FCC BDC import (polars), H3 r8 aggregation, overlap matrix.
- Phase 3: entity model, acquisitions, carve-outs, scenarios, diff map.
- Phase 4: fuzzing, signing, SBOM packet, optional project encryption, pilot.
