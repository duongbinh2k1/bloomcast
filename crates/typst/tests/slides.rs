//! Typst backend: presentations printed to PDF.

mod common;

use bloomcast_typst::{Error, Options, convert_pptx, pptx_gaps};
use common::{BEST_EFFORT, fonts};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const TREE_START: &str = r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

fn fixture() -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../fixtures/presentation-slides/expected.pptx",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// A master in PowerPoint's manner: title and body placeholders, a slide
/// number, a rule under every slide, bulleted body levels.
fn master() -> String {
    format!(
        r#"<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>{TREE_START}
<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="457200" y="205978"/><a:ext cx="8229600" cy="857250"/></a:xfrm></p:spPr><p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:r><a:t>Title</a:t></a:r></a:p></p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="3" name="Body"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="457200" y="1200150"/><a:ext cx="5000000" cy="3394472"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Body</a:t></a:r></a:p></p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="4" name="Number"/><p:cNvSpPr/><p:nvPr><p:ph type="sldNum" sz="quarter" idx="12"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="6553200" y="4767263"/><a:ext cx="2133600" cy="273844"/></a:xfrm></p:spPr><p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle><a:lvl1pPr algn="r"><a:defRPr sz="1200"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="50000"/><a:lumOff val="50000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:fld id="{{1}}" type="slidenum"><a:t>‹#›</a:t></a:fld></a:p></p:txBody></p:sp>
<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="5" name="Rule"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off x="457200" y="4700000"/><a:ext cx="8229600" cy="0"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="19050"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln></p:spPr></p:cxnSp>
</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
<p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:buNone/><a:defRPr sz="4000" b="1"><a:solidFill><a:schemeClr val="tx2"/></a:solidFill><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle>
<p:bodyStyle><a:lvl1pPr marL="228600" indent="-228600"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPts val="1000"/></a:spcBef><a:buFont typeface="Arial"/><a:buChar char="•"/><a:defRPr sz="2400"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr><a:lvl2pPr marL="685800" indent="-228600"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPts val="500"/></a:spcBef><a:buFont typeface="Arial"/><a:buChar char="–"/><a:defRPr sz="2000"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl2pPr></p:bodyStyle>
<p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#
    )
}

/// A layout that places the body and keeps the master's positions.
fn layout() -> String {
    format!(
        r#"<p:sldLayout {NS} type="obj" preserve="1"><p:cSld name="Title and Content">{TREE_START}
<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Title</a:t></a:r></a:p></p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr/><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Text</a:t></a:r></a:p></p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="4" name="Number"/><p:cNvSpPr/><p:nvPr><p:ph type="sldNum" sz="quarter" idx="12"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id="{{1}}" type="slidenum"><a:t>‹#›</a:t></a:fld></a:p></p:txBody></p:sp>
</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#
    )
}

/// Placeholders without positions, bullets on two levels, numbers, a
/// shape drawn from its style references, a translucent ellipse.
fn slide_one() -> String {
    format!(
        r#"<p:sld {NS}><p:cSld>{TREE_START}
<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="vi-VN"/><a:t>Kết quả quý 4</a:t></a:r></a:p></p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="3" name="Content 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr><a:normAutofit/></a:bodyPr><a:lstStyle/>
<a:p><a:r><a:rPr lang="vi-VN"/><a:t>Doanh thu tăng ở mọi miền</a:t></a:r></a:p>
<a:p><a:pPr lvl="1"/><a:r><a:rPr lang="vi-VN"/><a:t>Miền Bắc 12%, miền Nam 9%</a:t></a:r></a:p>
<a:p><a:pPr marL="342900" indent="-342900"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:rPr lang="vi-VN" b="1"/><a:t>Mở thêm hai cửa hàng</a:t></a:r></a:p>
<a:p><a:pPr marL="342900" indent="-342900"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:rPr lang="vi-VN"/><a:t>Tuyển </a:t></a:r><a:r><a:rPr lang="vi-VN" i="1"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:rPr><a:t>mười</a:t></a:r><a:r><a:rPr lang="vi-VN"/><a:t> nhân viên</a:t></a:r></a:p>
</p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="4" name="Goal"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="5800000" y="1400000"/><a:ext cx="2800000" cy="1000000"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style><p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="vi-VN" sz="2000" b="1"/><a:t>Mục tiêu: 20 tỷ</a:t></a:r></a:p></p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="5" name="Dot"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="6600000" y="2700000"/><a:ext cx="1200000" cy="1200000"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent2"><a:alpha val="60000"/></a:schemeClr></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="6" name="Slide number"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldNum" sz="quarter" idx="12"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id="{{1}}" type="slidenum"><a:rPr lang="vi-VN"/><a:t>‹#›</a:t></a:fld></a:p></p:txBody></p:sp>
</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    )
}

