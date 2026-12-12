//! Template errors and warnings with locations users can act on.

use std::fmt;

/// A table cell, 1-based. `table` counts tables in document order within the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableCell {
    pub table: usize,
    pub row: usize,
    pub cell: usize,
}

/// Where something is in a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// Part name, e.g. `word/document.xml`.
    pub part: String,
    /// 1-based paragraph number within the part, in document order.
    pub paragraph: usize,
    /// Innermost table cell containing the paragraph, if any.
    pub table: Option<TableCell>,
    /// Surrounding text, to find the spot in Word.
    pub snippet: String,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, paragraph {}", self.part, self.paragraph)?;
        if let Some(cell) = self.table {
            write!(
                f,
                ", table {}, row {}, cell {}",
                cell.table, cell.row, cell.cell
            )?;
        }
        write!(f, ": \"…{}…\"", self.snippet)
    }
}

/// An error (`E…`) or warning (`W…`) found in a template.
#[derive(Debug, Clone, PartialEq, Eq)]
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
