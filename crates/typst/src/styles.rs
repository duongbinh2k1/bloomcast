//! `styles.xml` and theme fonts → resolved paragraph/run properties.
//! Cascade: docDefaults → paragraph style chain (`basedOn`) → character style
//! chain → direct formatting. Everything is resolved at parse time, so the
//! Typst generator never sees Word's inheritance.

use std::collections::HashMap;

use crate::model::{
    Align, BorderLine, CellBorders, FrameProps, LineSpacing, LineStyle, MarginSides,
    ParagraphBorders, ParagraphProps, RunProps, TabKind, TabLeader, TabStop, TableBorders,
    VerticalAlign,
};
use crate::numbering::NumberRef;
use crate::xml::Element;

/// Twentieths of a point.
pub fn twips(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok().map(|v| v / 20.0)
}

/// `w:val` toggles: absent or true/1/on → true.
pub fn toggle(element: &Element) -> bool {
    !matches!(element.attr("val"), Some("0" | "false" | "off" | "none"))
}

#[derive(Debug, Default)]
struct Style {
    based_on: Option<String>,
    paragraph: ParagraphProps,
    run: RunProps,
    /// Table styles: the lines `w:tblPr/w:tblBorders` draws.
    borders: Option<TableBorders>,
    /// Table styles: `w:tblPr/w:tblCellMar`.
    cell_margins: MarginSides,
    /// Paragraph styles: list numbering (`w:pPr/w:numPr`).
    number: Option<NumberRef>,
}

#[derive(Debug, Default)]
pub struct StyleSheet {
    default_paragraph: ParagraphProps,
    default_run: RunProps,
    paragraph_styles: HashMap<String, Style>,
    character_styles: HashMap<String, Style>,
    table_styles: HashMap<String, Style>,
    default_paragraph_style: Option<String>,
    theme: ThemeFonts,
}

/// Latin fonts of the theme (`minorHAnsi`/`majorHAnsi`).
#[derive(Debug, Default, Clone)]
pub struct ThemeFonts {
    pub minor: Option<String>,
    pub major: Option<String>,
}

impl ThemeFonts {
    pub fn read(theme: Option<&Element>) -> Self {
        let Some(theme) = theme else {
            return Self::default();
        };
        let latin = |which: &str| {
            find(theme, "fontScheme")
                .and_then(|scheme| scheme.child(which))
                .and_then(|font| font.child("latin"))
                .and_then(|latin| latin.attr("typeface"))
                .filter(|face| !face.is_empty())
                .map(str::to_string)
        };
        Self {
            minor: latin("minorFont"),
            major: latin("majorFont"),
        }
    }
}

fn find<'a>(element: &'a Element, name: &str) -> Option<&'a Element> {
    if element.name == name {
        return Some(element);
    }
    element.elements().find_map(|child| find(child, name))
}

impl StyleSheet {
    pub fn read(styles: Option<&Element>, theme: ThemeFonts) -> Self {
        let mut sheet = Self {
            theme,
            ..Self::default()
        };
        let Some(styles) = styles else {
            return sheet;
        };
        if let Some(defaults) = styles.child("docDefaults") {
            if let Some(ppr) = defaults.child("pPrDefault").and_then(|d| d.child("pPr")) {
                sheet.default_paragraph = paragraph_props(ppr);
            }
            if let Some(rpr) = defaults.child("rPrDefault").and_then(|d| d.child("rPr")) {
                sheet.default_run = sheet.run_props(rpr);
            }
        }
        for style in styles.elements().filter(|e| e.name == "style") {
            let Some(id) = style.attr("styleId") else {
                continue;
            };
            let entry = Style {
                based_on: style.child_val("basedOn").map(str::to_string),
                paragraph: style.child("pPr").map(paragraph_props).unwrap_or_default(),
                run: style
                    .child("rPr")
                    .map(|rpr| sheet.run_props(rpr))
                    .unwrap_or_default(),
                borders: style
                    .child("tblPr")
                    .and_then(|p| p.child("tblBorders"))
                    .map(table_borders),
                cell_margins: style
                    .child("tblPr")
                    .and_then(|p| p.child("tblCellMar"))
                    .map(margin_sides)
                    .unwrap_or_default(),
                number: style
                    .child("pPr")
                    .and_then(|p| p.child("numPr"))
                    .and_then(NumberRef::read),
            };
            match style.attr("type") {
                Some("paragraph") => {
                    if style
                        .attr("default")
                        .is_some_and(|d| d == "1" || d == "true")
                    {
                        sheet.default_paragraph_style = Some(id.to_string());
                    }
                    sheet.paragraph_styles.insert(id.to_string(), entry);
                }
                Some("character") => {
                    sheet.character_styles.insert(id.to_string(), entry);
                }
                Some("table") => {
                    sheet.table_styles.insert(id.to_string(), entry);
                }
                _ => {}
            }
        }
        sheet
    }

