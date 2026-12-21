//! The table parts of a worksheet (`<tableParts>`): each table's range,
//! header and total rows and column names for table references, and the
//! style `<tableStyleInfo>` names for its cells.

use bloomcast_ooxml::{Package, TargetMode};

use super::{MAX_COL, MAX_ROW, filters, part};
use crate::Error;
use crate::sheet::formula;
use crate::sheet::tables::{Shown, TableLook, TableStyles};
use crate::xml::Element;

/// Most tables a workbook may define.
const MAX_TABLES: usize = 10_000;
/// Most styled tables a sheet may hold: each cell looks through them.
const MAX_STYLED_TABLES: usize = 256;

/// The tables of a worksheet (`<tableParts>`): for table references, and
/// with their style for its cells. `true` when a table's style cannot be
/// followed: one the workbook names but neither it nor Excel defines, or
/// more styled tables than [`MAX_STYLED_TABLES`].
pub fn read(
    package: &Package,
    sheet: &Element,
    sheet_part: &str,
    index: usize,
    styles: &mut TableStyles<'_>,
    out: &mut Vec<formula::Table>,
    looks: &mut Vec<TableLook>,
) -> Result<bool, Error> {
    let Some(parts) = sheet.child("tableParts") else {
        return Ok(false);
    };
    let mut refused = false;
    let rels = package.relationships_of(sheet_part).unwrap_or_default();
    for id in parts.elements().filter_map(|t| t.attr("id")) {
        if out.len() >= MAX_TABLES {
            break;
        }
        let Some(rel) = rels
            .iter()
            .find(|r| r.id == id && r.mode == TargetMode::Internal)
        else {
            continue;
        };
        let Some(root) = part(package, &rel.target)? else {
            continue;
        };
        let Some(table) = table(&root, index) else {
            continue;
        };
        match look(&root, &table, styles) {
            Ok(Some(_)) if looks.len() >= MAX_STYLED_TABLES => refused = true,
            Ok(Some(look)) => looks.push(look),
            Ok(None) => {}
            Err(UnknownStyle) => refused = true,
        }
        out.push(table);
    }
    Ok(refused)
}

/// A table names a style that cannot be read.
struct UnknownStyle;

/// The style `<tableStyleInfo>` gives a table; none for a table without
/// one.
fn look(
    root: &Element,
    table: &formula::Table,
    styles: &mut TableStyles<'_>,
) -> Result<Option<TableLook>, UnknownStyle> {
    let Some((info, name)) = root
        .child("tableStyleInfo")
        .and_then(|i| Some((i, i.attr("name")?)))
    else {
        return Ok(None);
    };
    // The table escapes a line break in the name (`_x000a_`), styles.xml
    // writes it as a character reference.
    let style = styles.get(&unescape(name)).ok_or(UnknownStyle)?;
    let on = |name: &str| info.attr(name).is_some_and(|v| v == "1" || v == "true");
    let shown = Shown {
        first_column: on("showFirstColumn"),
        last_column: on("showLastColumn"),
        row_stripes: on("showRowStripes"),
        column_stripes: on("showColumnStripes"),
    };
    Ok(Some(TableLook::new(table, style, shown)))
}

fn table(root: &Element, sheet: usize) -> Option<formula::Table> {
    let name = root.attr("displayName").or_else(|| root.attr("name"))?;
    let (a, b) = root.attr("ref")?.split_once(':')?;
    let (r0, c0) = formula::cell_ref(a)?;
    let (r1, c1) = formula::cell_ref(b)?;
    // Past the sheet's last row or column: not a table Excel would open.
    if r0.max(r1) > MAX_ROW || c0.max(c1) > MAX_COL {
        return None;
    }
    let count = |attr: &str, default: u32| {
        root.attr(attr)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
            .min(1)
    };
    let columns: Vec<String> = root
        .child("tableColumns")
        .map(|c| {
            c.elements()
                .filter(|e| e.name == "tableColumn")
                .map(|e| unescape(e.attr("name").unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default();
    let rows = (r0.min(r1), r0.max(r1));
    let header_rows = count("headerRowCount", 1);
    Some(formula::Table {
        name: name.to_string(),
        sheet,
        rows,
        cols: (c0.min(c1), c0.max(c1)),
        header_rows,
        // A one-row table cannot hold both a header and totals.
        totals_rows: count("totalsRowCount", 0).min(rows.1 - rows.0 + 1 - header_rows),
        columns,
        filtered: root.child("autoFilter").is_some_and(filters),
    })
}

/// `_x000A_` escapes in table column and style names (line breaks).
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        let code = rest.get(at + 2..at + 6);
        match code
            .filter(|_| rest.get(at + 6..at + 7) == Some("_"))
            .and_then(|c| u32::from_str_radix(c, 16).ok())
            .and_then(char::from_u32)
        {
            Some(c) => {
                out.push(c);
                rest = &rest[at + 7..];
            }
            None => {
                out.push_str("_x");
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawingml::Theme;
    use crate::sheet::style::Dxf;
    use crate::xml;

    fn parse(xml: &str) -> Element {
        xml::parse("part.xml", xml.as_bytes()).expect("well formed")
    }

    #[test]
    fn unreadable_styles_and_ranges_are_refused() {
        let theme = Theme::default();
        let root = parse(
            r#"<styleSheet><tableStyles><tableStyle name="Broken">
                <tableStyleElement type="headerRow" dxfId="7"/>
            </tableStyle></tableStyles></styleSheet>"#,
        );
        let mut styles = TableStyles::read(Some(&root), &[], &theme);
        let named = |name: &str| {
            parse(&format!(
                r#"<table ref="A1:B3" displayName="T"><tableStyleInfo name="{name}"/></table>"#
            ))
        };
        for name in ["Broken", "Nobody's"] {
            let part = named(name);
            let t = table(&part, 0).expect("a table");
            assert!(look(&part, &t, &mut styles).is_err(), "{name}");
        }
        let plain = parse(r#"<table ref="A1:B3" displayName="T"/>"#);
        let t = table(&plain, 0).expect("a table");
        assert!(matches!(look(&plain, &t, &mut styles), Ok(None)));
        let huge = parse(r#"<table ref="A1:A4294967295" displayName="Huge"/>"#);
        assert!(table(&huge, 0).is_none());
    }

    #[test]
    fn style_names_unescape_line_breaks() {
        let theme = Theme::default();
        let root = parse(
            "<styleSheet><tableStyles><tableStyle name=\"List &#xA;\">\
             <tableStyleElement type=\"headerRow\" dxfId=\"0\"/>\
             </tableStyle></tableStyles></styleSheet>",
        );
        let mut styles = TableStyles::read(Some(&root), &[Dxf::default()], &theme);
        let part = parse(
            r#"<table ref="A1:B3" displayName="T"><tableStyleInfo name="List _x000a_"/></table>"#,
        );
        let t = table(&part, 0).expect("a table");
        assert!(matches!(look(&part, &t, &mut styles), Ok(Some(_))));
    }

    #[test]
    fn totals_never_overlap_the_header() {
        let one = parse(r#"<table ref="A1:B1" displayName="T" totalsRowCount="1"/>"#);
        let t = table(&one, 0).expect("a table");
        assert_eq!((t.header_rows, t.totals_rows), (1, 0));
    }
}
