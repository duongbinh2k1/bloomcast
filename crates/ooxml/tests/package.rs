mod common;

use bloomcast_ooxml::{Limits, Package, PackageError, TargetMode};
use common::{build_zip, build_zip_with, minimal_docx, minimal_docx_entries, unzip};
use zip::CompressionMethod;

fn read(bytes: &[u8]) -> Result<Package, PackageError> {
    Package::read(bytes, &Limits::default())
}

// ---------- reading & lookup ----------

#[test]
fn reads_parts_in_archive_order() {
    let package = read(&minimal_docx()).unwrap();
    let names: Vec<&str> = package.part_names().collect();
    assert_eq!(
        names,
        [
            "[Content_Types].xml",
            "_rels/.rels",
            "word/document.xml",
            "word/_rels/document.xml.rels",
            "word/footer1.xml",
            "word/media/image1.png",
        ]
    );
}

#[test]
fn part_lookup_ignores_case_and_leading_slash() {
    let package = read(&minimal_docx()).unwrap();
    let expected = common::DOCUMENT.as_bytes();
    assert_eq!(package.part("word/document.xml"), Some(expected));
    assert_eq!(package.part("/Word/Document.XML"), Some(expected));
    assert_eq!(package.part("word/missing.xml"), None);
}

#[test]
fn finds_main_document_through_root_relationships() {
    let package = read(&minimal_docx()).unwrap();
    assert_eq!(package.main_document().unwrap(), "word/document.xml");
}

#[test]
fn resolves_relationship_targets_relative_to_source_part() {
    let package = read(&minimal_docx()).unwrap();
    let rels = package.relationships_of("word/document.xml").unwrap();

    assert_eq!(rels.len(), 3);
    assert_eq!(rels[0].id, "rId1");
    assert!(rels[0].rel_type.ends_with("/image"));
    assert_eq!(rels[0].target, "word/media/image1.png");
    assert_eq!(rels[0].mode, TargetMode::Internal);

    assert_eq!(rels[1].target, "https://example.com/");
    assert_eq!(rels[1].mode, TargetMode::External);

    assert_eq!(rels[2].target, "word/footer1.xml");
}

#[test]
fn part_without_relationships_has_none() {
    let package = read(&minimal_docx()).unwrap();
    assert!(
        package
            .relationships_of("word/footer1.xml")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn content_types_use_overrides_then_case_insensitive_defaults() {
    let package = read(&minimal_docx()).unwrap();
    let types = package.content_types().unwrap();
    assert_eq!(
        types.of("word/document.xml"),
        Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")
    );
    assert_eq!(types.of("word/media/image1.png"), Some("image/png"));
    assert_eq!(types.of("word/footer1.xml"), Some("application/xml"));
    assert_eq!(types.of("word/media/photo.jpeg"), None);
}

// ---------- writing ----------

#[test]
fn round_trip_keeps_every_part_byte_identical_and_in_order() {
    let package = read(&minimal_docx()).unwrap();
    let written = package.write().unwrap();
    assert_eq!(unzip(&written), minimal_docx_entries());
}

#[test]
fn round_trip_keeps_stored_entries_stored() {
    let original = build_zip_with(&minimal_docx_entries(), CompressionMethod::Stored);
    let written = read(&original).unwrap().write().unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&written)).unwrap();
    for i in 0..archive.len() {
        assert_eq!(
            archive.by_index(i).unwrap().compression(),
            CompressionMethod::Stored
        );
    }
}

#[test]
fn writes_content_types_first_even_if_it_was_not() {
    let mut entries = minimal_docx_entries();
    entries.rotate_left(1); // move [Content_Types].xml to the end
    let written = read(&build_zip(&entries)).unwrap().write().unwrap();
    assert_eq!(unzip(&written)[0].0, "[Content_Types].xml");
}

#[test]
fn writing_is_deterministic() {
    let mut package = read(&minimal_docx()).unwrap();
    package
        .set_part("word/document.xml", b"<changed/>".to_vec())
        .unwrap();
    package
        .set_part("word/media/image2.png", vec![1, 2, 3])
        .unwrap();
    let first = package.write().unwrap();
    let second = package.write().unwrap();
    assert_eq!(first, second);

    let again = read(&first).unwrap().write().unwrap();
    assert_eq!(first, again);
}

