//! Columns of unequal widths. Typst only lays out equal ones, so each
//! column's content (up to a column break) goes into a grid cell of the
//! column's width. That matches Word while every column fits on the page;
//! text that would flow on to the next column or page cannot be laid out
//! this way, so a marker records the overflow for strict mode.

use std::fmt::Write;

use super::{Generator, pt};
use crate::model::{Block, Section};

/// Label of the metadata written when a grid of columns runs past its page.
pub const OVERFLOW_LABEL: &str = "docgen-columns-overflow";

impl Generator<'_> {
    pub(super) fn unequal_columns(&mut self, index: usize, section: &Section) {
        let columns = &section.columns;
        let count = columns.unequal.len();
        let mut groups: Vec<&[Block]> = section
            .blocks
            .split(|block| matches!(block, Block::ColumnBreak))
            .collect();
        if groups.len() > count {
            // A break out of the last column starts a new page in Word.
            self.unsupported.insert("unequal-columns");
            groups.truncate(count);
        }
        let widths: Vec<String> = columns.unequal.iter().map(|(w, _)| pt(*w)).collect();
        let gutters: Vec<String> = columns.unequal[..count - 1]
            .iter()
            .map(|(_, space)| pt(*space))
            .collect();
        let start = format!("docgen-columns-{index}");
        let _ = writeln!(
            self.out,
            "#metadata(none) <{start}>\n#grid(columns: ({},), column-gutter: ({},),",
            widths.join(", "),
            gutters.join(", "),
        );
        let (width, in_columns) = (self.column_width, self.in_columns);
        self.in_columns = true;
        for (column, (column_width, _)) in columns.unequal.iter().enumerate() {
            self.column_width = *column_width;
            self.out.push_str("[\n");
            if let Some(blocks) = groups.get(column) {
                self.blocks(blocks, true);
            }
            self.out.push_str("],\n");
        }
        (self.column_width, self.in_columns) = (width, in_columns);
        let _ = writeln!(
            self.out,
            ")\n#context if locate(<{start}>).page() != here().page() [#metadata({index}) <{OVERFLOW_LABEL}>]"
        );
    }
}