    /// Properties of a paragraph style (or the default one) with docDefaults under it.
    pub fn paragraph_style(&self, id: Option<&str>) -> (ParagraphProps, RunProps) {
        let id = id
            .filter(|id| self.paragraph_styles.contains_key(*id))
            .or(self.default_paragraph_style.as_deref());
        let chain = chain(&self.paragraph_styles, id);
        let mut paragraph = self.default_paragraph.clone();
        let mut run = self.default_run.clone();
        for style in chain.iter().rev() {
            paragraph = paragraph.overlay(&style.paragraph);
            run = run.overlay(&style.run);
        }
        (paragraph, run)
    }

    /// List numbering a paragraph style (or one it is based on) applies.
    pub fn paragraph_number(&self, id: Option<&str>) -> Option<NumberRef> {
        let id = id
            .filter(|id| self.paragraph_styles.contains_key(*id))
            .or(self.default_paragraph_style.as_deref());
        chain(&self.paragraph_styles, id)
            .iter()
            .find_map(|style| style.number.clone())
    }

    /// The lines a table style (or one it is based on) draws.
    /// An unknown style draws none, as in Word.
    pub fn table_borders(&self, id: Option<&str>) -> TableBorders {
        chain(&self.table_styles, id)
            .iter()
            .find_map(|style| style.borders)
            .unwrap_or_default()
    }

    /// Cell margins a table style chain sets, side by side (the nearest
    /// style that names a side wins).
    pub fn table_cell_margins(&self, id: Option<&str>) -> MarginSides {
        chain(&self.table_styles, id)
            .iter()
            .rev()
            .fold(MarginSides::default(), |sides, style| {
                sides.overlay(style.cell_margins)
            })
    }

    /// Run properties of a character style chain.
    pub fn character_style(&self, id: Option<&str>) -> RunProps {
        chain(&self.character_styles, id)
            .iter()
            .rev()
            .fold(RunProps::default(), |run, style| run.overlay(&style.run))
    }

    /// Direct run properties (`w:rPr`).
    pub fn run_props(&self, rpr: &Element) -> RunProps {
        let mut props = RunProps::default();
        for child in rpr.elements() {
            match child.name.as_str() {
                "rFonts" => props.font = self.font_name(child),
                "sz" => {
                    props.size = child
                        .attr("val")
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|half| half / 2.0)
                }
                "b" => props.bold = Some(toggle(child)),
                "i" => props.italic = Some(toggle(child)),
                "strike" | "dstrike" => props.strike = Some(toggle(child)),
                "caps" => props.caps = Some(toggle(child)),
                "u" => props.underline = Some(child.attr("val").is_some_and(|v| v != "none")),
                "color" => props.color = child.attr("val").and_then(hex_color),
                "highlight" => props.highlight = child.attr("val").and_then(highlight_color),
                "shd" => {
                    if let Some(fill) = child.attr("fill").and_then(hex_color) {
                        props.highlight = Some(fill);
                    }
                }
                "vertAlign" => {
                    props.vertical = match child.attr("val") {
                        Some("superscript") => Some(VerticalAlign::Superscript),
                        Some("subscript") => Some(VerticalAlign::Subscript),
                        _ => None,
                    }
                }
                _ => {}
            }
        }
        props
    }

    /// The Latin font of `w:rFonts`: explicit names first, then theme fonts.
    fn font_name(&self, fonts: &Element) -> Option<String> {
        for key in ["ascii", "hAnsi"] {
            if let Some(name) = fonts.attr(key).filter(|n| !n.is_empty()) {
                return Some(name.to_string());
            }
        }
        for key in ["asciiTheme", "hAnsiTheme"] {
            match fonts.attr(key) {
                Some(theme) if theme.starts_with("major") => return self.theme.major.clone(),
                Some(theme) if theme.starts_with("minor") => return self.theme.minor.clone(),
                _ => {}
            }
        }
        None
    }
}

/// The style and its `basedOn` ancestors, nearest first; cycles are cut.
fn chain<'a>(styles: &'a HashMap<String, Style>, id: Option<&str>) -> Vec<&'a Style> {
    let mut chain = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut next = id;
    while let Some(id) = next {
        if seen.contains(&id) || chain.len() > 32 {
            break;
        }
        let Some((key, style)) = styles.get_key_value(id) else {
            break;
        };
        seen.push(key.as_str());
        chain.push(style);
        next = style.based_on.as_deref();
    }
    chain
}

