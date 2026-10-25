//! Hostile-input tests: random and adversarial bytes must never panic, only return errors.
use fibermap_lib::kml;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]
    #[test]
    fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = kml::parse_kml(&bytes);
        let _ = kml::read_kmz(&bytes);
        let _ = kml::import_bytes(&bytes, "kmz");
        let _ = fibermap_lib::store::wkb::decode_gpkg(&bytes);
    }

    #[test]
    fn xml_fragments_never_panic(s in "(<[a-zA-Z:]{1,12}( [a-z]+=\"[^\"]{0,8}\")?>|</[a-zA-Z:]{1,12}>|[-0-9., ]{1,30}|&[a-z#0-9]{1,6};|<!DOCTYPE x [<!ENTITY a \"b\">]>){1,60}") {
        let _ = kml::parse_kml(s.as_bytes());
    }
}

#[test]
fn deep_nesting_is_rejected_not_overflowed() {
    let mut s = String::from("<kml>");
    for _ in 0..10_000 { s.push_str("<Folder>"); }
    assert!(matches!(kml::parse_kml(s.as_bytes()), Err(fibermap_lib::error::FmError::Rejected(_))));
}

#[test]
fn billion_laughs_is_rejected() {
    let s = r#"<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;">]><kml><Placemark><name>&lol2;</name></Placemark></kml>"#;
    assert!(matches!(kml::parse_kml(s.as_bytes()), Err(fibermap_lib::error::FmError::Rejected(_))));
}

#[test]
fn undeclared_entity_is_an_error_not_a_panic() {
    let s = r#"<kml><Placemark><name>&evil;</name><Point><coordinates>1,2</coordinates></Point></Placemark></kml>"#;
    assert!(kml::parse_kml(s.as_bytes()).is_err());
}

#[test]
fn zip_with_nested_kmz_and_huge_entry_count_is_rejected() {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for i in 0..2_100 {
            w.start_file(format!("f{i}.txt"), zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap();
    }
    assert!(matches!(kml::read_kmz(&buf.into_inner()), Err(fibermap_lib::error::FmError::Rejected(_))));
}
