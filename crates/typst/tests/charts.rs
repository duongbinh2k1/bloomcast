//! Typst backend: charts in documents, workbooks and presentations.

mod common;

use bloomcast_typst::{Error, Options, convert, convert_pptx, convert_xlsx, typst_source};
use common::{docx_with_body, fonts};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const CHART_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";

/// A chart part: `plot` inside `c:plotArea`, with a title and a legend.
fn chart_part(plot: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Doanh thu theo miền</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/><c:plotArea><c:layout/>{plot}</c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart></c:chartSpace>"#
    )
    .into_bytes()
}

/// A series with cached categories and values (and a reference `f`).
fn series(index: usize, name: &str, f: &str, values: &[f64]) -> String {
    let categories = ["Bắc", "Trung", "Nam"];
    let points = |items: Vec<String>| {
        items
            .iter()
            .enumerate()
            .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
            .collect::<String>()
    };
    format!(
        r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>{name}</c:v></c:tx><c:cat><c:strRef><c:f>Sheet1!$A$2:$A$4</c:f><c:strCache><c:ptCount val="3"/>{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>{f}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>{}</c:numCache></c:numRef></c:val></c:ser>"#,
        points(categories.iter().map(|c| (*c).to_string()).collect()),
        values.len(),
        points(values.iter().map(f64::to_string).collect()),
    )
}

const AXES: &str = r##"<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="#,##0" sourceLinked="0"/><c:crossAx val="1"/></c:valAx>"##;

/// Clustered columns of two series, labels showing values.
fn columns() -> Vec<u8> {
    chart_part(&format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}{}<c:dLbls><c:showVal val="1"/></c:dLbls>{AXES}"#,
        series(0, "Năm 2025", "Sheet1!$B$2:$B$4", &[12.5, 8.25, 15.0]),
        series(1, "Năm 2026", "Sheet1!$C$2:$C$4", &[14.0, 9.5, 17.75]),
    ))
}

/// A doughnut with percentages on its slices.
fn doughnut() -> Vec<u8> {
    chart_part(&format!(
        r#"<c:doughnutChart><c:varyColors val="1"/>{}<c:dLbls><c:showVal val="0"/><c:showPercent val="1"/></c:dLbls><c:holeSize val="50"/></c:doughnutChart>"#,
        series(0, "Thị phần", "Sheet1!$B$2:$B$4", &[50.0, 30.0, 20.0]),
    ))
}

