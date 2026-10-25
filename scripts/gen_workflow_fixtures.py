#!/usr/bin/env python3
"""Generate synthetic KMZ files that mimic the analyst's two real workflows.

    python3 scripts/gen_workflow_fixtures.py [--stress-mb 50] [--out fixtures/workflow]

All companies, customers, circuits and footprints are fictional. City centers are real
(public) coordinates so the maps land in plausible places. Output is deterministic (seeded).

  01_bluebonnet_provider_raw.kmz    CIM cleanup: a messy company-provided OSP export
  02_stress_national_network.kmz    performance: dense national network (~--stress-mb MB)
  03_competitive_fcc_jun2026.kmz    competitive map: incumbent block footprint + FCC-style hexes
  04_ma_update_2026q3.kmz           M&A update: acquirer's pro-forma footprint + a carve-out
"""
import argparse
import io
import math
import os
import random
import zipfile
import zlib

R = 6_371_008.8

# Real city centers (lat, lon).
TX = {
    "Dallas": (32.7767, -96.7970), "Fort Worth": (32.7555, -97.3308), "Plano": (33.0198, -96.6989),
    "Frisco": (33.1507, -96.8236), "Arlington": (32.7357, -97.1081), "Denton": (33.2148, -97.1331),
    "Waco": (31.5493, -97.1467), "Austin": (30.2672, -97.7431), "Round Rock": (30.5083, -97.6789),
    "San Marcos": (29.8833, -97.9414), "New Braunfels": (29.7030, -98.1245), "San Antonio": (29.4241, -98.4936),
    "Houston": (29.7604, -95.3698), "The Woodlands": (30.1658, -95.4613), "Katy": (29.7858, -95.8245),
    "Sugar Land": (29.6197, -95.6349), "Beaumont": (30.0802, -94.1266), "College Station": (30.6280, -96.3344),
    "Bryan": (30.6744, -96.3700), "Temple": (31.0982, -97.3428), "Killeen": (31.1171, -97.7278),
    "Tyler": (32.3513, -95.3011), "Longview": (32.5007, -94.7405), "Shreveport": (32.5252, -93.7502),
    "Texarkana": (33.4418, -94.0477), "Sherman": (33.6357, -96.6089), "Wichita Falls": (33.9137, -98.4934),
    "Ardmore": (34.1743, -97.1436), "Oklahoma City": (35.4676, -97.5164), "Tulsa": (36.1540, -95.9928),
    "Lawton": (34.6036, -98.3959), "Little Rock": (34.7465, -92.2896), "Fort Smith": (35.3859, -94.3985),
    "Hot Springs": (34.5037, -93.0552), "Pine Bluff": (34.2284, -92.0032), "Monroe": (32.5093, -92.1193),
    "Lake Charles": (30.2266, -93.2174), "Lafayette": (30.2241, -92.0198), "Baton Rouge": (30.4515, -91.1871),
    "Corpus Christi": (27.8006, -97.3964), "Victoria": (28.8053, -97.0036), "Laredo": (27.5306, -99.4803),
}
US = {
    "New York": (40.7128, -74.0060), "Los Angeles": (34.0522, -118.2437), "Chicago": (41.8781, -87.6298),
    "Houston": (29.7604, -95.3698), "Phoenix": (33.4484, -112.0740), "Philadelphia": (39.9526, -75.1652),
    "San Antonio": (29.4241, -98.4936), "San Diego": (32.7157, -117.1611), "Dallas": (32.7767, -96.7970),
    "San Jose": (37.3382, -121.8863), "Austin": (30.2672, -97.7431), "Jacksonville": (30.3322, -81.6557),
    "Columbus": (39.9612, -82.9988), "Charlotte": (35.2271, -80.8431), "Indianapolis": (39.7684, -86.1581),
    "Seattle": (47.6062, -122.3321), "Denver": (39.7392, -104.9903), "Washington": (38.9072, -77.0369),
    "Nashville": (36.1627, -86.7816), "Oklahoma City": (35.4676, -97.5164), "El Paso": (31.7619, -106.4850),
    "Boston": (42.3601, -71.0589), "Portland": (45.5152, -122.6784), "Las Vegas": (36.1699, -115.1398),
    "Memphis": (35.1495, -90.0490), "Louisville": (38.2527, -85.7585), "Baltimore": (39.2904, -76.6122),
    "Milwaukee": (43.0389, -87.9065), "Albuquerque": (35.0844, -106.6504), "Tucson": (32.2226, -110.9747),
    "Kansas City": (39.0997, -94.5786), "Atlanta": (33.7490, -84.3880), "Omaha": (41.2565, -95.9345),
    "Minneapolis": (44.9778, -93.2650), "St. Louis": (38.6270, -90.1994), "Salt Lake City": (40.7608, -111.8910),
    "Miami": (25.7617, -80.1918), "New Orleans": (29.9511, -90.0715), "Cleveland": (41.4993, -81.6944),
    "Pittsburgh": (40.4406, -79.9959), "Detroit": (42.3314, -83.0458), "Sacramento": (38.5816, -121.4944),
    "San Francisco": (37.7749, -122.4194), "Tampa": (27.9506, -82.4572), "Orlando": (28.5383, -81.3792),
    "Raleigh": (35.7796, -78.6382), "Richmond": (37.5407, -77.4360), "Cincinnati": (39.1031, -84.5120),
    "Birmingham": (33.5186, -86.8104), "Boise": (43.6150, -116.2023), "Spokane": (47.6588, -117.4260),
    "Billings": (45.7833, -108.5007), "Cheyenne": (41.1400, -104.8202), "Des Moines": (41.5868, -93.6250),
}


