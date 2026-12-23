//! Frames (`w:framePr`): consecutive paragraphs with the same frame
//! properties become one `Block::Frame`. Paragraphs whose frame places
//! nothing stay in the text, as Word flows them. A floating table
//! (`w:tblpPr`) is a frame around the table, placed by the same rules.

use crate::model::{
    Align, Block, DropCap, FrameProps, FrameWrap, Margins, Placement, Position, PositionFrom,
    Table, TextFrame,
};
use crate::styles::twips;
use crate::xml::Element;

/// `table` as its `w:tblpPr` (`position`) places it. The place replaces the
/// table's own alignment and indent; one that states only distances from
/// the text leaves the table in it.
pub(super) fn floating_table(position: &Element, table: Table) -> Block {
    let length = |key: &str| position.attr(key).and_then(twips);
    let text = |key: &str| position.attr(key).map(str::to_string);
    let props = FrameProps {
        x: length("tblpX"),
        x_align: text("tblpXSpec"),
        y: length("tblpY"),
        y_align: text("tblpYSpec"),
        h_anchor: text("horzAnchor"),
        v_anchor: text("vertAnchor"),
        ..FrameProps::default()
    };
    if !props.places() {
        return Block::Table(table);
    }
    let gap = |key: &str| length(key).unwrap_or(0.0).max(0.0);
    Block::Frame(Box::new(TextFrame {
        width: Some(table.columns.iter().sum()).filter(|w| *w > 0.0),
        gaps: Margins {
            top: gap("topFromText"),
            left: gap("leftFromText"),
            bottom: gap("bottomFromText"),
            right: gap("rightFromText"),
        },
        blocks: vec![Block::Table(Table {
            align: Align::Left,
            indent: 0.0,
            ..table
        })],
        ..resolve(&props)
    }))
}

/// `blocks` with each run of framed paragraphs gathered into a frame.
pub(super) fn group(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    let mut open: Option<(FrameProps, TextFrame)> = None;
    for block in blocks {
        let frame = match &block {
            Block::Paragraph(p) => p.props.frame.as_deref().filter(|f| f.places()).cloned(),
            _ => None,
        };
        let Some(props) = frame else {
            if let Some((_, frame)) = open.take() {
                out.push(Block::Frame(Box::new(frame)));
            }
            out.push(block);
            continue;
        };
        let Block::Paragraph(mut paragraph) = block else {
            unreachable!("only paragraphs have frames");
        };
        paragraph.props.frame = None;
        match &mut open {
            Some((current, frame)) if *current == props => {
                frame.blocks.push(Block::Paragraph(paragraph));
            }
            _ => {
                if let Some((_, frame)) = open.take() {
                    out.push(Block::Frame(Box::new(frame)));
                }
                let mut frame = resolve(&props);
                frame.blocks.push(Block::Paragraph(paragraph));
                open = Some((props, frame));
            }
        }
    }
    if let Some((_, frame)) = open {
        out.push(Block::Frame(Box::new(frame)));
    }
    out
}

/// Frame properties as Word reads them: an alignment replaces the offset,
/// a horizontal position counts from the column and a vertical one from
/// the margin unless the frame says otherwise.
fn resolve(props: &FrameProps) -> TextFrame {
    let horizontal = Position {
        from: match props.h_anchor.as_deref() {
            Some("page") => PositionFrom::Page,
            Some("margin") => PositionFrom::Margin,
            _ => PositionFrom::Text,
        },
        place: match props.x_align.as_deref() {
            Some("left" | "inside") => Placement::Start,
            Some("center") => Placement::Center,
            Some("right" | "outside") => Placement::End,
            _ => Placement::Offset(props.x.unwrap_or(0.0)),
        },
    };
    let vertical = Position {
        from: match props.v_anchor.as_deref() {
            Some("page") => PositionFrom::Page,
            Some("text") => PositionFrom::Text,
            _ => PositionFrom::Margin,
        },
        place: match props.y_align.as_deref() {
            Some("top" | "inline" | "inside") => Placement::Start,
            Some("center") => Placement::Center,
            Some("bottom" | "outside") => Placement::End,
            _ => Placement::Offset(props.y.unwrap_or(0.0)),
        },
    };
    let height = match props.height_rule.as_deref() {
        Some("exact") => props.height.map(|h| (h, true)),
        Some("atLeast") => props.height.map(|h| (h, false)),
        // `auto` (the default) sizes the frame to its text.
        _ => None,
    };
    let space_x = props.h_space.unwrap_or(0.0).max(0.0);
    let space_y = props.v_space.unwrap_or(0.0).max(0.0);
    TextFrame {
        horizontal,
        vertical,
        width: props.width.filter(|w| *w > 0.0),
        height,
        wrap: match props.wrap.as_deref() {
            Some("notBeside") => FrameWrap::NotBeside,
            Some("none") => FrameWrap::None,
            _ => FrameWrap::Around,
        },
        gaps: Margins {
            top: space_y,
            left: space_x,
            bottom: space_y,
            right: space_x,
        },
        drop_cap: match props.drop_cap.as_deref() {
            Some("drop") => Some(DropCap::Drop {
                lines: props.lines.unwrap_or(1).max(1),
            }),
            Some("margin") => Some(DropCap::Margin),
            _ => None,
        },
        blocks: Vec::new(),
    }
}
