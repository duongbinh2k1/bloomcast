//! Images loaded while rendering, the media parts they become, and the
//! relationships each part needs to show them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use base64::Engine as _;
use bloomcast_ooxml::{Package, PackageError};
use serde_json::Value;

use super::ImageResolver;
use super::format::{Format, probe};

const IMAGE_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const HYPERLINK_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
/// Largest image accepted, decoded.
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MEDIA_FOLDER: &str = "word/media/";

pub(crate) struct Image {
    pub name: String,
    bytes: Vec<u8>,
    format: Format,
    /// Pixel size.
    pub pixels: (u32, u32),
}

#[derive(Default)]
struct PartLinks {
    used_ids: HashSet<String>,
    /// Image index → relationship id, in the order added.
    added: BTreeMap<usize, String>,
    /// Hyperlink URL → relationship id (rich text links).
    urls: BTreeMap<String, String>,
}

#[derive(Default)]
pub(crate) struct Media {
    resolver: Option<Arc<dyn ImageResolver>>,
    images: Vec<Image>,
    by_bytes: HashMap<Vec<u8>, usize>,
    by_ref: HashMap<String, Result<usize, String>>,
    taken_names: HashSet<String>,
    parts: HashMap<String, PartLinks>,
    drawings: u32,
    /// Where new images go: `media/` next to the main document.
    folder: Option<String>,
}

impl Media {
    /// For rendering `parts` of `package`.
    pub(crate) fn new(
        resolver: Option<Arc<dyn ImageResolver>>,
        package: &Package,
        parts: &[String],
    ) -> Result<Self, PackageError> {
        let folder = package
            .main_document()
            .ok()
            .map(|main| match main.rsplit_once('/') {
                Some((dir, _)) => format!("{dir}/media/"),
                None => "media/".to_string(),
            });
        let mut media = Self {
            resolver,
            taken_names: package.part_names().map(str::to_ascii_lowercase).collect(),
            folder,
            ..Self::default()
        };
        for part in parts {
            let used_ids = package
                .relationships_of(part)?
                .into_iter()
                .map(|r| r.id)
                .collect();
            media.parts.insert(
                part.clone(),
                PartLinks {
                    used_ids,
                    ..PartLinks::default()
                },
            );
        }
        Ok(media)
    }

    pub(crate) fn image(&self, index: usize) -> &Image {
        &self.images[index]
    }

    /// A `wp:docPr` id for a new picture, above those Word assigns, so
    /// pictures in different parts (header, body) do not collide.
    pub(crate) fn next_drawing_id(&mut self) -> u32 {
        const FIRST_ID: u32 = 100_000;
        self.drawings += 1;
        FIRST_ID + self.drawings
    }

    pub(crate) fn has_links(&self) -> bool {
        self.parts
            .values()
            .any(|p| !p.added.is_empty() || !p.urls.is_empty())
    }

    /// Loads an image value: `{"data": "<base64 or data: URL>"}` or `{"ref": "id"}`.
    pub(crate) fn load(&mut self, value: &Value) -> Result<usize, String> {
        let field = |name: &str| value.get(name).and_then(Value::as_str);
        if let Some(data) = field("data") {
            let bytes = decode(data)?;
            return self.add(bytes);
        }
        let Some(reference) = field("ref") else {
            return Err(format!(
                "expected {{\"data\": \"<base64>\"}} or {{\"ref\": \"<id>\"}}, found {}",
                short(value)
            ));
        };
        if let Some(cached) = self.by_ref.get(reference) {
            return cached.clone();
        }
        let loaded = match &self.resolver {
            None => Err(format!(
                "no image resolver is set up for {{\"ref\": \"{reference}\"}}"
            )),
            Some(resolver) => resolver
                .resolve(reference)
                .map_err(|e| format!("image \"{reference}\": {e}")),
        }
        .and_then(|bytes| self.add(bytes));
        self.by_ref.insert(reference.to_string(), loaded.clone());
        loaded
    }

    /// Adds image bytes made while rendering (a QR code, a barcode).
    pub(crate) fn add_bytes(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        self.add(bytes)
    }