/// A gradient background, a scaled group, a styled table and a cropped,
/// rotated picture.
fn slide_two() -> String {
    let cell = |text: &str| {
        format!(
            r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="vi-VN" sz="1400"/><a:t>{text}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#
        )
    };
    let row = |a: &str, b: &str| format!(r#"<a:tr h="370840">{}{}</a:tr>"#, cell(a), cell(b));
    format!(
        r#"<p:sld {NS}><p:cSld><p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="bg1"/></a:gs><a:gs pos="100000"><a:schemeClr val="accent1"><a:lumMod val="20000"/><a:lumOff val="80000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill><a:effectLst/></p:bgPr></p:bg>{TREE_START}
<p:grpSp><p:nvGrpSpPr><p:cNvPr id="2" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="457200" y="300000"/><a:ext cx="2000000" cy="500000"/><a:chOff x="0" y="0"/><a:chExt cx="4000000" cy="1000000"/></a:xfrm></p:grpSpPr>
<p:sp><p:nvSpPr><p:cNvPr id="3" name="A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1800000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:spPr></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="4" name="B"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="2200000" y="0"/><a:ext cx="1800000" cy="1000000"/></a:xfrm><a:prstGeom prst="triangle"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent6"/></a:solidFill></p:spPr></p:sp>
</p:grpSp>
<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="5" name="Table"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="457200" y="1100000"/><a:ext cx="5000000" cy="1483360"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}</a:tableStyleId></a:tblPr><a:tblGrid><a:gridCol w="3000000"/><a:gridCol w="2000000"/></a:tblGrid>{}{}{}{}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>
<p:pic><p:nvPicPr><p:cNvPr id="6" name="Photo"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:srcRect l="10000" r="10000"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm rot="600000"><a:off x="6000000" y="1300000"/><a:ext cx="2400000" cy="1600000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="12700"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:ln></p:spPr></p:pic>
</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
        row("Miền", "Doanh thu"),
        row("Bắc", "8,2 tỷ"),
        row("Trung", "3,1 tỷ"),
        row("Nam", "7,4 tỷ"),
    )
}

/// PowerPoint's "Medium Style 2 – Accent 1", as it writes it.
fn table_styles() -> String {
    let edge = |name: &str| {
        format!(
            r#"<a:{name}><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:{name}>"#
        )
    };
    format!(
        r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}"><a:tblStyle styleId="{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}" styleName="Medium Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr>{}{}{}{}{}{}</a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="20000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1H><a:band2H><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2H><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:bottom><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle></a:tblStyleLst>"#,
        edge("left"),
        edge("right"),
        edge("top"),
        edge("bottom"),
        edge("insideH"),
        edge("insideV"),
    )
}

/// The fixture's package with this master, layout and two slides.
fn deck(first: &str, second: &str) -> Vec<u8> {
    let mut package = bloomcast_ooxml::Package::read(&fixture(), &Default::default()).unwrap();
    let put = |package: &mut bloomcast_ooxml::Package, name: &str, xml: String| {
        package
            .set_part(
                name,
                format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{xml}")
                    .into_bytes(),
            )
            .unwrap();
    };
    put(&mut package, "ppt/slideMasters/slideMaster1.xml", master());
    put(&mut package, "ppt/slideLayouts/slideLayout1.xml", layout());
    put(&mut package, "ppt/slides/slide1.xml", first.to_string());
    put(&mut package, "ppt/slides/slide2.xml", second.to_string());
    put(&mut package, "ppt/tableStyles.xml", table_styles());
    package
        .ensure_override_content_type(
            "/ppt/tableStyles.xml",
            "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml",
        )
        .unwrap();
    package
        .add_relationship(
            "ppt/presentation.xml",
            "rId20",
            &format!("{REL}tableStyles"),
            "tableStyles.xml",
        )
        .unwrap();
    // Two slides only.
    let presentation = String::from_utf8(package.part("ppt/presentation.xml").unwrap().to_vec())
        .unwrap()
        .replace(
            r#"<p:sldId id="260" r:id="rIdBloomcastSlide1"/><p:sldId id="261" r:id="rIdBloomcastSlide2"/><p:sldId id="258" r:id="rId4"/>"#,
            "",
        );
    package
        .set_part("ppt/presentation.xml", presentation.into_bytes())
        .unwrap();
    package.write().unwrap()
}

