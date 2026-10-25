//! KMZ (zip) reader with zip-bomb and path-traversal limits.

use crate::error::{FmError, Result};
use std::io::Read;

pub const MAX_ENTRIES: usize = 2_000;
pub const MAX_TOTAL_UNCOMPRESSED: u64 = 2 << 30; // 2 GiB
pub const MAX_RATIO: u64 = 200;

/// Return the bytes of the main KML document inside a KMZ.
/// Prefers `doc.kml` at the root, then the first `.kml` entry (shallowest path wins).
pub fn read_kmz(bytes: &[u8]) -> Result<Vec<u8>> {
    let cursor = std::io::Cursor::new(bytes);
    let mut zip = zip::ZipArchive::new(cursor)?;
    if zip.len() > MAX_ENTRIES {
        return Err(FmError::Rejected(format!("KMZ has {} entries (limit {MAX_ENTRIES})", zip.len())));
    }

    let mut total: u64 = 0;
    let mut candidates: Vec<(usize, String, u64, u64)> = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i)?;
        // Path traversal: zip's enclosed_name rejects `..` and absolute paths.
        let name = match entry.enclosed_name() {
            Some(p) => p.to_string_lossy().to_string(),
            None => return Err(FmError::Rejected(format!("unsafe zip entry path: {}", entry.name().map(|n| n.to_string()).unwrap_or_else(|_| "<undecodable>".into())))),
        };
        let size = entry.size();
        let comp = entry.compressed_size().max(1);
        total = total.saturating_add(size);
        if total > MAX_TOTAL_UNCOMPRESSED {
            return Err(FmError::Rejected("KMZ uncompressed size exceeds 2 GiB".into()));
        }
        if size > 1 << 20 && size / comp > MAX_RATIO {
            return Err(FmError::Rejected(format!("zip entry '{name}' compression ratio exceeds {MAX_RATIO}:1")));
        }
        if name.to_ascii_lowercase().ends_with(".kml") {
            candidates.push((i, name, size, comp));
        }
    }

    let pick = candidates
        .iter()
        .find(|c| c.1.eq_ignore_ascii_case("doc.kml"))
        .or_else(|| candidates.iter().min_by_key(|c| c.1.matches('/').count()))
        .ok_or_else(|| FmError::Rejected("KMZ contains no .kml document".into()))?;

    if pick.2 > super::MAX_KML_BYTES {
        return Err(FmError::Rejected("KML inside KMZ larger than 512 MiB".into()));
    }

    let mut entry = zip.by_index(pick.0)?;
    let mut out = Vec::with_capacity(pick.2 as usize);
    // Read with a hard cap even if the header lied about the size.
    let mut limited = (&mut entry).take(super::MAX_KML_BYTES + 1);
    limited.read_to_end(&mut out)?;
    if out.len() as u64 > super::MAX_KML_BYTES {
        return Err(FmError::Rejected("KML inside KMZ larger than declared size".into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            for (name, data) in entries {
                w.start_file(*name, SimpleFileOptions::default()).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn picks_doc_kml_first() {
        let z = make_zip(&[("files/other.kml", b"<kml>other</kml>"), ("doc.kml", b"<kml>doc</kml>")]);
        assert_eq!(read_kmz(&z).unwrap(), b"<kml>doc</kml>");
    }

    #[test]
    fn rejects_traversal() {
        let z = make_zip(&[("../evil.kml", b"<kml/>")]);
        assert!(matches!(read_kmz(&z), Err(FmError::Rejected(_))));
    }

    #[test]
    fn rejects_bomb_ratio() {
        let big = vec![0u8; 8 << 20];
        let z = make_zip(&[("doc.kml", &big)]);
        assert!(matches!(read_kmz(&z), Err(FmError::Rejected(_))));
    }

    #[test]
    fn no_kml_is_error() {
        let z = make_zip(&[("readme.txt", b"hi")]);
        assert!(matches!(read_kmz(&z), Err(FmError::Rejected(_))));
    }
}