def kml_color(hex_rgb, alpha=1.0):
    """'#rrggbb' -> KML 'aabbggrr'."""
    r, g, b = hex_rgb[1:3], hex_rgb[3:5], hex_rgb[5:7]
    return f"{int(round(alpha * 255)):02x}{b}{g}{r}"


def offset(lat, lon, north_m, east_m):
    return lat + north_m / 111_132.0, lon + east_m / (111_320.0 * math.cos(math.radians(lat)))


def dist_m(a, b):
    (la1, lo1), (la2, lo2) = a, b
    p1, p2 = math.radians(la1), math.radians(la2)
    dp, dl = p2 - p1, math.radians(lo2 - lo1)
    h = math.sin(dp / 2) ** 2 + math.cos(p1) * math.cos(p2) * math.sin(dl / 2) ** 2
    return 2 * R * math.asin(math.sqrt(h))


def road(rng, waypoints, step_m, wander_m):
    """Densify a waypoint path into a road-like polyline (smooth lateral wander)."""
    out = [waypoints[0]]
    for a, b in zip(waypoints, waypoints[1:]):
        d = dist_m(a, b)
        n = max(2, int(d / step_m))
        # perpendicular unit (in meters frame)
        dn = (b[0] - a[0]) * 111_132.0
        de = (b[1] - a[1]) * 111_320.0 * math.cos(math.radians(a[0]))
        L = math.hypot(dn, de) or 1.0
        pn, pe = -de / L, dn / L
        phase, phase2 = rng.uniform(0, 6.28), rng.uniform(0, 6.28)
        k1, k2 = rng.uniform(1.5, 4), rng.uniform(6, 14)
        drift = 0.0
        for i in range(1, n + 1):
            t = i / n
            env = math.sin(math.pi * t)  # pinned at both cities
            drift += rng.gauss(0, wander_m * 0.02)
            drift *= 0.98
            w = env * (wander_m * math.sin(k1 * math.pi * t + phase) + 0.3 * wander_m * math.sin(k2 * math.pi * t + phase2) + drift)
            lat = a[0] + (b[0] - a[0]) * t
            lon = a[1] + (b[1] - a[1]) * t
            out.append(offset(lat, lon, pn * w, pe * w) if i < n else b)
    return out


def snap(p, origin, block_m):
    n = (p[0] - origin[0]) * 111_132.0
    e = (p[1] - origin[1]) * 111_320.0 * math.cos(math.radians(origin[0]))
    return round(n / block_m), round(e / block_m)


def unsnap(ij, origin, block_m):
    return offset(origin[0], origin[1], ij[0] * block_m, ij[1] * block_m)


def manhattan(rng, a_ij, b_ij):
    """Staircase path between two street-grid intersections, one vertex per block."""
    i, j = a_ij
    path = [(i, j)]
    while (i, j) != b_ij:
        di, dj = b_ij[0] - i, b_ij[1] - j
        if di and (not dj or rng.random() < abs(di) / (abs(di) + abs(dj))):
            i += 1 if di > 0 else -1
        else:
            j += 1 if dj > 0 else -1
        path.append((i, j))
    return path


def grid_ring(rng, center, radius_m, block_m, n_ctrl=14):
    """A metro ring that follows a street grid around a center."""
    ctrl = []
    for k in range(n_ctrl):
        ang = 2 * math.pi * k / n_ctrl
        r = radius_m * rng.uniform(0.7, 1.25)
        ctrl.append(snap(offset(center[0], center[1], r * math.sin(ang), r * math.cos(ang)), center, block_m))
    path = [ctrl[0]]
    for a, b in zip(ctrl, ctrl[1:] + ctrl[:1]):
        path += manhattan(rng, a, b)[1:]
    return [unsnap(ij, center, block_m) for ij in path]


