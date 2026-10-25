# Workflow test files

Synthetic KMZs that mimic the analyst's two real exercises. Every company, customer, circuit and
footprint is fictional. City centers are real, so the maps land in plausible places in TX/OK/AR/LA.
To regenerate them (deterministic): `python3 scripts/gen_workflow_fixtures.py` (`--stress-mb 0` skips the 44 MB file).
`cargo test --release --test workflow_fixtures -- --include-ignored` checks the numbers below.

## Exercise 1: clean up a company-provided KMZ for a CIM

**`01_bluebonnet_provider_raw.kmz`** is "Bluebonnet Fiber", a regional provider, as an OSP export
from a GIS/CAD team. It has 1,867 placemarks, about 2,000 route miles before cleanup, DFW, Austin,
San Antonio and Houston metros, and I-35/I-45/I-10 backbones.

| What's messy | Where | Expected |
|---|---|---|
| Backbones cut into 37 touching segments, some reversed, sub-meter jitter at joins | `BACKBONE / Long Haul` | Merge → 6 routes at 1 m snap, 5 at 5 m (I-45 has one 4 m gap) |
| DFW rings exported twice | `Copy of Metro Rings` | Dedupe removes 15 |
| Some rings split into 3 arcs with the same name | `Metro Rings/*` | Merge joins them |
| 860 building laterals on a street grid (street-level zoom), 8 zero-length, ~66 with repeated vertices | `Bldg Laterals` | Repair removes 8 and fixes 67 |
| Customer names, circuit IDs, MRC in descriptions and ExtendedData | laterals, IRU | 930 stripped, never exported |
| 900 splice cases / handholes / vaults | `OSP Structures` | Stray points: drop for the CIM |
| 7 POPs | `POPs & Data Centers` | Keep or drop |
| Planned / under-construction routes | `Proposed 2027 Build`, `Under Construction` | Class `planned` (3) |
| Service areas: one with a hole, one bowtie (self-intersecting), one unclosed ring | `Service Area` | Class `footprint` (4) |
| "Untitled Path" ×2, "Path" with an inline style, a gx:Track, a MultiGeometry, Google Earth whitespace | `misc` | Class `other`: reclassify by hand |
| Garbage coordinates, a 1-point line | `misc` | Dropped on import |
| NetworkLink to a live feed, remote icon href | document | Reported, never fetched |

Try this: import, then Cleanup (defaults), then drop stray points, reclassify `misc`, and export a
16:9 PNG. Do it twice: once zoomed out (backbone + metros) and once zoomed into Dallas CBD
(laterals at street level). Then build "footprint from routes" for the large-provider view. The
exported KMZ should contain no customer names.

**`02_stress_national_network.kmz`** (44 MB, 714k features, 10.2M vertices) is a national mesh with
metro rings and laterals in 54 US metros. It tests the plan's target of "a 50 MB KMZ loads in
under 3 s and pans at 60 fps". On an M-series Mac in release mode, the Rust side parses it in
2.6 s and cleans it up in 3.9 s. Rendering (`tests/bench.rs`, 8 cores, 1440×900 logical px):
the national view draws in ~15 ms, a metro at zoom 11–13 in ~12–15 ms, street level in ~5 ms;
building the scene index takes ~0.3 s and a style-only rebuild ~0.14 s.

## Exercise 2: update a competitive map for M&A

**`03_competitive_fcc_jun2026.kmz`** is the baseline competitive map:
- **Meridian Telecom** (incumbent): 5 large, smooth, semi-transparent footprint blocks, two with holes. This is the "block out a big provider" style.
- **6 regional fiber providers** as FCC-BDC-style hex coverage (~1.2 km hexes on a shared grid, 5,959 hexes):
  Bluebonnet 1,659 · Brazos Valley 966 · Hill Country 950 · Piney Woods 468 · Gulf Coast 1,054 · Red River 862.
- Overlap is real because the grid is shared: Bluebonnet ∩ Hill Country = 252 hexes (Austin/San Antonio), Bluebonnet ∩ Brazos Valley = 27 (Round Rock).

**`04_ma_update_2026q3.kmz`** contains the deal news that the FCC data doesn't show yet:
- *Acquisition:* Bluebonnet acquires Brazos Valley Broadband (closed 2026-09-30). The file holds the pro forma footprint polygons and Brazos's metro rings and long haul.
- *Carve-out:* Meridian sells its Ark-La-Tex fiber assets (Shreveport/Texarkana, Monroe) to Piney Woods Fiber.

Try this: load 03, recolor Brazos Valley as Bluebonnet, overlay 04, cut the carve-out areas out of
Meridian and give them to Piney Woods, then export "As filed (Jun-2026)" next to "Pro forma".

> ⚠️ Known issue: running **Cleanup** on 03 deletes 279 hexes. Those are exactly the overlap.
> Dedupe matches on geometry only, so a hex that two providers both serve looks like a duplicate.
> Don't run dedupe on competitive layers until that's fixed.
