# FiberMap: security review guide

Written for the IT reviewer who has to approve this application for use inside a bank.
Everything below can be verified from the source with `scripts/it-review.sh`.

## What it is

A single native executable (Rust, no runtime, no interpreter, no web view) that opens fiber
network files, lets an analyst clean and style them, and writes map images and cleaned files.
It is a desktop drawing tool. It has no accounts, no login, no server, no cloud component.

## Data flow: nothing leaves the machine

| Direction | What | How |
|---|---|---|
| In | `.kmz` / `.kml` files the user picks or drops onto the window | read with the standard file dialog or drag-and-drop |
| In | `.gpkg` project files the user opens | read-only SQLite connection |
| In | Optional offline basemap packs (`.fmbasemap`) placed next to the executable | read-only SQLite connection |
| Out | `.gpkg`, `.kmz`, `.geojson`, `.svg`, `.png`, `.pdf` at a path the user chooses in a save dialog | written directly; project saves go to `<name>.gpkg.tmp` then rename |

There is **no outbound traffic of any kind**: no HTTP client, no DNS, no update check, no crash
reporter, no analytics, no font or tile download. The dependency tree contains no networking
crate, and `cargo deny` (policy in `deny.toml`) fails the build if one is ever added.
`tests/no_network.rs` re-checks the lock file and the source on every test run.

The app writes nothing outside the files the user chooses: no registry keys, no app-data folder,
no log file, no settings file, no temp files (project saves use a sibling `.tmp` that is renamed).

## Attack surface and mitigations

The only untrusted input is files. Each parser is bounded:

| Input | Threat | Mitigation (where) |
|---|---|---|
| KML | XML external entities, DTD expansion ("billion laughs") | DOCTYPE rejected before parsing (`src/kml/parser.rs`) |
| KML | Remote fetches via `NetworkLink`, remote `href` | Reported to the user as blocked; never fetched |
| KML | Memory exhaustion | Caps: 2,000,000 placemarks, 60,000,000 vertices, 512 nesting levels, 512 MiB per document |
| KMZ | Zip bomb, path traversal | 2,000 entries, 2 GiB total, 200:1 ratio, `..`/absolute paths rejected (`src/kml/kmz.rs`) |
| GeoPackage | Malicious SQLite file | Opened read-only with `trusted_schema=OFF`, `cell_size_check=ON`, `query_only=ON`; row count capped; geometry decoder bounds-checked (`src/store/`) |
| Any | Parser crash | Workers run under `catch_unwind`; a bad file produces an error message, never a crash |
| Any | Memory-safety bugs | The whole crate is `#![forbid(unsafe_code)]`; SQLite is the vendored C library, used only through the `rusqlite` safe API |
| PDF export | Third-party PDF library surface | None: the PDF writer is ~200 lines in `src/export/pdf.rs` (PDF 1.4, one page, one Flate image, standard Helvetica fonts) |

Property-based tests (`tests/hostile_input.rs`) feed random bytes and adversarial XML to every
parser on each run.

## What leaves in exports

Exports contain geometry, names, folder names, route classes and colors. The importer discards
`ExtendedData`, descriptions, embedded images and original file paths at parse time, so they
cannot reappear in any export. PNGs are re-encoded by the app. A PDF's information dictionary holds
only the map title and "FiberMap" as producer: no author, no dates, no XMP. Project files store
file *names* of imported sources, never paths.

## Build provenance

- `Cargo.lock` is committed; CI builds with `--locked`. `cargo deny check` passes on all four
  gates (advisories, bans, licenses, sources) against the shipping targets; the policy is in
  `deny.toml` and the per-target dependency count is printed by the review script (about 170
  crates for Windows, almost all from the UI toolkit and SQLite).
- CI (`.github/workflows/build.yml`) runs `cargo deny`, `cargo audit`, clippy with warnings as
  errors, and the test suite on macOS and Windows before building installers.
- Each release attaches a CycloneDX SBOM and a `SHA256SUMS` file per platform
  (`fibermap-windows.cdx.json`, `SHA256SUMS-windows.txt`, and the macOS equivalents). Installers are per-user
  (no administrator rights) via cargo-wix (MSI) and cargo-bundle (DMG). The MSI installs to
  `%LOCALAPPDATA%\Programs\FiberMap` (the exe, its license and the `basemap` packs), adds one
  Start Menu shortcut and a `HKCU\Software\FiberMap` key Windows Installer uses to track it.
  It changes nothing else (no PATH entry, services, file associations or machine-wide settings)
  and uninstalls cleanly from Settings > Apps.
- Authenticode signing is a one-line step in the workflow once a certificate is available.
- Developer tooling (screenshot harness, scripted scenes, environment-variable overrides,
  stderr logging) lives behind the `devtools` Cargo feature and is not compiled into releases.
  `strings fibermap | grep FIBERMAP_` returns nothing on a release binary.
- `scripts/build-release.sh` remaps build paths, so the binary carries no build-machine user
  names or directories, and fails the build if one slips through.
- The only URL-shaped strings in the binary are XML namespaces (KML, SVG, PDF/XMP) and source
  comments inside the bundled UI library's shaders. None is ever requested; the review script
  lists them so this can be confirmed on each release.

## Runtime requirements

Windows 10/11 x64 or macOS 12+. Rendering uses OpenGL 3.3 through the system driver; no GPU
is required beyond what Windows provides.

## Where to look

```
src/kml/        parsers for untrusted KML/KMZ (start here)
src/store/      GeoPackage read/write, WKB decoder
src/export/     writers; note what is and is not emitted
src/tasks.rs    worker threads and panic isolation
deny.toml       dependency policy
tests/          hostile_input.rs, no_network.rs
```
