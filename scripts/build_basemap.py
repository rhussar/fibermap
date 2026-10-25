#!/usr/bin/env python3
"""Build offline FiberMap basemap packs from public-domain data (no attribution required).

Sources (`scripts/fetch_basemap_sources.sh` downloads them; nothing here touches the network):
  Natural Earth 1:10m GeoJSON   https://github.com/nvkelso/natural-earth-vector/tree/master/geojson
      ne_10m_admin_0_countries, ne_10m_lakes, ne_10m_rivers_lake_centerlines,
      ne_10m_urban_areas, ne_10m_populated_places_simple
  US Census TIGER/Line 2024     https://www2.census.gov/geo/tiger/TIGER2024/
      RAILS/tl_2024_us_rails.zip, PRIMARYROADS/tl_2024_us_primaryroads.zip,
      PRISECROADS/tl_2024_<state>_prisecroads.zip, ROADS/tl_2024_<county>_roads.zip
  US Census cartographic boundaries 2023  https://www2.census.gov/geo/tiger/GENZ2023/shp/
      cb_2023_us_state_500k.zip, cb_2023_us_county_500k.zip

    python3 -I scripts/build_basemap.py base    --ne DIR --tiger DIR -o assets/basemap/us_base.fmbasemap
    python3 -I scripts/build_basemap.py streets --tiger DIR -o assets/basemap/streets_tx.fmbasemap

A pack is a SQLite file:
  meta(key TEXT PRIMARY KEY, value TEXT)
  feat(layer INT, minz INT, maxz INT, rank INT, name TEXT, geom BLOB)
geom is zlib-compressed little-endian: u32 parts, then per part u32 n + n × (f32 lon, f32 lat).
Each feature may be stored several times at different simplification levels for zoom bands.
"""
import argparse
import array
import glob
import json
import math
import os
import re
import sqlite3
import struct
import sys
import zipfile
import zlib

# Layer ids. Keep in sync with src/basemap/mod.rs.
LAND, LAKE, RIVER, URBAN, STATE, COUNTY, RAIL, INTERSTATE, HIGHWAY, STREET, RAMP, PLACE = range(1, 13)

# North America-ish extent; everything else is dropped.
EXTENT = (-170.0, 14.0, -50.0, 72.0)


# ------------------------------------------------------------------ readers

def read_shapefile(zpath, fields):
    """Yield (attrs, parts) from a zipped shapefile. parts: list of [(lon, lat), ...].
    Pure stdlib: polyline/polygon(/Z/M) shapes only, which is all TIGER uses."""
    with zipfile.ZipFile(zpath) as z:
        names = z.namelist()
        shp = z.read(next(n for n in names if n.lower().endswith(".shp")))
        dbf = z.read(next(n for n in names if n.lower().endswith(".dbf")))
    # DBF header and field descriptors.
    nrec, hlen, rlen = struct.unpack("<IHH", dbf[4:12])
    desc, off = [], 32
    while dbf[off] != 0x0D:
        name = dbf[off:off + 11].split(b"\0")[0].decode("ascii")
        desc.append((name, dbf[off + 16]))
        off += 32
    col, pos = {}, 1
    for name, width in desc:
        col[name] = (pos, width)
        pos += width
    want = [(f, col[f]) for f in fields if f in col]
    # SHP records.
    p = 100
    i = 0
    while p < len(shp):
        _, clen = struct.unpack(">II", shp[p:p + 8])
        body = shp[p + 8:p + 8 + clen * 2]
        p += 8 + clen * 2
        rec = dbf[hlen + i * rlen:hlen + (i + 1) * rlen]
        i += 1
        stype = struct.unpack("<i", body[:4])[0]
        if stype not in (3, 5, 13, 15, 23, 25):
            continue
        nparts, npts = struct.unpack("<ii", body[36:44])
        starts = list(struct.unpack(f"<{nparts}i", body[44:44 + 4 * nparts])) + [npts]
        pts = array.array("d")
        pts.frombytes(body[44 + 4 * nparts:44 + 4 * nparts + 16 * npts])
        if sys.byteorder != "little":
            pts.byteswap()
        parts = [[(pts[2 * k], pts[2 * k + 1]) for k in range(starts[j], starts[j + 1])] for j in range(nparts)]
        attrs = {f: rec[a:a + w].decode("latin-1").strip() for f, (a, w) in want}
        yield attrs, parts


def read_geojson(path):
    with open(path, "rb") as f:
        data = json.load(f)
    for feat in data["features"]:
        g = feat.get("geometry") or {}
        t, c = g.get("type"), g.get("coordinates")
        if t == "Polygon":
            polys = [c]
        elif t == "MultiPolygon":
            polys = c
        elif t == "LineString":
            polys = [[c]]
        elif t == "MultiLineString":
            polys = [[l] for l in c]
        elif t == "Point":
            polys = [[[c]]]
        else:
            continue
        yield feat.get("properties") or {}, [[[(p[0], p[1]) for p in ring] for ring in poly] for poly in polys]