fn sample() -> Vec<u8> {
    let pptx = deck(&slide_one(), &slide_two());
    // Kept for a look beside LibreOffice's PDF of the same file.
    let _ = std::fs::write(
        format!("{}/sample-deck.pptx", env!("CARGO_TARGET_TMPDIR")),
        &pptx,
    );
    pptx
}

#[test]
fn fixture_deck_prints_each_slide() {
    let rendered = convert_pptx(&fixture(), &fonts(), Options::default()).unwrap();
    assert_eq!(rendered.pages, 5);
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert!(rendered.source.contains("Danh mục sản phẩm"));
    // The table and the picture of each product slide.
    assert!(rendered.source.contains("table("));
    assert!(rendered.source.contains("image(\"media/"));
}

#[test]
fn placeholders_inherit_layout_and_master() {
    let rendered = convert_pptx(&sample(), &fonts(), Options::default()).unwrap();
    assert!(
        rendered.unsupported.is_empty(),
        "{:?}",
        rendered.unsupported
    );
    assert_eq!(rendered.pages, 2);
    let source = &rendered.source;
    // Title at the master's place and size, in tx2 (1F3864).
    assert!(source.contains("dx: 36pt, dy: 16.22pt"), "{source}");
    assert!(source.contains("size: 40pt, weight: \"bold\", fill: rgb(\"#1f3864\")"));
    // Body bullets from the master, the second level's dash, numbers.
    assert!(source.contains("#\"•\""));
    assert!(source.contains("#\"–\""));
    assert!(source.contains("#\"1.\"") && source.contains("#\"2.\""));
    // Shape style: fill accent1 (2F5597), white text, line shaded.
    assert!(source.contains("fill: rgb(\"#2f5597\")"));
    assert!(source.contains("fill: rgb(\"#ffffff\"))[#\"Mục tiêu: 20 tỷ\"]"));
    // Translucent ellipse; slide number; the master's rule.
    assert!(source.contains("ellipse("));
    assert!(source.contains("rgb(\"#c55a1199\")"));
    assert!(source.contains("#\"1\"]"));
    assert!(source.contains("line(start:"));
    // Slide two: gradient background, the group scaled by half, the
    // table style's header fill and bands, the picture cropped.
    assert!(source.contains("#page(fill: gradient.linear("));
    assert!(source.contains("dx: 36pt, dy: 23.62pt, box(width: 70.87pt, height: 39.37pt)"));
    // A preset other than a rectangle or ellipse, from its definition.
    assert!(source.contains("curve(fill: "));
    assert!(source.contains("table.cell(x: 0, y: 0, fill: rgb(\"#2f5597\")"));
    assert!(source.contains("weight: \"bold\", fill: rgb(\"#ffffff\"))[#\"Miền\"]"));
    assert!(source.contains("rotate(10deg"));
    assert!(source.contains("dx: -23.62pt"));
}

#[test]
fn charts_whose_part_is_missing_fall_back() {
    let chart = slide_one().replace(
        "</p:spTree>",
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="9" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId9"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree>"#,
    );
    let pptx = deck(&chart, &slide_two());
    match convert_pptx(&pptx, &fonts(), Options::default()) {
        Err(Error::Unsupported(features)) => assert_eq!(features, vec!["charts"]),
        other => panic!("expected unsupported, got {:?}", other.map(|r| r.pages)),
    }
    assert!(pptx_gaps(&pptx, &fonts()).unwrap().contains("charts"));
    assert_eq!(convert_pptx(&pptx, &fonts(), BEST_EFFORT).unwrap().pages, 2);
}

#[test]
fn hidden_slides_are_not_printed() {
    let hidden = slide_two().replacen("<p:sld ", "<p:sld show=\"0\" ", 1);
    let rendered =
        convert_pptx(&deck(&slide_one(), &hidden), &fonts(), Options::default()).unwrap();
    assert_eq!(rendered.pages, 1);
}

