//! Stored templates (`BLOOMCAST_TEMPLATE_DIR`): one folder per template id,
//! one `<n>.docx` per version with its `<n>.json` metadata. Versions are
//! never changed once written; a version exists once its metadata does
//! (both are written to a temporary name and renamed into place).

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bloomcast_core::DocumentKind;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ApiError;

/// Longest template id.
const MAX_ID: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct VersionInfo {
    pub version: u64,
    /// Hex SHA-256 of the .docx.
    pub sha256: String,
    pub size: u64,
    /// UTC, RFC 3339.
    pub created: String,
    /// What the package is, recorded at upload; missing in metadata
    /// written before it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<DocumentKind>,
}

#[derive(Debug)]
pub(crate) struct Store {
    root: PathBuf,
    /// Writers one at a time: version numbers come from what is on disk.
    write: std::sync::Mutex<()>,
}

/// What adding a version did.
pub(crate) enum Added {
    New(VersionInfo),
    /// Same bytes as the latest version: nothing written.
    Unchanged(VersionInfo),
}

/// Whether an upload may create the template, or must add to an existing one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Create,
    Update,
}

impl Store {
    pub(crate) fn open(root: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(root)?;
        Ok(Self {
            root: root.to_path_buf(),
            write: std::sync::Mutex::new(()),
        })
    }

    fn folder(&self, id: &str) -> Result<PathBuf, ApiError> {
        check_id(id)?;
        Ok(self.root.join(id))
    }

    /// Versions of `id`, oldest first; 404 when there is no such template.
    pub(crate) fn versions(&self, id: &str) -> Result<Vec<VersionInfo>, ApiError> {
        let folder = self.folder(id)?;
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(not_found(id)),
            Err(e) => return Err(ApiError::internal(format!("{}: {e}", folder.display()))),
        };
        let mut versions = Vec::new();
        for entry in entries {
            let path = entry.map_err(ApiError::internal)?.path();
            let is_meta = path.extension().is_some_and(|e| e == "json")
                && path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.parse::<u64>().is_ok());
            if !is_meta {
                continue;
            }
            let text = fs::read(&path).map_err(ApiError::internal)?;
            let info: VersionInfo = serde_json::from_slice(&text)
                .map_err(|e| ApiError::internal(format!("{}: {e}", path.display())))?;
            versions.push(info);
        }
        if versions.is_empty() {
            return Err(not_found(id));
        }
        versions.sort_by_key(|v| v.version);
        Ok(versions)
    }

    /// The metadata of a version (the latest when `version` is `None`),
    /// reading that one metadata file only.
    pub(crate) fn info(&self, id: &str, version: Option<u64>) -> Result<VersionInfo, ApiError> {
        let folder = self.folder(id)?;
        let version = match version {
            Some(n) => n,
            None => self.latest(id, &folder)?,
        };
        let path = folder.join(format!("{version}.json"));
        match fs::read(&path) {
            Ok(text) => serde_json::from_slice(&text)
                .map_err(|e| ApiError::internal(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                // No such version, or no such template.
                if folder.is_dir() {
                    Err(ApiError::not_found(format!(
                        "template \"{id}\" has no version {version}"
                    )))
                } else {
                    Err(not_found(id))
                }
            }
            Err(e) => Err(ApiError::internal(format!("{}: {e}", path.display()))),
        }
    }

    /// The highest version number with metadata, from the file names.
    fn latest(&self, id: &str, folder: &Path) -> Result<u64, ApiError> {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(not_found(id)),
            Err(e) => return Err(ApiError::internal(format!("{}: {e}", folder.display()))),
        };
        let mut latest = None;
        for entry in entries {
            let path = entry.map_err(ApiError::internal)?.path();
            if path.extension().is_some_and(|e| e == "json")
                && let Some(n) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u64>().ok())
            {
                latest = latest.max(Some(n));
            }
        }
        latest.ok_or_else(|| not_found(id))
    }

    /// The template file of a version.
    pub(crate) fn file(&self, id: &str, info: &VersionInfo) -> Result<Vec<u8>, ApiError> {
        let path = self.folder(id)?.join(format!("{}.docx", info.version));
        match fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            // Deleted since its metadata was read.
            Err(e) if e.kind() == ErrorKind::NotFound => Err(not_found(id)),
            Err(e) => Err(ApiError::internal(format!("{}: {e}", path.display()))),
        }
    }

    /// A version (the latest when `version` is `None`) and its bytes.
    pub(crate) fn read(
        &self,
        id: &str,
        version: Option<u64>,
    ) -> Result<(VersionInfo, Vec<u8>), ApiError> {
        let info = self.info(id, version)?;
        let bytes = self.file(id, &info)?;
        Ok((info, bytes))
    }

    /// Stores `bytes` as the next version of `id`.
    pub(crate) fn add(
        &self,
        id: &str,
        bytes: &[u8],
        kind: DocumentKind,
        mode: Mode,
    ) -> Result<Added, ApiError> {
        let folder = self.folder(id)?;
        let _guard = self.write.lock().map_err(ApiError::internal)?;
        let existing = match self.versions(id) {
            Ok(versions) => versions,
            Err(e) if e.is_not_found() => Vec::new(),
            Err(e) => return Err(e),
        };
        match (mode, existing.last()) {
            (Mode::Create, Some(_)) => {
                return Err(ApiError::conflict(format!(
                    "template \"{id}\" already exists; PUT /v1/templates/{id} adds a version"
                )));
            }
            (Mode::Update, None) => return Err(not_found(id)),
            _ => {}
        }
        let sha256 = sha256_hex(bytes);
        if let Some(latest) = existing.last()
            && latest.sha256 == sha256
        {
            return Ok(Added::Unchanged(latest.clone()));
        }
        let info = VersionInfo {
            version: existing.last().map_or(1, |v| v.version + 1),
            sha256,
            size: bytes.len() as u64,
            created: now_rfc3339(),
            kind: Some(kind),
        };
        fs::create_dir_all(&folder).map_err(ApiError::internal)?;
        let meta = serde_json::to_vec_pretty(&info).map_err(ApiError::internal)?;
        write_atomic(&folder.join(format!("{}.docx", info.version)), bytes)?;
        write_atomic(&folder.join(format!("{}.json", info.version)), &meta)?;
        Ok(Added::New(info))
    }

    /// Removes `id` and all its versions.
    pub(crate) fn delete(&self, id: &str) -> Result<(), ApiError> {
        let folder = self.folder(id)?;
        let _guard = self.write.lock().map_err(ApiError::internal)?;
        match fs::remove_dir_all(&folder) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Err(not_found(id)),
            Err(e) => Err(ApiError::internal(format!("{}: {e}", folder.display()))),
        }
    }

    /// Every template with its latest version, by id.
    pub(crate) fn list(&self) -> Result<Vec<(String, VersionInfo)>, ApiError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(ApiError::internal)? {
            let entry = entry.map_err(ApiError::internal)?;
            let Some(id) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if check_id(&id).is_err() || !entry.path().is_dir() {
                continue;
            }
            match self.versions(&id) {
                Ok(versions) => {
                    if let Some(latest) = versions.into_iter().last() {
                        out.push((id, latest));
                    }
                }
                Err(e) if e.is_not_found() => {}
                Err(e) => return Err(e),
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }
}

