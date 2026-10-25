//! GeoPackageBinary header + little-endian WKB for Point, LineString, Polygon.

use crate::error::{FmError, Result};
use crate::model::{Coord, Geometry};

fn put_f64(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub fn encode_wkb(g: &Geometry) -> Vec<u8> {
    let mut out = vec![1u8]; // little endian
    match g {
        Geometry::Point(c) => {
            put_u32(&mut out, 1);
            put_f64(&mut out, c[0]);
            put_f64(&mut out, c[1]);
        }
        Geometry::Line(c) => {
            put_u32(&mut out, 2);
            put_u32(&mut out, c.len() as u32);
            for p in c {
                put_f64(&mut out, p[0]);
                put_f64(&mut out, p[1]);
            }
        }
        Geometry::Polygon(rings) => {
            put_u32(&mut out, 3);
            put_u32(&mut out, rings.len() as u32);
            for r in rings {
                put_u32(&mut out, r.len() as u32);
                for p in r {
                    put_f64(&mut out, p[0]);
                    put_f64(&mut out, p[1]);
                }
            }
        }
    }
    out
}

pub fn encode_gpkg(g: &Geometry) -> Vec<u8> {
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for c in crate::model_iter::coords(g) {
        minx = minx.min(c[0]);
        miny = miny.min(c[1]);
        maxx = maxx.max(c[0]);
        maxy = maxy.max(c[1]);
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"GP");
    out.push(0); // version
    out.push(0b0000_0011); // little endian, envelope = xy
    out.extend_from_slice(&4326i32.to_le_bytes());
    for v in [minx, maxx, miny, maxy] {
        put_f64(&mut out, v);
    }
    out.extend(encode_wkb(g));
    out
}

struct Rd<'a> {
    b: &'a [u8],
    i: usize,
    le: bool,
}
impl<'a> Rd<'a> {
    fn u8(&mut self) -> Result<u8> {
        let v = *self.b.get(self.i).ok_or_else(|| FmError::Rejected("truncated geometry".into()))?;
        self.i += 1;
        Ok(v)
    }
    fn u32(&mut self) -> Result<u32> {
        let s = self.b.get(self.i..self.i + 4).ok_or_else(|| FmError::Rejected("truncated geometry".into()))?;
        self.i += 4;
        let a: [u8; 4] = s.try_into().unwrap();
        Ok(if self.le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    }
    fn f64(&mut self) -> Result<f64> {
        let s = self.b.get(self.i..self.i + 8).ok_or_else(|| FmError::Rejected("truncated geometry".into()))?;
        self.i += 8;
        let a: [u8; 8] = s.try_into().unwrap();
        Ok(if self.le { f64::from_le_bytes(a) } else { f64::from_be_bytes(a) })
    }
    fn coord(&mut self, dims: usize) -> Result<Coord> {
        let x = self.f64()?;
        let y = self.f64()?;
        for _ in 2..dims {
            self.f64()?;
        }
        // NaN or out-of-range values would poison bounds, the spatial index and every metric.
        if !(x.is_finite() && y.is_finite() && (-180.0..=180.0).contains(&x) && (-90.0..=90.0).contains(&y)) {
            return Err(FmError::Rejected("coordinate is not a valid longitude/latitude".into()));
        }
        Ok([x, y])
    }
}

pub fn decode_wkb(b: &[u8]) -> Result<Geometry> {
    let mut r = Rd { b, i: 0, le: true };
    r.le = r.u8()? == 1;
    let t = r.u32()?;
    let (base, dims) = match t {
        1..=7 => (t, 2),
        1001..=1007 | 2001..=2007 => (t % 1000, 3),
        3001..=3007 => (t % 1000, 4),
        _ if t & 0x8000_0000 != 0 => (t & 0xff, 3), // EWKB Z flag
        _ => return Err(FmError::Rejected(format!("unsupported WKB type {t}"))),
    };
    let max = 50_000_000u32;
    match base {
        1 => Ok(Geometry::Point(r.coord(dims)?)),
        2 => {
            let n = r.u32()?;
            if n > max {
                return Err(FmError::Rejected("geometry too large".into()));
            }
            let mut c = Vec::with_capacity(n as usize);
            for _ in 0..n {
                c.push(r.coord(dims)?);
            }
            Ok(Geometry::Line(c))
        }
        3 => {
            let nr = r.u32()?;
            if nr > 100_000 {
                return Err(FmError::Rejected("geometry too large".into()));
            }
            let mut rings = Vec::with_capacity(nr as usize);
            for _ in 0..nr {
                let n = r.u32()?;
                if n > max {
                    return Err(FmError::Rejected("geometry too large".into()));
                }
                let mut c = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    c.push(r.coord(dims)?);
                }
                rings.push(c);
            }
            Ok(Geometry::Polygon(rings))
        }
        _ => Err(FmError::Rejected(format!("unsupported WKB geometry type {base}"))),
    }
}

pub fn decode_gpkg(b: &[u8]) -> Result<Geometry> {
    if b.len() < 8 || &b[0..2] != b"GP" {
        return Err(FmError::Rejected("not a GeoPackage geometry".into()));
    }
    let flags = b[3];
    let env = (flags >> 1) & 0x7;
    let env_len = match env {
        0 => 0,
        1 => 32,
        2 | 3 => 48,
        4 => 64,
        _ => return Err(FmError::Rejected("bad envelope flag".into())),
    };
    let start = 8 + env_len;
    decode_wkb(b.get(start..).ok_or_else(|| FmError::Rejected("truncated geometry".into()))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_coordinates() {
        for g in [Geometry::Point([f64::NAN, 1.0]), Geometry::Line(vec![[0.0, 0.0], [f64::INFINITY, 1.0]]), Geometry::Point([200.0, 0.0]), Geometry::Point([0.0, -95.0])] {
            assert!(matches!(decode_gpkg(&encode_gpkg(&g)), Err(FmError::Rejected(_))), "{g:?}");
        }
    }

    #[test]
    fn roundtrip_all() {
        for g in [
            Geometry::Point([1.0, 2.0]),
            Geometry::Line(vec![[0.0, 0.0], [1.0, 1.0], [2.0, 0.5]]),
            Geometry::Polygon(vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]], vec![[0.2, 0.2], [0.4, 0.2], [0.4, 0.4], [0.2, 0.2]]]),
        ] {
            assert_eq!(decode_gpkg(&encode_gpkg(&g)).unwrap(), g);
        }
    }
}
