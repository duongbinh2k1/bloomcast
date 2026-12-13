//! A1 references in formulas and attributes: finding them, shifting them
//! (to unshare a shared formula) and moving them to the rows a render
//! produced (`RowMap`).

use std::collections::BTreeMap;
/// Largest row and column of a worksheet.
pub(crate) const MAX_ROW: u32 = 1_048_576;
pub(crate) const MAX_COLUMN: u32 = 16_384;

/// One end of a reference: a column, a row, or both (`$` marks absolute).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct End {
    pub column: Option<(u32, bool)>,
    pub row: Option<(u32, bool)>,
}

/// A reference found in a formula: `A1`, `$B$2:C9`, `3:5`, `A:C`, with an
/// optional sheet prefix (unquoted name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reference {
    pub sheet: Option<String>,
    pub first: End,
    pub last: Option<End>,
}

pub(crate) fn column_name(mut column: u32) -> String {
    let mut name = Vec::new();
    while column > 0 {
        let rem = (column - 1) % 26;
        name.push(b'A' + u8::try_from(rem).unwrap_or(0));
        column = (column - 1) / 26;
    }
    name.reverse();
    String::from_utf8(name).unwrap_or_default()
}

fn column_number(letters: &str) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let n = letters.bytes().try_fold(0u32, |acc, b| {
        b.is_ascii_alphabetic()
            .then(|| acc * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1))
    })?;
    (n <= MAX_COLUMN).then_some(n)
}

/// `B12` → (2, 12).
pub(crate) fn parse_cell(text: &str) -> Option<(u32, u32)> {
    let split = text.find(|c: char| c.is_ascii_digit())?;
    let column = column_number(&text[..split])?;
    let row: u32 = text[split..].parse().ok()?;
    (1..=MAX_ROW).contains(&row).then_some((column, row))
}

impl End {
    fn write(&self, out: &mut String) {
        if let Some((column, absolute)) = self.column {
            if absolute {
                out.push('$');
            }
            out.push_str(&column_name(column));
        }
        if let Some((row, absolute)) = self.row {
            if absolute {
                out.push('$');
            }
            out.push_str(&row.to_string());
        }
    }
}

impl Reference {
    /// The reference without its sheet prefix.
    pub fn local(&self) -> String {
        let mut out = String::new();
        self.first.write(&mut out);
        if let Some(last) = &self.last {
            out.push(':');
            last.write(&mut out);
        }
        out
    }
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?')
}

/// Reads one end at `at`: `$A$1`, `A1`, `A`, `1` (as allowed by `kinds`).
fn read_end(chars: &[char], at: usize) -> Option<(End, usize)> {
    let mut i = at;
    let mut end = End {
        column: None,
        row: None,
    };
    let column_abs = chars.get(i) == Some(&'$');
    let start = i + usize::from(column_abs);
    let mut j = start;
    while j < chars.len() && chars[j].is_ascii_alphabetic() {
        j += 1;
    }
    if j > start {
        let letters: String = chars[start..j].iter().collect();
        end.column = Some((column_number(&letters)?, column_abs));
        i = j;
    }
    let row_abs = chars.get(i) == Some(&'$');
    let start = i + usize::from(row_abs);
    let mut j = start;
    while j < chars.len() && chars[j].is_ascii_digit() {
        j += 1;
    }
    if j > start {
        let digits: String = chars[start..j].iter().collect();
        let row: u32 = digits.parse().ok()?;
        if !(1..=MAX_ROW).contains(&row) {
            return None;
        }
        end.row = Some((row, row_abs));
        i = j;
    } else if end.column.is_none() || row_abs || (column_abs && end.column.is_none()) {
        return None;
    }
    Some((end, i))
}

/// A reference starting at `at` (after any sheet prefix), and where it ends.
fn read_reference(chars: &[char], at: usize) -> Option<(End, Option<End>, usize)> {
    let (first, mut i) = read_end(chars, at)?;
    let mut last = None;
    if chars.get(i) == Some(&':')
        && let Some((end, next)) = read_end(chars, i + 1)
    {
        let same_kind = end.column.is_some() == first.column.is_some()
            && end.row.is_some() == first.row.is_some();
        if same_kind {
            last = Some(end);
            i = next;
        }
    }
    // A cell alone must have both parts; `A:C` and `1:3` need both ends.
    let complete = first.column.is_some() && first.row.is_some();
    if !complete && last.is_none() {
        return None;
    }
    // Followed by a name character or `(`: part of a name or a function.
    if chars
        .get(i)
        .is_some_and(|&c| is_name_char(c) || c == '(' || c == '!')
    {
        return None;
    }
    Some((first, last, i))
}