/// Direct paragraph properties (`w:pPr`).
pub fn paragraph_props(ppr: &Element) -> ParagraphProps {
    let mut props = ParagraphProps::default();
    for child in ppr.elements() {
        match child.name.as_str() {
            "jc" => {
                props.align = match child.attr("val") {
                    Some("center") => Some(Align::Center),
                    Some("right" | "end") => Some(Align::Right),
                    Some(
                        "both" | "distribute" | "lowKashida" | "mediumKashida" | "highKashida",
                    ) => Some(Align::Justify),
                    Some("left" | "start") => Some(Align::Left),
                    _ => None,
                }
            }
            "ind" => {
                let get = |keys: &[&str]| keys.iter().find_map(|k| child.attr(k)).and_then(twips);
                if let Some(left) = get(&["left", "start"]) {
                    props.indent_left = Some(left);
                }
                if let Some(right) = get(&["right", "end"]) {
                    props.indent_right = Some(right);
                }
                if let Some(hanging) = get(&["hanging"]) {
                    props.first_line = Some(-hanging);
                } else if let Some(first) = get(&["firstLine"]) {
                    props.first_line = Some(first);
                }
            }
            "spacing" => {
                if let Some(before) = child.attr("before").and_then(twips) {
                    props.space_before = Some(before);
                }
                if let Some(after) = child.attr("after").and_then(twips) {
                    props.space_after = Some(after);
                }
                if let Some(line) = child.attr("line").and_then(|v| v.parse::<f64>().ok()) {
                    props.line = Some(match child.attr("lineRule") {
                        Some("exact") => LineSpacing::Exact(line / 20.0),
                        Some("atLeast") => LineSpacing::AtLeast(line / 20.0),
                        _ => LineSpacing::Auto(line / 240.0),
                    });
                }
            }
            "pageBreakBefore" => props.page_break_before = Some(toggle(child)),
            "keepNext" => props.keep_next = Some(toggle(child)),
            "keepLines" => props.keep_lines = Some(toggle(child)),
            "widowControl" => props.widow_control = Some(toggle(child)),
            "tabs" => {
                let mut stops: Vec<TabStop> = child
                    .elements()
                    .filter(|t| t.name == "tab")
                    .filter_map(|t| {
                        let kind = match t.attr("val") {
                            Some("center") => TabKind::Center,
                            Some("right" | "end") => TabKind::Right,
                            Some("decimal") => TabKind::Decimal,
                            Some("clear") => TabKind::Clear,
                            // A bar tab draws a line and stops nothing.
                            Some("bar") => return None,
                            _ => TabKind::Left,
                        };
                        let leader = match t.attr("leader") {
                            Some("dot") => TabLeader::Dot,
                            Some("hyphen") => TabLeader::Hyphen,
                            Some("underscore" | "heavy") => TabLeader::Underscore,
                            Some("middleDot") => TabLeader::MiddleDot,
                            _ => TabLeader::None,
                        };
                        Some(TabStop {
                            position: t.attr("pos").and_then(twips)?,
                            kind,
                            leader,
                        })
                    })
                    .collect();
                stops.sort_by(|a, b| a.position.total_cmp(&b.position));
                props.tabs = Some(stops);
            }
            "pBdr" => {
                let get = |names: &[&str]| {
                    names
                        .iter()
                        .find_map(|n| child.child(n))
                        .and_then(border_line)
                };
                props.borders = Some(Box::new(ParagraphBorders {
                    top: get(&["top"]),
                    left: get(&["left", "start"]),
                    bottom: get(&["bottom"]),
                    right: get(&["right", "end"]),
                    between: get(&["between"]),
                }));
            }
            "shd" => props.shading = Some(shading(child)),
            "framePr" => props.frame = Some(Box::new(frame_props(child))),
            _ => {}
        }
    }
    props
}

/// A `w:pBdr` side, `None` when it draws nothing.
fn border_line(border: &Element) -> Option<BorderLine> {
    if !visible(border) {
        return None;
    }
    let style = match border.attr("val") {
        Some("dotted") => LineStyle::Dotted,
        Some("dashed" | "dashSmallGap" | "dotDash" | "dotDotDash") => LineStyle::Dashed,
        Some("double") => LineStyle::Double,
        _ => LineStyle::Solid,
    };
    let eighths = border
        .attr("sz")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(4.0);
    Some(BorderLine {
        // Word draws `sz` between 2 (¼pt) and 96 (12pt).
        width: eighths.clamp(2.0, 96.0) / 8.0,
        color: border.attr("color").and_then(hex_color),
        space: border
            .attr("space")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
        style,
    })
}