/// Ids are names, not paths: letters, digits, `.`, `_`, `-`, starting
/// with a letter or digit, at most 64 characters.
pub(crate) fn check_id(id: &str) -> Result<(), ApiError> {
    let first_ok = id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    let rest_ok = id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if first_ok && rest_ok && id.len() <= MAX_ID {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!(
            "invalid template id \"{}\": use letters, digits, '.', '_' or '-', starting with a letter or digit, at most {MAX_ID} characters",
            id.chars().take(MAX_ID + 8).collect::<String>()
        )))
    }
}

fn not_found(id: &str) -> ApiError {
    ApiError::not_found(format!("no template \"{id}\""))
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let temp = path.with_file_name(format!(".{name}.tmp"));
    fs::write(&temp, bytes)
        .and_then(|()| fs::rename(&temp, path))
        .map_err(|e| ApiError::internal(format!("{}: {e}", path.display())))
}

/// Now, as `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    rfc3339(secs)
}

/// Seconds since 1970 as UTC `YYYY-MM-DDTHH:MM:SSZ` (days to civil date:
/// Howard Hinnant's algorithm).
pub(crate) fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "bloomcast-store-unit-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        (Store::open(&dir).unwrap(), dir)
    }

    #[test]
    fn info_reads_one_version_and_finds_the_latest() {
        let (store, dir) = temp_store("info");
        for bytes in [b"one".as_slice(), b"two", b"three"] {
            store
                .add("t", bytes, DocumentKind::Spreadsheet, Mode::Update)
                .or_else(|_| store.add("t", bytes, DocumentKind::Spreadsheet, Mode::Create))
                .unwrap();
        }
        let latest = store.info("t", None).unwrap();
        assert_eq!(latest.version, 3);
        assert_eq!(latest.kind, Some(DocumentKind::Spreadsheet));
        assert_eq!(store.file("t", &latest).unwrap(), b"three");
        assert_eq!(store.info("t", Some(2)).unwrap().sha256, sha256_hex(b"two"));
        assert!(store.info("t", Some(9)).unwrap_err().is_not_found());
        assert!(store.info("none", None).unwrap_err().is_not_found());
        assert!(store.info("none", Some(1)).unwrap_err().is_not_found());
        // A broken metadata file of another version is not read.
        fs::write(dir.join("t").join("1.json"), b"{").unwrap();
        assert_eq!(store.info("t", None).unwrap().version, 3);
        // Metadata written before `kind` was recorded still reads.
        let old = r#"{"version":3,"sha256":"00","size":5,"created":"2026-01-01T00:00:00Z"}"#;
        fs::write(dir.join("t").join("3.json"), old).unwrap();
        assert_eq!(store.info("t", None).unwrap().kind, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dates_are_utc_rfc3339() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339(1_797_123_845), "2026-12-13T01:04:05Z");
    }

    #[test]
    fn ids_are_names_not_paths() {
        for good in ["sales-contract", "a", "HD_2026.v2", &"x".repeat(64)] {
            assert!(check_id(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "../x",
            ".hidden",
            "a/b",
            "a\\b",
            "c:",
            "tên",
            &"x".repeat(65),
            "-a",
        ] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
    }
}