    fn add(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "the image is larger than {} MiB",
                MAX_IMAGE_BYTES >> 20
            ));
        }
        if let Some(&index) = self.by_bytes.get(&bytes) {
            return Ok(index);
        }
        let (format, pixels) =
            probe(&bytes).ok_or("not a supported image (PNG, JPEG, GIF or BMP)")?;
        let name = (1..)
            .map(|n| {
                let folder = self.folder.as_deref().unwrap_or(MEDIA_FOLDER);
                format!("{folder}bloomcast-image{n}.{}", format.extension())
            })
            .find(|name| !self.taken_names.contains(name))
            .unwrap_or_default();
        self.taken_names.insert(name.clone());
        let index = self.images.len();
        self.by_bytes.insert(bytes.clone(), index);
        self.images.push(Image {
            name,
            bytes,
            format,
            pixels,
        });
        Ok(index)
    }

    /// The relationship id `part` uses for image `index` (added if new).
    pub(crate) fn link(&mut self, part: &str, index: usize) -> String {
        let links = self.parts.entry(part.to_string()).or_default();
        if let Some(id) = links.added.get(&index) {
            return id.clone();
        }
        let id = (1..)
            .map(|n| format!("rIdBloomcastImage{n}"))
            .find(|id| !links.used_ids.contains(id))
            .unwrap_or_default();
        links.used_ids.insert(id.clone());
        links.added.insert(index, id.clone());
        id
    }

    /// The relationship id `part` uses for a hyperlink to `url` (added if new).
    pub(crate) fn link_url(&mut self, part: &str, url: &str) -> String {
        let links = self.parts.entry(part.to_string()).or_default();
        if let Some(id) = links.urls.get(url) {
            return id.clone();
        }
        let id = (1..)
            .map(|n| format!("rIdBloomcastLink{n}"))
            .find(|id| !links.used_ids.contains(id))
            .unwrap_or_default();
        links.used_ids.insert(id.clone());
        links.urls.insert(url.to_string(), id.clone());
        id
    }

    /// Writes the linked images, their content types and relationships.
    pub(crate) fn apply(self, package: &mut Package) -> Result<(), PackageError> {
        let mut parts: Vec<(&String, &PartLinks)> = self.parts.iter().collect();
        parts.sort_by_key(|(name, _)| *name);
        let mut written = HashSet::new();
        for (part, links) in parts {
            for (&index, id) in &links.added {
                let image = &self.images[index];
                if written.insert(index) {
                    package.set_part(&image.name, image.bytes.clone())?;
                    package.ensure_default_content_type(
                        image.format.extension(),
                        image.format.content_type(),
                    )?;
                }
                package.add_relationship(
                    part,
                    id,
                    IMAGE_RELATIONSHIP,
                    &relative(part, &image.name),
                )?;
            }
            for (url, id) in &links.urls {
                package.add_external_relationship(part, id, HYPERLINK_RELATIONSHIP, url)?;
            }
        }
        Ok(())
    }
}

/// Base64 or a `data:image/…;base64,` URL.
fn decode(data: &str) -> Result<Vec<u8>, String> {
    let payload = match data.strip_prefix("data:") {
        Some(url) => url
            .split_once(";base64,")
            .map(|(_, payload)| payload)
            .ok_or("a data: URL must be base64 (data:image/png;base64,…)")?,
        None => data,
    };
    let compact: String = payload
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact)
        .map_err(|e| format!("\"data\" is not valid base64: {e}"))
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(40) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

/// `target` relative to the folder of `source` (`word/document.xml`,
/// `word/media/a.png` → `media/a.png`).
pub(crate) fn relative(source: &str, target: &str) -> String {
    let from: Vec<&str> = source.split('/').collect();
    let from = &from[..from.len() - 1];
    let to: Vec<&str> = target.split('/').collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut path: Vec<&str> = vec![".."; from.len() - common];
    path.extend(&to[common..]);
    path.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_targets() {
        assert_eq!(
            relative("word/document.xml", "word/media/a.png"),
            "media/a.png"
        );
        assert_eq!(
            relative("word/sub/header.xml", "word/media/a.png"),
            "../media/a.png"
        );
        assert_eq!(
            relative("document.xml", "word/media/a.png"),
            "word/media/a.png"
        );
    }
}
