//! KML/KMZ import. Hostile-input hardening:
//! - DTDs and entity declarations are rejected (no XXE).
//! - NetworkLink and remote hrefs are reported and never fetched.
//! - KMZ archives are checked for entry count, total size, compression ratio and path traversal.
//! - ExtendedData is counted and discarded so it can never leak into an export.

pub mod kmz;
pub mod parser;

pub use kmz::read_kmz;
pub use parser::parse_kml;

use crate::error::{FmError, Result};
use crate::model::{Feature, ImportReport};
use std::path::Path;

/// Largest KML document we will parse, uncompressed.
pub const MAX_KML_BYTES: u64 = 1 << 29; // 512 MiB

pub struct Imported {
    pub features: Vec<Feature>,
    pub report: ImportReport,
}

/// Read a `.kml` or `.kmz` file from disk. Feature ids are assigned by the caller.
pub fn import_path(path: &Path) -> Result<Imported> {
    import_path_with(path, &|_| {})
}

/// `import_path` that reports how far through the file it is (0.0..=1.0).
pub fn import_path_with(path: &Path, on_progress: &dyn Fn(f64)) -> Result<Imported> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let bytes = std::fs::read(path)?;
    on_progress(0.05);
    import_bytes_with(&bytes, &ext, on_progress)
}

pub fn import_bytes(bytes: &[u8], ext: &str) -> Result<Imported> {
    import_bytes_with(bytes, ext, &|_| {})
}

/// Reading and unzipping count as the first 10%, parsing as the rest.
pub fn import_bytes_with(bytes: &[u8], ext: &str, on_progress: &dyn Fn(f64)) -> Result<Imported> {
    let kml = match ext {
        "kmz" => read_kmz(bytes)?,
        "kml" => {
            if bytes.len() as u64 > MAX_KML_BYTES {
                return Err(FmError::Rejected("KML larger than 512 MiB".into()));
            }
            bytes.to_vec()
        }
        // Sniff: a zip starts with PK.
        _ if bytes.starts_with(b"PK\x03\x04") => read_kmz(bytes)?,
        _ => bytes.to_vec(),
    };
    on_progress(0.1);
    let (features, report) = parser::parse_kml_with(&kml, &|f| on_progress(0.1 + 0.9 * f))?;
    Ok(Imported { features, report })
}
