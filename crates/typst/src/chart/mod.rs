//! Charts (`c:chartSpace` parts) drawn with Typst: column, bar, line,
//! area, scatter, radar, pie and doughnut charts, clustered, stacked or
//! 100% stacked, groups on a secondary value axis, 3-D columns, bars and
//! pies, with their title, legend, axes, gridlines and data labels. The
//! same drawing serves documents, workbooks and presentations: [`markup`]
//! gives a Typst expression for a box of the chart's size, which each
//! format places where its frame says. Other charts (bubble, stock,
//! surface, bar of pie, 3-D lines and areas, perspective 3-D, trendlines…)
//! are reported as `charts`, so the document goes to the fallback
//! converter.

mod axes;
mod canvas;
mod draw;
mod legend;
mod map;
mod pie;
mod radar;
mod read;
mod scale;
mod series;
mod solid;
mod stack;
mod ticks;

use crate::drawingml::{Paint, Palette};
use crate::drawingml::{Rgb, from_hsl, hsl};
use crate::fonts::FontSet;
use crate::xml::Element;

/// What `charts` means in a list of unsupported features.
pub(crate) const DESCRIPTION: &str = "a chart other than column, bar, line, area, scatter, radar, \
     pie or doughnut (bubble, stock, surface, 3-D lines or areas, a perspective 3-D view, a log scale, \
     trendlines…)";

/// A cell a chart reads in a workbook: its shown text and its number.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub text: String,
    pub number: Option<f64>,
}

/// Looks up the cells of a reference in a workbook.
pub type Cells<'a> = &'a dyn Fn(&str) -> Option<Vec<Cell>>;

/// What reading a chart takes from the document around it.
pub struct Reading<'a> {
    pub palette: &'a Palette,
    pub major: Option<&'a str>,
    pub minor: Option<&'a str>,
    pub cells: Option<Cells<'a>>,
}

/// What the chart takes from the document around it.
pub struct Host<'a> {
    pub fonts: &'a FontSet,
    /// The theme colours (and colour map) of the part showing the chart.
    pub palette: &'a Palette,
    /// Theme fonts for `+mj-lt` and `+mn-lt`.
    pub major: Option<&'a str>,
    pub minor: Option<&'a str>,
    /// Text size when the chart sets none: 18 pt in PowerPoint, which
    /// takes it from the presentation, 10 pt elsewhere.
    pub size: f64,
    /// A workbook's cells for a reference such as `Sheet1!$B$2:$B$5`, read
    /// instead of the chart's cache (rendering changes the cells, not the
    /// cache). `None` elsewhere, where the cache is the data.
    pub cells: Option<Cells<'a>>,
}

/// The chart in `part` as a Typst expression: a box `width` × `height` pt.
/// `Err` names what this backend cannot draw.
pub fn markup(
    part: &str,
    xml: &[u8],
    width: f64,
    height: f64,
    host: &Host<'_>,
) -> Result<String, &'static str> {
    let space = crate::xml::parse(part, xml).map_err(|_| "charts")?;
    let chart = read::chart(&space, &host.reading())?;
    if !(width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()) {
        return Ok("box()".to_string());
    }
    Ok(draw::chart(&chart, width, height, host))
}

impl<'a> Host<'a> {
    fn reading(&self) -> Reading<'a> {
        Reading {
            palette: self.palette,
            major: self.major,
            minor: self.minor,
            cells: self.cells,
        }
    }
}

/// Whether this backend can draw the chart in `part`; `Err` names what not.
pub fn check(part: &str, xml: &[u8]) -> Result<(), &'static str> {
    let space = crate::xml::parse(part, xml).map_err(|_| "charts")?;
    let palette = Palette::new(crate::drawingml::Theme::read(None), None);
    let reading = Reading {
        palette: &palette,
        major: None,
        minor: None,
        cells: None,
    };
    read::chart(&space, &reading).map(|_| ())
}

/// The automatic colour of series (or point) `index`: the six accents, then
/// darker, then lighter versions of them, as Office's default style does.
pub(crate) fn automatic(palette: &Palette, index: usize) -> Paint {
    let accent = palette
        .theme
        .named(&format!("accent{}", index % 6 + 1))
        .unwrap_or(Rgb(0x44, 0x72, 0xC4));
    let rgb = match (index / 6) % 4 {
        0 => accent,
        1 => luminance(accent, 0.6, 0.0),
        2 => luminance(accent, 0.8, 0.2),
        _ => luminance(accent, 0.8, 0.0),
    };
    Paint::solid(rgb)
}

/// DrawingML `lumMod`/`lumOff` on a colour.
pub(crate) fn luminance(rgb: Rgb, modulate: f64, offset: f64) -> Rgb {
    let (h, s, l) = hsl(rgb);
    from_hsl(h, s, (l * modulate + offset).clamp(0.0, 1.0))
}

/// `paint` darkened to `share` of its lightness, for the faces of a 3-D
/// shape turned away from the light.
pub(crate) fn shade(paint: Option<Paint>, share: f64) -> Option<Paint> {
    paint.map(|p| Paint {
        rgb: luminance(p.rgb, share, 0.0),
        ..p
    })
}

/// `tx1` lightened to `share` (0.85: gridlines, 0.75: axis lines).
pub(crate) fn grey(host: &Host<'_>, share: f64) -> Rgb {
    luminance(scheme(host.palette, "tx1"), 1.0 - share, share)
}

/// The scheme colour `name` (`tx1`, `bg1`…) through the palette's map.
pub(crate) fn scheme(palette: &Palette, name: &str) -> Rgb {
    let slot = palette.map.get(name).map_or(name, String::as_str);
    palette.theme.named(slot).unwrap_or(match name {
        "bg1" | "lt1" => Rgb(0xFF, 0xFF, 0xFF),
        _ => Rgb(0, 0, 0),
    })
}

/// The chart part a graphic frame names (`c:chart/@r:id`).
pub fn relationship(graphic_data: &Element) -> Option<&str> {
    graphic_data
        .elements()
        .find(|e| e.name == "chart")
        .and_then(|c| c.attr("id"))
}