#[test]
fn set_part_replaces_in_place_and_appends_new_parts() {
    let mut package = read(&minimal_docx()).unwrap();
    package
        .set_part("/word/document.xml", b"<new/>".to_vec())
        .unwrap();
    package.set_part("word/media/image2.png", vec![9]).unwrap();

    let parts = unzip(&package.write().unwrap());
    assert_eq!(
        parts[2],
        ("word/document.xml".to_string(), b"<new/>".to_vec())
    );
    assert_eq!(
        parts.last().unwrap(),
        &("word/media/image2.png".to_string(), vec![9])
    );
    assert_eq!(parts.len(), 7);
}

#[test]
fn set_part_rejects_unsafe_names() {
    let mut package = read(&minimal_docx()).unwrap();
    let err = package.set_part("../evil.xml", vec![]).unwrap_err();
    assert!(matches!(err, PackageError::UnsafePath(_)));
}

#[test]
fn remove_part_drops_it_from_the_output() {
    let mut package = read(&minimal_docx()).unwrap();
    assert!(package.remove_part("word/footer1.xml"));
    assert!(!package.remove_part("word/footer1.xml"));
    let names: Vec<String> = unzip(&package.write().unwrap())
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert!(!names.contains(&"word/footer1.xml".to_string()));
}

// ---------- rejecting unsupported or unsafe input ----------

#[test]
fn rejects_legacy_ole2_files_with_e006() {
    let mut doc = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    doc.extend_from_slice(&[0; 512]);
    let err = read(&doc).unwrap_err();
    assert!(matches!(err, PackageError::LegacyOrEncrypted));
    assert_eq!(err.code(), "E006");
}

#[test]
fn rejects_password_protected_entries_with_e006() {
    // Set the "encrypted" flag (bit 0) on every local and central directory header.
    let mut bytes = minimal_docx();
    for (signature, flag_offset) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        let starts: Vec<usize> = bytes
            .windows(4)
            .enumerate()
            .filter(|(_, w)| w == signature)
            .map(|(i, _)| i)
            .collect();
        for start in starts {
            bytes[start + flag_offset] |= 1;
        }
    }
    let err = read(&bytes).unwrap_err();
    assert!(matches!(err, PackageError::LegacyOrEncrypted), "{err:?}");
}

#[test]
fn rejects_non_zip_input_with_e006() {
    let err = read(b"just some text, not a document").unwrap_err();
    assert!(matches!(err, PackageError::NotAPackage));
    assert_eq!(err.code(), "E006");
}

#[test]
fn rejects_package_larger_than_limit() {
    let limits = Limits {
        max_package_bytes: 100,
        ..Limits::default()
    };
    let err = Package::read(&minimal_docx(), &limits).unwrap_err();
    assert!(matches!(err, PackageError::LimitExceeded { .. }));
    assert_eq!(err.code(), "E007");
}

#[test]
fn rejects_too_many_entries() {
    let limits = Limits {
        max_entries: 3,
        ..Limits::default()
    };
    let err = Package::read(&minimal_docx(), &limits).unwrap_err();
    assert!(matches!(err, PackageError::LimitExceeded { .. }));
}

#[test]
fn rejects_total_uncompressed_size_over_limit() {
    let limits = Limits {
        max_total_uncompressed_bytes: 200,
        ..Limits::default()
    };
    let err = Package::read(&minimal_docx(), &limits).unwrap_err();
    assert!(matches!(err, PackageError::LimitExceeded { .. }));
}

#[test]
fn rejects_zip_bomb_by_compression_ratio() {
    let mut entries = minimal_docx_entries();
    entries.push(("word/bomb.bin".into(), vec![0u8; 4 * 1024 * 1024]));
    let err = read(&build_zip(&entries)).unwrap_err();
    assert!(matches!(err, PackageError::LimitExceeded { .. }), "{err:?}");
}

