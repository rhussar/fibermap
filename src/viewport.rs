//! Web Mercator viewport: lon/lat <-> screen pixels, pan, zoom, fit.

use crate::model::Coord;

const TILE: f64 = 256.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub center: Coord, // lon, lat
    pub zoom: f64,
    pub width: f64,
    pub height: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport { center: [-96.8, 32.8], zoom: 5.5, width: 800.0, height: 600.0 }
    }
}

/// Web Mercator in normalized world units: (0, 0) is the north-west corner, (1, 1) the south-east.
/// Screen pixels are `merc * 256 * 2^zoom` plus an offset, so anything precomputed in this space
/// projects with one multiply-add per axis.
pub fn merc(c: Coord) -> [f64; 2] {
    let x = (c[0] + 180.0) / 360.0;
    let lat = c[1].clamp(-85.0511, 85.0511).to_radians();
    let y = (1.0 - lat.tan().asinh() / std::f64::consts::PI) / 2.0;
    [x, y]
}

fn world(c: Coord, zoom: f64) -> (f64, f64) {
    let s = TILE * 2f64.powf(zoom);
    let m = merc(c);
    (m[0] * s, m[1] * s)
}

/// The affine part of a viewport: `screen = merc * s + (ox, oy)`. Build once per frame and
/// project millions of vertices without touching `powf` again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projector {
    pub s: f64,
    pub ox: f64,
    pub oy: f64,
}

impl Projector {
    #[inline]
    pub fn px(&self, m: [f64; 2]) -> (f64, f64) {
        (m[0] * self.s + self.ox, m[1] * self.s + self.oy)
    }
    #[inline]
    pub fn project(&self, c: Coord) -> (f64, f64) {
        self.px(merc(c))
    }
    /// Mercator rectangle `[minx, miny, maxx, maxy]` covering a screen rectangle.
    pub fn merc_rect(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> [f64; 4] {
        [(x0 - self.ox) / self.s, (y0 - self.oy) / self.s, (x1 - self.ox) / self.s, (y1 - self.oy) / self.s]
    }
}

fn unworld(x: f64, y: f64, zoom: f64) -> Coord {
    let s = TILE * 2f64.powf(zoom);
    let lon = x / s * 360.0 - 180.0;
    let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * y / s;
    let lat = (0.5 * (n.exp() - (-n).exp())).atan().to_degrees();
    [lon, lat]
}

impl Viewport {
    pub fn projector(&self) -> Projector {
        let s = TILE * 2f64.powf(self.zoom);
        let (cx, cy) = world(self.center, self.zoom);
        Projector { s, ox: self.width / 2.0 - cx, oy: self.height / 2.0 - cy }
    }

    pub fn to_screen(&self, c: Coord) -> (f64, f64) {
        self.projector().project(c)
    }

    pub fn from_screen(&self, sx: f64, sy: f64) -> Coord {
        let (cx, cy) = world(self.center, self.zoom);
        unworld(sx - self.width / 2.0 + cx, sy - self.height / 2.0 + cy, self.zoom)
    }

    /// Ground meters per screen pixel at the view center.
    pub fn meters_per_pixel(&self) -> f64 {
        40_075_016.686 * self.center[1].to_radians().cos() / (TILE * 2f64.powf(self.zoom))
    }

    pub fn pan_px(&mut self, dx: f64, dy: f64) {
        let (cx, cy) = world(self.center, self.zoom);
        self.center = unworld(cx - dx, cy - dy, self.zoom);
    }

    /// Zoom by `delta` levels keeping the ground point under (sx, sy) fixed.
    pub fn zoom_at(&mut self, sx: f64, sy: f64, delta: f64) {
        let anchor = self.from_screen(sx, sy);
        self.zoom = (self.zoom + delta).clamp(1.0, 20.0);
        let (ax, ay) = self.to_screen(anchor);
        self.pan_px(sx - ax, sy - ay);
    }

    pub fn fit_bounds(&mut self, b: [f64; 4], padding_px: f64) {
        let w = (self.width - 2.0 * padding_px).max(50.0);
        let h = (self.height - 2.0 * padding_px).max(50.0);
        self.center = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let mut lo = 1.0;
        let mut hi = 20.0;
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            let (x0, y0) = world([b[0], b[3]], mid);
            let (x1, y1) = world([b[2], b[1]], mid);
            if (x1 - x0) <= w && (y1 - y0) <= h {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.zoom = lo.min(16.0);
    }

    /// Lon/lat bounds of the visible area.
    pub fn bounds(&self) -> [f64; 4] {
        let a = self.from_screen(0.0, self.height);
        let b = self.from_screen(self.width, 0.0);
        [a[0], a[1], b[0], b[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let v = Viewport::default();
        let c = [-97.1234, 31.9876];
        let (x, y) = v.to_screen(c);
        let back = v.from_screen(x, y);
        assert!((back[0] - c[0]).abs() < 1e-9 && (back[1] - c[1]).abs() < 1e-9);
    }

    #[test]
    fn zoom_keeps_anchor() {
        let mut v = Viewport::default();
        let anchor = v.from_screen(100.0, 50.0);
        v.zoom_at(100.0, 50.0, 2.0);
        let (x, y) = v.to_screen(anchor);
        assert!((x - 100.0).abs() < 1e-6 && (y - 50.0).abs() < 1e-6);
    }

    #[test]
    fn projector_matches_to_screen() {
        let v = Viewport { zoom: 13.3, ..Default::default() };
        let p = v.projector();
        for c in [[-97.1, 32.9], [-96.5, 32.7], [-180.0, -85.0], [179.0, 84.0]] {
            let a = v.to_screen(c);
            let b = p.px(merc(c));
            assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6);
        }
        let r = p.merc_rect(0.0, 0.0, v.width, v.height);
        let b = v.bounds();
        let nw = merc([b[0], b[3]]);
        let se = merc([b[2], b[1]]);
        assert!((r[0] - nw[0]).abs() < 1e-12 && (r[1] - nw[1]).abs() < 1e-12 && (r[2] - se[0]).abs() < 1e-12 && (r[3] - se[1]).abs() < 1e-12);
    }

    #[test]
    fn fit_contains_bounds() {
        let mut v = Viewport::default();
        let b = [-98.0, 31.0, -96.0, 33.5];
        v.fit_bounds(b, 20.0);
        let vb = v.bounds();
        assert!(vb[0] <= b[0] && vb[1] <= b[1] && vb[2] >= b[2] && vb[3] >= b[3], "{vb:?}");
    }
}
