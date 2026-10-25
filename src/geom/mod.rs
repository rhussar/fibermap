//! Geometry cleanup and metrics. All inputs are WGS84 lon/lat.

pub mod albers;

use crate::model::{Coord, Feature, Geometry, RouteClass};
use geo::concave_hull::ConcaveHullOptions;
use geo::{Area, ConcaveHull, MultiPoint, Point as GPoint};
use rstar::{PointDistance, RTree};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const EARTH_R_M: f64 = 6_371_008.8;
pub const METERS_PER_MILE: f64 = 1609.344;

pub fn haversine_m(a: Coord, b: Coord) -> f64 {
    let (lon1, lat1) = (a[0].to_radians(), a[1].to_radians());
    let (lon2, lat2) = (b[0].to_radians(), b[1].to_radians());
    let dlat = lat2 - lat1;
    let dlon = lon2 - lon1;
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_R_M * h.sqrt().asin()
}

pub fn line_length_m(line: &[Coord]) -> f64 {
    line.windows(2).map(|w| haversine_m(w[0], w[1])).sum()
}

pub fn feature_length_m(f: &Feature) -> f64 {
    match &f.geometry {
        Geometry::Line(c) => line_length_m(c),
        _ => 0.0,
    }
}

/// Area in square miles using an equal-area projection (EPSG:5070 CONUS Albers).
pub fn polygon_area_sqmi(rings: &[Vec<Coord>]) -> f64 {
    let proj = |ring: &Vec<Coord>| -> geo::LineString<f64> {
        ring.iter().map(|c| albers::project(*c)).map(|(x, y)| geo::Coord { x, y }).collect()
    };
    let Some(outer) = rings.first() else { return 0.0 };
    let holes: Vec<_> = rings.iter().skip(1).map(proj).collect();
    let poly = geo::Polygon::new(proj(outer), holes);
    poly.unsigned_area() / (METERS_PER_MILE * METERS_PER_MILE)
}