/// A chart type outside the subset.
fn scatter() -> Vec<u8> {
    chart_part(r#"<c:scatterChart><c:scatterStyle val="lineMarker"/></c:scatterChart>"#)
}

fn docx_with_chart(chart: Vec<u8>, anchored: bool) -> Vec<u8> {
    let graphic = r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rIdChart1"/></a:graphicData></a:graphic>"#;
    let frame = if anchored {
        format!(
            r#"<wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="4572000" cy="2743200"/><wp:wrapTopAndBottom/><wp:docPr id="1" name="Chart"/>{graphic}</wp:anchor>"#
        )
    } else {
        format!(
            r#"<wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="4572000" cy="2743200"/><wp:docPr id="1" name="Chart"/>{graphic}</wp:inline>"#
        )
    };
    let body = format!(
        r#"<w:p><w:r><w:t>Biểu đồ:</w:t></w:r></w:p><w:p><w:r><w:drawing>{frame}</w:drawing></w:r></w:p>"#
    );
    let mut package =
        bloomcast_ooxml::Package::read(&docx_with_body(&body), &Default::default()).unwrap();
    package.set_part("word/charts/chart1.xml", chart).unwrap();
    package
        .ensure_override_content_type("/word/charts/chart1.xml", CHART_TYPE)
        .unwrap();
    package
        .add_relationship(
            "word/document.xml",
            "rIdChart1",
            &format!("{REL}chart"),
            "charts/chart1.xml",
        )
        .unwrap();
    package.write().unwrap()
}

#[test]
fn document_charts_are_drawn_in_line_and_anchored() {
    for anchored in [false, true] {
        let docx = docx_with_chart(columns(), anchored);
        let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
        assert_eq!(rendered.pages, 1);
        let source = typst_source(&docx, &fonts()).unwrap();
        assert!(source.contains("Doanh thu theo miền"), "{source}");
        assert!(source.contains("Năm 2026"));
        // Value labels in the series' format, axis ticks in the axis's.
        assert!(source.contains("#\"17.75\""));
        assert!(source.contains("#\"20\""));
        // A box of the frame's size: 360 × 216 pt.
        assert!(source.contains("box(width: 360pt, height: 216pt, clip: true)"));
    }
}

#[test]
fn doughnut_slices_carry_their_share() {
    let docx = docx_with_chart(doughnut(), false);
    let source = typst_source(&docx, &fonts()).unwrap();
    for share in ["50%", "30%", "20%"] {
        assert!(source.contains(&format!("#\"{share}\"")), "{share}");
    }
    // Each slice is a closed curve with straight edges.
    assert_eq!(source.matches("curve.close(mode: \"straight\")").count(), 3);
}

#[test]
fn charts_outside_the_subset_fall_back() {
    let docx = docx_with_chart(scatter(), false);
    match convert(&docx, &fonts(), Options::default()) {
        Err(Error::Unsupported(features)) => assert_eq!(features, vec!["charts"]),
        other => panic!("expected unsupported, got {:?}", other.map(|r| r.pages)),
    }
}

/// The presentation fixture with a chart frame on its first slide.
fn deck_with_chart(chart: Vec<u8>) -> Vec<u8> {
    let fixture = std::fs::read(format!(
        "{}/../../fixtures/presentation-slides/expected.pptx",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut package = bloomcast_ooxml::Package::read(&fixture, &Default::default()).unwrap();
    let slide = "ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.part(slide).unwrap().to_vec()).unwrap();
    let frame = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="90" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="5080000" cy="2540000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rIdChart1"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree>"#;
    let xml = xml.replacen("</p:spTree>", frame, 1);
    package.set_part(slide, xml.into_bytes()).unwrap();
    package.set_part("ppt/charts/chart1.xml", chart).unwrap();
    package
        .ensure_override_content_type("/ppt/charts/chart1.xml", CHART_TYPE)
        .unwrap();
    package
        .add_relationship(
            slide,
            "rIdChart1",
            &format!("{REL}chart"),
            "../charts/chart1.xml",
        )
        .unwrap();
    package.write().unwrap()
}

#[test]
fn slide_charts_fill_their_frame() {
    let pptx = deck_with_chart(columns());
    let rendered = convert_pptx(&pptx, &fonts(), Options::default()).unwrap();
    assert!(
        rendered
            .source
            .contains("box(width: 400pt, height: 200pt, clip: true)")
    );
    assert!(rendered.source.contains("Doanh thu theo miền"));
    let pptx = deck_with_chart(scatter());
    match convert_pptx(&pptx, &fonts(), Options::default()) {
        Err(Error::Unsupported(features)) => assert_eq!(features, vec!["charts"]),
        other => panic!("expected unsupported, got {:?}", other.map(|r| r.pages)),
    }
}

/// The report fixture with a chart over its print area: the series refer to
/// cells computed by formulas, while the chart's cache is empty.
fn workbook_with_chart() -> Vec<u8> {
    let fixture = std::fs::read(format!(
        "{}/../../fixtures/spreadsheet-report/expected.xlsx",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut package = bloomcast_ooxml::Package::read(&fixture, &Default::default()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let xml = String::from_utf8(package.part(sheet).unwrap().to_vec()).unwrap();
    let xml = xml.replacen(
        "</worksheet>",
        r#"<drawing r:id="rIdDrawing1"/></worksheet>"#,
        1,
    );
    package.set_part(sheet, xml.into_bytes()).unwrap();
    let drawing = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>11</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>16</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rIdChart1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#;
    package
        .set_part("xl/drawings/drawing1.xml", drawing.as_bytes().to_vec())
        .unwrap();
    package
        .ensure_override_content_type(
            "/xl/drawings/drawing1.xml",
            "application/vnd.openxmlformats-officedocument.drawing+xml",
        )
        .unwrap();
    package
        .add_relationship(
            sheet,
            "rIdDrawing1",
            &format!("{REL}drawing"),
            "../drawings/drawing1.xml",
        )
        .unwrap();
    // Revenue per product: the formulas in E5:E8, with no cached values.
    let chart = chart_part(
        r##"<c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Doanh thu</c:v></c:tx><c:cat><c:strRef><c:f>'Báo cáo'!$B$5:$B$8</c:f></c:strRef></c:cat><c:val><c:numRef><c:f>'Báo cáo'!$E$5:$E$8</c:f></c:numRef></c:val></c:ser><c:dLbls><c:numFmt formatCode="#,##0" sourceLinked="0"/><c:showVal val="1"/></c:dLbls><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorGridlines/><c:crossAx val="1"/></c:valAx>"##,
    );
    package.set_part("xl/charts/chart1.xml", chart).unwrap();
    package
        .ensure_override_content_type("/xl/charts/chart1.xml", CHART_TYPE)
        .unwrap();
    package
        .add_relationship(
            "xl/drawings/drawing1.xml",
            "rIdChart1",
            &format!("{REL}chart"),
            "../charts/chart1.xml",
        )
        .unwrap();
    package.write().unwrap()
}

#[test]
fn sheet_charts_read_the_computed_cells() {
    let xlsx = workbook_with_chart();
    let rendered = convert_xlsx(&xlsx, &fonts(), Options::default()).unwrap();
    let source = &rendered.source;
    // 12 × 4,590,000 from the formula in E5.
    assert!(source.contains("#\"55,080,000\""), "{source}");
    assert!(source.contains("Máy lọc không khí AD-200"));
    // Placed from the cell of its top-left corner, clipped to the page's columns.
    assert!(source.contains("clip: true, place(top + left, dx: 0pt, box(width: "));
}