def blob(rng, center, radius_m, n=72, rough=0.25, holes=()):
    """Irregular smooth polygon (company-drawn service area)."""
    harm = [(rng.uniform(-rough, rough) / (k ** 0.8), rng.uniform(0, 6.28), k) for k in range(2, 9)]
    ring = []
    for i in range(n):
        ang = 2 * math.pi * i / n
        r = radius_m * (1 + sum(a * math.sin(k * ang + ph) for a, ph, k in harm))
        ring.append(offset(center[0], center[1], r * math.sin(ang), r * math.cos(ang)))
    ring.append(ring[0])
    return [ring] + [blob(rng, c, r, 36, 0.15)[0] for c, r in holes]


# Shared hex grid (pointy-top, ~1.2 km edge, like H3 res 7) so overlapping providers emit
# byte-identical hexes, the way FCC BDC hex downloads do.
HEX_EDGE_M = 1_200.0
HEX_ORIGIN = (31.0, -97.0)


def hex_center(q, r):
    x = HEX_EDGE_M * math.sqrt(3) * (q + r / 2)
    y = HEX_EDGE_M * 1.5 * r
    return offset(HEX_ORIGIN[0], HEX_ORIGIN[1], y, x)


def hex_ring(q, r):
    c = hex_center(q, r)
    ring = [offset(c[0], c[1], HEX_EDGE_M * math.sin(math.radians(60 * k + 30)), HEX_EDGE_M * math.cos(math.radians(60 * k + 30))) for k in range(6)]
    return ring + [ring[0]]


def hexes_in(rng, center, radius_m, fill=0.85):
    """Axial hex ids covering a noisy disk; `fill` thins the edge like real availability data."""
    lat0, lon0 = HEX_ORIGIN
    y = (center[0] - lat0) * 111_132.0
    x = (center[1] - lon0) * 111_320.0 * math.cos(math.radians(lat0))
    r0 = y / (HEX_EDGE_M * 1.5)
    q0 = x / (HEX_EDGE_M * math.sqrt(3)) - r0 / 2
    span = int(radius_m / HEX_EDGE_M) + 2
    noise = [(rng.uniform(-0.25, 0.25), rng.uniform(0, 6.28), k) for k in (2, 3, 5)]
    out = []
    for dr in range(-span, span + 1):
        for dq in range(-span, span + 1):
            q, r = round(q0) + dq, round(r0) + dr
            c = hex_center(q, r)
            d = dist_m(c, center)
            ang = math.atan2(c[0] - center[0], c[1] - center[1])
            lim = radius_m * (1 + sum(a * math.sin(k * ang + ph) for a, ph, k in noise))
            if d < lim * 0.75 or (d < lim and rng.random() < fill):
                out.append((q, r))
    return out


# ---------------------------------------------------------------- KML writing

def esc(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def fmt(coords, alt=True, sep=" "):
    if alt:
        return sep.join(f"{lon:.6f},{lat:.6f},0" for lat, lon in coords)
    return sep.join(f"{lon:.6f},{lat:.6f}" for lat, lon in coords)


class Kml:
    def __init__(self, name):
        self.parts = ['<?xml version="1.0" encoding="UTF-8"?>\n<kml xmlns="http://www.opengis.net/kml/2.2" '
                      'xmlns:gx="http://www.google.com/kml/ext/2.2">\n<Document>\n'
                      f"<name>{esc(name)}</name>\n<open>1</open>\n"]

    def w(self, s):
        self.parts.append(s)

    def line_style(self, sid, color, width, alpha=1.0):
        self.w(f'<Style id="{sid}"><LineStyle><color>{kml_color(color, alpha)}</color><width>{width}</width></LineStyle></Style>\n')

    def poly_style(self, sid, color, alpha, outline=None, width=1.0):
        oc = kml_color(outline or color, 1.0)
        self.w(f'<Style id="{sid}"><LineStyle><color>{oc}</color><width>{width}</width></LineStyle>'
               f"<PolyStyle><color>{kml_color(color, alpha)}</color><fill>1</fill><outline>1</outline></PolyStyle></Style>\n")

    def style_map(self, sid, normal, highlight):
        self.w(f'<StyleMap id="{sid}"><Pair><key>normal</key><styleUrl>#{normal}</styleUrl></Pair>'
               f"<Pair><key>highlight</key><styleUrl>#{highlight}</styleUrl></Pair></StyleMap>\n")

    def folder(self, name):
        self.w(f"<Folder><name>{esc(name)}</name>\n")

    def end_folder(self):
        self.w("</Folder>\n")

    def _head(self, name, style, desc, ext):
        s = f"<Placemark><name>{esc(name)}</name>"
        if desc:
            s += f"<description><![CDATA[{desc}]]></description>"
        if style:
            s += f"<styleUrl>#{style}</styleUrl>" if not style.startswith("<") else style
        if ext:
            s += "<ExtendedData>" + "".join(f'<Data name="{esc(k)}"><value>{esc(str(v))}</value></Data>' for k, v in ext.items()) + "</ExtendedData>"
        return s

    def line(self, name, coords, style=None, desc=None, ext=None, alt=True, raw=None):
        body = raw if raw is not None else fmt(coords, alt)
        self.w(self._head(name, style, desc, ext) + f"<LineString><tessellate>1</tessellate><coordinates>{body}</coordinates></LineString></Placemark>\n")

    def point(self, name, p, style=None, desc=None, ext=None):
        self.w(self._head(name, style, desc, ext) + f"<Point><coordinates>{p[1]:.6f},{p[0]:.6f},0</coordinates></Point></Placemark>\n")

    @staticmethod
    def _poly(rings):
        s = f"<Polygon><outerBoundaryIs><LinearRing><coordinates>{fmt(rings[0])}</coordinates></LinearRing></outerBoundaryIs>"
        for h in rings[1:]:
            s += f"<innerBoundaryIs><LinearRing><coordinates>{fmt(h)}</coordinates></LinearRing></innerBoundaryIs>"
        return s + "</Polygon>"

    def polygon(self, name, rings, style=None, desc=None, ext=None):
        self.w(self._head(name, style, desc, ext) + self._poly(rings) + "</Placemark>\n")

    def multi_polygon(self, name, polys, style=None, desc=None, ext=None):
        self.w(self._head(name, style, desc, ext) + "<MultiGeometry>" + "".join(self._poly(p) for p in polys) + "</MultiGeometry></Placemark>\n")

    def text(self):
        return "".join(self.parts) + "</Document>\n</kml>\n"


def write_kmz(path, kml_text, extra=None):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        z.writestr("doc.kml", kml_text)
        for name, data in (extra or {}).items():
            z.writestr(name, data)
    return os.path.getsize(path), len(kml_text.encode())


# 1x1 transparent PNG, standing in for the icon/logo files real exports bundle.
PNG_1PX = bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010806000000"
    "1f15c4890000000d49444154789c6360000002000154a24f5d0000000049454e44ae426082")


