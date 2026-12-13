//! Reading and writing the zip container.

use std::collections::HashSet;
use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use crate::content_types::CONTENT_TYPES_PART;
use crate::{
    ContentTypes, Limits, PackageError, Relationship, TargetMode, part_name, relationships, xml,
};

const OLE2_MAGIC: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const OFFICE_DOCUMENT_REL: &str = "/officeDocument";

/// Where an entry's bytes come from when writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// Unchanged entry at this index of the source zip: raw-copied on write.
    Source(usize),
    /// New or replaced content: compressed on write.
    Modified,
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    data: Vec<u8>,
    compression: CompressionMethod,
    origin: Origin,
}

/// An OOXML package held in memory.
///
/// Parts keep the order of the source zip. Unchanged parts are written back by raw
/// copy, so their bytes (compressed data included) stay identical.
#[derive(Debug, Clone)]
pub struct Package {
    source: Vec<u8>,
    entries: Vec<Entry>,
}

impl Package {
    /// Reads a package, enforcing `limits` and rejecting unsafe content.
    pub fn read(bytes: &[u8], limits: &Limits) -> Result<Self, PackageError> {
        check_limit(
            "max_package_bytes",
            bytes.len() as u64,
            limits.max_package_bytes,
        )?;
        if bytes.starts_with(OLE2_MAGIC) {
            return Err(PackageError::LegacyOrEncrypted);
        }
        if !bytes.starts_with(ZIP_MAGIC) {
            return Err(PackageError::NotAPackage);
        }
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| PackageError::Corrupt(e.to_string()))?;
        check_limit(
            "max_entries",
            archive.len() as u64,
            limits.max_entries as u64,
        )?;

