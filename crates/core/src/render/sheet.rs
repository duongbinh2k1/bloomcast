//! Rendering a worksheet (`crate::sheet`): rows repeated or dropped and
//! numbered again, typed cell values, and every reference moved to where
//! its rows went.

use std::collections::HashSet;

use serde_json::Value;

use super::eval::{Frame, Scope};
use super::{Renderer, data_diagnostic};
use crate::format::{Decimal, Locale};
use crate::image::Media;
use crate::sheet::refs::{self, Copies, MAX_ROW, RowMap};
use crate::sheet::{Cell, CellValue, Row, RowItem, Sheet};
use crate::syntax::Expr;
use crate::{Diagnostic, Options};

/// Marks a formula to finish once every row has its number.
const MARK: u8 = 0;

struct State {
    next: u32,
    copies: Copies,
    map: RowMap,
    /// Formulas and array ranges, with the copies they were rendered in.
    formulas: Vec<(String, Copies)>,
    full: bool,
}

/// Renders a worksheet; `Ok` holds its XML, where its rows went, and warnings.
pub(crate) fn render_sheet(
    sheet: &Sheet,
    data: &Value,
    options: &Options,
) -> Result<(Vec<u8>, RowMap, Vec<Diagnostic>), Vec<Diagnostic>> {
    let part = sheet.part.as_str();
    let locale = Locale::from_tag(&options.locale).ok_or_else(|| {
        let message = format!("unknown locale \"{}\"", options.locale);
        vec![data_diagnostic(part, "E010", message)]
    })?;
    let mut media = Media::default();
    let mut renderer = Renderer {
        part,
        strict: options.strict,
        formatters: &options.formatters,
        locale,
        media: &mut media,
        scope: Scope {
            root: data,
            frames: Vec::new(),
            problems: std::cell::RefCell::new(Vec::new()),
        },
        out: Vec::new(),
        diagnostics: Vec::new(),
        reported: HashSet::new(),
        plain: true,
    };
    let mut state = State {
        next: 1,
        copies: Vec::new(),
        map: RowMap::default(),
        formulas: Vec::new(),
        full: false,
    };
    renderer.items(&sheet.rows, &mut state);
    state.map.finish(sheet.last_row, state.next);
    let Renderer {
        out,
        mut diagnostics,
        ..
    } = renderer;
    if diagnostics.iter().any(Diagnostic::is_error) {
        diagnostics.sort_by_key(|d| !d.is_error());
        return Err(diagnostics);
    }
    let rows = finish_formulas(&out, &state, &sheet.name);
    let mut xml = crate::sheet::fix_sheet_xml(&sheet.head, &state.map);
    xml.extend(rows);
    xml.extend(crate::sheet::fix_sheet_xml(&sheet.tail, &state.map));
    Ok((xml, state.map, diagnostics))
}

