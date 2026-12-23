//! `w:drawing` → what it shows (a picture, a chart, or a shape or group
//! drawn by the DrawingML shape renderer), its size and (for `wp:anchor`)
//! its position.

use crate::model::{Placement, Position, PositionFrom, Wrap, WrapKind, WrapSides};
use crate::xml::Element;

/// English Metric Units per point.
const EMU_PER_POINT: f64 = 12_700.0;

/// The `a:graphicData` kinds of a Word shape and a group of them.
const SHAPE_URIS: [&str; 2] = ["wordprocessingShape", "wordprocessingGroup"];

/// Where a drawing goes and how big it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub width: f64,
    pub height: f64,
    /// Position of a floating drawing; `None` for one in the line of text.
    pub anchor: Option<(Position, Position)>,
    /// How text wraps around a floating drawing.
    pub wrap: Option<Wrap>,
}

/// What a `w:drawing` holds.
#[derive(Debug, Clone)]
pub enum Drawing<'e> {
    /// A picture: `embed` is the relationship id of its image part
    /// (`a:blip/@r:embed`).
    Picture { embed: String, frame: Frame },
    /// A chart: `id` names the chart part (`c:chart/@r:id`).
    Chart { id: String, frame: Frame },
    /// A shape or group (`wps:wsp`, `wpg:wgp`) in its `a:graphicData`.
    Shape { graphic: &'e Element, frame: Frame },
    /// A canvas, diagram, ink or linked picture.
    Other,
}

pub fn read(drawing: &Element) -> Drawing<'_> {
    let Some(placed) = drawing
        .elements()
        .find(|e| e.name == "inline" || e.name == "anchor")
    else {
        return Drawing::Other;
    };
    let extent = placed.child("extent");
    let size = |key: &str| {
        extent
            .and_then(|e| e.attr(key))
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(0.0, |emu| emu.max(0.0) / EMU_PER_POINT)
    };
    let floating = placed.name == "anchor";
    let frame = Frame {
        width: size("cx"),
        height: size("cy"),
        anchor: floating.then(|| {
            (
                position(placed.child("positionH")),
                position(placed.child("positionV")),
            )
        }),
        wrap: if floating { wrap(placed) } else { None },
    };
    let Some(graphic) = descendant(placed, "graphicData") else {
        return Drawing::Other;
    };
    let uri = graphic.attr("uri").unwrap_or_default();
    if uri.ends_with("/chart") {
        return match crate::chart::relationship(graphic) {
            Some(id) => Drawing::Chart {
                id: id.to_string(),
                frame,
            },
            None => Drawing::Other,
        };
    }
    if SHAPE_URIS.iter().any(|kind| uri.ends_with(kind)) {
        return Drawing::Shape { graphic, frame };
    }
    match descendant(graphic, "blip").and_then(|b| b.attr("embed")) {
        Some(embed) => Drawing::Picture {
            embed: embed.to_string(),
            frame,
        },
        None => Drawing::Other,
    }
}

/// The wrapping element of a `wp:anchor` and its distances from the text.
fn wrap(frame: &Element) -> Option<Wrap> {
    let (kind, element) = frame.elements().find_map(|e| match e.name.as_str() {
        "wrapSquare" | "wrapTight" | "wrapThrough" => Some((WrapKind::Square, e)),
        "wrapTopAndBottom" => Some((WrapKind::TopAndBottom, e)),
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
        sides: WrapSides::read(element.attr("wrapText")),
        top: distance("distT"),
        bottom: distance("distB"),
        left: distance("distL"),
        right: distance("distR"),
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

    fn parse(source: &str) -> Element {
        xml::parse("d.xml", source.as_bytes()).unwrap()
    }

    #[test]
    fn inline_picture_has_its_size_in_points() {
        let root = parse(
            r#"<w:drawing xmlns:w="w" xmlns:wp="wp" xmlns:a="a" xmlns:r="r"><wp:inline><wp:extent cx="127000" cy="254000"/><a:graphic><a:graphicData><pic:pic xmlns:pic="p"><pic:blipFill><a:blip r:embed="rId5"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#,
        );
        let Drawing::Picture { embed, frame } = read(&root) else {
            panic!("expected a picture");
        };
        assert_eq!(embed, "rId5");
        assert_eq!((frame.width, frame.height), (10.0, 20.0));
        assert!(frame.anchor.is_none());
    }

    #[test]
    fn anchored_picture_keeps_its_position() {
        let root = parse(
            r#"<w:drawing xmlns:w="w" xmlns:wp="wp" xmlns:a="a" xmlns:r="r"><wp:anchor><wp:positionH relativeFrom="column"><wp:posOffset>25400</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:align>bottom</wp:align></wp:positionV><wp:extent cx="12700" cy="12700"/><wp:wrapNone/><a:graphic><a:graphicData><a:blip r:embed="rId1"/></a:graphicData></a:graphic></wp:anchor></w:drawing>"#,
        );
        let Drawing::Picture { frame, .. } = read(&root) else {
            panic!("expected a picture");
        };
        let (h, v) = frame.anchor.unwrap();
        assert_eq!(h.from, PositionFrom::Text);
        assert_eq!(h.place, Placement::Offset(2.0));
        assert_eq!(v.from, PositionFrom::Page);
        assert_eq!(v.place, Placement::End);
        assert!(frame.wrap.is_none());
    }

    #[test]
    fn shapes_and_groups_keep_their_graphic() {
        for (uri, object) in [
            ("wordprocessingShape", "wsp"),
            ("wordprocessingGroup", "wgp"),
        ] {
            let source = format!(
                r#"<w:drawing xmlns:w="w" xmlns:wp="wp" xmlns:a="a" xmlns:wps="s"><wp:inline><wp:extent cx="1270000" cy="0"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/{uri}"><wps:{object}/></a:graphicData></a:graphic></wp:inline></w:drawing>"#
            );
            let root = parse(&source);
            let Drawing::Shape { graphic, frame } = read(&root) else {
                panic!("expected a shape");
            };
            assert_eq!(graphic.elements().next().unwrap().name, object);
            assert_eq!((frame.width, frame.height), (100.0, 0.0));
        }
    }

    #[test]
    fn drawings_without_a_graphic_are_other() {
        assert!(matches!(
            read(&parse(
                r#"<w:drawing xmlns:w="w" xmlns:wp="wp"><wp:anchor><wp:extent cx="1" cy="1"/></wp:anchor></w:drawing>"#
            )),
            Drawing::Other
        ));
    }
}