# ------------------------------------------------------------------ geometry

def bbox(parts):
    xs = [x for part in parts for x, _ in part]
    ys = [y for part in parts for _, y in part]
    return min(xs), min(ys), max(xs), max(ys)


def in_extent(b):
    return b[2] >= EXTENT[0] and b[0] <= EXTENT[2] and b[3] >= EXTENT[1] and b[1] <= EXTENT[3]


def simplify(pts, tol_m, closed=False):
    """Douglas-Peucker in a local equirectangular meter frame."""
    if tol_m <= 0 or len(pts) < 3:
        return pts
    lat0 = math.radians(pts[0][1])
    kx, ky = 111_320.0 * math.cos(lat0), 110_574.0
    xy = [(x * kx, y * ky) for x, y in pts]
    keep = bytearray(len(pts))
    keep[0] = keep[-1] = 1
    stack = [(0, len(pts) - 1)]
    t2 = tol_m * tol_m
    while stack:
        a, b = stack.pop()
        ax, ay = xy[a]
        bx, by = xy[b]
        dx, dy = bx - ax, by - ay
        l2 = dx * dx + dy * dy
        best, idx = -1.0, -1
        for i in range(a + 1, b):
            px, py = xy[i]
            if l2 == 0:
                d = (px - ax) ** 2 + (py - ay) ** 2
            else:
                t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / l2))
                d = (px - ax - t * dx) ** 2 + (py - ay - t * dy) ** 2
            if d > best:
                best, idx = d, i
        if best > t2:
            keep[idx] = 1
            stack.append((a, idx))
            stack.append((idx, b))
    out = [p for p, k in zip(pts, keep) if k]
    if closed and len(out) < 4:
        return []
    return out


def linemerge(lines):
    """Join line segments end-to-end through degree-2 nodes (TIGER stores roads/rails as short edges)."""
    key = lambda p: (round(p[0], 6), round(p[1], 6))
    ends = {}
    for i, l in enumerate(lines):
        ends.setdefault(key(l[0]), []).append(i)
        ends.setdefault(key(l[-1]), []).append(i)
    used = bytearray(len(lines))
    out = []

    def walk(chain, tail):
        while True:
            k = key(tail[-1])
            nb = [j for j in ends.get(k, ()) if not used[j]]
            if len(ends.get(k, ())) != 2 or len(nb) != 1:
                return
            j = nb[0]
            used[j] = 1
            seg = lines[j] if key(lines[j][0]) == k else lines[j][::-1]
            chain.extend(seg[1:])
            tail = chain

    for i, l in enumerate(lines):
        if used[i]:
            continue
        used[i] = 1
        fwd = list(l)
        walk(fwd, fwd)
        back = fwd[::-1]
        walk(back, back)
        out.append(back)
    return out


def encode(parts):
    buf = [struct.pack("<I", len(parts))]
    for part in parts:
        a = array.array("f", [v for p in part for v in p])
        if sys.byteorder != "little":
            a.byteswap()
        buf.append(struct.pack("<I", len(part)))
        buf.append(a.tobytes())
    return zlib.compress(b"".join(buf), 6)


class Pack:
    def __init__(self, path, kind):
        if os.path.exists(path):
            os.remove(path)
        os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
        self.db = sqlite3.connect(path)
        self.db.executescript(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);"
            "CREATE TABLE feat(layer INT NOT NULL, minz INT NOT NULL, maxz INT NOT NULL, rank INT NOT NULL DEFAULT 0, name TEXT, geom BLOB NOT NULL);")
        self.meta = {"format": "fibermap-basemap/1", "kind": kind,
                     "license": "Public domain: US Census TIGER/Line and Natural Earth. No attribution required."}
        self.counts = {}
        self.verts = 0

    def add(self, layer, parts, bands, closed=False, name=None, rank=0):
        """bands: [(minz, maxz, tol_m)]"""
        for minz, maxz, tol in bands:
            sp = [simplify(p, tol, closed) for p in parts]
            sp = [p for p in sp if len(p) >= (4 if closed else 2)]
            if not sp:
                continue
            self.db.execute("INSERT INTO feat VALUES(?,?,?,?,?,?)", (layer, minz, maxz, rank, name, encode(sp)))
            self.counts[layer] = self.counts.get(layer, 0) + 1
            self.verts += sum(len(p) for p in sp)

    def add_point(self, layer, pt, name, rank, minz=0, maxz=22):
        self.db.execute("INSERT INTO feat VALUES(?,?,?,?,?,?)", (layer, minz, maxz, rank, name, encode([[pt]])))
        self.counts[layer] = self.counts.get(layer, 0) + 1

    def close(self, sources):
        self.meta["sources"] = "; ".join(sources)
        self.db.executemany("INSERT INTO meta VALUES(?,?)", self.meta.items())
        self.db.commit()
        self.db.execute("VACUUM")
        self.db.close()
        print("features per layer:", dict(sorted(self.counts.items())), "vertices:", self.verts)