#[test]
fn rejects_unsafe_entry_paths() {
    for bad in [
        "../evil.xml",
        "word/../../evil.xml",
        "/etc/passwd",
        "word\\document.xml",
        "C:/x.xml",
    ] {
        let mut entries = minimal_docx_entries();
        entries.push((bad.into(), b"x".to_vec()));
        let err = read(&build_zip(&entries)).unwrap_err();
        assert!(matches!(err, PackageError::UnsafePath(_)), "{bad}: {err:?}");
        assert_eq!(err.code(), "E008");
    }
}

#[test]
fn rejects_duplicate_part_names_ignoring_case() {
    let mut entries = minimal_docx_entries();
    entries.push(("WORD/Document.xml".into(), b"<x/>".to_vec()));
    let err = read(&build_zip(&entries)).unwrap_err();
    assert!(matches!(err, PackageError::DuplicatePart(_)), "{err:?}");
}

#[test]
fn rejects_xml_parts_with_a_doctype() {
    let mut entries = minimal_docx_entries();
    entries[2].1 =
        br#"<?xml version="1.0"?><!DOCTYPE lol [<!ENTITY a "aaaa">]><w:document/>"#.to_vec();
    let err = read(&build_zip(&entries)).unwrap_err();
    assert!(
        matches!(err, PackageError::DoctypeNotAllowed(ref part) if part == "word/document.xml"),
        "{err:?}"
    );
    assert_eq!(err.code(), "E008");
}

#[test]
fn rejects_package_without_content_types() {
    let entries: Vec<_> = minimal_docx_entries().into_iter().skip(1).collect();
    let err = read(&build_zip(&entries)).unwrap_err();
    assert!(
        matches!(err, PackageError::MissingPart(ref p) if p == "[Content_Types].xml"),
        "{err:?}"
    );
}

#[test]
fn main_document_errors_when_root_relationship_is_missing() {
    let entries: Vec<_> = minimal_docx_entries()
        .into_iter()
        .filter(|(name, _)| name != "_rels/.rels")
        .collect();
    let package = read(&build_zip(&entries)).unwrap();
    assert!(matches!(
        package.main_document(),
        Err(PackageError::MissingPart(_))
    ));
}

#[test]
fn directory_entries_are_ignored() {
    let mut entries = minimal_docx_entries();
    entries.push(("word/media/".into(), Vec::new()));
    let package = read(&build_zip(&entries)).unwrap();
    assert!(package.part_names().all(|n| !n.ends_with('/')));
}

#[test]
fn delete_part_removes_its_override_relationships_and_own_rels() {
    let mut entries = common::minimal_docx_entries();
    entries[0].1 = common::CONTENT_TYPES
        .replace(
            "</Types>",
            r#"<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#,
        )
        .into_bytes();
    entries.push((
        "word/_rels/footer1.xml.rels".into(),
        br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#
            .to_vec(),
    ));
    let mut package = read(&common::build_zip(&entries)).unwrap();
    let image_rels_before = package.relationships_of("word/document.xml").unwrap().len();

    assert!(package.delete_part("word/footer1.xml").unwrap());

    assert!(package.part("word/footer1.xml").is_none());
    assert!(package.part("word/_rels/footer1.xml.rels").is_none());
    let rels = package.relationships_of("word/document.xml").unwrap();
    assert_eq!(rels.len(), image_rels_before - 1);
    assert!(rels.iter().all(|r| r.target != "word/footer1.xml"));
    let types = package.content_types().unwrap();
    assert_eq!(
        types.of("word/footer1.xml"),
        Some("application/xml"),
        "override gone, default left"
    );
    assert_eq!(
        types.of("word/document.xml"),
        Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")
    );
    let written = read(&package.write().unwrap()).unwrap();
    assert!(written.part("word/footer1.xml").is_none());
    assert!(
        !package.delete_part("word/footer1.xml").unwrap(),
        "already gone"
    );
}

