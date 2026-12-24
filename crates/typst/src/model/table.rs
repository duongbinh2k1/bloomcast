//! Tables, rows, cells, their borders and margins.

use super::Block;
use super::props::Align;

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Column widths from `w:tblGrid`, in points.
    pub columns: Vec<f64>,
    pub rows: Vec<Row>,
    /// Rows marked as header rows (repeated on each page), counted from the top.
    pub header_rows: usize,
    /// Lines drawn by the table (`w:tblBorders`, direct or from its style).
    pub borders: TableBorders,
    /// Default cell margins (`w:tblCellMar`, direct or from the style).
    pub cell_margins: Margins,
    pub align: Align,
    /// `w:tblInd`: distance from the left margin to the table's left edge,
    /// in points; negative pulls the table into the margin.
    pub indent: f64,
}

impl Table {
    /// Width of `cell`'s text: its grid columns less its margins.
    pub fn text_width(&self, cell: &Cell) -> f64 {
        let columns = self.columns.iter().skip(cell.column).take(cell.col_span);
        columns.sum::<f64>() - cell.margins.left - cell.margins.right
    }
}

/// Which of a table's lines are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TableBorders {
    pub top: bool,
    pub left: bool,
    pub bottom: bool,
    pub right: bool,
    pub inside_h: bool,
    pub inside_v: bool,
}

impl TableBorders {
    pub const ALL: Self = Self {
        top: true,
        left: true,
        bottom: true,
        right: true,
        inside_h: true,
        inside_v: true,
    };

    pub fn any(&self) -> bool {
        *self != Self::default()
    }
}

/// A cell's own border overrides (`w:tcBorders`); `None` keeps the table's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellBorders {
    pub top: Option<bool>,
    pub left: Option<bool>,
    pub bottom: Option<bool>,
    pub right: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Minimum height in points.
    pub min_height: Option<f64>,
    /// `w:cantSplit`: the row moves to the next page whole.
    pub cant_split: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// First grid column the cell occupies.
    pub column: usize,
    pub col_span: usize,
    pub row_span: usize,
    /// `RRGGBB`.
    pub fill: Option<String>,
    pub valign: CellAlign,
    pub borders: CellBorders,
    /// The table's margins with this cell's `w:tcMar` over them.
    pub margins: Margins,
    pub blocks: Vec<Block>,
}

/// Cell margins in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
}

impl Margins {
    /// Word's default cell margins: 0.08" left and right, none above and below.
    pub const WORD: Self = Self {
        top: 0.0,
        left: 5.4,
        bottom: 0.0,
        right: 5.4,
    };

    /// These margins with the sides `over` names replaced.
    pub fn with(self, over: MarginSides) -> Self {
        Self {
            top: over.top.unwrap_or(self.top),
            left: over.left.unwrap_or(self.left),
            bottom: over.bottom.unwrap_or(self.bottom),
            right: over.right.unwrap_or(self.right),
        }
    }
}

/// The sides a `w:tblCellMar`/`w:tcMar` sets.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MarginSides {
    pub top: Option<f64>,
    pub left: Option<f64>,
    pub bottom: Option<f64>,
    pub right: Option<f64>,
}

impl MarginSides {
    /// `over` wins where it says something.
    pub fn overlay(self, over: Self) -> Self {
        Self {
            top: over.top.or(self.top),
            left: over.left.or(self.left),
            bottom: over.bottom.or(self.bottom),
            right: over.right.or(self.right),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellAlign {
    #[default]
    Top,
    Center,
    Bottom,
}
