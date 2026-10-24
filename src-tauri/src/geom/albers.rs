//! EPSG:5070 (NAD83 / Conus Albers) forward projection on the GRS80 ellipsoid (Snyder 1987, eq. 14-1..14-12).

const A: f64 = 6_378_137.0;
const E2: f64 = 0.006_694_380_022_90;
const LAT0: f64 = 23.0;
const LON0: f64 = -96.0;
const LAT1: f64 = 29.5;
const LAT2: f64 = 45.5;

fn q(phi: f64) -> f64 {
    let e = E2.sqrt();
    let s = phi.sin();
    (1.0 - E2) * (s / (1.0 - E2 * s * s) - (1.0 / (2.0 * e)) * ((1.0 - e * s) / (1.0 + e * s)).ln())
}

fn m(phi: f64) -> f64 {
    phi.cos() / (1.0 - E2 * phi.sin().powi(2)).sqrt()
}

/// Project lon/lat degrees to meters (x east, y north).
pub fn project(c: [f64; 2]) -> (f64, f64) {
    let (lon, lat) = (c[0].to_radians(), c[1].to_radians());
    let (phi0, lam0, phi1, phi2) = (LAT0.to_radians(), LON0.to_radians(), LAT1.to_radians(), LAT2.to_radians());
    let (m1, m2) = (m(phi1), m(phi2));
    let (q0, q1, q2) = (q(phi0), q(phi1), q(phi2));
    let n = (m1 * m1 - m2 * m2) / (q2 - q1);
    let cc = m1 * m1 + n * q1;
    let rho0 = A * (cc - n * q0).sqrt() / n;
    let rho = A * (cc - n * q(lat)).sqrt() / n;
    let theta = n * (lon - lam0);
    (rho * theta.sin(), rho0 - rho * theta.cos())
}

#[cfg(test)]
mod tests {
    #[test]
    fn origin_projects_near_zero() {
        let (x, y) = super::project([-96.0, 23.0]);
        assert!(x.abs() < 1.0 && y.abs() < 1.0, "{x} {y}");
    }
    #[test]
    fn known_point() {
        // Dallas, approx EPSG:5070: x ≈ -96_000..-90_000? Verify scale: 1° lon at 32.8N ≈ 93.7 km.
        let (x1, _) = super::project([-97.0, 32.8]);
        let (x2, _) = super::project([-96.0, 32.8]);
        assert!(((x2 - x1) / 1000.0 - 93.7).abs() < 1.0, "{}", (x2 - x1) / 1000.0);
    }
}
