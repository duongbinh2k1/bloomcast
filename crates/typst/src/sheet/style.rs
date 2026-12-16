//! `xl/styles.xml` and the theme colours: cell formats (`cellXfs`) resolved
//! into fonts, fills, borders, alignment and number formats, plus the
//! differential formats (`dxfs`) conditional formats apply.

use crate::xml::Element;

/// An sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// Theme colour slots in the order cells index them (`theme="n"`): Excel
/// swaps the first two pairs of the scheme (light before dark).
#[derive(Debug, Clone)]
pub struct Theme {
    colours: [Rgb; 12],
}

/// The Office theme colours, used when the package has no theme.
const OFFICE_THEME: [Rgb; 12] = [
    Rgb(0xFF, 0xFF, 0xFF),
    Rgb(0x00, 0x00, 0x00),
    Rgb(0xE7, 0xE6, 0xE6),
    Rgb(0x44, 0x54, 0x6A),
    Rgb(0x44, 0x72, 0xC4),
    Rgb(0xED, 0x7D, 0x31),
    Rgb(0xA5, 0xA5, 0xA5),
    Rgb(0xFF, 0xC0, 0x00),
    Rgb(0x5B, 0x9B, 0xD5),
    Rgb(0x70, 0xAD, 0x47),
    Rgb(0x05, 0x63, 0xC1),
    Rgb(0x95, 0x4F, 0x72),
];

impl Default for Theme {
    fn default() -> Self {
        Self {
            colours: OFFICE_THEME,
        }
    }
}

impl Theme {
    pub fn read(theme: Option<&Element>) -> Self {
        let Some(scheme) = theme
            .and_then(|t| t.child("themeElements"))
            .and_then(|e| e.child("clrScheme"))
        else {
            return Self::default();
        };
        let mut colours = OFFICE_THEME;
        let names = [
            "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        for (slot, name) in names.iter().enumerate() {
            let Some(entry) = scheme.child(name) else {
                continue;
            };
            let value = entry
                .child("srgbClr")
                .and_then(|c| c.attr("val"))
                .or_else(|| entry.child("sysClr").and_then(|c| c.attr("lastClr")));
            if let Some(rgb) = value.and_then(hex_rgb) {
                colours[slot] = rgb;
            }
        }
        Self { colours }
    }
}