/// `w:shd` as a fill: `RRGGBB`, or an empty string when it clears one.
fn shading(shd: &Element) -> String {
    let solid = shd.attr("val") == Some("solid");
    let fill = if solid {
        // Solid shading paints the pattern colour (automatic: black).
        Some(
            shd.attr("color")
                .and_then(hex_color)
                .unwrap_or_else(|| "000000".to_string()),
        )
    } else {
        shd.attr("fill").and_then(hex_color)
    };
    fill.unwrap_or_default()
}

/// The sides a `w:tblCellMar` or `w:tcMar` sets; widths other than
/// twips (`pct`, `auto`) are left to the table's default.
pub fn margin_sides(margins: &Element) -> MarginSides {
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| margins.child(n))
            .filter(|m| matches!(m.attr("type"), None | Some("dxa" | "nil")))
            .and_then(|m| {
                if m.attr("type") == Some("nil") {
                    Some(0.0)
                } else {
                    m.attr("w").and_then(twips)
                }
            })
    };
    MarginSides {
        top: get(&["top"]),
        left: get(&["left", "start"]),
        bottom: get(&["bottom"]),
        right: get(&["right", "end"]),
    }
}

/// Whether one border element (`w:top`, `w:insideH`…) draws a line.
fn visible(border: &Element) -> bool {
    !matches!(border.attr("val"), None | Some("nil" | "none"))
}

/// One side of a `tblBorders`/`tcBorders`, by its Word 2007 or 2010 name.
fn side(borders: &Element, names: &[&str]) -> Option<bool> {
    names
        .iter()
        .find_map(|name| borders.child(name))
        .map(visible)
}

/// The lines a `w:tblBorders` draws; a missing side draws nothing.
pub fn table_borders(borders: &Element) -> TableBorders {
    let get = |names: &[&str]| side(borders, names).unwrap_or(false);
    TableBorders {
        top: get(&["top"]),
        left: get(&["left", "start"]),
        bottom: get(&["bottom"]),
        right: get(&["right", "end"]),
        inside_h: get(&["insideH"]),
        inside_v: get(&["insideV"]),
    }
}

/// A cell's `w:tcBorders`: only the sides it names override the table.
pub fn cell_borders(borders: &Element) -> CellBorders {
    CellBorders {
        top: side(borders, &["top"]),
        left: side(borders, &["left", "start"]),
        bottom: side(borders, &["bottom"]),
        right: side(borders, &["right", "end"]),
    }
}

fn hex_color(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 6 && value.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| value.to_ascii_uppercase())
}

/// `w:highlight` names → RGB (ECMA-376 17.18.40).
fn highlight_color(name: &str) -> Option<String> {
    let rgb = match name {
        "yellow" => "FFFF00",
        "green" => "00FF00",
        "cyan" => "00FFFF",
        "magenta" => "FF00FF",
        "blue" => "0000FF",
        "red" => "FF0000",
        "darkBlue" => "000080",
        "darkCyan" => "008080",
        "darkGreen" => "008000",
        "darkMagenta" => "800080",
        "darkRed" => "800000",
        "darkYellow" => "808000",
        "darkGray" => "808080",
        "lightGray" => "C0C0C0",
        "black" => "000000",
        "white" => "FFFFFF",
        _ => return None,
    };
    Some(rgb.to_string())
}

