//! References resolved to areas: cells and ranges, 3-D ranges across
//! sheets (`Jan:Mar!B2`), defined names, table references (`Sales[Qty]`,
//! `[@Qty]`), intersections (`B2:D4 C3:E5`) and the functions that return
//! a reference (`INDIRECT`, `OFFSET`).

use super::*;

/// A table of a worksheet (`xl/tables/tableN.xml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The name formulas use (`displayName`).
    pub name: String,
    pub sheet: usize,
    /// First and last row, headers and totals included.
    pub rows: (u32, u32),
    pub cols: (u32, u32),
    pub header_rows: u32,
    pub totals_rows: u32,
    pub columns: Vec<String>,
    /// The table has a filter: its hidden rows are filtered out.
    pub filtered: bool,
}

impl Table {
    /// Rows between the headers and the totals (none when they meet).
    fn data(&self) -> (u32, u32) {
        (
            self.rows.0.saturating_add(self.header_rows),
            self.rows.1.saturating_sub(self.totals_rows),
        )
    }

    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.rows.0..=self.rows.1).contains(&row) && (self.cols.0..=self.cols.1).contains(&col)
    }
}

/// The rows a table reference takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableRows {
    Data,
    All,
    Headers,
    Totals,
    ThisRow,
    HeadersData,
    DataTotals,
}

/// `Sales[[#Totals],[Qty]:[Price]]`, `[@Qty]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRef {
    /// None inside the table itself (`[@Qty]`).
    pub table: Option<String>,
    pub rows: TableRows,
    /// First and last column by name; None for every column.
    pub columns: Option<(String, String)>,
}

/// A block of cells on one sheet, or on a run of sheets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Area {
    pub sheets: (usize, usize),
    pub rows: (u32, u32),
    pub cols: (u32, u32),
}

impl Area {
    fn one_cell(&self) -> bool {
        self.sheets.0 == self.sheets.1 && self.rows.0 == self.rows.1 && self.cols.0 == self.cols.1
    }

    pub(super) fn height(&self) -> u32 {
        self.rows.1.saturating_add(1).saturating_sub(self.rows.0)
    }

    pub(super) fn width(&self) -> u32 {
        self.cols.1.saturating_add(1).saturating_sub(self.cols.0)
    }

    /// Fails for an area too large to read cell by cell.
    pub(super) fn check_size(&self) -> Res<()> {
        let sheets = (self.sheets.1 - self.sheets.0 + 1) as u64;
        let cells = sheets * u64::from(self.height()) * u64::from(self.width());
        if cells > MAX_AREA_CELLS {
            return Err(Unsupported("range too large".to_string()));
        }
        Ok(())
    }
}

/// What an expression points at: cells, or (not being a reference) a value.
pub(super) enum Target {
    Area(Area),
    Value(Arg),
}

/// Most cells one area may hold.
const MAX_AREA_CELLS: u64 = 1_000_000;
/// The last row and column Excel has.
const LAST_ROW: u32 = 1_048_575;
const LAST_COL: u32 = 16_383;

pub(super) fn is_3d(r: &Ref) -> bool {
    r.sheet.as_deref().is_some_and(|s| s.contains(':'))
}

pub(super) fn returns_reference(name: &str) -> bool {
    matches!(name, "INDIRECT" | "OFFSET")
}

pub(super) fn is_reference(expr: &Expr) -> bool {
    match expr {
        Expr::Ref(_)
        | Expr::Range(..)
        | Expr::Name { .. }
        | Expr::Intersect(..)
        | Expr::Table(_) => true,
        Expr::Call(name, _) => returns_reference(name),
        _ => false,
    }
}

