//! Columns of unequal widths. Typst only lays out equal ones, so each
//! column's content (up to a column break) goes into a grid cell of the
//! column's width. That matches Word while every column fits on the page;
//! text that would flow on to the next column or page cannot be laid out
//! this way, so a marker records the overflow for strict mode.

use std::fmt::Write;

use super::Generator;
use crate::markup::pt;
use crate::model::{Block, Columns, Section};

/// Label of the metadata written when a grid of columns runs past its page.
pub const OVERFLOW_LABEL: &str = "bloomcast-columns-overflow";
/// Marks columns that could not be balanced on their page.
pub const UNBALANCED_LABEL: &str = "bloomcast-columns-unbalanced";

/// Lays out `body` in `n` columns as Word does before a continuous break:
/// the shortest height that holds all of it, found by halving between an
/// even share of the text and the room left on the page. Columns laid out
/// with an available height report the height of their tallest column,
/// or the whole height when the text does not fit. Text taller than the
/// room left flows on as plain columns.
const BALANCE_HELPER: &str = "#let bloomcast-balance(n, gap, width, bottom, body) = context {
  let cols(h) = measure(width: width, height: h, block(columns(n, gutter: gap, body))).height
  let fits(h) = cols(h) < h
  let full = measure(width: (width - gap * (n - 1)) / n, body).height
  let room = bottom - here().position().y
  if full / n > room or not fits(room) {
    columns(n, gutter: gap, body)
    [#metadata(none) <bloomcast-columns-unbalanced>]
  } else {
    let lo = full / n
    let hi = room
    if fits(lo) { hi = lo }
    while hi - lo > 0.25pt {
      let mid = (lo + hi) / 2
      if fits(mid) { hi = mid } else { lo = mid }
    }
    block(height: cols(hi), block(height: hi, columns(n, gutter: gap, body)))
  }
}
";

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
        let start = format!("bloomcast-columns-{index}");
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

/// Word's line between columns (`w:sep`): from the top of the columns to
/// the foot of the longest one on each page.
pub(super) struct Separator {
    index: usize,
    /// Line positions from the page's left edge.
    xs: Vec<f64>,
    /// The page body's top and bottom, where lines start and end on pages
    /// the columns fill.
    top: f64,
    bottom: f64,
}

impl Generator<'_> {
    /// Marks where columns with lines between them begin.
    pub(super) fn separator_start(&mut self, index: usize, columns: &Columns) -> Separator {
        let left = self.page.margin_left;
        let xs = if columns.unequal.is_empty() {
            (1..columns.count)
                .map(|k| left + k as f64 * (self.column_width + columns.gap) - columns.gap / 2.0)
                .collect()
        } else {
            let mut x = left;
            columns.unequal[..columns.unequal.len() - 1]
                .iter()
                .map(|(width, space)| {
                    x += width + space;
                    x - space / 2.0
                })
                .collect()
        };
        let _ = writeln!(self.out, "#metadata(none) <bloomcast-sep-start-{index}>");
        Separator {
            index,
            xs,
            top: self.body_top,
            bottom: self.body_bottom,
        }
    }

    /// Marks where they end; the lines are drawn by `separators_background`.
    pub(super) fn separator_end(&mut self, separator: Separator) {
        let _ = writeln!(
            self.out,
            "#metadata(none) <bloomcast-sep-end-{}>",
            separator.index
        );
        self.separators.push(separator);
    }

    /// A page background drawing every separator on the pages its columns
    /// cover. On the last page the lines stop at the end of the text when it
    /// ends in the first column (columns fill in order, so the first is the
    /// longest); otherwise they reach the foot of the page body.
    pub(super) fn separators_background(&self) -> String {
        if self.separators.is_empty() {
            return String::new();
        }
        let regions: Vec<String> = self
            .separators
            .iter()
            .map(|s| {
                let xs: Vec<String> = s.xs.iter().map(|x| pt(*x)).collect();
                format!(
                    "(<bloomcast-sep-start-{i}>, <bloomcast-sep-end-{i}>, ({},), {}, {})",
                    xs.join(", "),
                    pt(s.top),
                    pt(s.bottom),
                    i = s.index
                )
            })
            .collect();
        format!(
            "#set page(background: context {{ let p = here().page(); \
             for (start, end, xs, body-top, body-bottom) in ({},) {{ \
             let a = locate(start).position(); let b = locate(end).position(); \
             if p >= a.page and p <= b.page {{ \
             let y0 = if p == a.page {{ a.y }} else {{ body-top }}; \
             let y1 = if p == b.page and b.x < xs.first() {{ b.y }} else {{ body-bottom }}; \
             if y1 > y0 {{ for x in xs {{ place(top + left, dx: x, dy: y0, line(end: (0pt, y1 - y0), stroke: 0.5pt + black)) }} }} }} }} }})\n",
            regions.join(", ")
        )
    }
}

impl Generator<'_> {
    /// Opens balanced columns; closed by `]` like a `columns` block.
    pub(super) fn balanced_columns_start(&mut self, columns: &Columns) {
        if !self.balance_helper {
            self.out.push_str(BALANCE_HELPER);
            self.balance_helper = true;
        }
        let width = self.page.width - self.page.margin_left - self.page.margin_right;
        let _ = writeln!(
            self.out,
            "#bloomcast-balance({}, {}, {}, {})[",
            columns.count,
            pt(columns.gap),
            pt(width),
            pt(self.body_bottom)
        );
    }
}
