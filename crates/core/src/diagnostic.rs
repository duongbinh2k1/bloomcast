//! Template errors and warnings with locations users can act on.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A table cell, 1-based. `table` counts tables in document order within the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCell {
    pub table: usize,
    pub row: usize,
    pub cell: usize,
}

/// Where something is in a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    /// Part name, e.g. `word/document.xml`.
    pub part: String,
    /// 1-based paragraph number within the part, in document order (0: unknown).
    pub paragraph: usize,
    /// Innermost table cell containing the paragraph, if any.
    pub table: Option<TableCell>,
    /// Surrounding text, to find the spot in Word.
    pub snippet: String,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.part)?;
        if self.paragraph == 0 {
            // Data problems found while rendering have no template position;
            // spreadsheet tags name their cell in the snippet.
            if !self.snippet.is_empty() {
                write!(f, ", {}", self.snippet)?;
            }
            return Ok(());
        }
        write!(f, ", paragraph {}", self.paragraph)?;
        if let Some(cell) = self.table {
            write!(
                f,
                ", table {}, row {}, cell {}",
                cell.table, cell.row, cell.cell
            )?;
        }
        if self.snippet.is_empty() {
            return Ok(());
        }
        write!(f, ": \"…{}…\"", self.snippet)
    }
}

/// An error (`E…`) or warning (`W…`) found in a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub location: Location,
}

impl Diagnostic {
    pub fn is_error(&self) -> bool {
        self.code.starts_with('E')
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} — {}", self.code, self.message, self.location)
    }
}

/// Every diagnostic code bloomcast emits (`docs/en/guide/templates.md` §9).
pub const CODES: &[&str] = &[
    "E001", "E002", "E003", "E004", "E005", "E006", "E007", "E008", "E009", "E010", "E011", "E999",
    "W101", "W102", "W103", "W104", "W105", "W201",
];

/// Deserialized form of [`Diagnostic`]: the code is matched against [`CODES`].
#[derive(Deserialize)]
struct StoredDiagnostic {
    code: String,
    message: String,
    location: Location,
}

impl<'de> Deserialize<'de> for Diagnostic {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::try_from(StoredDiagnostic::deserialize(deserializer)?)
            .map_err(serde::de::Error::custom)
    }
}

impl TryFrom<StoredDiagnostic> for Diagnostic {
    type Error = String;

    fn try_from(stored: StoredDiagnostic) -> Result<Self, Self::Error> {
        let code = CODES
            .iter()
            .find(|known| **known == stored.code)
            .copied()
            .ok_or_else(|| format!("unknown diagnostic code {:?}", stored.code))?;
        Ok(Self {
            code,
            message: stored.message,
            location: stored.location,
        })
    }
}