impl<B: Book> Evaluator<'_, B> {
    /// What a reference points at, or the value of any other expression.
    pub(super) fn target(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Target> {
        let area = match expr {
            Expr::Ref(r) => Area {
                sheets: self.sheets_of(r, sheet)?,
                rows: (r.row, r.row),
                cols: (r.col, r.col),
            },
            Expr::Range(a, b) => {
                let sheets = self.sheets_of(a, sheet)?;
                let (last_row, last_col) = (sheets.0..=sheets.1)
                    .map(|s| self.book.extent(s))
                    .fold((0, 0), |m, e| (m.0.max(e.0), m.1.max(e.1)));
                // Whole rows or columns (`u32::MAX`) end at the last used one.
                let lo = |x: u32, y: u32| if x.min(y) == u32::MAX { 0 } else { x.min(y) };
                let hi = |x: u32, y: u32, last: u32| {
                    if x.max(y) == u32::MAX { last } else { x.max(y) }
                };
                Area {
                    sheets,
                    rows: (lo(a.row, b.row), hi(a.row, b.row, last_row)),
                    cols: (lo(a.col, b.col), hi(a.col, b.col, last_col)),
                }
            }
            Expr::Name { name, sheet: of } => {
                let scope = match of {
                    Some(of) => self.sheet_named(of)?,
                    None => sheet,
                };
                return self.name_target(name, scope, sheet, at);
            }
            Expr::Intersect(a, b) => return self.intersection(a, b, sheet, at),
            Expr::Table(t) => match self.table_area(t, sheet, at)? {
                Ok(area) => area,
                Err(e) => return Ok(Target::Value(Arg::Scalar(e))),
            },
            Expr::Call(name, args) if name == "INDIRECT" => return self.indirect(args, sheet, at),
            Expr::Call(name, args) if name == "OFFSET" => return self.offset(args, sheet, at),
            _ => return Ok(Target::Value(self.arg(expr, sheet, at)?)),
        };
        Ok(Target::Area(area))
    }

    /// The values of an area, row by row (sheet after sheet for 3-D).
    pub(super) fn area(&mut self, area: &Area) -> Res<Arg> {
        if area.rows.1 < area.rows.0 || area.cols.1 < area.cols.0 {
            return Ok(Arg::Range(Vec::new(), 0));
        }
        area.check_size()?;
        let mut values = Vec::new();
        for s in area.sheets.0..=area.sheets.1 {
            for row in area.rows.0..=area.rows.1 {
                for col in area.cols.0..=area.cols.1 {
                    values.push(self.cell(s, row, col)?);
                }
            }
        }
        Ok(Arg::Range(values, area.width() as usize))
    }

    /// The one value of an area where a formula expects one: the cell
    /// itself, or the cell of a row or column in the formula's own row or
    /// column (implicit intersection). Anything else would spill or show
    /// `#VALUE!` depending on the Excel version, so it is unsupported.
    pub(super) fn intersect(&mut self, area: &Area, at: (u32, u32)) -> Res<Value> {
        let s = area.sheets.0;
        if area.one_cell() {
            return self.cell(s, area.rows.0, area.cols.0);
        }
        if area.sheets.0 == area.sheets.1 {
            if area.width() == 1 && (area.rows.0..=area.rows.1).contains(&at.0) {
                return self.cell(s, at.0, area.cols.0);
            }
            if area.height() == 1 && (area.cols.0..=area.cols.1).contains(&at.1) {
                return self.cell(s, area.rows.0, at.1);
            }
        }
        Err(Unsupported(
            "a range where a single value is expected".to_string(),
        ))
    }

    /// The first and last sheet a reference is on.
    fn sheets_of(&self, r: &Ref, current: usize) -> Res<(usize, usize)> {
        match r.sheet.as_deref() {
            None => Ok((current, current)),
            Some(name) => match name.split_once(':') {
                Some((first, last)) => {
                    let (a, b) = (self.sheet_named(first)?, self.sheet_named(last)?);
                    Ok((a.min(b), a.max(b)))
                }
                None => {
                    let s = self.sheet_named(name)?;
                    Ok((s, s))
                }
            },
        }
    }

    /// Runs `f` one level deeper into names and `INDIRECT`s.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.names >= MAX_NAME_DEPTH {
            return Err(Unsupported(
                "names or INDIRECT referring to each other too deeply".to_string(),
            ));
        }
        self.names += 1;
        let result = f(self);
        self.names -= 1;
        result
    }

    /// The cells two references share; `#NULL!` when none.
    fn intersection(&mut self, a: &Expr, b: &Expr, sheet: usize, at: (u32, u32)) -> Res<Target> {
        let (a, b) = match (self.target(a, sheet, at)?, self.target(b, sheet, at)?) {
            (Target::Area(a), Target::Area(b)) => (a, b),
            (Target::Value(Arg::Scalar(Value::Error(e))), _)
            | (_, Target::Value(Arg::Scalar(Value::Error(e)))) => {
                return Ok(Target::Value(Arg::Scalar(Value::Error(e))));
            }
            _ => return Ok(Target::Value(Arg::Scalar(Value::Error("#VALUE!")))),
        };
        fn overlap<T: Ord>(x: (T, T), y: (T, T)) -> (T, T) {
            (x.0.max(y.0), x.1.min(y.1))
        }
        let area = Area {
            sheets: overlap(a.sheets, b.sheets),
            rows: overlap(a.rows, b.rows),
            cols: overlap(a.cols, b.cols),
        };
        if area.sheets.0 > area.sheets.1 || area.rows.0 > area.rows.1 || area.cols.0 > area.cols.1 {
            return Ok(Target::Value(Arg::Scalar(Value::Error("#NULL!"))));
        }
        Ok(Target::Area(area))
    }

    /// What a defined name refers to, looked up on sheet `scope` (its own
    /// names first) and evaluated for the formula's cell; a name the
    /// workbook does not define is `#NAME?`, as in Excel.
    fn name_target(
        &mut self,
        name: &str,
        scope: usize,
        sheet: usize,
        at: (u32, u32),
    ) -> Res<Target> {
        let Some(text) = self.book.name(name, scope) else {
            // A table's name alone is its data.
            if self.book.table(name).is_some() {
                let whole = TableRef {
                    table: Some(name.to_string()),
                    rows: TableRows::Data,
                    columns: None,
                };
                return self.target(&Expr::Table(whole), sheet, at);
            }
            return Ok(Target::Value(Arg::Scalar(Value::Error("#NAME?"))));
        };
        let parsed = parse(text, (0, 0))?;
        self.nested(|ev| ev.target(&parsed, sheet, at))
    }

    fn table_area(&self, t: &TableRef, sheet: usize, at: (u32, u32)) -> Res<Result<Area, Value>> {
        let table = match &t.table {
            Some(name) => self
                .book
                .table(name)
                .ok_or_else(|| Unsupported(format!("table {name}")))?,
            None => match self.book.table_at(sheet, at.0, at.1) {
                Some(table) => table,
                None => return Ok(Err(Value::Error("#REF!"))),
            },
        };
        let column = |name: &str| {
            table
                .columns
                .iter()
                .position(|c| c.trim().eq_ignore_ascii_case(name.trim()))
                .map(|i| table.cols.0 + i as u32)
        };
        let cols = match &t.columns {
            None => table.cols,
            Some((first, last)) => match (column(first), column(last)) {
                (Some(a), Some(b)) => (a.min(b), a.max(b)),
                _ => return Ok(Err(Value::Error("#REF!"))),
            },
        };
        let data = table.data();
        let rows = match t.rows {
            TableRows::Data => data,
            TableRows::All => table.rows,
            TableRows::HeadersData => (table.rows.0, data.1),
            TableRows::DataTotals => (data.0, table.rows.1),
            TableRows::Headers if table.header_rows == 0 => return Ok(Err(Value::Error("#REF!"))),
            TableRows::Headers => (table.rows.0, table.rows.0),
            TableRows::Totals if table.totals_rows == 0 => return Ok(Err(Value::Error("#REF!"))),
            TableRows::Totals => (table.rows.1, table.rows.1),
            TableRows::ThisRow => {
                if table.sheet != sheet || !(data.0..=data.1).contains(&at.0) {
                    return Ok(Err(Value::Error("#VALUE!")));
                }
                (at.0, at.0)
            }
        };
        Ok(Ok(Area {
            sheets: (table.sheet, table.sheet),
            rows,
            cols,
        }))
    }

    /// `INDIRECT("Sheet2!B" & n)`: the reference a text spells.
    fn indirect(&mut self, args: &[Expr], sheet: usize, at: (u32, u32)) -> Res<Target> {
        if !(1..=2).contains(&args.len()) {
            return Err(Unsupported(format!(
                "INDIRECT with {} arguments",
                args.len()
            )));
        }
        if let Some(a1) = args.get(1) {
            match to_bool(&self.scalar(a1, sheet, at)?) {
                Ok(true) => {}
                Ok(false) => return Err(Unsupported("INDIRECT with R1C1 text".to_string())),
                Err(e) => return Ok(Target::Value(Arg::Scalar(e))),
            }
        }
        let text = match to_text(&self.scalar(&args[0], sheet, at)?) {
            Ok(text) => text,
            Err(e) => return Ok(Target::Value(Arg::Scalar(e))),
        };
        let known =
            |name: &str| self.book.name(name, sheet).is_some() || self.book.table(name).is_some();
        let reference = match parse(text.trim(), (0, 0)) {
            Ok(Expr::Name { name, sheet: None }) if !known(&name) => None,
            Ok(expr) if is_reference(&expr) => Some(expr),
            _ => None,
        };
        let Some(reference) = reference else {
            return Ok(Target::Value(Arg::Scalar(Value::Error("#REF!"))));
        };
        self.nested(|ev| ev.target(&reference, sheet, at))
    }

    /// `OFFSET(base, rows, cols, [height], [width])`.
    fn offset(&mut self, args: &[Expr], sheet: usize, at: (u32, u32)) -> Res<Target> {
        if !(3..=5).contains(&args.len()) {
            return Err(Unsupported(format!("OFFSET with {} arguments", args.len())));
        }
        let Target::Area(base) = self.target(&args[0], sheet, at)? else {
            return Ok(Target::Value(Arg::Scalar(Value::Error("#VALUE!"))));
        };
        let mut numbers = [0.0; 4];
        for (i, slot) in numbers.iter_mut().enumerate() {
            *slot = match args.get(i + 1) {
                None | Some(Expr::Missing) if i >= 2 => {
                    f64::from(if i == 2 { base.height() } else { base.width() })
                }
                None | Some(Expr::Missing) => 0.0,
                Some(e) => match to_number(&self.scalar(e, sheet, at)?) {
                    Ok(n) => n.trunc(),
                    Err(e) => return Ok(Target::Value(Arg::Scalar(e))),
                },
            };
        }
        let [down, right, height, width] = numbers;
        let row = f64::from(base.rows.0) + down;
        let col = f64::from(base.cols.0) + right;
        let last_row = row + height - 1.0;
        let last_col = col + width - 1.0;
        if height < 1.0
            || width < 1.0
            || row < 0.0
            || col < 0.0
            || last_row > f64::from(LAST_ROW)
            || last_col > f64::from(LAST_COL)
        {
            return Ok(Target::Value(Arg::Scalar(Value::Error("#REF!"))));
        }
        Ok(Target::Area(Area {
            sheets: base.sheets,
            rows: (row as u32, last_row as u32),
            cols: (col as u32, last_col as u32),
        }))
    }
}