# ------------------------------------------------- 01: messy provider export (CIM cleanup)

def split_with_gaps(rng, coords, pieces, gap_m=0.0, big_gap_at=None, big_gap_m=0.0):
    """Cut a route into end-to-end segments, as GIS exports do. Optional sub-meter jitter at
    joins (merges at the default 1 m snap) and one larger gap (needs a bigger snap)."""
    cuts = sorted(rng.sample(range(5, len(coords) - 5), pieces - 1))
    segs, start = [], 0
    for k, c in enumerate(cuts + [len(coords) - 1]):
        seg = list(coords[start:c + 1])
        if k > 0:
            g = big_gap_m if k == big_gap_at else gap_m
            if g:
                seg[0] = offset(seg[0][0], seg[0][1], g, 0.0)
        if rng.random() < 0.35:
            seg.reverse()  # exports don't keep digitizing direction consistent
        segs.append(seg)
        start = c
    return segs


def gen_provider_raw(rng):
    k = Kml("BBF_OSP_Export_FINAL_v3 (2)")
    k.line_style("lh", "#c1121f", 4)
    k.line_style("lh_hi", "#ff4d6d", 6)
    k.style_map("lh_map", "lh", "lh_hi")
    k.line_style("metro", "#1d4ed8", 2.5)
    k.line_style("metro_hi", "#60a5fa", 4)
    k.style_map("metro_map", "metro", "metro_hi")
    k.line_style("lat", "#059669", 1.5)
    k.line_style("planned", "#f59e0b", 2.5, 0.8)
    k.line_style("iru", "#7c3aed", 3)
    k.line_style("unused_legacy", "#999999", 1)
    k.poly_style("svc", "#1d4ed8", 0.25, "#1d4ed8", 1.5)
    # Remote icon href: must be reported, never fetched.
    k.w('<Style id="splice"><IconStyle><scale>0.6</scale><Icon><href>http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png</href></Icon></IconStyle></Style>\n')
    k.w('<Style id="pop"><IconStyle><scale>1.1</scale><Icon><href>files/pop.png</href></Icon></IconStyle></Style>\n')
    k.w('<NetworkLink><name>Live OSP status feed</name><Link><href>https://gis.bluebonnet-fiber.example/live/osp_status.kml</href>'
        '<refreshMode>onInterval</refreshMode><refreshInterval>300</refreshInterval></Link></NetworkLink>\n')
    k.w('<ScreenOverlay><name>Legend</name><Icon><href>files/legend.png</href></Icon></ScreenOverlay>\n')
    expect = {"long_haul_segments": 0, "long_haul_routes": 0, "dupes": 0, "zero_len": 0, "bad": 0}

    # Long haul: I-35, I-45, I-10, plus an IRU to Shreveport. Each split into touching segments.
    k.folder("BACKBONE / Long Haul")
    routes = [
        ("I-35 Backbone DFW-AUS", ["Dallas", "Waco", "Temple", "Round Rock", "Austin"], 9, 0.0, None),
        ("I-35 Backbone AUS-SAT", ["Austin", "San Marcos", "New Braunfels", "San Antonio"], 6, 0.3, None),
        ("I-45 Backbone DFW-HOU", ["Dallas", "The Woodlands", "Houston"], 10, 0.0, 4),  # one 4 m gap
        ("I-10 Backbone HOU-SAT", ["Houston", "Katy", "San Antonio"], 8, 0.4, None),
        ("DFW West Backbone", ["Dallas", "Arlington", "Fort Worth"], 4, 0.0, None),
    ]
    long_haul = {}
    for name, cities, pieces, gap, big in routes:
        coords = road(rng, [TX[c] for c in cities], 150, 1_800)
        long_haul[name] = coords
        segs = split_with_gaps(rng, coords, pieces, gap, big, 4.0)
        expect["long_haul_segments"] += len(segs)
        expect["long_haul_routes"] += 1 if big is None else 2
        for s in segs:
            desc = f"Route {name}. 288ct SMF. Owner: BBF. Internal: build cost ${rng.randint(18, 42)}k/mi"
            k.line(name, s, "lh_map", desc, {"route_id": f"BBF-LH-{rng.randint(1000, 9999)}", "fiber_count": 288,
                                             "owner": "Bluebonnet Fiber", "build_year": rng.choice([2009, 2012, 2015, 2018])})
    k.end_folder()

    k.folder("Intercity")
    iru = road(rng, [TX["Dallas"], TX["Tyler"], TX["Longview"], TX["Shreveport"]], 200, 2_500)
    k.line("DFW-SHV (IRU w/ 3rd party)", iru, "iru", "20-yr IRU, 24 strands. Counterparty name redacted.",
           {"iru_counterparty": "CONFIDENTIAL - DO NOT DISTRIBUTE", "expires": "2034-06-30"})
    k.end_folder()

    # Metro rings on a street grid, with building laterals hanging off them.
    metros = {
        "DFW": [("Dallas CBD Ring", "Dallas", 3_500), ("Uptown / Love Field Ring", "Dallas", 7_500),
                ("Plano Legacy Ring", "Plano", 4_000), ("Frisco Ring", "Frisco", 3_500),
                ("Fort Worth Downtown Ring", "Fort Worth", 3_000), ("Arlington Ring", "Arlington", 3_500),
                ("Denton Ring", "Denton", 3_000)],
        "Austin": [("Austin Downtown Ring", "Austin", 3_000), ("Austin North / Domain Ring", "Round Rock", 9_000),
                   ("Round Rock Ring", "Round Rock", 3_000)],
        "San Antonio": [("San Antonio CBD Ring", "San Antonio", 3_500), ("SA Medical Center Ring", "San Antonio", 9_000)],
        "Houston": [("Houston Downtown Ring", "Houston", 3_000), ("Energy Corridor Ring", "Katy", 6_000),
                    ("Woodlands Ring", "The Woodlands", 4_000), ("Sugar Land Ring", "Sugar Land", 3_500)],
    }
    ring_coords, ring_pieces = {}, {}
    k.folder("Metro Rings")
    for metro, rings in metros.items():
        k.folder(metro)
        for name, city, radius in rings:
            c = grid_ring(rng, TX[city], radius, 120)
            ring_coords[name] = (c, TX[city])
            # Some rings arrive as 2-3 arcs sharing a name (merge test); the rest are closed loops.
            pieces = [c]
            if rng.random() < 0.4:
                n = len(c)
                a, b = n // 3, 2 * n // 3
                pieces = [c[:a + 1], c[a:b + 1], c[b:]]
            ring_pieces[name] = pieces
            for arc in pieces:
                k.line(name, arc, "metro_map", None, {"ring_id": f"R-{rng.randint(100, 999)}"})
        k.end_folder()
    k.end_folder()

    # Someone exported the DFW rings twice.
    k.folder("Copy of Metro Rings")
    k.folder("DFW")
    for name, _, _ in metros["DFW"]:
        for arc in ring_pieces[name]:
            k.line(name, arc, "metro_map")
            expect["dupes"] += 1
    k.end_folder()
    k.end_folder()

    customers = ["Acme Health System", "Lone Peak Bank", "Contoso Data Center", "Fabrikam ISD", "Northwind Logistics",
                 "Tailspin Hospital", "Litware County", "Adventure Works HQ", "Proseware Tower", "Wingtip Toys DC"]
    k.folder("Bldg Laterals")
    n_lat = 0
    for name, (c, center) in ring_coords.items():
        for _ in range(int(len(c) / 6)):
            start = rng.randrange(len(c))
            s_ij = snap(c[start], center, 120)
            e_ij = (s_ij[0] + rng.randint(-6, 6), s_ij[1] + rng.randint(-6, 6))
            path = [unsnap(ij, center, 120) for ij in manhattan(rng, s_ij, e_ij)]
            # Final drop into the building isn't on the grid.
            path.append(offset(path[-1][0], path[-1][1], rng.uniform(-40, 40), rng.uniform(-40, 40)))
            n_lat += 1
            lid = f"LAT-{n_lat:05d}"
            cust = rng.choice(customers)
            if n_lat % 97 == 0:  # zero-length stub
                path = [path[0], path[0]]
                expect["zero_len"] += 1
            elif n_lat % 13 == 0:  # repeated vertices from snapping in the source CAD
                i = rng.randrange(len(path))
                path.insert(i, path[i])
                path.insert(i, path[i])
            k.line(lid, path, "lat", f"<b>{esc(cust)}</b><br/>MRC ${rng.randint(800, 9000)} / Term {rng.choice([36, 60])} mo",
                   {"customer": cust, "circuit_id": f"BBF/{rng.randint(10000, 99999)}/ETH", "on_net_date": f"20{rng.randint(15, 26)}-0{rng.randint(1, 9)}-01"},
                   alt=rng.random() < 0.5)
    k.end_folder()
    expect["laterals"] = n_lat

    k.folder("Proposed 2027 Build")
    k.line("Waco Spur (proposed)", road(rng, [TX["Waco"], TX["College Station"]], 200, 1_500), "planned")
    k.line("Killeen-Temple extension", road(rng, [TX["Temple"], TX["Killeen"]], 150, 600), "planned")
    k.end_folder()
    k.folder("Under Construction")
    k.line("Round Rock east lateral bundle", road(rng, [TX["Round Rock"], offset(*TX["Round Rock"], -2_000, 9_000)], 60, 200), "planned")
    k.end_folder()

    # OSP structures: hundreds of points along the network (strays for a CIM map).
    k.folder("OSP Structures")
    every = list(long_haul.values()) + [c for c, _ in ring_coords.values()]
    for i in range(900):
        path = rng.choice(every)
        p = path[rng.randrange(len(path))]
        kind = rng.choice(["Splice Case", "Handhole", "Vault", "Slack Loop"])
        k.point(f"{kind} {i:04d}", offset(p[0], p[1], rng.uniform(-8, 8), rng.uniform(-8, 8)), "splice")
    k.end_folder()
    k.folder("POPs & Data Centers")
    for city in ["Dallas", "Fort Worth", "Plano", "Austin", "San Antonio", "Houston", "Waco"]:
        k.point(f"POP-{city[:3].upper()}-01", TX[city], "pop", f"Colo cage {rng.randint(1, 40)}, {city}")
    k.end_folder()

    k.folder("Service Area")
    dfw = TX["Dallas"]
    k.polygon("DFW service area", blob(rng, (32.86, -97.02), 38_000, holes=[((32.62, -97.05), 5_000)]), "svc")
    k.polygon("Austin service area", blob(rng, (30.38, -97.72), 22_000), "svc")
    # Self-intersecting bowtie, as drawn by hand in Google Earth.
    a, b = offset(*TX["Houston"], -6_000, -9_000), offset(*TX["Houston"], 6_000, 9_000)
    c, d = offset(*TX["Houston"], -6_000, 9_000), offset(*TX["Houston"], 6_000, -9_000)
    k.polygon("Houston service area (draft)", [[a, b, c, d, a]], "svc")
    # Unclosed ring.
    sa = blob(rng, TX["San Antonio"], 16_000, n=40)[0][:-1]
    k.polygon("San Antonio coverage", [sa], "svc")
    k.end_folder()

    k.folder("misc")
    k.line("Untitled Path", road(rng, [dfw, offset(*dfw, 3_000, 5_000)], 50, 150), None)
    k.line("Untitled Path", road(rng, [TX["Austin"], offset(*TX["Austin"], -2_500, 4_000)], 50, 150), None)
    k.line("Path", road(rng, [TX["Houston"], offset(*TX["Houston"], 4_000, -2_000)], 50, 150),
           '<Style><LineStyle><color>ff00ffff</color><width>7</width></LineStyle></Style>')
    track = road(rng, [TX["Arlington"], offset(*TX["Arlington"], 1_500, 2_500)], 15, 40)
    k.w("<Placemark><name>Field walk 2026-03-14</name><gx:Track>" + "".join(f"<gx:coord>{lon:.6f} {lat:.6f} 180</gx:coord>" for lat, lon in track) + "</gx:Track></Placemark>\n")
    mg = [road(rng, [TX["Arlington"], offset(*TX["Arlington"], dn, de)], 40, 60) for dn, de in [(800, 1_200), (-900, 700), (300, -1_100)]]
    k.w("<Placemark><name>Arlington lateral bundle</name><styleUrl>#lat</styleUrl><MultiGeometry>"
        + "".join(f"<LineString><coordinates>{fmt(m)}</coordinates></LineString>" for m in mg) + "</MultiGeometry></Placemark>\n")
    # Google Earth-style whitespace-heavy coordinates.
    gw = road(rng, [TX["Frisco"], offset(*TX["Frisco"], 2_000, 2_000)], 80, 100)
    k.line("Frisco lateral (GE export)", gw, "lat", raw="\n\t\t\t\t" + "\n\t\t\t\t".join(f"{lon:.6f},{lat:.6f},0" for lat, lon in gw) + "\n\t\t\t")
    # Broken geometry: garbage numbers, out-of-range latitude, single-point line.
    k.line("BROKEN - do not use", [], "lat", raw="-97.1,32.9,0 abc,def,0 -97.2,132.9,0")
    k.line("stub", [TX["Denton"]], "lat")
    expect["bad"] += 2
    k.end_folder()

    return k.text(), expect


