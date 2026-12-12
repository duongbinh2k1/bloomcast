//! Part name validation, normalization and relative reference resolution.

use crate::PackageError;

/// Case-insensitive lookup key for a part name (OPC part names are case-insensitive).
pub(crate) fn key(name: &str) -> String {
    name.trim_start_matches('/').to_lowercase()
}

/// Validates a zip entry name as a safe, relative part name.
pub(crate) fn validate(name: &str) -> Result<(), PackageError> {
    let unsafe_path = || Err(PackageError::UnsafePath(name.to_string()));
    let has_drive = name.as_bytes().get(1) == Some(&b':');
    if name.is_empty() || name.starts_with('/') || name.contains(['\\', '\0']) || has_drive {
        return unsafe_path();
    }
    if name
        .split('/')
        .any(|segment| matches!(segment, "" | "." | ".."))
    {
        return unsafe_path();
    }
    Ok(())
}

/// Resolves a relationship target relative to the folder of `source_part`
/// (empty for the package root) into a normalized part name.
pub(crate) fn resolve(source_part: &str, target: &str) -> Result<String, PackageError> {
    let target = percent_decode(target);
    let mut segments: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        let base = source_part.trim_start_matches('/');
        if let Some((dir, _file)) = base.rsplit_once('/') {
            segments.extend(dir.split('/'));
        }
    }
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.pop().is_none() {
                    return Err(PackageError::UnsafePath(target.clone()));
                }
            }
            other => segments.push(other),
        }
    }
    let resolved = segments.join("/");
    validate(&resolved)?;
    Ok(resolved)
}

/// Decodes `%XX` escapes in a relationship target (URIs may encode spaces etc.).
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(value)) => {
                out.push(value);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_targets() {
        assert_eq!(
            resolve("word/document.xml", "media/a.png").unwrap(),
            "word/media/a.png"
        );
        assert_eq!(
            resolve("word/document.xml", "../customXml/item1.xml").unwrap(),
            "customXml/item1.xml"
        );
        assert_eq!(
            resolve("word/document.xml", "/word/styles.xml").unwrap(),
            "word/styles.xml"
        );
        assert_eq!(
            resolve("", "word/document.xml").unwrap(),
            "word/document.xml"
        );
        assert_eq!(
            resolve("word/document.xml", "media/my%20pic.png").unwrap(),
            "word/media/my pic.png"
        );
    }

    #[test]
    fn rejects_targets_escaping_the_package() {
        assert!(resolve("word/document.xml", "../../evil.xml").is_err());
        assert!(resolve("", "../evil.xml").is_err());
    }

    #[test]
    fn keys_are_case_insensitive_without_leading_slash() {
        assert_eq!(key("/Word/Document.XML"), "word/document.xml");
    }
}
