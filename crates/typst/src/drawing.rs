//! `w:drawing` → a picture reference, its size and (for `wp:anchor`) its
//! position. Only pictures (`a:blip`) are read; shapes are not.

use crate::model::{Line, Placement, Position, PositionFrom, Wrap, WrapKind};
use crate::xml::Element;

/// English Metric Units per point.
const EMU_PER_POINT: f64 = 12_700.0;

/// A drawing that shows a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Relationship id of the image part (`a:blip/@r:embed`).
    pub embed: String,
    pub width: f64,
    pub height: f64,
    /// Position of a floating picture; `None` for one in the line of text.
    pub anchor: Option<(Position, Position)>,
    /// How text wraps around a floating picture.
    pub wrap: Option<Wrap>,
}

/// What a `w:drawing` holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawing {
    Picture(Picture),
    /// A floating straight line (`prstGeom` line or straight connector).
    Line(Line, (Position, Position)),
    /// A chart: `embed` names the chart part (`c:chart/@r:id`).
    Chart(Picture),
    /// A shape, chart, diagram or linked picture.
    Other,
}

pub fn read(drawing: &Element) -> Drawing {
    let Some(frame) = drawing
        .elements()
        .find(|e| e.name == "inline" || e.name == "anchor")
    else {
        return Drawing::Other;
    };
    let extent = frame.child("extent");
    let size = |key: &str| {
        extent
            .and_then(|e| e.attr(key))
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(0.0, |emu| emu.max(0.0) / EMU_PER_POINT)
    };
    let anchor = (frame.name == "anchor").then(|| {
        (
            position(frame.child("positionH")),
            position(frame.child("positionV")),
        )
    });
    let wrap = if frame.name == "anchor" {
        wrap(frame)
    } else {
        None
    };
    let chart = descendant(frame, "graphicData")
        .filter(|g| g.attr("uri").is_some_and(|u| u.ends_with("/chart")))
        .and_then(crate::chart::relationship);
    if let Some(id) = chart {
        return Drawing::Chart(Picture {
            embed: id.to_string(),
            width: size("cx"),
            height: size("cy"),
            anchor,
            wrap,
        });
    }
    let Some(embed) = descendant(frame, "blip").and_then(|b| b.attr("embed")) else {
        return match (line(frame, size("cx"), size("cy")), anchor) {
            (Some(line), Some(anchor)) => Drawing::Line(line, anchor),
            _ => Drawing::Other,
        };
    };
    Drawing::Picture(Picture {
        embed: embed.to_string(),
        width: size("cx"),
        height: size("cy"),
        anchor,
        wrap,
    })
}

/// The wrapping element of a `wp:anchor` and its distances from the text.
fn wrap(frame: &Element) -> Option<Wrap> {
    let kind = frame.elements().find_map(|e| match e.name.as_str() {
        "wrapSquare" | "wrapTight" | "wrapThrough" => Some(WrapKind::Square),
        "wrapTopAndBottom" => Some(WrapKind::TopAndBottom),
        _ => None,
    })?;
    let distance = |key: &str| {
        frame
            .attr(key)
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(0.0, |emu| emu.max(0.0) / EMU_PER_POINT)
    };
    Some(Wrap {
        kind,
        top: distance("distT"),
        bottom: distance("distB"),
        left: distance("distL"),
        right: distance("distR"),
    })
}

/// Word's default line width (0.75pt) when `a:ln` gives none.
const DEFAULT_LINE_WIDTH: f64 = 0.75;

/// A shape that is only a straight line, with its stroke; `None` for any
/// other shape or a line drawn without a stroke.
fn line(frame: &Element, width: f64, height: f64) -> Option<Line> {
    let geometry = descendant(frame, "prstGeom")?.attr("prst")?;
    if !matches!(geometry, "line" | "straightConnector1") {
        return None;
    }
    let properties = descendant(frame, "spPr")?;
    let outline = properties.child("ln");
    if outline.is_some_and(|ln| ln.child("noFill").is_some()) {
        return None;
    }
    let stroke = outline
        .and_then(|ln| ln.attr("w"))
        .and_then(|w| w.parse::<f64>().ok())
        .map_or(DEFAULT_LINE_WIDTH, |emu| emu / EMU_PER_POINT);
    let color = outline
        .and_then(|ln| ln.child("solidFill"))
        .and_then(|fill| fill.child("srgbClr"))
        .and_then(|c| c.attr("val"))
        .filter(|v| v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit()))
        .map_or_else(|| "000000".to_string(), str::to_ascii_uppercase);
    let flips = properties.child("xfrm");
    let flipped = |key: &str| {
        flips
            .and_then(|x| x.attr(key))
            .is_some_and(|v| v == "1" || v == "true")
    };
    Some(Line {
        width,
        height,
        stroke,
        color,
        rising: flipped("flipV") != flipped("flipH"),
    })
}

