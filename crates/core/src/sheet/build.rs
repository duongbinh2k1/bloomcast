//! Compiling a workbook: tags found in cell text, row blocks resolved,
//! cells turned into [`CellValue`]s.

use bloomcast_ooxml::Package;

use super::read::{self, SourceCell, Worksheet, get, write_attributes};
use super::{Cell, CellValue, Row, RowItem, Sheet, SheetBranch};
use crate::ir::{Branch, Node, Scope};
use crate::normalize::Delimiters;
use crate::syntax::{Expr, ParsedTag, Tag, blocks, parse_tag, unknown_formatters};
use crate::{CoreError, Diagnostic, Location};

/// Compiles every worksheet holding tags. Diagnostics hold errors and warnings.
pub(crate) fn compile(
    package: &Package,
    workbook: &str,
    delimiters: &Delimiters,
    formatters: &[&str],
) -> Result<(Vec<Sheet>, Vec<Diagnostic>), CoreError> {
    let strings = read::shared_strings(package, workbook)?;
    let mut sheets = Vec::new();
    let mut diagnostics = Vec::new();
    for (name, part) in read::sheets(package, workbook)? {
        let xml = package.part(&part).unwrap_or_default();
        let Some(mut worksheet) = read::worksheet(&part, xml, &strings)? else {
            continue;
        };
        let builder = Builder {
            part: &part,
            delimiters,
            formatters,
        };
        let Some(cells) = builder.parse(&worksheet, &mut diagnostics) else {
            continue; // no tags: the sheet is copied as is
        };
        if diagnostics.iter().any(Diagnostic::is_error) {
            continue;
        }
        read::unshare_formulas(&mut worksheet);
        let mut used: Vec<usize> = worksheet
            .rows
            .iter()
            .zip(&cells)
            .flat_map(|(row, tags)| row.cells.iter().zip(tags))
            .filter(|(_, tags)| {
                !tags.row_level.is_empty()
                    || tags.content.iter().any(|p| matches!(p, Piece::Tag(_)))
            })
            .filter_map(|(cell, _)| cell.shared)
            .collect();
        used.sort_unstable();
        used.dedup();
        match builder.rows(&worksheet, &cells) {
            Ok(rows) => sheets.push(Sheet {
                part: part.clone(),
                name,
                head: worksheet.head,
                last_row: worksheet.rows.last().map_or(0, |r| r.number),
                rows,
                tail: worksheet.tail,
                strings: used,
            }),
            Err(errors) => diagnostics.extend(errors),
        }
    }
    Ok((sheets, diagnostics))
}

/// A piece of a cell's text.
#[derive(Debug, Clone)]
enum Piece {
    Text(String),
    Tag(Box<ParsedTag>),
}

/// Tags of a cell: what stays in the cell and the row-level block tags.
#[derive(Debug, Default)]
struct CellTags {
    content: Vec<Piece>,
    row_level: Vec<ParsedTag>,
}

struct Builder<'a> {
    part: &'a str,
    delimiters: &'a Delimiters,
    formatters: &'a [&'a str],
}

fn location(part: &str, cell: &str) -> Location {
    Location {
        part: part.to_string(),
        paragraph: 0,
        table: None,
        snippet: format!("cell {cell}"),
    }
}

fn escape(text: &str) -> Vec<u8> {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out.into_bytes()
}