/// `w:framePr`, attributes as written (positions in points).
fn frame_props(frame: &Element) -> FrameProps {
    let length = |key: &str| frame.attr(key).and_then(twips);
    let text = |key: &str| frame.attr(key).map(str::to_string);
    FrameProps {
        width: length("w"),
        height: length("h"),
        height_rule: text("hRule"),
        x: length("x"),
        x_align: text("xAlign"),
        y: length("y"),
        y_align: text("yAlign"),
        h_anchor: text("hAnchor"),
        v_anchor: text("vAnchor"),
        wrap: text("wrap"),
        h_space: length("hSpace"),
        v_space: length("vSpace"),
        drop_cap: text("dropCap"),
        lines: frame.attr("lines").and_then(|v| v.parse().ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml::parse;

    const STYLES: &str = r#"<w:styles xmlns:w="w">
      <w:docDefaults>
        <w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi"/><w:sz w:val="22"/></w:rPr></w:rPrDefault>
        <w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault>
      </w:docDefaults>
      <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:rPr><w:rFonts w:ascii="Times New Roman"/><w:sz w:val="26"/></w:rPr></w:style>
      <w:style w:type="paragraph" w:styleId="Title"><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>
      <w:style w:type="paragraph" w:styleId="Loop"><w:basedOn w:val="Loop"/></w:style>
      <w:style w:type="table" w:styleId="Grid"><w:tblPr><w:tblBorders><w:top w:val="single"/><w:insideV w:val="single"/><w:bottom w:val="nil"/></w:tblBorders></w:tblPr></w:style>
      <w:style w:type="table" w:styleId="GridChild"><w:basedOn w:val="Grid"/></w:style>
      <w:style w:type="character" w:styleId="Strong"><w:rPr><w:b/><w:color w:val="ff0000"/></w:rPr></w:style>
    </w:styles>"#;

    fn sheet() -> StyleSheet {
        let styles = parse("styles.xml", STYLES.as_bytes()).unwrap();
        StyleSheet::read(
            Some(&styles),
            ThemeFonts {
                minor: Some("Calibri".into()),
                major: None,
            },
        )
    }

    #[test]
    fn cascade_defaults_then_style_chain() {
        let sheet = sheet();
        let (p, r) = sheet.paragraph_style(Some("Title"));
        assert_eq!(p.align, Some(Align::Center));
        assert_eq!(p.space_after, Some(8.0));
        assert!(matches!(p.line, Some(LineSpacing::Auto(f)) if (f - 259.0 / 240.0).abs() < 1e-9));
        assert_eq!(r.font.as_deref(), Some("Times New Roman"));
        assert_eq!(r.size, Some(13.0));
        assert_eq!(r.bold, Some(true));
    }

    #[test]
    fn unknown_style_falls_back_to_default_paragraph_and_cycles_stop() {
        let sheet = sheet();
        let (_, r) = sheet.paragraph_style(Some("Missing"));
        assert_eq!(r.size, Some(13.0));
        let (_, r) = sheet.paragraph_style(Some("Loop"));
        assert_eq!(r.size, Some(11.0));
        assert_eq!(r.font.as_deref(), Some("Calibri"));
    }

    #[test]
    fn table_borders_come_from_the_style_chain() {
        let sheet = sheet();
        let inherited = sheet.table_borders(Some("GridChild"));
        assert!(inherited.top && inherited.inside_v);
        assert!(!inherited.bottom && !inherited.left && !inherited.inside_h);
        assert!(!sheet.table_borders(Some("TableGrid")).any());
        assert!(!sheet.table_borders(None).any());
    }

    #[test]
    fn character_style_and_direct_props() {
        let sheet = sheet();
        let c = sheet.character_style(Some("Strong"));
        assert_eq!(c.bold, Some(true));
        assert_eq!(c.color.as_deref(), Some("FF0000"));
        let rpr = parse(
            "x",
            br#"<w:rPr xmlns:w="w"><w:b w:val="0"/><w:u w:val="single"/><w:highlight w:val="yellow"/><w:vertAlign w:val="superscript"/></w:rPr>"#,
        )
        .unwrap();
        let direct = sheet.run_props(&rpr);
        assert_eq!(direct.bold, Some(false));
        assert_eq!(direct.underline, Some(true));
        assert_eq!(direct.highlight.as_deref(), Some("FFFF00"));
        assert_eq!(direct.vertical, Some(VerticalAlign::Superscript));
        assert_eq!(c.overlay(&direct).bold, Some(false));
    }

    #[test]
    fn indentation_and_tabs() {
        let ppr = parse(
            "x",
            br#"<w:pPr xmlns:w="w"><w:ind w:left="720" w:hanging="360"/><w:tabs><w:tab w:val="right" w:pos="9000"/><w:tab w:val="center" w:pos="4500"/><w:tab w:val="clear" w:pos="100"/></w:tabs><w:spacing w:line="300" w:lineRule="exact"/></w:pPr>"#,
        )
        .unwrap();
        let p = paragraph_props(&ppr);
        assert_eq!(p.indent_left, Some(36.0));
        assert_eq!(p.first_line, Some(-18.0));
        assert_eq!(p.line, Some(LineSpacing::Exact(15.0)));
        let tabs = p.tabs.unwrap();
        // Clear stops stay until styles are merged.
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs[0].kind, TabKind::Clear);
        assert_eq!(tabs[1].kind, TabKind::Center);
        assert_eq!(tabs[2].position, 450.0);
    }
}
