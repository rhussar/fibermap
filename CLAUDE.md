# FiberMap: notes for Claude

FiberMap is a native Rust desktop app (egui/eframe 0.37 + tiny-skia) for mapping fiber providers in
bank credit memos: import KMZ/KML, clean, classify and style routes, measure route miles, export
PNG/PDF/SVG/KMZ/GeoJSON. It ships to Windows through bank IT, so it must stay **offline,
reviewable and boring to approve**. Read `README.md` for the stack and `SECURITY.md` for the
guarantees we make to IT.

## Hard rules

- **No network, ever.** No HTTP clients, sockets, telemetry, update checks or remote fonts.
  `tests/no_network.rs` and `deny.toml` enforce this; don't add crates they would reject.
- **No `unsafe`.** Both crates are `#![forbid(unsafe_code)]`.
- **Untrusted input.** KML/KMZ and `.gpkg` files come from outside: keep the limits in `src/kml/`
  (no DTDs, zip-bomb and traversal checks, size caps) and the read-only SQLite pragmas in
  `src/store/`.
- **Dev tooling stays out of releases.** The screenshot harness and every `FIBERMAP_*` env var live
  in `src/devtools.rs` behind the `devtools` Cargo feature.

## UI conventions

- Build every screen from `src/ui/components.rs` and `src/ui/theme.rs`. Panels don't draw raw egui
  buttons or frames; add a component if one is missing.
- Every action gets a tooltip. Copy is terse: section titles and one-line hints, no paragraphs.
- The bundled fonts lack many symbols (▸ ⌖ ● ⓘ ↶): paint icons with the painter instead.
- egui 0.37: `ui.interact` over a rect that already has child widgets steals their clicks (ties go
  to the last registered); `Ui::id` is deprecated (`scope_id`), `Id::new` too (`Id::unique`).
- Long work runs on worker threads via `src/tasks.rs` and reports progress through
  `activity::Progress`; the Activity dock shows it. Call `app.notify` for results (toast + log)
  and `app.checkpoint("label")` before any edit so it can be undone.

## Commands

```bash
cargo test --all-targets                                   # all tests
cargo clippy --all-targets --all-features -- -D warnings   # CI runs exactly this
cargo run                                                  # the app
bash scripts/build-release.sh                              # release build + basemap + license next to the exe
```

Visual check (devtools only): `FIBERMAP_SCREENSHOT=out.png FIBERMAP_OPEN=fixtures/sample_fiber.kmz
FIBERMAP_SCENE=<scene> cargo run --features devtools`, scenes listed at the top of
`src/devtools.rs`. The app exits once the shot is taken; run it with a time limit, since a scene
that never settles keeps the window open.

## Basemap packs

`assets/basemap/*.fmbasemap` (~63 MB) are not in git. Get them from the `basemap-v1` release:
`gh release download basemap-v1 --pattern '*.fmbasemap' --dir assets/basemap`. Without them the map
draws a plain background and the basemap test skips. To rebuild them, see README "Basemap".

## Shipping a new version

1. Bump `version` in `Cargo.toml`, commit, push to `main`. CI tests on macOS and Windows.
2. Tag it: `git tag v0.3.0 && git push origin v0.3.0`. CI builds `FiberMap.msi` (per-user, no
   admin, Start Menu shortcut, basemap included) and attaches it to a **draft** release with
   per-platform `SHA256SUMS-*.txt` and SBOMs.
3. Check the draft on GitHub and publish it. The installer is not code-signed yet
   (see the commented signtool step in `.github/workflows/build.yml`).
