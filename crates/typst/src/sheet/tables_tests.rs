use super::*;
use crate::sheet::Area;

fn look(style: Arc<TableStyle>, totals_rows: u32, first_column: bool) -> TableLook {
    // B2:D7: a header row, four data rows (or three and totals).
    TableLook {
        area: Area {
            top: 1,
            left: 1,
            bottom: 6,
            right: 3,
        },
        header_rows: 1,
        totals_rows,
        shown: Shown {
            first_column,
            row_stripes: true,
            ..Shown::default()
        },
        style,
    }
}

#[test]
fn every_builtin_style_reads() {
    let theme = Theme::default();
    let names = ["Light", "Medium", "Dark"]
        .iter()
        .zip([21, 28, 11])
        .flat_map(|(kind, n)| (1..=n).map(move |i| format!("TableStyle{kind}{i}")));
    for name in names {
        let style = builtin(&name, &theme).unwrap_or_else(|| panic!("{name}"));
        assert!(
            style.parts.iter().any(|(p, _)| *p == Part::HeaderRow),
            "{name}"
        );
    }
    assert!(builtin("TableStyleMedium29", &theme).is_none());
}

#[test]
fn medium2_header_stripes_and_borders() {
    let theme = Theme::default();
    let accent = theme.indexed(4);
    let mut styles = TableStyles::read(None, &[], &theme);
    let style = styles.get("TableStyleMedium2").expect("built in");
    let t = look(style, 1, false);
    // Header: bold white on the accent colour.
    let h = t.dxf(1, 2).expect("in the table");
    assert_eq!(h.fill, accent);
    assert_eq!(h.bold, Some(true));
    assert_eq!(h.colour, theme.indexed(0));
    // First data row is a first stripe (tinted), the second is not.
    let first = t.dxf(2, 2).expect("in the table");
    let second = t.dxf(3, 2).expect("in the table");
    assert!(first.fill.is_some() && first.fill != accent);
    assert_eq!(second.fill, None);
    // The whole table's horizontal border falls between data rows.
    assert!(second.border.top.is_some_and(|e| e.width > 0.0));
    // Totals: bold with a double top border, no stripe.
    let total = t.dxf(6, 2).expect("in the table");
    assert_eq!(total.bold, Some(true));
    assert_eq!(total.border.top.map(|e| e.width), Some(2.0));
    assert_eq!(t.dxf(7, 2), None);
    assert_eq!(t.dxf(1, 0), None);
}

#[test]
fn first_column_and_wide_stripes() {
    let theme = Theme::default();
    let bold = Dxf {
        bold: Some(true),
        ..Dxf::default()
    };
    let fill = Dxf {
        fill: Some(crate::drawingml::Rgb(1, 2, 3)),
        ..Dxf::default()
    };
    let root = xml::parse(
        "styles.xml",
        br#"<styleSheet><tableStyles><tableStyle name="Mine">
            <tableStyleElement type="firstColumn" dxfId="0"/>
            <tableStyleElement type="firstRowStripe" dxfId="1" size="2"/>
            <tableStyleElement type="pageFieldLabels" dxfId="1"/>
        </tableStyle><tableStyle name="Pivot only" table="0"/></tableStyles></styleSheet>"#,
    )
    .expect("well formed");
    let mut styles = TableStyles::read(Some(&root), &[bold, fill], &theme);
    assert!(styles.get("Pivot only").is_none());
    assert!(styles.get("Nobody's").is_none());
    let t = look(styles.get("Mine").expect("custom"), 0, true);
    let fills: Vec<bool> = (2..=6)
        .map(|r| t.dxf(r, 2).is_some_and(|d| d.fill.is_some()))
        .collect();
    assert_eq!(fills, [true, true, false, true, true]);
    assert_eq!(t.dxf(4, 1).and_then(|d| d.bold), Some(true));
    assert_eq!(t.dxf(4, 2).and_then(|d| d.bold), None);
}

#[test]
fn the_cell_own_format_wins() {
    let normal = Format::default();
    let table = Dxf {
        bold: Some(true),
        fill: Some(crate::drawingml::Rgb(9, 9, 9)),
        colour: Some(crate::drawingml::Rgb::BLACK),
        ..Dxf::default()
    };
    let plain = under(&normal, &normal, &table);
    assert!(plain.font.bold);
    assert_eq!(plain.fill, table.fill);
    let mut own = normal.clone();
    own.fill = Some(crate::drawingml::Rgb(255, 0, 0));
    own.font.colour = Some(crate::drawingml::Rgb(0, 0, 255));
    let kept = under(&own, &normal, &table);
    assert_eq!(kept.fill, own.fill);
    assert_eq!(kept.font.colour, own.font.colour);
    assert!(kept.font.bold);
}

#[test]
fn stripes_wrap_and_stop_at_the_end() {
    assert_eq!(stripe(2, 2, (1, 1), 9), ((2, 2), false));
    assert_eq!(stripe(2, 3, (1, 1), 9), ((3, 3), true));
    assert_eq!(stripe(2, 6, (2, 3), 9), ((4, 6), true));
    assert_eq!(stripe(2, 8, (2, 3), 8), ((7, 8), false));
}

#[test]
fn edge_cases_stay_inside_the_table() {
    let theme = Theme::default();
    let mut styles = TableStyles::read(None, &[], &theme);
    let style = styles.get("TableStyleMedium2").expect("built in");
    // One row at the top of the sheet, all totals: no data rows to band.
    let mut t = look(style, 1, false);
    t.header_rows = 0;
    t.area = Area {
        top: 0,
        left: 0,
        bottom: 0,
        right: 0,
    };
    assert_eq!(t.body(), None);
    let total = t.dxf(0, 0).expect("in the table");
    assert_eq!(total.bold, Some(true));
}

#[test]
fn banded_rows_with_hidden_rows_are_flagged() {
    let theme = Theme::default();
    let mut styles = TableStyles::read(None, &[], &theme);
    let t = look(styles.get("TableStyleMedium2").expect("built in"), 1, false);
    let mut sheet = crate::sheet::Sheet::default();
    let hidden = crate::sheet::RowProps {
        hidden: true,
        ..Default::default()
    };
    // The header (row 1) and the totals (row 6) may be hidden: no bands.
    sheet.rows.insert(1, hidden);
    sheet.rows.insert(6, hidden);
    assert!(!t.bands_hidden_rows(&sheet));
    sheet.rows.insert(3, hidden);
    assert!(t.bands_hidden_rows(&sheet));
}
