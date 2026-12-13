//! Spreadsheet templates (XLSX, `docs/04-template-syntax.md` §11): tags in
//! cell text, loops and conditions over rows, and the references (formulas,
//! merged cells, print areas, tables) that move with the rows.

mod build;
pub(crate) mod read;
pub(crate) mod refs;
mod workbook;

use serde::{Deserialize, Serialize};

pub(crate) use build::compile;
pub(crate) use workbook::{finish, fix_sheet_xml};

use crate::ir::{Branch, Node, Scope};
use crate::syntax::{Expr, Filter};

/// A worksheet with tags, compiled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub part: String,
    /// The tab's name, to recognize references to this sheet.
    pub name: String,
    /// The XML up to and including `<sheetData>`.
    pub head: Vec<u8>,
    pub rows: Vec<RowItem>,
    /// The XML from `</sheetData>`.
    pub tail: Vec<u8>,
    /// The template's last row number.
    pub last_row: u32,
    /// Shared strings this sheet's tag cells used: rendered cells hold
    /// inline text instead, so these entries are emptied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strings: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RowItem {
    Row(Row),
    /// Template rows with no `<row>` element: they keep their place.
    Gap {
        start: u32,
        count: u32,
    },
    Each {
        list: Expr,
        item: Option<String>,
        index: Option<String>,
        body: Vec<RowItem>,
        empty: Vec<RowItem>,
        /// Numbers blocks, to tell copies apart in references.
        block: u32,
    },
    If {
        branches: Vec<SheetBranch>,
        otherwise: Vec<RowItem>,
        block: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetBranch {
    pub cond: Expr,
    pub body: Vec<RowItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// The template row number.
    pub source: u32,
    /// The `<row>` attributes but `r`, as written.
    pub attrs: Vec<u8>,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub column: u32,
    /// The `<c>` attributes but `r` and `t`, as written.
    pub attrs: Vec<u8>,
    pub value: CellValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CellValue {
    /// Copied as is (`t` and content).
    Raw {
        kind: Option<String>,
        inner: Vec<u8>,
    },
    /// A formula; its references move with the rows, its cached value is
    /// dropped. `array` is the range of an array formula.
    Formula {
        attrs: Vec<u8>,
        array: Option<String>,
        text: String,
    },
    /// A tag alone in the cell: the value keeps its type (number, boolean, text).
    Value { expr: Expr, filters: Vec<Filter> },
    /// Text with tags, written as an inline string.
    Text(Vec<Node>),
    /// Only control tags were in the cell: its style stays.
    Empty,
}

impl Sheet {
    /// The sheet as IR nodes, for schema inference.
    pub(crate) fn nodes(&self) -> Vec<Node> {
        items_nodes(&self.rows)
    }
}

fn items_nodes(items: &[RowItem]) -> Vec<Node> {
    let mut nodes = Vec::new();
    for item in items {
        match item {
            RowItem::Row(row) => {
                for cell in &row.cells {
                    match &cell.value {
                        CellValue::Value { expr, filters } => nodes.push(Node::Output {
                            expr: expr.clone(),
                            filters: filters.clone(),
                        }),
                        CellValue::Text(text) => nodes.extend(text.iter().cloned()),
                        CellValue::Raw { .. } | CellValue::Formula { .. } | CellValue::Empty => {}
                    }
                }
            }
            RowItem::Gap { .. } => {}
            RowItem::Each {
                list,
                item,
                index,
                body,
                empty,
                ..
            } => nodes.push(Node::Each {
                list: list.clone(),
                item: item.clone(),
                index: index.clone(),
                scope: Scope::Row,
                body: items_nodes(body),
                empty: items_nodes(empty),
                merge: None,
            }),
            RowItem::If {
                branches,
                otherwise,
                ..
            } => nodes.push(Node::If {
                scope: Scope::Row,
                branches: branches
                    .iter()
                    .map(|b| Branch {
                        cond: b.cond.clone(),
                        body: items_nodes(&b.body),
                    })
                    .collect(),
                otherwise: items_nodes(otherwise),
            }),
        }
    }
    nodes
}
