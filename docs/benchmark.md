# First-map benchmark

Both apps open the same [synthetic national KMZ](../fixtures/workflow/02_stress_national_network.kmz) and render its full extent in Web Mercator to a 2,880 × 1,800 pixel image. The 44 MB archive contains 716,724 placemarks and about 10.2 million vertices. QGIS reports all 716,724 features. FiberMap imports 714,295 because it skips 2,429 line placemarks with only one coordinate.

Timing starts immediately before opening the file and ends once the first image is ready. Both tests use the built-in parallel renderer with default layer styling and no basemap. The timings include layer and scene preparation and exclude application startup, GUI interaction, and writing the image to disk. QGIS discovers and opens the KMZ sublayers through its OGR provider. FiberMap imports one layer and builds its scene index. The results measure time to the first map on this fixture with each app's native import and rendering behavior.

## Results

Apple M5 Pro, 64 GB RAM, macOS 27.2.1. The median uses three fresh loads after one warm-up run. All times are in seconds.

| App | Warm-up | Run 1 | Run 2 | Run 3 | Median |
| --- | ---: | ---: | ---: | ---: | ---: |
| FiberMap release build from `a9c5f34` plus the timing harness | 1.952 | 1.901 | 1.901 | 1.796 | **1.901** |
| QGIS 3.44.16 | 26.902 | 25.874 | 25.706 | 25.798 | **25.798** |

## Reproduce

From the repository root, using a release build of FiberMap:

```sh
export FIBERMAP_BENCH="$PWD/fixtures/workflow/02_stress_national_network.kmz"
cargo test --locked --release --test bench bench_first_frame -- --nocapture --ignored
```

Run `scripts/bench_qgis.py` with the Python environment bundled with QGIS. For the official QGIS 3.44.16 macOS bundle:

```sh
qgis_app=/Applications/QGIS.app
qgis_bundle="$qgis_app/Contents"

PYTHONPATH="$qgis_bundle/Resources/python3.11/site-packages" \
QT_PLUGIN_PATH="$qgis_bundle/PlugIns" \
QT_QPA_PLATFORM=offscreen \
QGIS_PREFIX_PATH="$qgis_app" \
QGIS_CUSTOM_CONFIG_PATH="$(mktemp -d)" \
PROJ_DATA="$qgis_bundle/Resources/qgis/proj" \
GDAL_DATA="$qgis_bundle/Resources/qgis/gdal" \
  "$qgis_bundle/MacOS/python" scripts/bench_qgis.py
```

For FiberMap-only timings of parsing, rendering at different zooms, cleanup, and export, select `bench_big_kmz` instead of `bench_first_frame` in the Cargo command.