        let mut entries = Vec::with_capacity(archive.len());
        let mut seen = HashSet::new();
        let mut total: u64 = 0;
        for index in 0..archive.len() {
            if let Some(entry) = read_entry(&mut archive, index, limits, &mut total)? {
                if !seen.insert(part_name::key(&entry.name)) {
                    return Err(PackageError::DuplicatePart(entry.name));
                }
                entries.push(entry);
            }
        }
        let package = Self {
            source: bytes.to_vec(),
            entries,
        };
        if package.part(CONTENT_TYPES_PART).is_none() {
            return Err(PackageError::MissingPart(CONTENT_TYPES_PART.to_string()));
        }
        Ok(package)
    }

    /// Part names in package order.
    pub fn part_names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.name.as_str())
    }

    /// Bytes of a part. The name is case-insensitive; a leading `/` is ignored.
    pub fn part(&self, name: &str) -> Option<&[u8]> {
        self.position(name).map(|i| self.entries[i].data.as_slice())
    }

    /// Replaces a part's content, or appends a new part at the end.
    /// The name is validated like any part name read from a zip.
    pub fn set_part(&mut self, name: &str, data: Vec<u8>) -> Result<(), PackageError> {
        let name = name.trim_start_matches('/');
        part_name::validate(name)?;
        match self.position(name) {
            Some(i) => {
                let entry = &mut self.entries[i];
                entry.data = data;
                entry.origin = Origin::Modified;
            }
            None => self.entries.push(Entry {
                name: name.to_string(),
                data,
                compression: CompressionMethod::Deflated,
                origin: Origin::Modified,
            }),
        }
        Ok(())
    }

    /// Removes a part. Returns whether it existed.
    pub fn remove_part(&mut self, name: &str) -> bool {
        match self.position(name) {
            Some(i) => {
                self.entries.remove(i);
                true
            }
            None => false,
        }
    }

    /// Removes a part together with everything that points to it: its
    /// `Override` in `[Content_Types].xml`, every relationship targeting it, and
    /// its own relationships part. Other parts stay byte-identical. Returns
    /// whether the part existed.
    pub fn delete_part(&mut self, name: &str) -> Result<bool, PackageError> {
        let name = name.trim_start_matches('/');
        let Some(index) = self.position(name) else {
            return Ok(false);
        };
        let name = self.entries[index].name.clone();
        let key = part_name::key(&name);
        self.entries.remove(index);
        self.remove_part(&relationships::rels_part_for(&name));

        let types = self.part(CONTENT_TYPES_PART).map(<[u8]>::to_vec);
        if let Some(types) = types {
            let edited = xml::remove_elements(CONTENT_TYPES_PART, &types, |e| {
                e.name == "Override" && e.attr("PartName").is_some_and(|p| part_name::key(p) == key)
            })?;
            if let Some(edited) = edited {
                self.set_part(CONTENT_TYPES_PART, edited)?;
            }
        }

        let rels_parts: Vec<String> = self
            .entries
            .iter()
            .map(|e| e.name.clone())
            .filter(|n| relationships::source_of(n).is_some())
            .collect();
        for rels_part in rels_parts {
            let source = relationships::source_of(&rels_part).unwrap_or_default();
            let data = self
                .part(&rels_part)
                .map(<[u8]>::to_vec)
                .unwrap_or_default();
            let targeting: Vec<String> = relationships::parse(&source, &rels_part, &data)?
                .into_iter()
                .filter(|r| r.mode == TargetMode::Internal && part_name::key(&r.target) == key)
                .map(|r| r.id)
                .collect();
            if targeting.is_empty() {
                continue;
            }
            let edited = xml::remove_elements(&rels_part, &data, |e| {
                e.name == "Relationship"
                    && e.attr("Id")
                        .is_some_and(|id| targeting.iter().any(|t| t == id))
            })?;
            if let Some(edited) = edited {
                self.set_part(&rels_part, edited)?;
            }
        }
        Ok(true)
    }

    /// Adds relationship `id` from `source_part` to `target` (relative to the
    /// source part's folder, as written in `.rels` files), creating the
    /// relationships part if needed. Fails if `id` is already used.
    pub fn add_relationship(
        &mut self,
        source_part: &str,
        id: &str,
        rel_type: &str,
        target: &str,
    ) -> Result<(), PackageError> {
        self.insert_relationship(source_part, id, rel_type, target, TargetMode::Internal)
    }

    /// Like [`Package::add_relationship`], for a target outside the package
    /// (`TargetMode="External"`, e.g. a hyperlink's URL), written as given.
    pub fn add_external_relationship(
        &mut self,
        source_part: &str,
        id: &str,
        rel_type: &str,
        target: &str,
    ) -> Result<(), PackageError> {
        self.insert_relationship(source_part, id, rel_type, target, TargetMode::External)
    }

    fn insert_relationship(
        &mut self,
        source_part: &str,
        id: &str,
        rel_type: &str,
        target: &str,
        mode: TargetMode,
    ) -> Result<(), PackageError> {
        let source = source_part.trim_start_matches('/');
        let rels_part = relationships::rels_part_for(source);
        if self.relationships_of(source)?.iter().any(|r| r.id == id) {
            return Err(PackageError::InvalidXml {
                part: rels_part,
                message: format!("relationship id {id:?} is already used"),
            });
        }
        let element = format!(
            r#"<Relationship Id="{}" Type="{}" Target="{}"{}/>"#,
            xml::escape_attribute(id),
            xml::escape_attribute(rel_type),
            xml::escape_attribute(target),
            match mode {
                TargetMode::Internal => "",
                TargetMode::External => r#" TargetMode="External""#,
            }
        );
        let data = match self.part(&rels_part) {
            Some(existing) => xml::append_to_root(&rels_part, existing, &element)?,
            None => format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{element}</Relationships>"#
            )
            .into_bytes(),
        };
        self.set_part(&rels_part, data)
    }

    /// Declares `content_type` for files with extension `extension` unless a
    /// `Default` for it exists already (case-insensitive).
    pub fn ensure_default_content_type(
        &mut self,
        extension: &str,
        content_type: &str,
    ) -> Result<(), PackageError> {
        let types = self
            .part(CONTENT_TYPES_PART)
            .ok_or_else(|| PackageError::MissingPart(CONTENT_TYPES_PART.to_string()))?;
        let exists = xml::elements(CONTENT_TYPES_PART, types)?.iter().any(|e| {
            e.name == "Default"
                && e.attr("Extension")
                    .is_some_and(|x| x.eq_ignore_ascii_case(extension))
        });
        if exists {
            return Ok(());
        }
        let element = format!(
            r#"<Default Extension="{}" ContentType="{}"/>"#,
            xml::escape_attribute(extension),
            xml::escape_attribute(content_type)
        );
        let data = xml::append_to_root(CONTENT_TYPES_PART, types, &element)?;
        self.set_part(CONTENT_TYPES_PART, data)
    }

    /// Declares `content_type` for part `name` with an `Override`, unless the
    /// part already has one.
    pub fn ensure_override_content_type(
        &mut self,
        name: &str,
        content_type: &str,
    ) -> Result<(), PackageError> {
        let name = name.trim_start_matches('/');
        part_name::validate(name)?;
        let key = part_name::key(name);
        let types = self
            .part(CONTENT_TYPES_PART)
            .ok_or_else(|| PackageError::MissingPart(CONTENT_TYPES_PART.to_string()))?;
        let exists = xml::elements(CONTENT_TYPES_PART, types)?.iter().any(|e| {
            e.name == "Override" && e.attr("PartName").is_some_and(|p| part_name::key(p) == key)
        });
        if exists {
            return Ok(());
        }
        let element = format!(
            r#"<Override PartName="/{}" ContentType="{}"/>"#,
            xml::escape_attribute(name),
            xml::escape_attribute(content_type)
        );
        let data = xml::append_to_root(CONTENT_TYPES_PART, types, &element)?;
        self.set_part(CONTENT_TYPES_PART, data)
    }

    /// Parsed `[Content_Types].xml`.
    pub fn content_types(&self) -> Result<ContentTypes, PackageError> {
        let xml = self
            .part(CONTENT_TYPES_PART)
            .ok_or_else(|| PackageError::MissingPart(CONTENT_TYPES_PART.to_string()))?;
        ContentTypes::parse(xml)
    }

    /// Relationships whose source is `source_part` (`""` for the package root).
    /// A part without a relationships part has none.
    pub fn relationships_of(&self, source_part: &str) -> Result<Vec<Relationship>, PackageError> {
        let rels_part = relationships::rels_part_for(source_part);
        match self.part(&rels_part) {
            Some(xml) => relationships::parse(source_part, &rels_part, xml),
            None => Ok(Vec::new()),
        }
    }

    /// Name of the main document part (e.g. `word/document.xml`), found through
    /// the package-level `officeDocument` relationship.
    pub fn main_document(&self) -> Result<String, PackageError> {
        self.relationships_of("")?
            .into_iter()
            .find(|r| r.mode == TargetMode::Internal && r.rel_type.ends_with(OFFICE_DOCUMENT_REL))
            .map(|r| r.target)
            .ok_or_else(|| {
                PackageError::MissingPart("officeDocument relationship in _rels/.rels".into())
            })
    }

    /// Writes the package: `[Content_Types].xml` first, then the other parts in order.
    /// The output is deterministic for a given package state.
    pub fn write(&self) -> Result<Vec<u8>, PackageError> {
        let internal = |e: &dyn std::fmt::Display| PackageError::Internal(e.to_string());
        let mut source =
            ZipArchive::new(Cursor::new(self.source.as_slice())).map_err(|e| internal(&e))?;
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));

        let content_types_key = part_name::key(CONTENT_TYPES_PART);
        let (first, rest): (Vec<&Entry>, Vec<&Entry>) = self
            .entries
            .iter()
            .partition(|e| part_name::key(&e.name) == content_types_key);
        for entry in first.into_iter().chain(rest) {
            match entry.origin {
                Origin::Source(index) => {
                    let file = source.by_index_raw(index).map_err(|e| internal(&e))?;
                    writer.raw_copy_file(file).map_err(|e| internal(&e))?;
                }
                Origin::Modified => {
                    let options = SimpleFileOptions::default()
                        .compression_method(entry.compression)
                        .last_modified_time(DateTime::DEFAULT)
                        .unix_permissions(0o644);
                    writer
                        .start_file(entry.name.as_str(), options)
                        .map_err(|e| internal(&e))?;
                    writer.write_all(&entry.data).map_err(|e| internal(&e))?;
                }
            }
        }
        let cursor = writer.finish().map_err(|e| internal(&e))?;
        Ok(cursor.into_inner())
    }

    fn position(&self, name: &str) -> Option<usize> {
        let key = part_name::key(name);
        self.entries
            .iter()
            .position(|e| part_name::key(&e.name) == key)
    }
}

