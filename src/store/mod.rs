//! GeoPackage (.gpkg) project store. One file per deal; QGIS can open it as a fallback.

pub mod wkb;

use crate::error::{FmError, Result};
use crate::model::{Feature, Layer, Project, RouteClass, Style};
use rusqlite::{params, Connection};
use std::path::Path;

const SCHEMA: &str = r#"
PRAGMA application_id = 0x47504B47; -- 'GPKG'
PRAGMA user_version = 10300;
CREATE TABLE IF NOT EXISTS gpkg_spatial_ref_sys (
  srs_name TEXT NOT NULL, srs_id INTEGER NOT NULL PRIMARY KEY, organization TEXT NOT NULL,
  organization_coordsys_id INTEGER NOT NULL, definition TEXT NOT NULL, description TEXT);
INSERT OR IGNORE INTO gpkg_spatial_ref_sys VALUES
 ('WGS 84 geographic', 4326, 'EPSG', 4326, 'GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563,AUTHORITY["EPSG","7030"]],AUTHORITY["EPSG","6326"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AUTHORITY["EPSG","4326"]]', 'longitude/latitude'),
 ('Undefined cartesian SRS', -1, 'NONE', -1, 'undefined', 'undefined cartesian coordinate reference system'),
 ('Undefined geographic SRS', 0, 'NONE', 0, 'undefined', 'undefined geographic coordinate reference system');
CREATE TABLE IF NOT EXISTS gpkg_contents (
  table_name TEXT NOT NULL PRIMARY KEY, data_type TEXT NOT NULL, identifier TEXT UNIQUE, description TEXT DEFAULT '',
  last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER,
  CONSTRAINT fk_gc_r_srs_id FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys(srs_id));
CREATE TABLE IF NOT EXISTS gpkg_geometry_columns (
  table_name TEXT NOT NULL, column_name TEXT NOT NULL, geometry_type_name TEXT NOT NULL, srs_id INTEGER NOT NULL,
  z TINYINT NOT NULL, m TINYINT NOT NULL, CONSTRAINT pk_geom_cols PRIMARY KEY (table_name, column_name));
CREATE TABLE IF NOT EXISTS features (
  fid INTEGER PRIMARY KEY AUTOINCREMENT, geom GEOMETRY, layer_id INTEGER NOT NULL, name TEXT, folder TEXT,
  class TEXT, stroke TEXT, width REAL, fill TEXT, fill_opacity REAL, visible INTEGER NOT NULL DEFAULT 1);
INSERT OR IGNORE INTO gpkg_contents (table_name, data_type, identifier, srs_id) VALUES ('features','features','features',4326);
INSERT OR IGNORE INTO gpkg_geometry_columns VALUES ('features','geom','GEOMETRY',4326,0,0);
CREATE TABLE IF NOT EXISTS fibermap_layers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, source TEXT, visible INTEGER NOT NULL DEFAULT 1, ord INTEGER);
CREATE TABLE IF NOT EXISTS fibermap_meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS fibermap_audit (id INTEGER PRIMARY KEY AUTOINCREMENT, entry TEXT NOT NULL);
"#;