# ------------------------------------------------------------------ builds

def build_base(a):
    pk = Pack(a.output, "base")
    src = []
    ne = lambda n: os.path.join(a.ne, f"ne_10m_{n}.geojson")

    for props, polys in read_geojson(ne("admin_0_countries")):
        for rings in polys:
            if in_extent(bbox(rings)):
                pk.add(LAND, rings, [(0, 5, 3000), (6, 22, 300)], closed=True)
    for props, polys in read_geojson(ne("lakes")):
        for rings in polys:
            if in_extent(bbox(rings)):
                pk.add(LAKE, rings, [(0, 6, 1500), (7, 22, 100)], closed=True, rank=int(props.get("scalerank") or 0))
    for props, polys in read_geojson(ne("rivers_lake_centerlines")):
        for rings in polys:
            if in_extent(bbox(rings)):
                r = int(props.get("scalerank") or 0)
                pk.add(RIVER, rings, [(max(3, r - 2), 22, 150)], rank=r)
    for props, polys in read_geojson(ne("urban_areas")):
        for rings in polys:
            if in_extent(bbox(rings)):
                pk.add(URBAN, rings, [(6, 12, 80)], closed=True)
    for props, polys in read_geojson(ne("populated_places_simple")):
        (lon, lat) = polys[0][0][0]
        if in_extent((lon, lat, lon, lat)) and props.get("name"):
            pk.add_point(PLACE, (lon, lat), props["name"], int(props.get("scalerank") or 10))
    src.append("Natural Earth 1:10m (countries, lakes, rivers, urban areas, populated places)")

    for attrs, parts in read_shapefile(os.path.join(a.tiger, "state.zip"), ["NAME"]):
        pk.add(STATE, parts, [(0, 5, 2000), (6, 9, 250), (10, 22, 30)], closed=True, name=attrs.get("NAME"))
    for attrs, parts in read_shapefile(os.path.join(a.tiger, "county.zip"), ["NAME"]):
        pk.add(COUNTY, parts, [(7, 9, 200), (10, 22, 25)], closed=True, name=attrs.get("NAME"))
    src.append("Census cartographic boundaries 2023 (states, counties, 1:500k)")

    def merged(kind, lines, bands):
        n = len(lines)
        lines = linemerge(lines)
        print(f"layer {kind}: {n} segments -> {len(lines)} lines")
        for l in lines:
            pk.add(kind, [l], bands)

    rails = [p for attrs, parts in read_shapefile(os.path.join(a.tiger, "rails.zip"), ["MTFCC"]) if attrs.get("MTFCC") == "R1011" for p in parts]
    merged(RAIL, rails, [(5, 8, 400), (9, 11, 40), (12, 22, 3)])
    pri = [p for _, parts in read_shapefile(os.path.join(a.tiger, "primaryroads.zip"), ["MTFCC"]) for p in parts]
    merged(INTERSTATE, pri, [(3, 7, 600), (8, 10, 60), (11, 22, 3)])
    sec = []
    for z in sorted(glob.glob(os.path.join(a.tiger, "prisec_*.zip"))):
        sec += [p for attrs, parts in read_shapefile(z, ["MTFCC"]) if attrs.get("MTFCC") == "S1200" for p in parts]
    merged(HIGHWAY, sec, [(7, 10, 60), (11, 22, 3)])
    src.append("TIGER/Line 2024 (rails, primary roads, secondary roads)")
    pk.close(src)


def build_streets(a):
    pk = Pack(a.output, "streets")
    files = sorted(glob.glob(os.path.join(a.tiger, "roads_*.zip")))
    groups = {(STREET, 12): [], (RAMP, 12): [], (STREET, 14): []}
    for z in files:
        for attrs, parts in read_shapefile(z, ["MTFCC"]):
            g = {"S1400": (STREET, 12), "S1630": (RAMP, 12), "S1640": (STREET, 14)}.get(attrs.get("MTFCC"))
            if g:
                groups[g] += parts
    for (kind, minz), lines in groups.items():
        for l in linemerge(lines):
            pk.add(kind, [l], [(minz, 22, 1)])
    counties = ",".join(re.findall(r"roads_(\d+)\.zip", " ".join(os.path.basename(f) for f in files)))
    pk.meta["counties"] = counties
    pk.close([f"TIGER/Line 2024 all roads, counties {counties}"])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("kind", choices=["base", "streets"])
    ap.add_argument("--ne")
    ap.add_argument("--tiger", required=True)
    ap.add_argument("-o", "--output", required=True)
    a = ap.parse_args()
    (build_base if a.kind == "base" else build_streets)(a)
    print(a.output, os.path.getsize(a.output) // 1024, "KB")


if __name__ == "__main__":
    main()