#[test]
fn delete_part_leaves_untouched_parts_byte_identical() {
    let entries = common::minimal_docx_entries();
    let mut package = read(&common::build_zip(&entries)).unwrap();
    package.delete_part("word/media/image1.png").unwrap();
    assert_eq!(
        package.part("word/document.xml"),
        Some(common::DOCUMENT.as_bytes())
    );
    assert_eq!(
        package.part("[Content_Types].xml"),
        Some(common::CONTENT_TYPES.as_bytes())
    );
    assert_eq!(
        package.part("_rels/.rels"),
        Some(common::ROOT_RELS.as_bytes())
    );
    let rels = String::from_utf8(
        package
            .part("word/_rels/document.xml.rels")
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(
        !rels.contains("image1.png")
            && rels.contains(r#"Id="rId2""#)
            && rels.contains(r#"Id="rId3""#)
    );
}

#[test]
fn add_relationship_appends_and_rejects_duplicate_ids() {
    let mut package = read(&common::build_zip(&common::minimal_docx_entries())).unwrap();
    package
        .add_relationship(
            "word/document.xml",
            "rIdNew",
            "http://example.com/image",
            "media/new.png",
        )
        .unwrap();
    let rels = package.relationships_of("word/document.xml").unwrap();
    let new = rels.iter().find(|r| r.id == "rIdNew").unwrap();
    assert_eq!(new.target, "word/media/new.png");
    assert_eq!(rels.len(), 4);
    assert!(
        package
            .add_relationship("word/document.xml", "rId1", "t", "x.png")
            .is_err()
    );
}

#[test]
fn add_relationship_creates_a_missing_rels_part() {
    let mut package = read(&common::build_zip(&common::minimal_docx_entries())).unwrap();
    package
        .add_relationship(
            "word/footer1.xml",
            "rId1",
            "http://example.com/image",
            "media/f.png",
        )
        .unwrap();
    let rels = package.relationships_of("word/footer1.xml").unwrap();
    assert_eq!(rels[0].target, "word/media/f.png");
    assert!(package.part("word/_rels/footer1.xml.rels").is_some());
}

#[test]
fn add_external_relationship_keeps_the_url_and_marks_it_external() {
    let mut package = read(&common::build_zip(&common::minimal_docx_entries())).unwrap();
    package
        .add_external_relationship(
            "word/document.xml",
            "rIdLink",
            "http://example.com/hyperlink",
            "https://example.com/a?b=1&c=2",
        )
        .unwrap();
    let rels = package.relationships_of("word/document.xml").unwrap();
    let link = rels.iter().find(|r| r.id == "rIdLink").unwrap();
    assert_eq!(link.mode, TargetMode::External);
    assert_eq!(link.target, "https://example.com/a?b=1&c=2");
}

#[test]
fn ensure_default_content_type_adds_once() {
    let mut package = read(&common::build_zip(&common::minimal_docx_entries())).unwrap();
    package
        .ensure_default_content_type("png", "image/png")
        .unwrap();
    assert_eq!(
        package.part("[Content_Types].xml"),
        Some(common::CONTENT_TYPES.as_bytes()),
        "PNG already there (any case)"
    );
    package
        .ensure_default_content_type("jpeg", "image/jpeg")
        .unwrap();
    package
        .ensure_default_content_type("jpeg", "image/jpeg")
        .unwrap();
    let types = String::from_utf8(package.part("[Content_Types].xml").unwrap().to_vec()).unwrap();
    assert_eq!(types.matches(r#"Extension="jpeg""#).count(), 1);
    assert_eq!(
        package.content_types().unwrap().of("word/media/a.jpeg"),
        Some("image/jpeg")
    );
}

#[test]
fn ensure_override_content_type_adds_once() {
    let mut package = read(&common::build_zip(&common::minimal_docx_entries())).unwrap();
    let kind = "application/vnd.example.slide+xml";
    package
        .ensure_override_content_type("/word/extra.xml", kind)
        .unwrap();
    package
        .ensure_override_content_type("word/extra.xml", kind)
        .unwrap();
    let types = String::from_utf8(package.part("[Content_Types].xml").unwrap().to_vec()).unwrap();
    assert_eq!(types.matches(r#"PartName="/word/extra.xml""#).count(), 1);
    assert_eq!(
        package.content_types().unwrap().of("word/extra.xml"),
        Some(kind)
    );
    assert!(
        package
            .ensure_override_content_type("../x.xml", kind)
            .is_err()
    );
}