#[test]
fn tables_without_a_style_take_the_default_one() {
    let plain = slide_two().replace(
        "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>",
        "",
    );
    let rendered = convert_pptx(&deck(&slide_one(), &plain), &fonts(), Options::default()).unwrap();
    assert!(
        rendered
            .source
            .contains("table.cell(x: 0, y: 0, fill: rgb(\"#2f5597\")")
    );
}

#[test]
fn gradient_stops_short_of_the_ends_hold_their_colours() {
    // Stops at 30% and 60% (and two at 100%, as PowerPoint writes after a
    // colour is dragged to the end): Typst wants a stop at 0% and at 100%.
    let solid = r#"<a:solidFill><a:schemeClr val="accent2"><a:alpha val="60000"/></a:schemeClr></a:solidFill>"#;
    for stops in [
        r#"<a:gs pos="30000"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="60000"><a:srgbClr val="0000FF"/></a:gs>"#,
        r#"<a:gs pos="100000"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs>"#,
    ] {
        let slide = slide_one().replace(
            solid,
            &format!(r#"<a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#),
        );
        let rendered =
            convert_pptx(&deck(&slide, &slide_two()), &fonts(), Options::default()).unwrap();
        assert!(
            rendered
                .source
                .contains(r##"gradient.linear((rgb("#ff0000"), 0%)"##),
            "{}",
            rendered.source
        );
        assert!(
            rendered
                .source
                .contains(r##"(rgb("#0000ff"), 100%), angle: 90deg)"##)
        );
    }
}

#[test]
fn any_preset_and_custom_geometry_is_drawn() {
    let shapes = slide_one().replace(
        "</p:spTree>",
        r#"<p:sp><p:nvSpPr><p:cNvPr id="10" name="Star"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="star5"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFC000"/></a:solidFill></p:spPr></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="11" name="Brace"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="1270000"/><a:ext cx="635000" cy="1270000"/></a:xfrm><a:prstGeom prst="leftBrace"><a:avLst/></a:prstGeom><a:ln w="12700"><a:solidFill><a:srgbClr val="7030A0"/></a:solidFill></a:ln></p:spPr></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="12" name="Cloud"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:custGeom><a:avLst/><a:gdLst/><a:pathLst><a:path w="2" h="2"><a:moveTo><a:pt x="0" y="1"/></a:moveTo><a:arcTo wR="1" hR="1" stAng="10800000" swAng="10800000"/><a:close/></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="00B050"/></a:solidFill></p:spPr></p:sp>
</p:spTree>"#,
    );
    let rendered =
        convert_pptx(&deck(&shapes, &slide_two()), &fonts(), Options::default()).unwrap();
    let source = &rendered.source;
    // A star from the standard's definition: ten corners.
    let star = source.split("rgb(\"#ffc000\")").nth(1).unwrap();
    let star = &star[..star.find("curve.close").unwrap()];
    assert_eq!(star.matches("curve.line").count(), 9, "{star}");
    // A brace is only stroked: its fill path has no outline and vice versa.
    assert!(source.contains("stroke: 1pt + rgb(\"#7030a0\"), curve.move("));
    // A custom half circle, 100 × 50 pt: an arc as Bézier pieces.
    let cloud = source.split("rgb(\"#00b050\")").nth(1).unwrap();
    assert!(cloud.contains("curve.move((0pt, 25pt))"), "{cloud}");
    assert!(cloud.contains("curve.cubic("));
}

#[test]
fn pictures_missing_from_the_package_are_left_out() {
    let broken = slide_one().replace(
        "</p:spTree>",
        r#"<p:pic><p:nvPicPr><p:cNvPr id="13" name="Gone"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdNowhere"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></a:xfrm></p:spPr></p:pic></p:spTree>"#,
    );
    let rendered =
        convert_pptx(&deck(&broken, &slide_two()), &fonts(), Options::default()).unwrap();
    assert!(rendered.approximations.contains("missing-pictures"));
    let linked = slide_one().replace(
        "</p:spTree>",
        r#"<p:pic><p:nvPicPr><p:cNvPr id="13" name="Linked"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:link="rIdOutside"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></a:xfrm></p:spPr></p:pic></p:spTree>"#,
    );
    match convert_pptx(&deck(&linked, &slide_two()), &fonts(), Options::default()) {
        Err(Error::Unsupported(features)) => assert_eq!(features, vec!["images"]),
        other => panic!("expected unsupported, got {:?}", other.map(|r| r.pages)),
    }
}
