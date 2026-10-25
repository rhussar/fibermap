# FiberMap

Fast, fully offline fiber-provider mapping for CIMs. Replaces the one QGIS workflow a banking
analyst actually needs: import a provider's KMZ/KML files, clean them up, classify and style
routes, measure route miles, and export presentation-ready PNG / PDF / SVG plus a cleaned KMZ or
GeoPackage.

One native Rust binary. Mac is the development platform; Windows is the ship target.

## Stack

| Layer | Choice |
|---|---|
| UI | [egui](https://github.com/emilk/egui) / eframe (native, GPU-composited, no web view) |
| Map | Own Web Mercator viewport + `tiny-skia` CPU renderer with per-zoom vertex thinning and culling. The same renderer produces the exports, so what you see is what you get. |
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

The **Basemap** button (top-right of the map) switches between:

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
  toolbar.rs       New / Open / Save / Save As / Import, project name, unsaved indicator
  layers_panel.rs  layer cards (visibility, rename, zoom, remove, metrics), last-import summary
  inspector.rs     Clean / Style / Export tabs + selected-feature card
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

## Performance

Release build, M-series Mac, frame size 2880×1800 (Retina). Two synthetic files: a 35 MB
provider KML (12,000 routes, 1.4 M vertices) and the national stress fixture
(714,000 features, 10.2 M vertices).

| Step | Provider file | National file |
|---|---|---|
| Parse KMZ | 0.4 s | 3.4 s |
| Render, whole extent | ~60 ms | ~60 ms |
| Render, regional zoom | ~60 ms | ~15 ms |
| Render, city zoom | ~40 ms | ~10 ms |
| Cleanup (off the UI thread) | 0.6 s | 4.2 s |
| Footprint hull | 0.15 s | 1.4 s |

How the renderer stays fast on big files:

- An R-tree over feature bounds, built on a worker thread, so a frame only visits what is in view.
- Level-of-detail cache: every line is pre-simplified per zoom bucket on first use.
- Features smaller than ~1.5 px are plotted directly as pixels; points are batched per color.
- The canvas is rendered in horizontal bands on all cores.
- Frames render on a worker thread; while one renders, the previous frame is reprojected so
  panning and zooming never stall. While you are actively zooming, frames render at 1× and the
  full-resolution frame follows once the view settles.

Reproduce with `FIBERMAP_BENCH=big.kmz cargo test --release --test bench -- --nocapture --ignored`.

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