pub fn feature_area_sqmi(f: &Feature) -> f64 {
    match &f.geometry {
        Geometry::Polygon(r) => polygon_area_sqmi(r),
        _ => 0.0,
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct CleanupReport {
    pub before: usize,
    pub after: usize,
    pub invalid_fixed: usize,
    pub removed_empty: usize,
    pub removed_duplicates: usize,
    pub merged_segments: usize,
    pub stray_points_removed: usize,
    pub vertices_before: usize,
    pub vertices_after: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupOptions {
    pub repair: bool,
    pub dedupe: bool,
    pub merge_touching: bool,
    /// Endpoint snap tolerance in meters for merging.
    pub snap_tolerance_m: f64,
    pub drop_stray_points: bool,
    /// Douglas-Peucker tolerance in meters; 0 disables.
    pub simplify_m: f64,
}

impl Default for CleanupOptions {
    fn default() -> Self {
        CleanupOptions { repair: true, dedupe: true, merge_touching: true, snap_tolerance_m: 1.0, drop_stray_points: false, simplify_m: 0.0 }
    }
}

pub fn vertex_count(fs: &[Feature]) -> usize {
    fs.iter()
        .map(|f| match &f.geometry {
            Geometry::Point(_) => 1,
            Geometry::Line(c) => c.len(),
            Geometry::Polygon(r) => r.iter().map(|x| x.len()).sum(),
        })
        .sum()
}

pub fn cleanup(features: &mut Vec<Feature>, opts: &CleanupOptions) -> CleanupReport {
    cleanup_with(features, opts, &|_, _| {})
}

/// `cleanup` that reports each step's name and the overall fraction done before it starts.
pub fn cleanup_with(features: &mut Vec<Feature>, opts: &CleanupOptions, on_step: &dyn Fn(&str, f64)) -> CleanupReport {
    let mut rep = CleanupReport { before: features.len(), vertices_before: vertex_count(features), ..Default::default() };
    let steps = [opts.repair, opts.dedupe, opts.drop_stray_points, opts.merge_touching, opts.simplify_m > 0.0];
    let n = steps.iter().filter(|s| **s).count().max(1) as f64;
    let mut i = 0.0;
    let mut step = |name: &str| {
        on_step(name, i / n);
        i += 1.0;
    };
    if opts.repair {
        step("Repairing geometry");
        repair(features, &mut rep);
    }
    if opts.dedupe {
        step("Removing duplicates");
        rep.removed_duplicates = dedupe(features);
    }
    if opts.drop_stray_points {
        step("Dropping stray points");
        let n = features.len();
        features.retain(|f| !matches!(f.geometry, Geometry::Point(_)));
        rep.stray_points_removed = n - features.len();
    }
    if opts.merge_touching {
        step("Merging segments");
        rep.merged_segments = merge_touching(features, opts.snap_tolerance_m.max(0.0));
    }
    if opts.simplify_m > 0.0 {
        step("Simplifying");
        simplify_all(features, opts.simplify_m);
    }
    on_step("Finishing", 1.0);
    rep.after = features.len();
    rep.vertices_after = vertex_count(features);
    rep
}

/// Remove repeated consecutive vertices, zero-length lines, degenerate rings; close rings.
pub fn repair(features: &mut Vec<Feature>, rep: &mut CleanupReport) {
    let mut keep = Vec::with_capacity(features.len());
    for mut f in features.drain(..) {
        let mut changed = false;
        let ok = match &mut f.geometry {
            Geometry::Point(c) => c.iter().all(|v| v.is_finite()),
            Geometry::Line(c) => {
                let n = c.len();
                dedup_consecutive(c);
                changed |= c.len() != n;
                c.len() >= 2 && line_length_m(c) > 0.0
            }
            Geometry::Polygon(rings) => {
                let n: usize = rings.iter().map(|r| r.len()).sum();
                for r in rings.iter_mut() {
                    dedup_consecutive(r);
                    if r.first() != r.last() {
                        if let Some(&first) = r.first() {
                            r.push(first);
                            changed = true;
                        }
                    }
                }
                rings.retain(|r| r.len() >= 4);
                changed |= rings.iter().map(|r| r.len()).sum::<usize>() != n;
                !rings.is_empty()
            }
        };
        if ok {
            if changed {
                rep.invalid_fixed += 1;
            }
            keep.push(f);
        } else {
            rep.removed_empty += 1;
        }
    }
    *features = keep;
}

fn dedup_consecutive(c: &mut Vec<Coord>) {
    c.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
}

fn geom_key(g: &Geometry) -> String {
    // Quantize to ~1 cm so round-trip noise doesn't defeat duplicate detection.
    let q = |c: &Coord| format!("{:.7},{:.7}", c[0], c[1]);
    match g {
        Geometry::Point(c) => format!("P{}", q(c)),
        Geometry::Line(c) => {
            let fwd: Vec<String> = c.iter().map(q).collect();
            let mut rev = fwd.clone();
            rev.reverse();
            // Direction-insensitive.
            let f = fwd.join(";");
            let r = rev.join(";");
            format!("L{}", if f <= r { f } else { r })
        }
        Geometry::Polygon(r) => format!("G{}", r.iter().map(|ring| ring.iter().map(q).collect::<Vec<_>>().join(";")).collect::<Vec<_>>().join("|")),
    }
}

/// Remove features with identical name and geometry (direction-insensitive for lines). Keying on
/// the name keeps byte-identical shapes that belong to different owners, e.g. FCC hexes two
/// providers both serve. Returns count removed.
pub fn dedupe(features: &mut Vec<Feature>) -> usize {
    let mut seen = HashSet::new();
    let n = features.len();
    features.retain(|f| seen.insert((f.name.clone(), geom_key(&f.geometry))));
    n - features.len()
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct EndPt {
    pos: [f64; 2],
    line: usize,
    end: bool, // false = start, true = end
}

impl rstar::RTreeObject for EndPt {
    type Envelope = rstar::AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        rstar::AABB::from_point(self.pos)
    }
}
impl PointDistance for EndPt {
    fn distance_2(&self, p: &[f64; 2]) -> f64 {
        let dx = self.pos[0] - p[0];
        let dy = self.pos[1] - p[1];
        dx * dx + dy * dy
    }
}

/// Join lines whose endpoints touch (within `tol_m`) when exactly two line ends meet there
/// and both lines share name, folder and class. Returns number of joins performed.
pub fn merge_touching(features: &mut Vec<Feature>, tol_m: f64) -> usize {
    // Work in degrees with a latitude-scaled tolerance; fine for < 1 km tolerances.
    let line_idx: Vec<usize> = features.iter().enumerate().filter(|(_, f)| matches!(f.geometry, Geometry::Line(_))).map(|(i, _)| i).collect();
    if line_idx.len() < 2 {
        return 0;
    }
    let mut lines: Vec<Option<Vec<Coord>>> = features
        .iter()
        .map(|f| match &f.geometry {
            Geometry::Line(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    let group_of: Vec<(String, String, RouteClass)> = features.iter().map(|f| (f.name.clone(), f.folder.clone(), f.class)).collect();

    let mut joins = 0;
    // Iterate until no more joins; each pass rebuilds the index (simple and robust).
    loop {
        let mut pts = Vec::new();
        for &i in &line_idx {
            if let Some(c) = &lines[i] {
                pts.push(EndPt { pos: c[0], line: i, end: false });
                pts.push(EndPt { pos: *c.last().unwrap(), line: i, end: true });
            }
        }
        let tree = RTree::bulk_load(pts.clone());
        let mut joined_this_pass = false;
        let mut consumed: HashSet<usize> = HashSet::new();
        for p in &pts {
            if consumed.contains(&p.line) {
                continue;
            }
            let lat_scale = p.pos[1].to_radians().cos().max(0.01);
            let tol_deg = tol_m / 111_320.0;
            let r2 = (tol_deg / lat_scale).powi(2);
            let near: Vec<&EndPt> = tree.locate_within_distance(p.pos, r2).filter(|q| q.line != p.line && !consumed.contains(&q.line)).collect();
            // Exactly one other line end here (degree-2 node) and same group.
            if near.len() != 1 || group_of[near[0].line] != group_of[p.line] {
                continue;
            }
            let q = near[0];
            // Also ensure no other ends of p's own line coincide (closed loops).
            let a = lines[p.line].take().unwrap();
            let b = lines[q.line].take().unwrap();
            let mut a = if p.end { a } else { a.into_iter().rev().collect() }; // a ends at junction
            let b: Vec<Coord> = if q.end { b.into_iter().rev().collect() } else { b }; // b starts at junction
            a.extend(b.into_iter().skip(1));
            lines[p.line] = Some(a);
            consumed.insert(p.line);
            consumed.insert(q.line);
            joins += 1;
            joined_this_pass = true;
        }
        if !joined_this_pass {
            break;
        }
    }
    // Write back; drop consumed lines (None).
    let mut out = Vec::with_capacity(features.len());
    for (i, f) in features.drain(..).enumerate() {
        match &f.geometry {
            Geometry::Line(_) => {
                if let Some(c) = lines[i].take() {
                    let mut f = f;
                    f.geometry = Geometry::Line(c);
                    out.push(f);
                }
            }
            _ => out.push(f),
        }
    }
    *features = out;
    joins
}

/// Douglas-Peucker on lon/lat with a tolerance in meters (approximate planar at local latitude).
pub fn simplify_line(c: &[Coord], tol_m: f64) -> Vec<Coord> {
    if c.len() < 3 {
        return c.to_vec();
    }
    let lat = c[0][1].to_radians().cos().max(0.01);
    let tol_deg = tol_m / 111_320.0;
    let pts: Vec<[f64; 2]> = c.iter().map(|p| [p[0] * lat, p[1]]).collect();
    let mut keep = vec![false; c.len()];
    keep[0] = true;
    *keep.last_mut().unwrap() = true;
    let mut stack = vec![(0usize, c.len() - 1)];
    while let Some((s, e)) = stack.pop() {
        if e <= s + 1 {
            continue;
        }
        let (mut best, mut bd) = (s, 0.0);
        for i in s + 1..e {
            let d = perp_dist(pts[i], pts[s], pts[e]);
            if d > bd {
                bd = d;
                best = i;
            }
        }
        if bd > tol_deg {
            keep[best] = true;
            stack.push((s, best));
            stack.push((best, e));
        }
    }
    c.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

fn perp_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
    let (x, y) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt()
}

pub fn simplify_all(features: &mut [Feature], tol_m: f64) {
    for f in features.iter_mut() {
        match &mut f.geometry {
            Geometry::Line(c) => *c = simplify_line(c, tol_m),
            Geometry::Polygon(rings) => {
                for r in rings.iter_mut() {
                    let s = simplify_line(r, tol_m);
                    if s.len() >= 4 {
                        *r = s;
                    }
                }
            }
            _ => {}
        }
    }
}

/// Build a footprint polygon around all route vertices (concave hull). `concavity` ~ 1.0 tight, 4.0+ loose.
pub fn footprint(features: &[Feature], concavity: f64) -> Option<Geometry> {
    // Thin the input first: the hull only needs the shape, not every vertex of every lateral.
    let total: usize = vertex_count(features);
    let tol_m = if total > 200_000 { 60.0 } else if total > 50_000 { 25.0 } else { 0.0 };
    let pts: Vec<GPoint<f64>> = features
        .iter()
        .flat_map(|f| match &f.geometry {
            Geometry::Point(c) => vec![*c],
            Geometry::Line(c) => if tol_m > 0.0 { simplify_line(c, tol_m) } else { c.clone() },
            Geometry::Polygon(r) => r.first().map(|r| if tol_m > 0.0 { simplify_line(r, tol_m) } else { r.clone() }).unwrap_or_default(),
        })
        .map(|c| GPoint::new(c[0], c[1]))
        .collect();
    if pts.len() < 3 {
        return None;
    }
    let mp = MultiPoint::from(pts);
    // geo 0.33: concavity is the ratio edge_length / max_drill_distance; lower digs deeper, infinity is the convex hull.
    let hull = mp.concave_hull_with_options(ConcaveHullOptions { concavity: concavity.max(0.5), length_threshold: 0.0 });
    let ring: Vec<Coord> = hull.exterior().coords().map(|c| [c.x, c.y]).collect();
    if ring.len() < 4 {
        return None;
    }
    Some(Geometry::Polygon(vec![ring]))
}

/// Ray-casting point in polygon (outer ring only, holes excluded).
pub fn point_in_polygon(p: Coord, rings: &[Vec<Coord>]) -> bool {
    let inside = |ring: &Vec<Coord>| {
        let mut inside = false;
        let n = ring.len();
        if n < 3 {
            return false;
        }
        let mut j = n - 1;
        for i in 0..n {
            let (xi, yi) = (ring[i][0], ring[i][1]);
            let (xj, yj) = (ring[j][0], ring[j][1]);
            if (yi > p[1]) != (yj > p[1]) && p[0] < (xj - xi) * (p[1] - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            j = i;
        }
        inside
    };
    let Some(outer) = rings.first() else { return false };
    inside(outer) && !rings.iter().skip(1).any(inside)
}

/// Clip features to a market polygon. Lines are split at the vertex level: runs of vertices
/// inside the polygon become separate lines. Returns number of features removed entirely.
pub fn clip_to_polygon(features: &mut Vec<Feature>, rings: &[Vec<Coord>]) -> usize {
    let n = features.len();
    let mut out = Vec::new();
    for f in features.drain(..) {
        match &f.geometry {
            Geometry::Point(c) => {
                if point_in_polygon(*c, rings) {
                    out.push(f)
                }
            }
            Geometry::Line(c) => {
                let mut run: Vec<Coord> = Vec::new();
                let mut runs = Vec::new();
                for p in c {
                    if point_in_polygon(*p, rings) {
                        run.push(*p);
                    } else if run.len() >= 2 {
                        runs.push(std::mem::take(&mut run));
                    } else {
                        run.clear();
                    }
                }
                if run.len() >= 2 {
                    runs.push(run);
                }
                for r in runs {
                    let mut g = f.clone();
                    g.geometry = Geometry::Line(r);
                    out.push(g);
                }
            }
            Geometry::Polygon(r) => {
                // Keep polygons whose centroid-ish (first vertex) is inside; full clipping is Phase 2.
                if r.first().map(|ring| ring.iter().any(|p| point_in_polygon(*p, rings))).unwrap_or(false) {
                    out.push(f)
                }
            }
        }
    }
    *features = out;
    n.saturating_sub(features.len())
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Metrics {
    pub features: usize,
    pub vertices: usize,
    pub total_miles: f64,
    pub miles_by_class: HashMap<String, f64>,
    pub miles_by_folder: HashMap<String, f64>,
    pub footprint_sqmi: f64,
    pub points: usize,
    pub lines: usize,
    pub polygons: usize,
}

pub fn metrics(features: &[Feature]) -> Metrics {
    let mut m = Metrics { features: features.len(), vertices: vertex_count(features), ..Default::default() };
    for f in features {
        match &f.geometry {
            Geometry::Point(_) => m.points += 1,
            Geometry::Line(_) => {
                m.lines += 1;
                let mi = feature_length_m(f) / METERS_PER_MILE;
                m.total_miles += mi;
                *m.miles_by_class.entry(f.class.as_str().to_string()).or_default() += mi;
                *m.miles_by_folder.entry(f.folder.clone()).or_default() += mi;
            }
            Geometry::Polygon(_) => {
                m.polygons += 1;
                m.footprint_sqmi += feature_area_sqmi(f);
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Style;

    fn line(name: &str, c: &[[f64; 2]]) -> Feature {
        Feature { id: 0, name: name.into(), folder: "f".into(), class: RouteClass::Metro, geometry: Geometry::Line(c.to_vec()), style: Style::default(), visible: true }
    }

    #[test]
    fn haversine_known() {
        // NYC to LA ≈ 3936 km
        let d = haversine_m([-74.0060, 40.7128], [-118.2437, 34.0522]);
        assert!((d / 1000.0 - 3936.0).abs() < 10.0, "{d}");
    }

    #[test]
    fn repair_removes_zero_length_and_dups() {
        let mut fs = vec![line("a", &[[0.0, 0.0], [0.0, 0.0]]), line("b", &[[0.0, 0.0], [0.0, 0.0], [1.0, 1.0]])];
        let mut rep = CleanupReport::default();
        repair(&mut fs, &mut rep);
        assert_eq!(fs.len(), 1);
        assert_eq!(rep.removed_empty, 1);
        assert_eq!(rep.invalid_fixed, 1);
        assert!(matches!(&fs[0].geometry, Geometry::Line(c) if c.len() == 2));
    }

    #[test]
    fn repair_is_idempotent() {
        let mut fs = vec![line("b", &[[0.0, 0.0], [0.0, 0.0], [1.0, 1.0]])];
        let mut rep = CleanupReport::default();
        repair(&mut fs, &mut rep);
        let snapshot = fs.clone();
        let mut rep2 = CleanupReport::default();
        repair(&mut fs, &mut rep2);
        assert_eq!(fs, snapshot);
        assert_eq!(rep2.invalid_fixed, 0);
    }

    #[test]
    fn dedupe_direction_insensitive() {
        let mut fs = vec![line("a", &[[0.0, 0.0], [1.0, 1.0]]), line("a", &[[1.0, 1.0], [0.0, 0.0]])];
        assert_eq!(dedupe(&mut fs), 1);
    }

    #[test]
    fn merge_preserves_length() {
        let mut fs = vec![line("a", &[[0.0, 0.0], [0.01, 0.0]]), line("a", &[[0.01, 0.0], [0.02, 0.0]]), line("a", &[[0.02, 0.0], [0.02, 0.01]])];
        let before: f64 = fs.iter().map(feature_length_m).sum();
        let joins = merge_touching(&mut fs, 1.0);
        assert_eq!(joins, 2);
        assert_eq!(fs.len(), 1);
        let after: f64 = fs.iter().map(feature_length_m).sum();
        assert!((before - after).abs() < 1e-6);
    }

    #[test]
    fn merge_skips_junctions_of_three() {
        let mut fs = vec![line("a", &[[0.0, 0.0], [0.01, 0.0]]), line("a", &[[0.01, 0.0], [0.02, 0.0]]), line("a", &[[0.01, 0.0], [0.01, 0.01]])];
        assert_eq!(merge_touching(&mut fs, 1.0), 0);
        assert_eq!(fs.len(), 3);
    }

    #[test]
    fn simplify_keeps_ends() {
        let s = simplify_line(&[[0.0, 0.0], [0.5, 0.00001], [1.0, 0.0]], 50.0);
        assert_eq!(s, vec![[0.0, 0.0], [1.0, 0.0]]);
    }

    #[test]
    fn square_area() {
        // 1° square at 32–33N: 110.9 km × 93.9 km ≈ 10,410 km² ≈ 4,020 sq mi
        let ring = vec![[-97.0, 32.0], [-96.0, 32.0], [-96.0, 33.0], [-97.0, 33.0], [-97.0, 32.0]];
        let a = polygon_area_sqmi(&[ring]);
        assert!((a - 4020.0).abs() < 40.0, "{a}");
    }

    #[test]
    fn pip_and_clip() {
        let sq = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]];
        assert!(point_in_polygon([0.5, 0.5], &sq));
        assert!(!point_in_polygon([1.5, 0.5], &sq));
        let mut fs = vec![line("a", &[[0.1, 0.5], [0.5, 0.5], [2.0, 0.5], [0.6, 0.6], [0.7, 0.7]])];
        clip_to_polygon(&mut fs, &sq);
        assert_eq!(fs.len(), 2);
    }

    #[test]
    fn footprint_builds_polygon() {
        let fs = vec![line("a", &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]), line("b", &[[0.0, 1.0], [0.5, 0.5]])];
        assert!(matches!(footprint(&fs, 2.0), Some(Geometry::Polygon(_))));
    }
}