impl Builder<'_> {
    fn error(&self, cell: &str, code: &'static str, message: String) -> Diagnostic {
        Diagnostic {
            code,
            message,
            location: location(self.part, cell),
        }
    }

    /// Splits text into pieces; tags are parsed and checked.
    fn pieces(&self, cell: &str, text: &str, diagnostics: &mut Vec<Diagnostic>) -> Vec<Piece> {
        let (open, close) = (self.delimiters.open(), self.delimiters.close());
        let mut pieces = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find(open) {
            let Some(length) = rest[start + open.len()..].find(close) else {
                break;
            };
            if start > 0 {
                pieces.push(Piece::Text(rest[..start].to_string()));
            }
            let end = start + open.len() + length + close.len();
            let source = &rest[start..end];
            let inner = &source[open.len()..source.len() - close.len()];
            let location = location(self.part, cell);
            match parse_tag(inner) {
                Ok(tag) => {
                    diagnostics.extend(unknown_formatters(
                        &tag,
                        source,
                        &location,
                        self.formatters,
                    ));
                    let unsupported = match &tag {
                        Tag::Image { .. } => Some("pictures and codes"),
                        Tag::RichText(_) => Some("rich text"),
                        Tag::PageBreak => Some("page breaks"),
                        Tag::Partial(_) => Some("sub-templates"),
                        _ => None,
                    };
                    let options = match &tag {
                        Tag::Each { options, .. }
                        | Tag::If { options, .. }
                        | Tag::Unless { options, .. } => options.first(),
                        _ => None,
                    };
                    if let Some(what) = unsupported {
                        diagnostics.push(self.error(
                            cell,
                            "E006",
                            format!("{source}: {what} are not supported in spreadsheets yet"),
                        ));
                    } else if let Some(option) = options {
                        diagnostics.push(self.error(cell, "E005", format!("{source}: the {}= option does not apply in spreadsheets (blocks cover the rows from the opening tag's row to the closing tag's)", option.name)));
                    } else {
                        pieces.push(Piece::Tag(Box::new(ParsedTag {
                            tag,
                            text: source.to_string(),
                            range: 0..0,
                            location,
                        })));
                    }
                }
                Err(err) => diagnostics.push(self.error(
                    cell,
                    "E001",
                    format!("Invalid tag {source}: {err}"),
                )),
            }
            rest = &rest[end..];
        }
        if !rest.is_empty() {
            pieces.push(Piece::Text(rest.to_string()));
        }
        pieces
    }

    /// Tags of every cell, by row and cell; `None` when the sheet has none.
    fn parse(
        &self,
        sheet: &Worksheet,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Vec<Vec<CellTags>>> {
        let open = self.delimiters.open();
        let mut any = false;
        let mut all_tags = Vec::new();
        let mut rows = Vec::new();
        for row in &sheet.rows {
            let mut cells = Vec::new();
            for cell in &row.cells {
                let text = cell.text.as_deref().filter(|t| t.contains(open));
                let pieces = match text {
                    Some(text) => self.pieces(&cell.name(), text, diagnostics),
                    None => Vec::new(),
                };
                any |= pieces.iter().any(|p| matches!(p, Piece::Tag(_)));
                all_tags.extend(pieces.iter().filter_map(|p| match p {
                    Piece::Tag(t) => Some((**t).clone()),
                    Piece::Text(_) => None,
                }));
                cells.push(split_cell(pieces));
            }
            rows.push(cells);
        }
        if !any && !diagnostics.iter().any(|d| d.location.part == self.part) {
            return None;
        }
        diagnostics.extend(blocks::check(&all_tags, open, self.delimiters.close()));
        Some(rows)
    }

    fn rows(
        &self,
        sheet: &Worksheet,
        tags: &[Vec<CellTags>],
    ) -> Result<Vec<RowItem>, Vec<Diagnostic>> {
        let mut tree = Tree::default();
        let mut previous = 0;
        for (row, cell_tags) in sheet.rows.iter().zip(tags) {
            if row.number > previous + 1 {
                tree.current().push(RowItem::Gap {
                    start: previous + 1,
                    count: row.number - previous - 1,
                });
            }
            previous = row.number;
            let cells: Vec<Cell> = row
                .cells
                .iter()
                .zip(cell_tags)
                .map(|(cell, tags)| cell_value(cell, tags))
                .collect();
            let events: Vec<&ParsedTag> =
                cell_tags.iter().flat_map(|c| c.row_level.iter()).collect();
            let marker = !events.is_empty() && cells.iter().all(is_blank);
            let mut built = Some(Row {
                source: row.number,
                attrs: write_attributes(&row.attrs, &[]),
                cells,
            });
            for event in events {
                let placed = built.is_none();
                match &event.tag {
                    Tag::Close(_) => {
                        tree.place(built.take(), marker);
                        tree.close();
                    }
                    _ if placed => {
                        return Err(vec![self.error(
                            event.location.snippet.trim_start_matches("cell "),
                            "E005",
                            format!("{}: a row cannot close a block and then open another one; put these tags in separate rows", event.text),
                        )]);
                    }
                    Tag::Else => tree.branch(None),
                    Tag::ElseIf(cond) => tree.branch(Some(cond.clone())),
                    tag => tree.open(tag.clone()),
                }
            }
            tree.place(built.take(), marker);
        }
        Ok(tree.finish())
    }
}

