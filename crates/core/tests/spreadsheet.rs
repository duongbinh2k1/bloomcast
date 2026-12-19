//! Spreadsheet templates (`docs/en/guide/templates.md` §11): tags in cells,
//! row loops and conditions, typed values, and references that follow rows.

use std::io::{Cursor, Read, Write};

use bloomcast_core::{Engine, Options};
use serde_json::{Value, json};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn strings(list: &[&str]) -> String {
    let items: String = list
        .iter()
        .map(|s| format!("<si><t xml:space=\"preserve\">{s}</t></si>"))
        .collect();
    format!(
        r#"<sst xmlns="{MAIN}" count="{0}" uniqueCount="{0}">{items}</sst>"#,
        list.len()
    )
}

/// A workbook with one sheet "Data", shared strings, a table, a print area
/// and a calculation chain.
fn workbook(sheet: &str, shared: &[&str], table: Option<&str>) -> Vec<u8> {
    let ct = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let mut entries = vec![
        (
            "[Content_Types].xml".to_string(),
            format!(
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{ct}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{ct}.worksheet+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="{ct}.sharedStrings+xml"/><Override PartName="/xl/calcChain.xml" ContentType="{ct}.calcChain+xml"/><Override PartName="/xl/tables/table1.xml" ContentType="{ct}.table+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels".to_string(),
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml".to_string(),
            format!(
                r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="_xlnm.Print_Area" localSheetId="0">Data!$A$1:$D$4</definedName></definedNames><calcPr calcId="191029"/></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_string(),
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId3" Type="{REL}/calcChain" Target="calcChain.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/worksheets/sheet1.xml".to_string(),
            format!(r#"<worksheet xmlns="{MAIN}" xmlns:r="{REL}">{sheet}</worksheet>"#),
        ),
        ("xl/sharedStrings.xml".to_string(), strings(shared)),
        (
            "xl/calcChain.xml".to_string(),
            format!(r#"<calcChain xmlns="{MAIN}"><c r="D4" i="1"/></calcChain>"#),
        ),
    ];
    if let Some(table) = table {
        entries.push(("xl/worksheets/_rels/sheet1.xml.rels".to_string(), format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/table" Target="../tables/table1.xml"/></Relationships>"#)));
        entries.push(("xl/tables/table1.xml".to_string(), table.to_string()));
    }
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn part(package: &[u8], name: &str) -> Option<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut file = archive.by_name(name).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    Some(text)
}

fn s(index: usize) -> String {
    format!(r#" t="s"><v>{index}</v></c>"#)
}

fn render(template: &[u8], data: Value) -> (Vec<u8>, Vec<String>) {
    let engine = Engine::new(Options::default());
    let compiled = engine.compile(template).unwrap_or_else(|e| panic!("{e}"));
    assert!(compiled.is_spreadsheet());
    let rendered = engine
        .render(&compiled, &data)
        .unwrap_or_else(|e| panic!("{e}"));
    let warnings = rendered
        .diagnostics
        .iter()
        .map(ToString::to_string)
        .collect();
    (rendered.document, warnings)
}

fn invoice() -> Vec<u8> {
    let shared = [
        "Report {{title}}",        // 0
        "Name",                    // 1
        "{{#each items}}{{name}}", // 2
        "{{qty}}",                 // 3
        "{{price}}{{/each}}",      // 4
        "Total",                   // 5
        "{{#if note}}",            // 6
        "Note: {{note}}",          // 7
        "{{/if}}",                 // 8
        "{{code}}",                // 9
    ];
    let sheet = format!(
        concat!(
            r#"<dimension ref="A1:F8"/><sheetViews><sheetView workbookViewId="0"><selection activeCell="D4" sqref="D4"/></sheetView></sheetViews>"#,
            "<sheetData>",
            r#"<row r="1"><c r="A1" s="1"{}</row>"#,
            r#"<row r="2"><c r="A2"{}<c r="B2" t="inlineStr"><is><t>Qty</t></is></c></row>"#,
            r#"<row r="3" ht="20" customHeight="1"><c r="A3"{}<c r="B3" s="2"{}<c r="C3" s="3"{}<c r="D3" s="3"><f>B3*C3</f><v>0</v></c><c r="E3"{}<c r="F3"/></row>"#,
            r#"<row r="4"><c r="A4"{}<c r="D4" s="3"><f>SUM(D3:D3)</f><v>0</v></c><c r="E4"><f t="shared" ref="E4:E5" si="0">D4*2</f><v>0</v></c></row>"#,
            r#"<row r="6"><c r="A6"{}<c r="E6"><f t="shared" si="0"/><v>0</v></c></row>"#,
            r#"<row r="7"><c r="A7"{}</row>"#,
            r#"<row r="8"><c r="A8"{}</row>"#,
            "</sheetData>",
            r#"<mergeCells count="2"><mergeCell ref="A4:C4"/><mergeCell ref="E3:F3"/></mergeCells>"#,
            r#"<conditionalFormatting sqref="D3"><cfRule type="cellIs" dxfId="0" priority="1" operator="greaterThan"><formula>100</formula></cfRule></conditionalFormatting>"#,
            r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#,
            r#"<rowBreaks count="1" manualBreakCount="1"><brk id="4" max="16383" man="1"/></rowBreaks>"#,
            r#"<tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#,
        ),
        s(0),
        s(1),
        s(2),
        s(3),
        s(4),
        s(9),
        s(5),
        s(6),
        s(7),
        s(8)
    );
    let table = format!(
        r#"<table xmlns="{MAIN}" id="1" name="Items" displayName="Items" ref="A2:D3"><autoFilter ref="A2:D3"/><tableColumns count="4"><tableColumn id="1" name="Name"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Price"/><tableColumn id="4" name="Amount"/></tableColumns></table>"#
    );
    workbook(&sheet, &shared, Some(&table))
}

#[test]
fn row_loops_repeat_rows_and_references_follow() {
    let data = json!({
        "title": "Q4 & more",
        "note": "checked",
        "items": [
            {"name": "Pens", "qty": 2, "price": 1.5, "code": "P1"},
            {"name": "Ink <black>", "qty": 3, "price": "4", "code": "I2"},
            {"name": "Paper", "qty": 10, "price": 0.25, "code": null}
        ]
    });
    let (out, warnings) = render(&invoice(), data);
    assert!(warnings.is_empty(), "{warnings:?}");
    let sheet = part(&out, "xl/worksheets/sheet1.xml").unwrap();
    let has = |needle: &str| assert!(sheet.contains(needle), "missing {needle} in {sheet}");
    has(
        r#"<c r="A1" s="1" t="inlineStr"><is><t xml:space="preserve">Report Q4 &amp; more</t></is></c>"#,
    );
    // Header row untouched, shared string kept.
    has(r#"<row r="2"><c r="A2" t="s"><v>1</v></c>"#);
    // Three copies of row 3, with the row's attributes, typed values and moved formulas.
    has(
        r#"<row r="3" ht="20" customHeight="1"><c r="A3" t="inlineStr"><is><t xml:space="preserve">Pens</t></is></c><c r="B3" s="2"><v>2</v></c><c r="C3" s="3"><v>1.5</v></c><c r="D3" s="3"><f>B3*C3</f></c><c r="E3" t="inlineStr"><is><t xml:space="preserve">P1</t></is></c><c r="F3"/></row>"#,
    );
    has(r#"<c r="A4" t="inlineStr"><is><t xml:space="preserve">Ink &lt;black&gt;</t></is></c>"#);
    has(
        r#"<c r="C4" s="3" t="inlineStr"><is><t xml:space="preserve">4</t></is></c><c r="D4" s="3"><f>B4*C4</f></c>"#,
    );
    has(r#"<c r="D5" s="3"><f>B5*C5</f></c><c r="E5"/>"#);
    // The total row moved down and its range covers every copy.
    has(
        r#"<row r="6"><c r="A6" t="s"><v>5</v></c><c r="D6" s="3"><f>SUM(D3:D5)</f></c><c r="E6"><f>D6*2</f></c></row>"#,
    );
    // Template row 5 was empty: still a gap; the shared formula member follows
    // it, and its row stays (a formula is content) without the control tag.
    has(r#"<row r="8"><c r="A8"/><c r="E8"><f>D8*2</f></c></row>"#);
    // The condition's marker rows are gone; its body row is kept.
    has(
        r#"<row r="9"><c r="A9" t="inlineStr"><is><t xml:space="preserve">Note: checked</t></is></c></row>"#,
    );
    assert!(!sheet.contains("r=\"10\""), "{sheet}");
    has(r#"<dimension ref="A1:F9"/>"#);
    has(r#"<selection activeCell="D6" sqref="D6"/>"#);
    has(
        r#"<mergeCells count="4"><mergeCell ref="A6:C6"/><mergeCell ref="E3:F3"/><mergeCell ref="E4:F4"/><mergeCell ref="E5:F5"/></mergeCells>"#,
    );
    has(r#"<conditionalFormatting sqref="D3:D5">"#);
    has(r#"<brk id="6" max="16383" man="1"/>"#);
    let table = part(&out, "xl/tables/table1.xml").unwrap();
    assert!(
        table.contains(r#"ref="A2:D5"><autoFilter ref="A2:D5"/>"#),
        "{table}"
    );
    let workbook = part(&out, "xl/workbook.xml").unwrap();
    assert!(
        workbook.contains("Data!$A$1:$D$6</definedName>"),
        "{workbook}"
    );
    assert!(
        workbook.contains(r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#),
        "{workbook}"
    );
    assert!(part(&out, "xl/calcChain.xml").is_none());
    let types = part(&out, "[Content_Types].xml").unwrap();
    assert!(!types.contains("calcChain"), "{types}");
}

#[test]
fn an_empty_loop_and_a_false_condition_remove_their_rows() {
    let (out, _) = render(&invoice(), json!({"title": "x", "items": [], "note": ""}));
    let sheet = part(&out, "xl/worksheets/sheet1.xml").unwrap();
    assert!(
        sheet.contains(
            r#"<row r="3"><c r="A3" t="s"><v>5</v></c><c r="D3" s="3"><f>SUM(#REF!)</f></c>"#
        ),
        "{sheet}"
    );
    assert!(
        sheet.contains(r#"<mergeCells count="1"><mergeCell ref="A3:C3"/></mergeCells>"#),
        "{sheet}"
    );
    assert!(!sheet.contains("conditionalFormatting"), "{sheet}");
    assert!(sheet.contains(r#"<dimension ref="A1:F4"/>"#), "{sheet}");
}

#[test]
fn values_keep_their_type_and_cells_their_style() {
    let shared = [
        "{{n}}",
        "{{flag}}",
        "{{text}}",
        "{{missing}}",
        "{{n * 2}}",
        "{{d | number:1}}",
        "Line {{text}}",
        "{{big / 3}}",
        "{{#each tags as |t|}}{{t}}{{#unless @last}}, {{/unless}}{{/each}}",
    ];
    let cells: String = (0..shared.len())
        .map(|i| {
            format!(
                r#"<c r="{}1" s="4"{}"#,
                (b'A' + u8::try_from(i).unwrap()) as char,
                s(i)
            )
        })
        .collect();
    let template = workbook(
        &format!("<sheetData><row r=\"1\">{cells}</row></sheetData>"),
        &shared,
        None,
    );
    let data = json!({"n": 42, "flag": true, "text": "00123\nx", "d": 1234.56, "big": 10, "tags": ["a", "b", "c"]});
    let (out, warnings) = render(&template, data);
    let sheet = part(&out, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.contains(r#"<c r="A1" s="4"><v>42</v></c><c r="B1" s="4" t="b"><v>1</v></c><c r="C1" s="4" t="inlineStr"><is><t xml:space="preserve">00123
x</t></is></c><c r="D1" s="4"/><c r="E1" s="4"><v>84</v></c><c r="F1" s="4" t="inlineStr"><is><t xml:space="preserve">1.234,6</t></is></c>"#), "{sheet}");
    assert!(
        sheet.contains(r#"<c r="H1" s="4"><v>3.3333333333</v></c>"#),
        "{sheet}"
    );
    assert!(
        sheet.contains(r#"<t xml:space="preserve">a, b, c</t>"#),
        "{sheet}"
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("W101") && warnings[0].contains("missing"));
}

#[test]
fn multi_row_loops_nest_and_formulas_stay_in_their_copy() {
    let shared = [
        "{{#each groups as |g|}}",
        "{{g.name}}",
        "{{#each g.lines}}{{label}}",
        "{{amount}}{{/each}}",
        "Subtotal",
        "{{/each}}",
        "Grand total",
    ];
    let sheet = format!(
        concat!(
            "<sheetData>",
            r#"<row r="1"><c r="A1"{}</row>"#,
            r#"<row r="2"><c r="A2"{}</row>"#,
            r#"<row r="3"><c r="A3"{}<c r="B3"{}</row>"#,
            r#"<row r="4"><c r="A4"{}<c r="B4"><f>SUM(B3:B3)</f></c></row>"#,
            r#"<row r="5"><c r="A5"{}</row>"#,
            r#"<row r="6"><c r="A6"{}<c r="B6"><f>SUMIF(A1:A5,"Subtotal",B1:B5)</f></c></row>"#,
            "</sheetData>"
        ),
        s(0),
        s(1),
        s(2),
        s(3),
        s(4),
        s(5),
        s(6)
    );
    let data = json!({"groups": [
        {"name": "G1", "lines": [{"label": "a", "amount": 1}, {"label": "b", "amount": 2}]},
        {"name": "G2", "lines": [{"label": "c", "amount": 5}]}
    ]});
    let (out, warnings) = render(&workbook(&sheet, &shared, None), data);
    assert!(warnings.is_empty(), "{warnings:?}");
    let sheet = part(&out, "xl/worksheets/sheet1.xml").unwrap();
    // G1 at 1, lines at 2-3, subtotal at 4; G2 at 5, line at 6, subtotal at 7; grand total at 8.
    assert!(
        sheet.contains(
            r#"<row r="4"><c r="A4" t="s"><v>4</v></c><c r="B4"><f>SUM(B2:B3)</f></c></row>"#
        ),
        "{sheet}"
    );
    assert!(
        sheet.contains(
            r#"<row r="7"><c r="A7" t="s"><v>4</v></c><c r="B7"><f>SUM(B6:B6)</f></c></row>"#
        ),
        "{sheet}"
    );
    assert!(sheet.contains(r#"<row r="8"><c r="A8" t="s"><v>6</v></c><c r="B8"><f>SUMIF(A1:A7,"Subtotal",B1:B7)</f></c></row>"#), "{sheet}");
}

#[test]
fn template_errors_name_the_cell() {
    let check = |shared: &[&str], code: &str, text: &str| {
        let cells: String = (0..shared.len())
            .map(|i| format!(r#"<row r="{}"><c r="A{0}"{}</row>"#, i + 1, s(i)))
            .collect();
        let template = workbook(&format!("<sheetData>{cells}</sheetData>"), shared, None);
        let err = Engine::default()
            .compile(&template)
            .unwrap_err()
            .to_string();
        assert!(err.contains(code) && err.contains(text), "{err}");
    };
    check(&["{{#each items}}"], "E002", "cell A1");
    check(&["{{%logo}}"], "E006", "not supported in spreadsheets");
    check(
        &["{{#each items scope=\"row\"}}", "{{/each}}"],
        "E005",
        "scope=",
    );
    check(&["{{a | nope}}"], "E004", "cell A1");
    check(
        &["{{#each a}}", "{{/each}}{{#each b}}", "{{/each}}"],
        "E005",
        "separate rows",
    );
}

#[test]
fn the_schema_reads_cells_and_row_loops() {
    let engine = Engine::default();
    let compiled = engine.compile(&invoice()).unwrap();
    let schema = compiled.schema();
    let items = &schema["properties"]["items"];
    assert_eq!(items["type"], json!(["array", "null"]), "{schema}");
    assert!(items["items"]["properties"]["qty"].is_object(), "{schema}");
    assert!(schema["properties"]["title"].is_object(), "{schema}");
}

#[test]
fn sheets_without_tags_stay_byte_identical() {
    let template = workbook(
        "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData>",
        &["{{x}}"],
        None,
    );
    let engine = Engine::default();
    let compiled = engine.compile(&template).unwrap();
    // Still a spreadsheet: hosts name and convert it as one.
    assert!(compiled.is_spreadsheet() && compiled.sheets.is_empty());
    let rendered = engine.render(&compiled, &json!({})).unwrap();
    assert_eq!(
        part(&rendered.document, "xl/worksheets/sheet1.xml"),
        part(&template, "xl/worksheets/sheet1.xml")
    );
}

/// Random edits of the fixture's sheet (rows and cells moved, removed,
/// duplicated, tags inserted) never panic and never give broken XML.
#[test]
fn random_sheets_never_break_the_output() {
    use bloomcast_core::ooxml::{Limits, Package};
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spreadsheet-report");
    let template = std::fs::read(root.join("template.xlsx")).unwrap();
    let data: Value =
        serde_json::from_slice(&std::fs::read(root.join("data.json")).unwrap()).unwrap();
    let limits = Limits::default();
    let original = Package::read(&template, &limits).unwrap();
    let sheet =
        String::from_utf8(original.part("xl/worksheets/sheet1.xml").unwrap().to_vec()).unwrap();
    let pieces: Vec<&str> = sheet.split_inclusive('>').collect();
    let inserts = [
        "<row r=\"5\"><c r=\"A5\" t=\"inlineStr\"><is><t>{{#each items}}</t></is></c></row>",
        "<c r=\"C3\"><f>SUM(A1:Z9)+'Báo cáo'!E5</f></c>",
        "<mergeCell ref=\"A5:E7\"/>",
        "<row r=\"30\"/>",
        "<c r=\"B5\" t=\"inlineStr\"><is><t>{{/each}}{{#if notes}}</t></is></c>",
        "<c r=\"D5\" t=\"s\"><v>99</v></c>",
        "<row r=\"7\"><c r=\"A7\" t=\"inlineStr\"><is><t>{{/if}}</t></is></c></row>",
        "<c r=\"E2\"><f>'Báo cáo'!$A:$A+IF(A1>\"x\",1:3,XFD1048576)+'x''y'!A1</f></c>",
        "<c r=\"F9\" t=\"inlineStr\"><is><t>{{qty * price}} &amp; {{#each signers as |s|}}{{s.name}}{{/each}}</t></is></c>",
        "<f t=\"shared\" si=\"0\" ref=\"E5:E9\">E5*2</f>",
        "<c r=\"E9\"><f t=\"shared\" si=\"0\"/></c>",
        "<c r=\"E6\"><f t=\"array\" ref=\"E6:E8\">C6:C8*2</f></c>",
        "<brk id=\"6\"/>",
        "<hyperlink ref=\"B5\" r:id=\"rId9\"/>",
        "<dataValidation sqref=\"C5 D5:D6\"/>",
    ];
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n as u64).unwrap()
    };
    let engine = Engine::default();
    for _ in 0..400 {
        let mut parts: Vec<String> = pieces.iter().map(ToString::to_string).collect();
        for _ in 0..1 + next(4) {
            let at = next(parts.len());
            match next(3) {
                0 => {
                    parts.remove(at);
                }
                1 => parts.insert(at, inserts[next(inserts.len())].to_string()),
                _ => {
                    let copy = parts[next(parts.len())].clone();
                    parts.insert(at, copy);
                }
            }
        }
        let mut package = Package::read(&template, &limits).unwrap();
        package
            .set_part("xl/worksheets/sheet1.xml", parts.concat().into_bytes())
            .unwrap();
        let Ok(edited) = package.write() else {
            continue;
        };
        let Ok(compiled) = engine.compile(&edited) else {
            continue;
        };
        let Ok(rendered) = engine.render(&compiled, &data) else {
            continue;
        };
        let output = Package::read(&rendered.document, &limits).unwrap();
        for name in [
            "xl/worksheets/sheet1.xml",
            "xl/workbook.xml",
            "xl/sharedStrings.xml",
        ] {
            let xml = output.part(name).unwrap();
            let mut reader = quick_xml::Reader::from_reader(xml);
            loop {
                match reader.read_event() {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => panic!("{name}: {e}\n{}", String::from_utf8_lossy(xml)),
                }
            }
        }
    }
}

/// Rows and formulas are placed without scanning every other copy: a large
/// loop renders in linear time.
#[test]
fn large_loops_render_quickly() {
    let items: Vec<Value> = (0..20_000)
        .map(|i| json!({"name": format!("item {i}"), "qty": i % 7, "price": 1000 + i, "code": i}))
        .collect();
    let started = std::time::Instant::now();
    let (out, warnings) = render(&invoice(), json!({"title": "t", "items": items}));
    let elapsed = started.elapsed();
    assert!(warnings.is_empty(), "{warnings:?}");
    let sheet = part(&out, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.contains("<f>SUM(D3:D20002)</f>"));
    assert!(sheet.contains("<f>B20002*C20002</f>"));
    // Generous for debug builds and slow machines; quadratic placement took minutes.
    assert!(elapsed.as_secs() < 20, "{elapsed:?}");
}