/// `wp:positionH`/`wp:positionV`: a reference frame and an offset or alignment.
fn position(element: Option<&Element>) -> Position {
    let from = match element.and_then(|e| e.attr("relativeFrom")) {
        Some("page") => PositionFrom::Page,
        Some("margin" | "topMargin" | "bottomMargin" | "leftMargin" | "rightMargin") => {
            PositionFrom::Margin
        }
        _ => PositionFrom::Text,
    };
    let place = element
        .and_then(|e| {
            if let Some(offset) = e.child("posOffset") {
                let emu = offset.text().trim().parse::<f64>().ok()?;
                return Some(Placement::Offset(emu / EMU_PER_POINT));
            }
            Some(match e.child("align")?.text().trim() {
                "center" => Placement::Center,
                "right" | "bottom" | "outside" => Placement::End,
                _ => Placement::Start,
            })
        })
        .unwrap_or(Placement::Offset(0.0));
    Position { from, place }
}

/// The first element named `name` below `element`, depth first.
fn descendant<'e>(element: &'e Element, name: &str) -> Option<&'e Element> {
    element.elements().find_map(|child| {
        if child.name == name {
            Some(child)
        } else {
            descendant(child, name)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml;

    fn drawing(source: &str) -> Drawing {
        let root = xml::parse("d.xml", source.as_bytes()).unwrap();
        read(&root)
    }

    #[test]
    fn inline_picture_has_its_size_in_points() {
        let Drawing::Picture(picture) = drawing(
            r#"<w:drawing xmlns:w="w" xmlns:wp="wp" xmlns:a="a" xmlns:r="r"><wp:inline><wp:extent cx="127000" cy="254000"/><a:graphic><a:graphicData><pic:pic xmlns:pic="p"><pic:blipFill><a:blip r:embed="rId5"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#,
        ) else {
            panic!("expected a picture");
        };
        assert_eq!(picture.embed, "rId5");
        assert_eq!((picture.width, picture.height), (10.0, 20.0));
        assert!(picture.anchor.is_none());
    }

    #[test]
    fn anchored_picture_keeps_its_position() {
        let Drawing::Picture(picture) = drawing(
            r#"<w:drawing xmlns:w="w" xmlns:wp="wp" xmlns:a="a" xmlns:r="r"><wp:anchor><wp:positionH relativeFrom="column"><wp:posOffset>25400</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:align>bottom</wp:align></wp:positionV><wp:extent cx="12700" cy="12700"/><wp:wrapNone/><a:blip r:embed="rId1"/></wp:anchor></w:drawing>"#,
        ) else {
            panic!("expected a picture");
        };
        let (h, v) = picture.anchor.unwrap();
        assert_eq!(h.from, PositionFrom::Text);
        assert_eq!(h.place, Placement::Offset(2.0));
        assert_eq!(v.from, PositionFrom::Page);
        assert_eq!(v.place, Placement::End);
        assert!(picture.wrap.is_none());
    }

    #[test]
    fn straight_line_shapes_are_read() {
        let Drawing::Line(line, _) = drawing(
            r#"<w:drawing xmlns:w="w" xmlns:wp="wp" xmlns:a="a" xmlns:wps="s"><wp:anchor><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1270000" cy="0"/><wp:wrapNone/><a:graphic><a:graphicData><wps:wsp><wps:spPr><a:xfrm flipV="1"/><a:prstGeom prst="straightConnector1"/><a:ln w="12700"><a:solidFill><a:srgbClr val="ff0000"/></a:solidFill></a:ln></wps:spPr></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing>"#,
        ) else {
            panic!("expected a line");
        };
        assert_eq!((line.width, line.height, line.stroke), (100.0, 0.0, 1.0));
        assert_eq!(line.color, "FF0000");
        assert!(line.rising);
    }

    #[test]
    fn shapes_without_a_picture_are_other() {
        assert_eq!(
            drawing(
                r#"<w:drawing xmlns:w="w" xmlns:wp="wp"><wp:anchor><wp:extent cx="1" cy="1"/></wp:anchor></w:drawing>"#
            ),
            Drawing::Other
        );
    }
}