/// Separates the block tags a cell opens or closes without the other end
/// (row-level blocks) from the cell's own content.
fn split_cell(pieces: Vec<Piece>) -> CellTags {
    // For each piece: whether it is a row-level block tag.
    let mut row_level = vec![false; pieces.len()];
    let mut stack: Vec<(usize, Vec<usize>)> = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        let Piece::Tag(tag) = piece else { continue };
        match &tag.tag {
            Tag::Each { .. } | Tag::If { .. } | Tag::Unless { .. } => stack.push((i, Vec::new())),
            Tag::Else | Tag::ElseIf(_) => match stack.last_mut() {
                Some((_, elses)) => elses.push(i),
                None => row_level[i] = true,
            },
            Tag::Close(_) if stack.pop().is_none() => row_level[i] = true,
            _ => {}
        }
    }
    for (open, elses) in stack {
        row_level[open] = true;
        for i in elses {
            row_level[i] = true;
        }
    }
    let mut out = CellTags::default();
    for (piece, row) in pieces.into_iter().zip(row_level) {
        match piece {
            Piece::Tag(tag) if row => out.row_level.push(*tag),
            piece => out.content.push(piece),
        }
    }
    out
}

fn is_blank(cell: &Cell) -> bool {
    match &cell.value {
        CellValue::Empty => true,
        CellValue::Raw { inner, .. } => inner.is_empty(),
        _ => false,
    }
}

/// What a cell holds once its row-level tags are taken out.
fn cell_value(cell: &SourceCell, tags: &CellTags) -> Cell {
    let skip: &[&str] = &["t"];
    if let Some(formula) = &cell.formula {
        let array = (get(&formula.attrs, "t") == Some("array"))
            .then(|| get(&formula.attrs, "ref").map(str::to_string))
            .flatten();
        let skip_f: &[&str] = if array.is_some() { &["ref"] } else { &[] };
        return Cell {
            column: cell.column,
            attrs: write_attributes(&cell.attrs, skip),
            value: CellValue::Formula {
                attrs: write_attributes(&formula.attrs, skip_f),
                array,
                text: formula.text.clone(),
            },
        };
    }
    let had_tags =
        !tags.row_level.is_empty() || tags.content.iter().any(|p| matches!(p, Piece::Tag(_)));
    if !had_tags {
        return Cell {
            column: cell.column,
            attrs: write_attributes(&cell.attrs, skip),
            value: CellValue::Raw {
                kind: cell.kind().map(str::to_string),
                inner: cell.inner.clone(),
            },
        };
    }
    let nodes = content_nodes(&tags.content);
    let value = match nodes.as_slice() {
        [] => CellValue::Empty,
        [Node::Output { expr, filters }] => CellValue::Value {
            expr: expr.clone(),
            filters: filters.clone(),
        },
        _ => CellValue::Text(nodes),
    };
    Cell {
        column: cell.column,
        attrs: write_attributes(&cell.attrs, skip),
        value,
    }
}

/// A cell's own text and tags as nodes (blocks inside it are inline).
fn content_nodes(pieces: &[Piece]) -> Vec<Node> {
    struct Open {
        tag: Tag,
        branches: Vec<(Option<Expr>, Vec<Node>)>,
    }
    let mut root = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    for piece in pieces {
        let current = match stack.last_mut() {
            Some(open) => &mut open.branches.last_mut().expect("a block has a branch").1,
            None => &mut root,
        };
        match piece {
            Piece::Text(text) => current.push(Node::Static(escape(text))),
            Piece::Tag(parsed) => match &parsed.tag {
                Tag::Output { expr, filters } => current.push(Node::Output {
                    expr: expr.clone(),
                    filters: filters.clone(),
                }),
                Tag::Each { .. } | Tag::If { .. } | Tag::Unless { .. } => {
                    let cond = match &parsed.tag {
                        Tag::If { cond, .. } => Some(cond.clone()),
                        Tag::Unless { cond, .. } => Some(Expr::Not(Box::new(cond.clone()))),
                        _ => None,
                    };
                    stack.push(Open {
                        tag: parsed.tag.clone(),
                        branches: vec![(cond, Vec::new())],
                    });
                }
                Tag::Else | Tag::ElseIf(_) => {
                    if let Some(open) = stack.last_mut() {
                        let cond = match &parsed.tag {
                            Tag::ElseIf(cond) => Some(cond.clone()),
                            _ => None,
                        };
                        open.branches.push((cond, Vec::new()));
                    }
                }
                Tag::Close(_) => {
                    let Some(open) = stack.pop() else { continue };
                    let node = block_node(open.tag, open.branches, |body| body, Scope::Inline);
                    match stack.last_mut() {
                        Some(outer) => outer
                            .branches
                            .last_mut()
                            .expect("a block has a branch")
                            .1
                            .push(node),
                        None => root.push(node),
                    }
                }
                _ => {} // comments
            },
        }
    }
    // Merge adjacent text.
    let mut merged: Vec<Node> = Vec::new();
    for node in root {
        match (merged.last_mut(), node) {
            (Some(Node::Static(a)), Node::Static(b)) => a.extend(b),
            (_, node) => merged.push(node),
        }
    }
    merged
}