/// Theme slot names, in the order of `Theme::colours`.
const SLOTS: [&str; 12] = [
    "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

impl Theme {
    /// A theme colour by its slot name (`dk1`, `accent2`…).
    pub fn named(&self, name: &str) -> Option<Rgb> {
        SLOTS
            .iter()
            .position(|s| *s == name)
            .map(|i| self.colours[i])
    }
}

/// `RRGGBB` or `AARRGGBB`.
pub(crate) fn hex_rgb(value: &str) -> Option<Rgb> {
    let value = value.trim();
    let hex = match value.len() {
        8 => &value[2..],
        6 => value,
        _ => return None,
    };
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some(Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// The legacy 64-colour palette (`indexed="n"`).
const INDEXED: [u32; 64] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x000000,
    0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000, 0x008000,
    0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366, 0xFFFFCC,
    0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF,
    0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF,
    0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600,
    0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399,
    0x333333,
];

/// A colour element (`color`, `fgColor`, `bgColor`); `None` for automatic
/// or unreadable colours.
pub fn colour(element: &Element, theme: &Theme) -> Option<Rgb> {
    if element
        .attr("auto")
        .is_some_and(|v| v == "1" || v == "true")
    {
        return None;
    }
    let base = if let Some(rgb) = element.attr("rgb") {
        hex_rgb(rgb)?
    } else if let Some(index) = element.attr("theme") {
        *theme.colours.get(index.parse::<usize>().ok()?)?
    } else {
        let index = element.attr("indexed")?;
        let n = *INDEXED.get(index.parse::<usize>().ok()?)?;
        Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
    };
    let tint = element
        .attr("tint")
        .and_then(|t| t.parse::<f64>().ok())
        .unwrap_or(0.0);
    Some(if tint == 0.0 {
        base
    } else {
        tinted(base, tint)
    })
}

/// Excel's tint: lightness moved toward black (negative) or white.
fn tinted(rgb: Rgb, tint: f64) -> Rgb {
    let (h, s, l) = hsl(rgb);
    let l = if tint < 0.0 {
        l * (1.0 + tint)
    } else {
        l * (1.0 - tint) + tint
    };
    from_hsl(h, s, l.clamp(0.0, 1.0))
}

pub(crate) fn hsl(Rgb(r, g, b): Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

pub(crate) fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let channel = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    if s == 0.0 {
        let v = channel(l);
        return Rgb(v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Rgb(
        channel(hue(h + 1.0 / 3.0)),
        channel(hue(h)),
        channel(hue(h - 1.0 / 3.0)),
    )
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Font {
    pub name: Option<String>,
    /// Points.
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub strike: bool,
    pub colour: Option<Rgb>,
    pub script: Script,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Script {
    #[default]
    Baseline,
    Super,
    Sub,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edge {
    /// Points; 0 = no line.
    pub width: f64,
    pub dash: Dash,
    pub colour: Option<Rgb>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
    Mixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Border {
    pub left: Edge,
    pub right: Edge,
    pub top: Edge,
    pub bottom: Edge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Horizontal {
    /// Text left, numbers right, booleans and errors centred.
    #[default]
    General,
    Left,
    Center,
    Right,
    Justify,
    /// Centred over the run of empty cells to the right.
    CenterContinuous,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Vertical {
    Top,
    Center,
    #[default]
    Bottom,
}

/// A resolved cell format.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Format {
    pub font: Font,
    pub fill: Option<Rgb>,
    pub border: Border,
    pub horizontal: Horizontal,
    pub vertical: Vertical,
    pub wrap: bool,
    pub shrink: bool,
    pub indent: u32,
    pub rotation: u32,
    pub number: String,
}

/// A differential format from a conditional format: only what it sets.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dxf {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub strike: Option<bool>,
    pub underline: Option<Underline>,
    pub colour: Option<Rgb>,
    pub fill: Option<Rgb>,
    pub number: Option<String>,
    /// Sets borders, which are drawn only approximately.
    pub border: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Styles {
    pub formats: Vec<Format>,
    pub dxfs: Vec<Dxf>,
    /// Fills drawn as a solid colour although they are a pattern or gradient.
    pub patterned: bool,
}

impl Styles {
    pub fn read(styles: Option<&Element>, theme: &Theme) -> Self {
        let Some(root) = styles else {
            return Self {
                formats: vec![default_format()],
                ..Self::default()
            };
        };
        let mut patterned = false;
        let custom: Vec<(u32, String)> = list(root, "numFmts", "numFmt")
            .filter_map(|f| {
                Some((
                    f.attr("numFmtId")?.parse().ok()?,
                    f.attr("formatCode")?.to_string(),
                ))
            })
            .collect();
        let number = |id: u32| -> String {
            custom
                .iter()
                .find(|(n, _)| *n == id)
                .map(|(_, code)| code.clone())
                .unwrap_or_else(|| builtin_format(id).to_string())
        };
        let fonts: Vec<Font> = list(root, "fonts", "font")
            .map(|f| font(f, theme))
            .collect();
        let fills: Vec<Option<Rgb>> = list(root, "fills", "fill")
            .map(|f| fill(f, theme, &mut patterned))
            .collect();
        let borders: Vec<Border> = list(root, "borders", "border")
            .map(|b| border(b, theme))
            .collect();
        let default_font = fonts
            .first()
            .cloned()
            .unwrap_or_else(|| default_format().font);
        let mut formats: Vec<Format> = list(root, "cellXfs", "xf")
            .map(|xf| {
                let index = |name: &str| {
                    xf.attr(name)
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0)
                };
                let alignment = xf.child("alignment");
                let align = |name: &str| alignment.and_then(|a| a.attr(name));
                Format {
                    font: fonts
                        .get(index("fontId"))
                        .cloned()
                        .unwrap_or_else(|| default_font.clone()),
                    fill: fills.get(index("fillId")).copied().flatten(),
                    border: borders.get(index("borderId")).copied().unwrap_or_default(),
                    horizontal: match align("horizontal") {
                        Some("left") => Horizontal::Left,
                        Some("center") => Horizontal::Center,
                        Some("right") => Horizontal::Right,
                        Some("justify" | "distributed") => Horizontal::Justify,
                        Some("centerContinuous") => Horizontal::CenterContinuous,
                        Some("fill") => Horizontal::Fill,
                        _ => Horizontal::General,
                    },
                    vertical: match align("vertical") {
                        Some("top") => Vertical::Top,
                        Some("center" | "justify" | "distributed") => Vertical::Center,
                        _ => Vertical::Bottom,
                    },
                    wrap: align("wrapText").is_some_and(truthy),
                    shrink: align("shrinkToFit").is_some_and(truthy),
                    indent: align("indent").and_then(|v| v.parse().ok()).unwrap_or(0),
                    rotation: align("textRotation")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                    number: number(index("numFmtId") as u32),
                }
            })
            .collect();
        if formats.is_empty() {
            formats.push(Format {
                font: default_font,
                ..default_format()
            });
        }
        let dxfs = list(root, "dxfs", "dxf")
            .map(|d| dxf(d, theme, &number))
            .collect();
        Self {
            formats,
            dxfs,
            patterned,
        }
    }

    /// The format of style index `s` (the first one when out of range).
    pub fn format(&self, s: usize) -> &Format {
        self.formats.get(s).unwrap_or(&self.formats[0])
    }

    /// The workbook's default font (the Normal style).
    pub fn default_font(&self) -> &Font {
        &self.formats[0].font
    }
}

fn default_format() -> Format {
    Format {
        font: Font {
            name: Some("Calibri".to_string()),
            size: 11.0,
            ..Font::default()
        },
        number: "General".to_string(),
        ..Format::default()
    }
}

fn truthy(value: &str) -> bool {
    value == "1" || value == "true"
}

fn list<'a>(root: &'a Element, group: &str, item: &'a str) -> impl Iterator<Item = &'a Element> {
    root.child(group)
        .into_iter()
        .flat_map(move |g| g.elements().filter(move |e| e.name == item))
}

/// A toggle such as `<b/>` or `<b val="0"/>`.
fn on(element: &Element, name: &str) -> Option<bool> {
    element
        .child(name)
        .map(|e| e.attr("val").is_none_or(|v| v != "0" && v != "false"))
}

fn font(element: &Element, theme: &Theme) -> Font {
    Font {
        name: element.child_val("name").map(str::to_string),
        size: element
            .child_val("sz")
            .and_then(|v| v.parse().ok())
            .filter(|s: &f64| *s > 0.0)
            .unwrap_or(11.0),
        bold: on(element, "b").unwrap_or(false),
        italic: on(element, "i").unwrap_or(false),
        underline: underline(element).unwrap_or_default(),
        strike: on(element, "strike").unwrap_or(false),
        colour: element.child("color").and_then(|c| colour(c, theme)),
        script: match element.child_val("vertAlign") {
            Some("superscript") => Script::Super,
            Some("subscript") => Script::Sub,
            _ => Script::Baseline,
        },
    }
}

/// The font of a rich-text run (`rPr`): what it sets over the cell's font.
pub fn run_font(rpr: &Element, base: &Font, theme: &Theme) -> Font {
    Font {
        name: rpr
            .child_val("rFont")
            .map(str::to_string)
            .or_else(|| base.name.clone()),
        size: rpr
            .child_val("sz")
            .and_then(|v| v.parse().ok())
            .filter(|s: &f64| *s > 0.0)
            .unwrap_or(base.size),
        bold: on(rpr, "b").unwrap_or(base.bold),
        italic: on(rpr, "i").unwrap_or(base.italic),
        underline: underline(rpr).unwrap_or(base.underline),
        strike: on(rpr, "strike").unwrap_or(base.strike),
        colour: rpr.child("color").map_or(base.colour, |c| colour(c, theme)),
        script: match rpr.child_val("vertAlign") {
            Some("superscript") => Script::Super,
            Some("subscript") => Script::Sub,
            _ => base.script,
        },
    }
}

fn underline(element: &Element) -> Option<Underline> {
    let u = element.child("u")?;
    Some(match u.attr("val") {
        Some("none") => Underline::None,
        Some("double" | "doubleAccounting") => Underline::Double,
        _ => Underline::Single,
    })
}

fn fill(element: &Element, theme: &Theme, patterned: &mut bool) -> Option<Rgb> {
    if let Some(gradient) = element.child("gradientFill") {
        *patterned = true;
        return gradient
            .elements()
            .find(|e| e.name == "stop")
            .and_then(|s| s.child("color"))
            .and_then(|c| colour(c, theme));
    }
    let pattern = element.child("patternFill")?;
    match pattern.attr("patternType") {
        None | Some("none") => None,
        Some("solid") => pattern
            .child("fgColor")
            .and_then(|c| colour(c, theme))
            .or(Some(Rgb::BLACK)),
        // The default second fill of every workbook; never drawn as such.
        Some("gray125") => None,
        Some(_) => {
            *patterned = true;
            pattern.child("fgColor").and_then(|c| colour(c, theme))
        }
    }
}

fn border(element: &Element, theme: &Theme) -> Border {
    let edge = |name: &str| {
        element
            .child(name)
            .map(|e| edge(e, theme))
            .unwrap_or_default()
    };
    Border {
        left: edge("left"),
        right: edge("right"),
        top: edge("top"),
        bottom: edge("bottom"),
    }
}

fn edge(element: &Element, theme: &Theme) -> Edge {
    // Excel draws thin as one device pixel, medium as two, thick as three.
    let (width, dash) = match element.attr("style") {
        None | Some("none") => return Edge::default(),
        Some("hair") => (0.5, Dash::Dotted),
        Some("dotted") => (0.75, Dash::Dotted),
        Some("dashed") => (0.75, Dash::Dashed),
        Some("dashDot" | "dashDotDot") => (0.75, Dash::Mixed),
        Some("medium") => (1.5, Dash::Solid),
        Some("mediumDashed") => (1.5, Dash::Dashed),
        Some("mediumDashDot" | "mediumDashDotDot" | "slantDashDot") => (1.5, Dash::Mixed),
        Some("thick") => (2.25, Dash::Solid),
        Some("double") => (2.0, Dash::Solid),
        Some(_) => (0.75, Dash::Solid),
    };
    Edge {
        width,
        dash,
        colour: element.child("color").and_then(|c| colour(c, theme)),
    }
}

fn dxf(element: &Element, theme: &Theme, number: &dyn Fn(u32) -> String) -> Dxf {
    let font = element.child("font");
    Dxf {
        bold: font.and_then(|f| on(f, "b")),
        italic: font.and_then(|f| on(f, "i")),
        strike: font.and_then(|f| on(f, "strike")),
        underline: font.and_then(underline),
        colour: font
            .and_then(|f| f.child("color"))
            .and_then(|c| colour(c, theme)),
        // In a dxf the solid colour of a fill is its background colour.
        fill: element
            .child("fill")
            .and_then(|f| f.child("patternFill"))
            .and_then(|p| {
                p.child("bgColor")
                    .or_else(|| p.child("fgColor"))
                    .and_then(|c| colour(c, theme))
            }),
        number: element.child("numFmt").map(|n| {
            n.attr("formatCode").map_or_else(
                || number(n.attr("numFmtId").and_then(|v| v.parse().ok()).unwrap_or(0)),
                str::to_string,
            )
        }),
        border: element.child("border").is_some_and(|b| {
            b.elements()
                .any(|e| e.attr("style").is_some_and(|s| s != "none"))
        }),
    }
}

/// Built-in number formats by id (the en-US forms; 14 and 22 show dates
/// day first, as Vietnamese Excel does).
pub fn builtin_format(id: u32) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "#,##0_);(#,##0)",
        6 => "#,##0_);[Red](#,##0)",
        7 => "#,##0.00_);(#,##0.00)",
        8 => "#,##0.00_);[Red](#,##0.00)",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "dd/mm/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "dd/mm/yyyy h:mm",
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => "General",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml;

    #[test]
    fn colours_from_rgb_theme_tint_and_index() {
        let theme = Theme::default();
        let read = |xml: &str| colour(&xml::parse("t", xml.as_bytes()).unwrap(), &theme);
        assert_eq!(
            read(r#"<color rgb="FFDCE6F1"/>"#),
            Some(Rgb(0xDC, 0xE6, 0xF1))
        );
        assert_eq!(read(r#"<color theme="1"/>"#), Some(Rgb(0, 0, 0)));
        assert_eq!(read(r#"<color indexed="10"/>"#), Some(Rgb(255, 0, 0)));
        assert_eq!(read(r#"<color auto="1"/>"#), None);
        // Accent 1 at 80% lighter, as Excel's palette shows it.
        assert_eq!(
            read(r#"<color theme="4" tint="0.79998168889431442"/>"#),
            Some(Rgb(0xDA, 0xE3, 0xF3))
        );
    }

    #[test]
    fn cell_formats_resolve_fonts_fills_borders_and_number_formats() {
        let xml = r##"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="#,##0&quot; ₫&quot;"/></numFmts>
            <fonts><font><sz val="11"/><name val="Arial"/></font><font><b/><sz val="14"/><name val="Arial"/><color rgb="FFFF0000"/></font></fonts>
            <fills><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFF2CC"/></patternFill></fill></fills>
            <borders><border/><border><left style="thin"><color auto="1"/></left><bottom style="medium"/></border></borders>
            <cellXfs><xf/><xf numFmtId="164" fontId="1" fillId="2" borderId="1"><alignment horizontal="center" vertical="top" wrapText="1"/></xf><xf numFmtId="3" fillId="1"/></cellXfs>
            <dxfs><dxf><font><b/><color rgb="FF9C0006"/></font><fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill></dxf></dxfs></styleSheet>"##;
        let styles = Styles::read(
            Some(&xml::parse("s", xml.as_bytes()).unwrap()),
            &Theme::default(),
        );
        assert_eq!(styles.default_font().name.as_deref(), Some("Arial"));
        let f = styles.format(1);
        assert_eq!(f.number, "#,##0\" ₫\"");
        assert!(f.font.bold && f.font.size == 14.0);
        assert_eq!(f.font.colour, Some(Rgb(255, 0, 0)));
        assert_eq!(f.fill, Some(Rgb(0xFF, 0xF2, 0xCC)));
        assert_eq!(f.border.left.width, 0.75);
        assert_eq!(f.border.bottom.width, 1.5);
        assert_eq!(
            (f.horizontal, f.vertical, f.wrap),
            (Horizontal::Center, Vertical::Top, true)
        );
        assert_eq!(styles.format(2).number, "#,##0");
        assert_eq!(styles.format(2).fill, None);
        assert_eq!(styles.format(99).number, "General");
        let d = &styles.dxfs[0];
        assert_eq!((d.bold, d.fill), (Some(true), Some(Rgb(0xFF, 0xC7, 0xCE))));
    }
}
