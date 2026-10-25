#!/usr/bin/env bash
# Download the public-domain inputs for scripts/build_basemap.py (run on a networked dev machine;
# the app itself never touches the network). Then build the packs:
#
#   scripts/fetch_basemap_sources.sh build/basemap_src
#   python3 -I scripts/build_basemap.py base --ne build/basemap_src/ne --tiger build/basemap_src/tiger -o assets/basemap/us_base.fmbasemap
#   python3 -I scripts/build_basemap.py streets --tiger build/basemap_src/tiger -o assets/basemap/streets_tx_metros.fmbasemap
#
# STATES (FIPS) get highways; COUNTIES (FIPS) get every street. Override either via env.
set -euo pipefail
out=${1:-build/basemap_src}
STATES=${STATES:-"48 40 22 05"}                                                      # TX OK LA AR
COUNTIES=${COUNTIES:-"48113 48439 48085 48121 48453 48491 48029 48201 48157 48339"}  # DFW, Austin, San Antonio, Houston
mkdir -p "$out/ne" "$out/tiger"

ne=https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson
for n in admin_0_countries lakes rivers_lake_centerlines urban_areas populated_places_simple; do
  curl -fL --retry 3 -o "$out/ne/ne_10m_$n.geojson" "$ne/ne_10m_$n.geojson"
done

t=https://www2.census.gov/geo/tiger
curl -fL --retry 3 -o "$out/tiger/rails.zip" "$t/TIGER2024/RAILS/tl_2024_us_rails.zip"
curl -fL --retry 3 -o "$out/tiger/primaryroads.zip" "$t/TIGER2024/PRIMARYROADS/tl_2024_us_primaryroads.zip"
curl -fL --retry 3 -o "$out/tiger/county.zip" "$t/GENZ2023/shp/cb_2023_us_county_500k.zip"
curl -fL --retry 3 -o "$out/tiger/state.zip" "$t/GENZ2023/shp/cb_2023_us_state_500k.zip"
for s in $STATES; do
  curl -fL --retry 3 -o "$out/tiger/prisec_$s.zip" "$t/TIGER2024/PRISECROADS/tl_2024_${s}_prisecroads.zip"
done
for c in $COUNTIES; do
  curl -fL --retry 3 -o "$out/tiger/roads_$c.zip" "$t/TIGER2024/ROADS/tl_2024_${c}_roads.zip"
done
du -sh "$out"