/// The node of a closed block (`branches[0]` holds the opening tag's body).
fn block_node<T>(
    tag: Tag,
    branches: Vec<(Option<Expr>, Vec<T>)>,
    convert: impl Fn(Vec<T>) -> Vec<Node>,
    scope: Scope,
) -> Node {
    let mut branches = branches.into_iter();
    let (_, body) = branches.next().unwrap_or((None, Vec::new()));
    match tag {
        Tag::Each {
            list, item, index, ..
        } => Node::Each {
            list,
            item,
            index,
            scope,
            body: convert(body),
            empty: branches.next().map(|(_, b)| convert(b)).unwrap_or_default(),
            merge: None,
        },
        tag => {
            let first = match tag {
                Tag::If { cond, .. } => cond,
                Tag::Unless { cond, .. } => Expr::Not(Box::new(cond)),
                _ => Expr::Literal(crate::syntax::Literal::Bool(false)),
            };
            let mut list = vec![Branch {
                cond: first,
                body: convert(body),
            }];
            let mut otherwise = Vec::new();
            for (cond, body) in branches {
                match cond {
                    Some(cond) => list.push(Branch {
                        cond,
                        body: convert(body),
                    }),
                    None => otherwise = convert(body),
                }
            }
            Node::If {
                scope,
                branches: list,
                otherwise,
            }
        }
    }
}

/// A block's branches so far: the condition (none for `else`) and rows.
type Branches = Vec<(Option<Expr>, Vec<RowItem>)>;

/// Row blocks being built.
#[derive(Default)]
struct Tree {
    root: Vec<RowItem>,
    stack: Vec<(Tag, u32, Branches)>,
    blocks: u32,
}

impl Tree {
    fn current(&mut self) -> &mut Vec<RowItem> {
        match self.stack.last_mut() {
            Some((_, _, branches)) => &mut branches.last_mut().expect("a block has a branch").1,
            None => &mut self.root,
        }
    }

    fn place(&mut self, row: Option<Row>, marker: bool) {
        if let Some(row) = row.filter(|_| !marker) {
            self.current().push(RowItem::Row(row));
        }
    }

    fn open(&mut self, tag: Tag) {
        let cond = match &tag {
            Tag::If { cond, .. } => Some(cond.clone()),
            Tag::Unless { cond, .. } => Some(Expr::Not(Box::new(cond.clone()))),
            _ => None,
        };
        self.stack
            .push((tag, self.blocks, vec![(cond, Vec::new())]));
        self.blocks += 1;
    }

    fn branch(&mut self, cond: Option<Expr>) {
        if let Some((_, _, branches)) = self.stack.last_mut() {
            branches.push((cond, Vec::new()));
        }
    }

    fn close(&mut self) {
        let Some((tag, block, branches)) = self.stack.pop() else {
            return;
        };
        let mut branches = branches.into_iter();
        let (first_cond, body) = branches.next().unwrap_or((None, Vec::new()));
        let item = match tag {
            Tag::Each {
                list, item, index, ..
            } => RowItem::Each {
                list,
                item,
                index,
                body,
                empty: branches.next().map(|(_, b)| b).unwrap_or_default(),
                block,
            },
            _ => {
                let mut list = vec![SheetBranch {
                    cond: first_cond.unwrap_or(Expr::Literal(crate::syntax::Literal::Bool(false))),
                    body,
                }];
                let mut otherwise = Vec::new();
                for (cond, body) in branches {
                    match cond {
                        Some(cond) => list.push(SheetBranch { cond, body }),
                        None => otherwise = body,
                    }
                }
                RowItem::If {
                    branches: list,
                    otherwise,
                    block,
                }
            }
        };
        self.current().push(item);
    }

    fn finish(mut self) -> Vec<RowItem> {
        while !self.stack.is_empty() {
            self.close();
        }
        self.root
    }
}
