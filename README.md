# FiberMap

**An offline desktop app for turning fiber-provider KMZs into maps for investment memos.**
Import a network, clean up and classify routes, measure route miles, and export a map for your deck.

[Releases](https://github.com/rhussar/fibermap/releases) · [Try the sample](#try-it) · [Compare with QGIS](#fibermap-vs-qgis)

![FiberMap showing a synthetic Texas fiber network, route mileage by class, and a before-and-after cleanup report.](docs/media/fibermap-desktop.png)

*Bluebonnet Fiber is a fictional provider. This cleanup reduced the layer from 1,867 to 1,798 features by repairing geometry, removing duplicates and empty shapes, and joining route segments.*

## Try it

Use the Windows or macOS installer on the [release page](https://github.com/rhussar/fibermap/releases/tag/v0.2.1), or build the current app with `cargo run --locked`.

1. Select **Import KMZ** and open the [Bluebonnet Fiber sample](fixtures/workflow/01_bluebonnet_provider_raw.kmz).
2. Select the layer and choose **Clean → Run cleanup**. The layer panel shows route miles by class and the cleanup report shows what changed.
3. Adjust the route styles or build a footprint, then open the menu next to **Save** to export a PNG, PDF, SVG, cleaned KMZ, or GeoJSON. Saving the project creates a GeoPackage.

## FiberMap vs. QGIS

FiberMap packages one fiber-mapping workflow into a dedicated desktop app. QGIS provides the broader GIS tools for configuring that workflow and extending it to other spatial analysis.

### Speed

![Horizontal bar chart of median time to first map on a 44 MB national KMZ. FiberMap took 1.9 seconds and QGIS 3.44.16 took 25.8 seconds.](docs/media/first-map-benchmark.png)

Both apps opened the same synthetic KMZ and rendered a full-extent map at 2,880 × 1,800 pixels with their default styling. FiberMap skipped 2,429 of the 716,724 placemarks because each had only one coordinate. [Method, raw timings, and reproduction commands](docs/benchmark.md)

### Workflow

| Task | FiberMap | QGIS |
| --- | --- | --- |
| **Get from KMZ to a map** | Import into a single workspace with layers, route classes, and an optional offline basemap. | Add vector data through the data source manager, then configure layers and styling for the project. |
| **Clean up routes** | Repair geometry, remove duplicates, and join touching segments with one configurable cleanup run. | Run individual Processing tools or combine them in a reusable model. |
| **Measure route miles** | See mileage by route class and totals for the current selection or visible layers. | Calculate geometry lengths with project-specific units and use expressions or statistics to aggregate them. |
| **Make a slide or handoff** | Export a 16:9 PDF with a key and scale, a PNG, an SVG, or a cleaned KMZ from the Save menu. | Export the map canvas directly or build a custom Print Layout with more control over the page. |
| **Work offline** | Uses local files and local basemap packs. Remote KML links are ignored during import. | Can use local datasets offline and also supports optional web map services. |
| **Extend the workflow** | Built-in tools for fiber route classes, market clipping, and footprint outlines. | General-purpose CRS, raster and vector processing, expressions, scripting, and plugins. |

QGIS documentation covers each of these workflows. [Opening data](https://docs.qgis.org/3.44/en/docs/user_manual/managing_data_source/opening_data.html) · [Vector geometry](https://docs.qgis.org/3.44/en/docs/user_manual/processing_algs/qgis/vectorgeometry.html) · [Model Designer](https://docs.qgis.org/3.44/en/docs/user_manual/processing/modeler.html) · [Layout exports](https://docs.qgis.org/3.44/en/docs/user_manual/print_layout/create_output.html)

<details>
<summary>Build, architecture, and deployment</summary>

## Stack

| Layer | Choice |
|---|---|
| UI | [egui](https://github.com/emilk/egui) / eframe (native, GPU-composited, no web view) |
| Map | Web Mercator viewport and `tiny-skia` CPU renderer with vertex thinning and culling. The desktop map and the raster map in PNG and PDF exports share a renderer. |
| Core | `quick-xml` (KML), `zip` (KMZ), `geo` + `rstar` (cleanup, hull, index), `rusqlite` (GeoPackage); PDF written by a small in-tree writer |
| Project file | GeoPackage `.gpkg` (QGIS can open it) |
| Basemap | Offline vector packs from **public-domain** US Census TIGER/Line + Natural Earth (no attribution or license fees), rendered by the same tiny-skia renderer into cached tiles. See [Basemap](#basemap). |
| Dialogs | `rfd` native file dialogs |

## Run

```bash
cargo run                      # desktop app (Rust toolchain: https://rustup.rs)
cargo test --all-targets       # unit tests + fixture end-to-end
cargo build --release          # single binary in target/release/
```

Screenshot mode for visual checks exists only with the `devtools` feature; release builds do not
contain it:

```bash
FIBERMAP_SCREENSHOT=out.png FIBERMAP_OPEN=fixtures/sample_fiber.kmz FIBERMAP_SCENE=select cargo run --features devtools
```

`FIBERMAP_SCENE` is one of the scenes listed at the top of `src/devtools.rs`. `FIBERMAP_BASEMAP`
(`light`, `dark`, `row`, `off`) picks the basemap theme and `FIBERMAP_VIEW=lon,lat,zoom` sets the view.

## Basemap

The map menu at the top right includes four basemap options.

| Theme | For |
|---|---|
| Light | CIM exports; muted so the fiber is the loudest thing on the page |
| Network ops (dark) | on-screen review; fiber colors pop |
| Rights-of-way | main-line railroads and interstates emphasized; most long-haul fiber runs in these corridors |
| None | flat background (the old look) |

It also has toggles for city names, county lines, railroads and streets. Basemap packs (`*.fmbasemap`,
SQLite, read-only) are loaded at startup from, in order: a `basemap/` folder next to the executable
(or `Contents/Resources/basemap` in a macOS bundle), `assets/basemap/` when run from a source checkout's `target/` directory, and the
deployment folders `%ProgramData%\FiberMap\basemap`, `%LOCALAPPDATA%\FiberMap\basemap`,
`~/Library/Application Support/FiberMap/basemap`. "Choose folder…" in the Basemap menu loads packs
from anywhere for the current session. (`$FIBERMAP_BASEMAP_DIR` is honored only with the `devtools`
feature.) `scripts/build-release.sh` copies the packs next to the binary. They're too big for git,
so build them:

```bash
scripts/fetch_basemap_sources.sh build/basemap_src     # ~240 MB download, needs network once
python3 -I scripts/build_basemap.py base --ne build/basemap_src/ne --tiger build/basemap_src/tiger -o assets/basemap/us_base.fmbasemap
python3 -I scripts/build_basemap.py streets --tiger build/basemap_src/tiger -o assets/basemap/streets_tx_metros.fmbasemap
```

| Pack | Contents | Size |
|---|---|---|
| `us_base` | land, lakes, rivers, urban areas, city names (Natural Earth 1:10m); states, counties (Census 1:500k); main-line railroads, interstates/freeways (TIGER, national); US/state highways (TIGER, `STATES`) | ~46 MB |
| `streets_*` | every street, ramp and service drive in the `COUNTIES` you fetch (default: DFW, Austin, San Antonio, Houston) | ~19 MB per 10 counties |

City labels are drawn on screen only. PNG/PDF exports include the basemap but not labels yet.

CI (`.github/workflows/build.yml`) tests and lints on macOS and Windows, builds a DMG and a
per-user MSI (basemap packs pulled from the `basemap-v1` release), runs `cargo audit` and
`cargo deny`, and attaches a CycloneDX SBOM. Pushing a `v*` tag puts the installers on a draft
GitHub release. See `CLAUDE.md` for the release steps.

## UI structure

```
src/ui/
  theme.rs         colors, spacing, type (one place)
  components.rs    reusable widgets: buttons, cards, sections, kv tables, toggles, pickers, toasts…
  toolbar.rs       Import / New / Open / Save, export menu, project name
  layers_panel.rs  layer cards (visibility, rename, zoom, remove, metrics), last-import summary
  inspector.rs     Clean / Market / Style tabs and selected-feature card
  map_view.rs      map texture, pan/zoom/select/draw input, zoom controls, legend, scale bar,
                   basemap switcher, city labels
  statusbar.rs     counts, cursor position, zoom
  dialogs.rs       native file dialogs wired to actions
src/app.rs         application state and all actions (no drawing)
src/tasks.rs       import/save/open/export on worker threads
src/render.rs      tiny-skia renderer + hit testing
src/viewport.rs    Web Mercator math
src/basemap/       basemap packs: loading, R-tree, tile cache, themes
```

Every action has a tooltip. Panels only compose `components.rs`; add new widgets there.

## Hardening checklist

- No networking crates in the dependency tree (`cargo deny check` fails the build if one appears).
- Parser caps: 2 M placemarks, 60 M vertices, 512 nesting levels, 512 MiB per document; DOCTYPE rejected.
- KMZ: 2,000 entries, 2 GiB total, 200:1 ratio, path traversal rejected.
- Project files open read-only with `trusted_schema=OFF`, `cell_size_check=ON`, `query_only=ON`.
- Worker threads catch panics; a hostile file produces an error toast, never a crash.
- `tests/hostile_input.rs`: property tests feeding random bytes and XML fragments to every parser.

## Security review

Start with [SECURITY.md](SECURITY.md) and run `scripts/it-review.sh`: it checks the dependency
policy, known vulnerabilities, the per-target dependency inventory, the source for sockets or
process spawning, runs the hostile-input tests, builds the SBOM and prints the release checksum.

## Security model (bank IT review)

- **No network.** No HTTP client anywhere (`deny.toml` bans networking crates from the dependency tree).
- **Hostile KML/KMZ.** DOCTYPE/entities rejected (no XXE). `NetworkLink` and remote `href`s are
  reported in the import summary and never fetched. KMZ limits: 2,000 entries, 2 GiB total,
  200:1 ratio, no path traversal. 512 MiB cap on any KML document.
- **Export hygiene.** Exports carry only name, folder, class, style, geometry. `ExtendedData`,
  descriptions, source paths, author and document metadata are stripped. Only file *names* are stored.
- **Least privilege.** Per-user install, reads only user-picked files, writes only where the user
  chooses. Every edit is appended to an audit log stored in the project file.

## Roadmap (from the plan)

- Phase 1 (this): CIM workflow. **Open:** fuzz target in CI, basemap packs in CI/installers,
  labels in exports, per-state/county miles, Authenticode certificate, acceptance targets
  measured on real provider files.
- Phase 2: FCC BDC import (polars), H3 r8 aggregation, overlap matrix.
- Phase 3: entity model, acquisitions, carve-outs, scenarios, diff map.
- Phase 4: fuzzing, signing, SBOM packet, optional project encryption, pilot.

</details>

FiberMap is proprietary software. See the [license](LICENSE) for terms.