/// A sheet prefix at `at`: `'My sheet'!` or `Sheet1!`; the name and the
/// position after the `!`.
fn read_prefix(chars: &[char], at: usize) -> Option<(String, usize)> {
    if chars.get(at) == Some(&'\'') {
        let mut name = String::new();
        let mut i = at + 1;
        loop {
            match chars.get(i)? {
                '\'' if chars.get(i + 1) == Some(&'\'') => {
                    name.push('\'');
                    i += 2;
                }
                '\'' => break,
                &c => {
                    name.push(c);
                    i += 1;
                }
            }
        }
        return (chars.get(i + 1) == Some(&'!')).then_some((name, i + 2));
    }
    let mut i = at;
    while i < chars.len() && is_name_char(chars[i]) {
        i += 1;
    }
    (i > at && chars.get(i) == Some(&'!')).then(|| (chars[at..i].iter().collect(), i + 1))
}

/// Rewrites every reference of a formula: `f` returns its replacement
/// (without the prefix, which is kept) or `None` to keep it. Strings,
/// structured references (`Table[Column]`) and names are left alone.
pub(crate) fn rewrite(formula: &str, mut f: impl FnMut(&Reference) -> Option<String>) -> String {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            out.extend(&chars[start..i]);
            continue;
        }
        if c == '[' {
            let start = i;
            let mut depth = 0;
            while i < chars.len() {
                match chars[i] {
                    '[' => depth += 1,
                    ']' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            out.extend(&chars[start..i]);
            continue;
        }
        let boundary = i == 0 || !(is_name_char(chars[i - 1]) || chars[i - 1] == '$');
        if boundary && (c == '\'' || c == '$' || is_name_char(c)) {
            let (sheet, body) = match read_prefix(&chars, i) {
                Some((name, after)) => (Some(name), after),
                None => (None, i),
            };
            if let Some((first, last, end)) = read_reference(&chars, body) {
                let reference = Reference { sheet, first, last };
                out.extend(&chars[i..body]);
                match f(&reference) {
                    Some(text) => out.push_str(&text),
                    None => out.extend(&chars[body..end]),
                }
                i = end;
                continue;
            }
            if c == '\'' {
                // A quoted name that is not a sheet prefix: copy it whole.
                let start = i;
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i = (i + 1).min(chars.len());
                out.extend(&chars[start..i]);
                continue;
            }
            // A name or number: copy it whole so its tail is not read as a reference.
            let start = i;
            while i < chars.len() && (is_name_char(chars[i]) || chars[i] == '$') {
                i += 1;
            }
            out.extend(&chars[start..i.max(start + 1)]);
            i = i.max(start + 1);
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// The formula of a shared formula's member cell: relative parts moved by
/// `rows` and `columns` (Excel's fill rule).
pub(crate) fn shift(formula: &str, rows: i64, columns: i64) -> String {
    let move_end = |end: End| -> Option<End> {
        let moved = |value: (u32, bool), by: i64, max: u32| -> Option<(u32, bool)> {
            if value.1 {
                return Some(value);
            }
            let n = i64::from(value.0) + by;
            (1..=i64::from(max))
                .contains(&n)
                .then(|| (u32::try_from(n).unwrap_or(1), false))
        };
        Some(End {
            column: match end.column {
                Some(c) => Some(moved(c, columns, MAX_COLUMN)?),
                None => None,
            },
            row: match end.row {
                Some(r) => Some(moved(r, rows, MAX_ROW)?),
                None => None,
            },
        })
    };
    rewrite(formula, |reference| {
        let first = move_end(reference.first);
        let last = reference.last.map(move_end);
        match (first, last) {
            (Some(first), None) => Some(
                Reference {
                    sheet: None,
                    first,
                    last: None,
                }
                .local(),
            ),
            (Some(first), Some(Some(last))) => Some(
                Reference {
                    sheet: None,
                    first,
                    last: Some(last),
                }
                .local(),
            ),
            _ => Some("#REF!".to_string()),
        }
    })
}

/// Which copy of each enclosing block a row was rendered in.
pub(crate) type Copies = Vec<(u32, u32)>;

/// Template rows `source..source+count` rendered at `out..`, in `copies`
/// (a long run of empty rows, kept whole).
#[derive(Debug, Clone)]
struct Segment {
    source: u32,
    count: u32,
    out: u32,
    copies: Copies,
}

/// Where one template row went: its enclosing loops, and for each prefix
/// of copy indices (outer loop first) the first, lowest and highest output
/// rows rendered within those copies.
#[derive(Debug, Clone, Default)]
struct RowEntry {
    blocks: Vec<u32>,
    by_copies: BTreeMap<Vec<u32>, (u32, u32, u32)>,
}

/// Empty rows longer than this stay one segment instead of being indexed row by row.
const INDEXED_RUN: u32 = 256;

/// Where each template row went in a rendered sheet.
#[derive(Debug, Clone, Default)]
pub(crate) struct RowMap {
    rows: BTreeMap<u32, RowEntry>,
    /// Long runs of empty rows.
    runs: Vec<Segment>,
    /// Last template row and the output row after the last one rendered.
    last_source: u32,
    next_out: u32,
}

/// Whether a run rendered in `copies` belongs with a formula in `context`:
/// for every block both are in, the same copy.
fn compatible(copies: &[(u32, u32)], context: &[(u32, u32)]) -> bool {
    copies.iter().all(|(block, copy)| {
        context
            .iter()
            .find(|(b, _)| b == block)
            .is_none_or(|(_, c)| c == copy)
    })
}

impl RowEntry {
    /// The copies of the loops this row shares with `context`: loops nest,
    /// so they are a prefix of both.
    fn key(&self, context: &[(u32, u32)]) -> Vec<u32> {
        self.blocks
            .iter()
            .zip(context)
            .take_while(|(block, (b, _))| *block == b)
            .map(|(_, (_, copy))| *copy)
            .collect()
    }
}

impl RowMap {
    pub fn record(&mut self, source: u32, count: u32, out: u32, copies: &[(u32, u32)]) {
        if count > INDEXED_RUN {
            self.runs.push(Segment {
                source,
                count,
                out,
                copies: copies.to_vec(),
            });
            return;
        }
        for i in 0..count {
            let entry = self.rows.entry(source + i).or_default();
            if entry.by_copies.is_empty() {
                entry.blocks = copies.iter().map(|(b, _)| *b).collect();
            }
            let row = out + i;
            for length in 0..=copies.len() {
                let key: Vec<u32> = copies[..length].iter().map(|(_, c)| *c).collect();
                entry
                    .by_copies
                    .entry(key)
                    .and_modify(|(_, low, high)| {
                        *low = (*low).min(row);
                        *high = (*high).max(row);
                    })
                    .or_insert((row, row, row));
            }
        }
    }

    pub fn finish(&mut self, last_source: u32, next_out: u32) {
        self.last_source = last_source;
        self.next_out = next_out;
    }

    /// The last output row (0 when nothing was rendered).
    pub fn last_out(&self) -> u32 {
        self.next_out.saturating_sub(1)
    }

    fn beyond(&self, source: u32) -> Option<u32> {
        (source > self.last_source)
            .then(|| (self.next_out + (source - self.last_source - 1)).min(MAX_ROW))
    }

    /// The output rows of template rows `first..=last` seen from `context`.
    fn span(&self, first: u32, last: u32, context: &[(u32, u32)]) -> Option<(u32, u32)> {
        let mut low: Option<u32> = None;
        let mut high: Option<u32> = None;
        let mut take = |a: u32, b: u32| {
            low = Some(low.map_or(a, |l| l.min(a)));
            high = Some(high.map_or(b, |h| h.max(b)));
        };
        for entry in self.rows.range(first..=last).map(|(_, e)| e) {
            if let Some(&(_, a, b)) = entry.by_copies.get(&entry.key(context)) {
                take(a, b);
            }
        }
        for s in &self.runs {
            let end = s.source + s.count - 1;
            if s.source > last || end < first || !compatible(&s.copies, context) {
                continue;
            }
            take(
                s.out + (first.max(s.source) - s.source),
                s.out + (last.min(end) - s.source),
            );
        }
        if let Some(n) = self.beyond(first) {
            take(n, n);
        }
        if let Some(n) = self.beyond(last) {
            take(n, n);
        }
        low.zip(high)
    }

    /// One cell's row: the first copy seen from `context`.
    pub fn single(&self, source: u32, context: &[(u32, u32)]) -> Option<u32> {
        if let Some(n) = self.beyond(source) {
            return Some(n);
        }
        if let Some(entry) = self.rows.get(&source) {
            return entry
                .by_copies
                .get(&entry.key(context))
                .map(|(first, _, _)| *first);
        }
        self.runs
            .iter()
            .find(|s| {
                (s.source..s.source + s.count).contains(&source) && compatible(&s.copies, context)
            })
            .map(|s| s.out + source - s.source)
    }

    /// Every copy a template row was rendered in, as a context.
    fn copies_of(&self, source: u32) -> Vec<Copies> {
        if let Some(entry) = self.rows.get(&source) {
            return entry
                .by_copies
                .keys()
                .filter(|key| key.len() == entry.blocks.len())
                .map(|key| {
                    entry
                        .blocks
                        .iter()
                        .copied()
                        .zip(key.iter().copied())
                        .collect()
                })
                .collect();
        }
        self.runs
            .iter()
            .filter(|s| (s.source..s.source + s.count).contains(&source))
            .map(|s| s.copies.clone())
            .collect()
    }

    /// Moves a reference's rows; `None` when its rows were not rendered.
    /// `spread`: a single cell inside a loop covers every copy (as a range).
    pub fn move_reference(
        &self,
        reference: &Reference,
        context: &[(u32, u32)],
        spread: bool,
    ) -> Option<String> {
        let row = |end: &End| end.row.map(|(r, _)| r);
        let with_row = |end: End, row: u32| End {
            row: end.row.map(|(_, abs)| (row, abs)),
            ..end
        };
        match (&reference.last, row(&reference.first)) {
            (_, None) => Some(reference.local()), // whole columns
            (None, Some(r)) if !spread => {
                let out = self.single(r, context)?;
                Some(
                    Reference {
                        sheet: None,
                        first: with_row(reference.first, out),
                        last: None,
                    }
                    .local(),
                )
            }
            (last, Some(r1)) => {
                let r2 = last.as_ref().and_then(row).unwrap_or(r1);
                let (a, b) = self.span(r1.min(r2), r1.max(r2), context)?;
                let first = with_row(reference.first, a);
                let last_end = with_row(last.unwrap_or(reference.first), b);
                let last = (last.is_some() || a != b).then_some(last_end);
                Some(
                    Reference {
                        sheet: None,
                        first,
                        last,
                    }
                    .local(),
                )
            }
        }
    }

    /// Moves the references of a formula on this sheet (`sheet` is its name;
    /// references without a prefix belong to it when `local` is true).
    pub fn move_formula(
        &self,
        formula: &str,
        sheet: &str,
        local: bool,
        context: &[(u32, u32)],
    ) -> String {
        rewrite(formula, |reference| {
            let here = match &reference.sheet {
                None => local,
                Some(name) => name.eq_ignore_ascii_case(sheet),
            };
            if !here {
                return None;
            }
            Some(
                self.move_reference(reference, context, false)
                    .unwrap_or_else(|| "#REF!".to_string()),
            )
        })
    }

    /// A merged range in every copy it was rendered in: one per copy of
    /// its first row (seen from that copy), duplicates removed.
    pub fn move_merge(&self, range: &str) -> Vec<String> {
        let chars: Vec<char> = range.chars().collect();
        let Some((first, Some(last), end)) = read_reference(&chars, 0) else {
            return vec![range.to_string()];
        };
        let (Some((r1, _)), Some((r2, _))) = (first.row, last.row) else {
            return vec![range.to_string()];
        };
        if end != chars.len() {
            return vec![range.to_string()];
        }
        let (top, bottom) = (r1.min(r2), r1.max(r2));
        let mut out: Vec<String> = Vec::new();
        let mut contexts = self.copies_of(top);
        if self.beyond(top).is_some() {
            contexts.push(Vec::new());
        }
        for context in &contexts {
            if let Some((a, b)) = self.span(top, bottom, context) {
                let text = Reference {
                    sheet: None,
                    first: End {
                        row: Some((a, false)),
                        column: first.column,
                    },
                    last: Some(End {
                        row: Some((b, false)),
                        column: last.column,
                    }),
                }
                .local();
                if (a != b || first.column != last.column) && !out.contains(&text) {
                    out.push(text);
                }
            }
        }
        out
    }

    /// Moves a space-separated list of ranges (`sqref`); `None` when none
    /// of them was rendered.
    pub fn move_sqref(&self, sqref: &str, spread: bool) -> Option<String> {
        let moved: Vec<String> = sqref
            .split_whitespace()
            .filter_map(|part| {
                let chars: Vec<char> = part.chars().collect();
                let (first, last, end) = read_reference(&chars, 0)?;
                if end != chars.len() {
                    return Some(part.to_string());
                }
                let reference = Reference {
                    sheet: None,
                    first,
                    last,
                };
                self.move_reference(&reference, &[], spread)
            })
            .collect();
        (!moved.is_empty()).then(|| moved.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(formula: &str) -> Vec<String> {
        let mut found = Vec::new();
        rewrite(formula, |r| {
            found.push(format!(
                "{}{}",
                r.sheet
                    .as_deref()
                    .map(|s| format!("{s}!"))
                    .unwrap_or_default(),
                r.local()
            ));
            None
        });
        found
    }

    #[test]
    fn finds_references_but_not_names_strings_or_functions() {
        assert_eq!(collect("SUM(D5:D9)*$B$2"), ["D5:D9", "$B$2"]);
        assert_eq!(
            collect("'My sheet'!A1+Data!$C3"),
            ["My sheet!A1", "Data!$C3"]
        );
        assert_eq!(collect("LOG10(A1)&\"B2\"&TAXES1"), ["A1"]);
        assert_eq!(collect("SUM(Table1[Amount])+A:A+3:5"), ["A:A", "3:5"]);
        assert_eq!(collect("my_name2+_x1+A1.5"), Vec::<String>::new());
        assert_eq!(collect("IF(A1>0,1.5E3,0)"), ["A1"]);
    }

    #[test]
    fn shifting_moves_relative_parts_only() {
        assert_eq!(shift("B5*C5+$D$5+E$5+$F5", 2, 1), "C7*D7+$D$5+F$5+$F7");
        assert_eq!(
            shift("SUM(A1:A3)", -1, 0),
            "#REF!".replace("#REF!", "SUM(#REF!)")
        );
        assert_eq!(column_name(28), "AB");
        assert_eq!(parse_cell("XFD1048576"), Some((16_384, 1_048_576)));
        assert_eq!(parse_cell("XFE1"), None);
    }

    #[test]
    fn row_map_follows_copies_and_spreads_ranges() {
        // Row 1 header, row 2 a loop rendered 3 times, row 3 a total.
        let mut map = RowMap::default();
        map.record(1, 1, 1, &[]);
        for copy in 0..3 {
            map.record(2, 1, 2 + copy, &[(0, copy)]);
        }
        map.record(3, 1, 5, &[]);
        map.finish(3, 6);
        assert_eq!(map.move_formula("B2*C2", "S", true, &[(0, 1)]), "B3*C3");
        assert_eq!(map.move_formula("SUM(D2:D2)", "S", true, &[]), "SUM(D2:D4)");
        assert_eq!(map.move_formula("D3+D1+D10", "S", true, &[]), "D5+D1+D12");
        assert_eq!(
            map.move_formula("Other!D3+s!D3", "S", true, &[]),
            "Other!D3+s!D5"
        );
        assert_eq!(map.move_sqref("A2:C2 E3", true).unwrap(), "A2:C4 E5");
        // An empty loop: its rows have no output.
        let mut empty = RowMap::default();
        empty.record(1, 1, 1, &[]);
        empty.record(3, 1, 2, &[]);
        empty.finish(3, 3);
        assert_eq!(
            empty.move_formula("SUM(D2:D2)+D2", "S", true, &[]),
            "SUM(#REF!)+#REF!"
        );
        assert_eq!(
            empty.move_formula("SUM(D1:D3)", "S", true, &[]),
            "SUM(D1:D2)"
        );
    }
}