pub fn save(project: &Project, path: &Path) -> Result<()> {
    // Write to a temp file then rename so a crash never leaves a half-written project.
    let tmp = path.with_extension("gpkg.tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        let mut conn = Connection::open(&tmp)?;
        conn.execute_batch(SCHEMA)?;
        let tx = conn.transaction()?;
        tx.execute("INSERT OR REPLACE INTO fibermap_meta VALUES ('name', ?1)", params![project.name])?;
        tx.execute("INSERT OR REPLACE INTO fibermap_meta VALUES ('next_id', ?1)", params![project.next_id as i64])?;
        tx.execute("INSERT OR REPLACE INTO fibermap_meta VALUES ('format', '1')", [])?;
        for (ord, l) in project.layers.iter().enumerate() {
            tx.execute(
                "INSERT INTO fibermap_layers (id, name, source, visible, ord) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![l.id as i64, l.name, l.source, l.visible as i64, ord as i64],
            )?;
            let mut stmt = tx.prepare_cached(
                "INSERT INTO features (fid, geom, layer_id, name, folder, class, stroke, width, fill, fill_opacity, visible) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            )?;
            for f in &l.features {
                stmt.execute(params![
                    f.id as i64,
                    wkb::encode_gpkg(&f.geometry),
                    l.id as i64,
                    f.name,
                    f.folder,
                    f.class.as_str(),
                    f.style.stroke,
                    f.style.width as f64,
                    f.style.fill,
                    f.style.fill_opacity as f64,
                    f.visible as i64
                ])?;
            }
        }
        for e in &project.audit {
            tx.execute("INSERT INTO fibermap_audit (entry) VALUES (?1)", params![e])?;
        }
        // Update extent in gpkg_contents.
        let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for f in project.layers.iter().flat_map(|l| l.features.iter()) {
            for c in crate::model_iter::coords(&f.geometry) {
                minx = minx.min(c[0]);
                miny = miny.min(c[1]);
                maxx = maxx.max(c[0]);
                maxy = maxy.max(c[1]);
            }
        }
        if minx <= maxx {
            tx.execute("UPDATE gpkg_contents SET min_x=?1, min_y=?2, max_x=?3, max_y=?4 WHERE table_name='features'", params![minx, miny, maxx, maxy])?;
        }
        tx.commit()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load(path: &Path) -> Result<Project> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    // A .gpkg from outside is untrusted input: no schema-level code, strict page checks, no writes.
    conn.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON; PRAGMA query_only = ON;")?;
    let mut project = Project::default();
    let meta = |k: &str| -> Result<Option<String>> {
        let mut s = conn.prepare("SELECT value FROM fibermap_meta WHERE key=?1")?;
        let mut rows = s.query(params![k])?;
        Ok(rows.next()?.map(|r| r.get::<_, String>(0)).transpose()?)
    };
    if meta("format")?.is_none() {
        return Err(FmError::Rejected("not a FiberMap project (missing fibermap_meta)".into()));
    }
    project.name = meta("name")?.unwrap_or_default();
    project.next_id = meta("next_id")?.and_then(|v| v.parse().ok()).unwrap_or(0);

    let mut ls = conn.prepare("SELECT id, name, source, visible FROM fibermap_layers ORDER BY ord")?;
    let layers: Vec<Layer> = ls
        .query_map([], |r| {
            Ok(Layer { id: r.get::<_, i64>(0)? as u64, name: r.get(1)?, source: r.get::<_, Option<String>>(2)?.unwrap_or_default(), visible: r.get::<_, i64>(3)? != 0, features: vec![] })
        })?
        .collect::<std::result::Result<_, _>>()?;
    project.layers = layers;

    let mut fs = conn.prepare("SELECT fid, geom, layer_id, name, folder, class, stroke, width, fill, fill_opacity, visible FROM features ORDER BY fid LIMIT 2000000")?;
    let rows = fs.query_map([], |r| {
        let blob: Vec<u8> = r.get(1)?;
        Ok((
            r.get::<_, i64>(2)? as u64,
            Feature {
                id: r.get::<_, i64>(0)? as u64,
                name: r.get::<_, Option<String>>(3)?.unwrap_or_default().into(),
                folder: r.get::<_, Option<String>>(4)?.unwrap_or_default().into(),
                class: RouteClass::parse(&r.get::<_, Option<String>>(5)?.unwrap_or_default()),
                geometry: crate::model::Geometry::Point([0.0, 0.0]).into(),
                style: Style {
                    stroke: r.get::<_, Option<String>>(6)?.unwrap_or_else(|| Style::default().stroke),
                    width: r.get::<_, Option<f64>>(7)?.unwrap_or(2.0) as f32,
                    fill: r.get::<_, Option<String>>(8)?.unwrap_or_else(|| Style::default().fill),
                    fill_opacity: r.get::<_, Option<f64>>(9)?.unwrap_or(0.25) as f32,
                }
                .into(),
                visible: r.get::<_, i64>(10)? != 0,
            },
            blob,
        ))
    })?;
    for row in rows {
        let (layer_id, mut f, blob) = row?;
        f.geometry = wkb::decode_gpkg(&blob)?.into();
        if let Some(l) = project.layer_mut(layer_id) {
            l.features.push(f);
        }
    }
    let mut au = conn.prepare("SELECT entry FROM fibermap_audit ORDER BY id")?;
    project.audit = au.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
    let max_id = project.layers.iter().flat_map(|l| std::iter::once(l.id).chain(l.features.iter().map(|f| f.id))).max().unwrap_or(0);
    project.next_id = project.next_id.max(max_id);
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Geometry;

    #[test]
    fn roundtrip() {
        let mut p = Project { name: "Deal".into(), ..Default::default() };
        let lid = p.alloc_id();
        let fid = p.alloc_id();
        p.layers.push(Layer {
            id: lid,
            name: "Provider".into(),
            source: "x.kmz".into(),
            visible: true,
            features: vec![Feature { id: fid, name: "R".into(), folder: "a/b".into(), class: RouteClass::Metro, geometry: Geometry::Line(vec![[0.0, 0.0], [1.5, 2.5]]).into(), style: Style::default().into(), visible: true }],
        });
        p.log("created");
        let dir = std::env::temp_dir().join(format!("fm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.gpkg");
        save(&p, &path).unwrap();
        let q = load(&path).unwrap();
        assert_eq!(q.name, "Deal");
        assert_eq!(q.layers.len(), 1);
        assert_eq!(q.layers[0].features[0], p.layers[0].features[0]);
        assert_eq!(q.audit.len(), 1);
        assert_eq!(q.next_id, 2);
        std::fs::remove_dir_all(dir).ok();
    }
}