# ------------------------------------------------------- 02: stress (performance target)

def gen_stress(rng, target_mb):
    k = Kml("Meridian Telecom - National Fiber Network (stress)")
    k.line_style("lh", "#c1121f", 3)
    k.line_style("metro", "#1d4ed8", 2)
    k.line_style("lat", "#059669", 1)
    names = list(US)
    k.folder("Long Haul")
    edges = set()
    for a in names:
        near = sorted((dist_m(US[a], US[b]), b) for b in names if b != a)[:3]
        for _, b in near:
            edges.add(tuple(sorted((a, b))))
    for a, b in sorted(edges):
        k.line(f"LH {a} - {b}", road(rng, [US[a], US[b]], 25, 4_000), "lh")
    k.end_folder()
    # Metro + laterals until the uncompressed size reaches the target (~7x compression).
    budget = target_mb * 6.8 * 1024 * 1024
    k.folder("Metro")
    size, i = sum(len(p) for p in k.parts), 0
    while size < budget:
        city = names[i % len(names)]
        center = offset(*US[city], rng.uniform(-12_000, 12_000), rng.uniform(-12_000, 12_000))
        ring = grid_ring(rng, center, rng.uniform(2_000, 9_000), 80, 18)
        k.line(f"{city} Ring {i // len(names) + 1}", ring, "metro")
        size += len(k.parts[-1])
        for j in range(len(ring) // 3):
            s_ij = snap(ring[rng.randrange(len(ring))], center, 80)
            e_ij = (s_ij[0] + rng.randint(-8, 8), s_ij[1] + rng.randint(-8, 8))
            k.line(f"{city} lateral {i}-{j}", [unsnap(ij, center, 80) for ij in manhattan(rng, s_ij, e_ij)], "lat")
            size += len(k.parts[-1])
        i += 1
    k.end_folder()
    return k.text()


# ------------------------------------------------ 03: competitive overlap (FCC-style)

PROVIDERS = {
    # name: (color, [(city, radius_m)])
    "Bluebonnet Fiber": ("#1d4ed8", [("Dallas", 30_000), ("Plano", 18_000), ("Fort Worth", 16_000), ("Austin", 22_000), ("San Antonio", 14_000)]),
    "Brazos Valley Broadband": ("#16a34a", [("Waco", 20_000), ("College Station", 16_000), ("Temple", 14_000), ("Killeen", 12_000), ("Round Rock", 14_000)]),
    "Hill Country Telecom": ("#9333ea", [("San Marcos", 20_000), ("New Braunfels", 18_000), ("Austin", 12_000), ("San Antonio", 20_000)]),
    "Piney Woods Fiber": ("#ea580c", [("Tyler", 18_000), ("Longview", 15_000)]),
    "Gulf Coast Lightwave": ("#0891b2", [("Houston", 26_000), ("Sugar Land", 15_000), ("Katy", 15_000), ("Beaumont", 15_000)]),
    "Red River Connect": ("#be123c", [("Sherman", 15_000), ("Wichita Falls", 16_000), ("Denton", 20_000), ("Ardmore", 12_000)]),
}

INCUMBENT = ("Meridian Telecom", "#64748b")
INCUMBENT_AREAS = [
    # (label, center, radius, holes) — big smooth blocks, the way large carriers are shown
    ("North Texas / Southern Oklahoma", (33.4, -97.4), 170_000, [((32.78, -96.80), 18_000)]),
    ("East Texas / Ark-La-Tex", (32.6, -94.4), 120_000, []),
    ("Arkansas", (34.75, -92.6), 130_000, [((34.75, -92.29), 10_000)]),
    ("Houston / Gulf Coast", (29.95, -95.0), 110_000, []),
    ("Central Oklahoma", (35.6, -97.2), 90_000, []),
]


def gen_competitive(rng):
    k = Kml("Competitive Overlap - TX/OK/AR/LA - FCC BDC Jun-2026 (SYNTHETIC)")
    name, color = INCUMBENT
    k.poly_style("inc", color, 0.35, color, 1)
    for p, (c, _) in PROVIDERS.items():
        k.poly_style(p.split()[0].lower(), c, 0.55, c, 0.5)
    k.folder(f"{name} - footprint (blocked out)")
    for label, center, radius, holes in INCUMBENT_AREAS:
        k.polygon(f"{name} footprint - {label}", blob(rng, center, radius, 120, 0.22, holes), "inc",
                  ext={"source": "Company 10-K map, digitized", "as_of": "2025-12-31"})
    k.end_folder()

    k.folder("Regional fiber providers - FCC BDC hex coverage (tech 50, >=1 Gbps)")
    stats = {}
    for p, (_, areas) in PROVIDERS.items():
        cells = set()
        for city, radius in areas:
            cells.update(hexes_in(rng, TX[city], radius))
        stats[p] = cells
        k.folder(f"{p} coverage")
        for q, r in sorted(cells):
            k.polygon(f"{p} hex {q},{r}", [hex_ring(q, r)], p.split()[0].lower(),
                      ext={"provider_id": zlib.crc32(p.encode()) % 900000 + 100000, "technology": 50, "max_down_mbps": 2000,
                           "locations": rng.randint(20, 900)})
        k.end_folder()
    k.end_folder()
    return k.text(), stats


# --------------------------------------------- 04: M&A update (acquisition + carve-out)

def gen_ma(rng, stats):
    k = Kml("Q3-2026 M&A update - pro forma footprints")
    k.poly_style("pf", "#1d4ed8", 0.45, "#1e3a8a", 2)
    k.poly_style("acq", "#16a34a", 0.45, "#14532d", 2)
    k.poly_style("carve", "#ea580c", 0.45, "#7c2d12", 2.5)
    k.line_style("acq_routes", "#16a34a", 2.5)

    k.folder("Bluebonnet Fiber + Brazos Valley Broadband (acquisition closed 2026-09-30)")
    k.folder("Bluebonnet legacy footprint")
    for city, radius in PROVIDERS["Bluebonnet Fiber"][1]:
        k.polygon(f"Bluebonnet footprint - {city}", blob(rng, TX[city], radius * 1.05, 64, 0.18), "pf")
    k.end_folder()
    k.folder("Acquired: Brazos Valley Broadband footprint")
    for city, radius in PROVIDERS["Brazos Valley Broadband"][1]:
        k.polygon(f"Brazos Valley footprint - {city}", blob(rng, TX[city], radius * 1.05, 64, 0.18), "acq")
    k.end_folder()
    k.folder("Acquired: Brazos Valley metro rings")
    for city in ["Waco", "College Station", "Bryan", "Temple", "Killeen"]:
        k.line(f"{city} Metro Ring", grid_ring(rng, TX[city], rng.uniform(2_500, 5_000), 120), "acq_routes")
    k.line("Waco - College Station Long Haul", road(rng, [TX["Waco"], TX["Bryan"], TX["College Station"]], 150, 1_500), "acq_routes")
    k.end_folder()
    k.end_folder()

    k.folder("Carve-out: Meridian Telecom Ark-La-Tex fiber assets -> Piney Woods Fiber (signed 2026-08-12)")
    k.polygon("Carve-out service area - Shreveport/Texarkana", blob(rng, (32.95, -94.0), 70_000, 90, 0.2), "carve",
              "Divested by Meridian; pending FCC/state approvals. Not yet reflected in BDC filings.")
    k.polygon("Carve-out service area - Monroe", blob(rng, TX["Monroe"], 28_000, 60, 0.2), "carve")
    k.end_folder()
    return k.text()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(os.path.dirname(__file__), "..", "fixtures", "workflow"))
    ap.add_argument("--stress-mb", type=float, default=50.0, help="approx compressed size of file 02; 0 skips it")
    ap.add_argument("--seed", type=int, default=20261024)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    rng = random.Random(a.seed)

    files = {"files/pop.png": PNG_1PX, "files/legend.png": PNG_1PX}
    kml, exp = gen_provider_raw(rng)
    out = os.path.join(a.out, "01_bluebonnet_provider_raw.kmz")
    print(out, write_kmz(out, kml, files), exp)

    if a.stress_mb > 0:
        out = os.path.join(a.out, "02_stress_national_network.kmz")
        print(out, write_kmz(out, gen_stress(random.Random(a.seed + 1), a.stress_mb)))

    kml, stats = gen_competitive(random.Random(a.seed + 2))
    out = os.path.join(a.out, "03_competitive_fcc_jun2026.kmz")
    shared = {f"{p} & {q}": len(stats[p] & stats[q]) for p in stats for q in stats if p < q and stats[p] & stats[q]}
    print(out, write_kmz(out, kml), {p: len(c) for p, c in stats.items()}, "overlap hexes:", shared)

    out = os.path.join(a.out, "04_ma_update_2026q3.kmz")
    print(out, write_kmz(out, gen_ma(random.Random(a.seed + 3), stats)))


if __name__ == "__main__":
    main()