/// Replaces each formula mark with the formula, its references moved.
fn finish_formulas(out: &[u8], state: &State, sheet: &str) -> Vec<u8> {
    let mut result = Vec::with_capacity(out.len());
    let mut parts = out.split(|&b| b == MARK);
    if let Some(first) = parts.next() {
        result.extend_from_slice(first);
    }
    let mut parts = parts.peekable();
    while let Some(index) = parts.next() {
        let index: Option<usize> = std::str::from_utf8(index).ok().and_then(|i| i.parse().ok());
        if let Some((formula, copies)) = index.and_then(|i| state.formulas.get(i)) {
            let moved = state.map.move_formula(formula, sheet, true, copies);
            result.extend_from_slice(escape(&moved).as_bytes());
        }
        if let Some(text) = parts.next() {
            result.extend_from_slice(text);
        }
    }
    result
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl<'d> Renderer<'_, 'd> {
    fn items(&mut self, items: &'d [RowItem], state: &mut State) {
        for item in items {
            match item {
                RowItem::Row(row) => self.sheet_row(row, state),
                RowItem::Gap { start, count } => {
                    state.map.record(*start, *count, state.next, &state.copies);
                    state.next = state.next.saturating_add(*count);
                }
                RowItem::Each {
                    list,
                    item,
                    index,
                    body,
                    empty,
                    block,
                } => {
                    let items = self.list(list);
                    self.flush_problems(false);
                    if items.is_empty() {
                        self.items(empty, state);
                        continue;
                    }
                    for (i, value) in items.iter().enumerate() {
                        self.scope.frames.push(Frame {
                            item: value,
                            alias: item.as_deref(),
                            index_alias: index.as_deref(),
                            index: i,
                            length: items.len(),
                        });
                        state
                            .copies
                            .push((*block, u32::try_from(i).unwrap_or(u32::MAX)));
                        self.items(body, state);
                        state.copies.pop();
                        self.scope.frames.pop();
                    }
                }
                RowItem::If {
                    branches,
                    otherwise,
                    ..
                } => {
                    let branch = branches.iter().find(|b| self.scope.truthy(&b.cond));
                    self.flush_problems(false);
                    match branch {
                        Some(branch) => self.items(&branch.body, state),
                        None => self.items(otherwise, state),
                    }
                }
            }
        }
    }

    fn sheet_row(&mut self, row: &'d Row, state: &mut State) {
        if state.next > MAX_ROW {
            if !state.full {
                state.full = true;
                let message =
                    format!("the sheet would have more than {MAX_ROW} rows; the rest is left out");
                self.data_problem("W102", message);
            }
            return;
        }
        let number = state.next;
        state.next += 1;
        state.map.record(row.source, 1, number, &state.copies);
        self.out
            .extend_from_slice(format!("<row r=\"{number}\"").as_bytes());
        self.out.extend_from_slice(&row.attrs);
        if row.cells.is_empty() {
            self.out.extend_from_slice(b"/>");
            return;
        }
        self.out.push(b'>');
        for cell in &row.cells {
            self.sheet_cell(cell, number, state);
        }
        self.out.extend_from_slice(b"</row>");
    }

    fn sheet_cell(&mut self, cell: &'d Cell, row: u32, state: &mut State) {
        let name = format!("{}{row}", refs::column_name(cell.column));
        let open = |out: &mut Vec<u8>, kind: Option<&str>| {
            out.extend_from_slice(format!("<c r=\"{name}\"").as_bytes());
            out.extend_from_slice(&cell.attrs);
            if let Some(kind) = kind {
                out.extend_from_slice(format!(" t=\"{kind}\"").as_bytes());
            }
        };
        match &cell.value {
            CellValue::Raw { kind, inner } => {
                open(&mut self.out, kind.as_deref());
                self.close_cell(inner);
            }
            CellValue::Formula { attrs, array, text } => {
                open(&mut self.out, None);
                self.out.extend_from_slice(b"><f");
                self.out.extend_from_slice(attrs);
                if let Some(range) = array {
                    self.out.extend_from_slice(b" ref=\"");
                    self.mark(range, state);
                    self.out.push(b'"');
                }
                self.out.push(b'>');
                self.mark(text, state);
                self.out.extend_from_slice(b"</f></c>");
            }
            CellValue::Empty => {
                open(&mut self.out, None);
                self.out.extend_from_slice(b"/>");
            }
            CellValue::Text(nodes) => {
                let saved = std::mem::take(&mut self.out);
                self.nodes(nodes);
                let text = std::mem::replace(&mut self.out, saved);
                self.inline_string(open, &text);
            }
            CellValue::Value { expr, filters } => {
                let value = self.filtered(expr, filters).flatten();
                let computed =
                    filters.is_empty() && matches!(expr, Expr::Arith(..) | Expr::Aggregate { .. });
                match value {
                    Some(Value::Number(n)) => {
                        open(&mut self.out, None);
                        self.out
                            .extend_from_slice(format!("><v>{n}</v></c>").as_bytes());
                    }
                    Some(Value::String(s)) if computed && Decimal::parse(&s).is_some() => {
                        open(&mut self.out, None);
                        self.out
                            .extend_from_slice(format!("><v>{s}</v></c>").as_bytes());
                    }
                    Some(Value::Bool(b)) => {
                        open(&mut self.out, Some("b"));
                        self.out
                            .extend_from_slice(format!("><v>{}</v></c>", u8::from(b)).as_bytes());
                    }
                    value => {
                        let text = self.printable(expr, value);
                        let mut escaped = Vec::new();
                        super::text::write_plain(&mut escaped, &text);
                        self.inline_string(open, &escaped);
                    }
                }
                self.flush_problems(true);
            }
        }
    }

    fn close_cell(&mut self, inner: &[u8]) {
        if inner.is_empty() {
            self.out.extend_from_slice(b"/>");
        } else {
            self.out.push(b'>');
            self.out.extend_from_slice(inner);
            self.out.extend_from_slice(b"</c>");
        }
    }

    fn inline_string(&mut self, open: impl Fn(&mut Vec<u8>, Option<&str>), text: &[u8]) {
        if text.is_empty() {
            open(&mut self.out, None);
            self.out.extend_from_slice(b"/>");
            return;
        }
        open(&mut self.out, Some("inlineStr"));
        self.out
            .extend_from_slice(b"><is><t xml:space=\"preserve\">");
        self.out.extend_from_slice(text);
        self.out.extend_from_slice(b"</t></is></c>");
    }

    fn mark(&mut self, formula: &str, state: &mut State) {
        let index = state.formulas.len();
        state
            .formulas
            .push((formula.to_string(), state.copies.clone()));
        self.out.push(MARK);
        self.out.extend_from_slice(index.to_string().as_bytes());
        self.out.push(MARK);
    }
}
