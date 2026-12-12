//! The Typst `World`: one virtual `main.typ`, the document's images held in
//! memory, fonts from the `FontSet`, no file or network access, no clock
//! (deterministic output).

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

use crate::fonts::FontSet;

/// The standard library is immutable: build it once per process.
fn library() -> &'static LazyHash<Library> {
    static LIBRARY: OnceLock<LazyHash<Library>> = OnceLock::new();
    LIBRARY.get_or_init(|| LazyHash::new(Library::default()))
}

pub struct DocWorld {
    source: Source,
    fonts: Arc<FontSet>,
    /// Images by virtual path (`media/1.png`).
    files: BTreeMap<String, Bytes>,
}

impl DocWorld {
    pub fn new(text: String, fonts: Arc<FontSet>, files: &BTreeMap<String, Vec<u8>>) -> Self {
        let path = VirtualPath::new("main.typ").expect("`main.typ` is a valid virtual path");
        let id = FileId::new(RootedPath::new(VirtualRoot::Project, path));
        Self {
            source: Source::new(id, text),
            fonts,
            files: files
                .iter()
                .map(|(path, bytes)| (path.clone(), Bytes::new(bytes.clone())))
                .collect(),
        }
    }
}

impl World for DocWorld {
    fn library(&self) -> &LazyHash<Library> {
        library()
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.source.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.source.id() {
            Ok(self.source.clone())
        } else {
            Err(not_found(id))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.source.id() {
            return Ok(Bytes::new(self.source.text().as_bytes().to_vec()));
        }
        self.files
            .get(id.vpath().get_without_slash())
            .cloned()
            .ok_or_else(|| not_found(id))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn not_found(id: FileId) -> FileError {
    FileError::NotFound(std::path::PathBuf::from(id.vpath().get_without_slash()))
}