fn check_limit(limit: &'static str, actual: u64, max: u64) -> Result<(), PackageError> {
    if actual > max {
        return Err(PackageError::LimitExceeded { limit, actual, max });
    }
    Ok(())
}

/// Reads one zip entry with limits. Returns `None` for directory entries.
fn read_entry(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    index: usize,
    limits: &Limits,
    total: &mut u64,
) -> Result<Option<Entry>, PackageError> {
    let mut file = archive.by_index(index).map_err(|e| match e {
        zip::result::ZipError::UnsupportedArchive(msg)
            if msg == zip::result::ZipError::PASSWORD_REQUIRED =>
        {
            PackageError::LegacyOrEncrypted
        }
        other => PackageError::Corrupt(other.to_string()),
    })?;
    if file.is_dir() {
        return Ok(None);
    }
    if file.encrypted() {
        return Err(PackageError::LegacyOrEncrypted);
    }
    let name = file
        .name()
        .map_err(|e| PackageError::Corrupt(e.to_string()))?
        .into_owned();
    part_name::validate(&name)?;

    // Never inflate more than the limits allow, whatever sizes the zip declares.
    let remaining = limits.max_total_uncompressed_bytes.saturating_sub(*total);
    let ratio_cap = file
        .compressed_size()
        .max(1)
        .saturating_mul(limits.max_compression_ratio)
        .max(limits.ratio_check_min_bytes);
    let cap = remaining.min(ratio_cap);
    let mut data = Vec::new();
    (&mut file)
        .take(cap.saturating_add(1))
        .read_to_end(&mut data)
        .map_err(|e| PackageError::Corrupt(format!("{name}: {e}")))?;
    let size = data.len() as u64;
    if size > remaining {
        return Err(PackageError::LimitExceeded {
            limit: "max_total_uncompressed_bytes",
            actual: total.saturating_add(size),
            max: limits.max_total_uncompressed_bytes,
        });
    }
    if size > ratio_cap {
        return Err(PackageError::LimitExceeded {
            limit: "max_compression_ratio",
            actual: size / file.compressed_size().max(1),
            max: limits.max_compression_ratio,
        });
    }
    *total += size;

    if xml::is_xml_part(&name) {
        xml::ensure_no_doctype(&name, &data)?;
    }
    Ok(Some(Entry {
        name,
        compression: file.compression(),
        data,
        origin: Origin::Source(index),
    }))
}
