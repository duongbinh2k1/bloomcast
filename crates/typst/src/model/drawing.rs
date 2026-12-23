//! Pictures, shapes, anchors and text frames.

use std::sync::Arc;

use super::{Block, Margins};
use crate::drawingml::{Design, DrawingPart};

/// Consecutive paragraphs sharing one `w:framePr`, or a floating table
/// (`w:tblpPr`). A frame anchored to the text is placed from the paragraph
/// after it.
#[derive(Debug, Clone, PartialEq)]
pub struct TextFrame {
    pub horizontal: Position,
    pub vertical: Position,
    /// `w:w`, or the table's; `None` sizes the frame to its text.
    pub width: Option<f64>,
    /// `w:h` and whether it is exact (`w:hRule="exact"`) or a minimum.
    pub height: Option<(f64, bool)>,
    pub wrap: FrameWrap,
    /// Gaps kept between the frame and the text around it (`w:hSpace` and
    /// `w:vSpace`; a table's `w:leftFromText`…).
    pub gaps: Margins,
    pub drop_cap: Option<DropCap>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameWrap {
    /// Text runs beside the frame (`around`, `auto`, `tight`, `through`).
    Around,
    /// Text goes on below the frame (`notBeside`).
    NotBeside,
    /// Text runs under the frame (`none`).
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropCap {
    /// In the text, beside the first `lines` lines of the next paragraph.
    Drop { lines: u32 },
    /// In the left margin.
    Margin,
}

/// `w:framePr` as written; a style's and a paragraph's merge attribute by
/// attribute.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameProps {
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub height_rule: Option<String>,
    pub x: Option<f64>,
    pub x_align: Option<String>,
    pub y: Option<f64>,
    pub y_align: Option<String>,
    pub h_anchor: Option<String>,
    pub v_anchor: Option<String>,
    pub wrap: Option<String>,
    pub h_space: Option<f64>,
    pub v_space: Option<f64>,
    pub drop_cap: Option<String>,
    pub lines: Option<u32>,
}

/// A picture: a file of `Document::files`, drawn at this size in points.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub path: String,
    pub width: f64,
    pub height: f64,
    /// A chart drawn in the picture's frame instead of a file.
    pub chart: Option<ChartPart>,
}

/// A chart part and the theme it takes its colours and fonts from.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartPart {
    pub part: String,
    pub xml: std::sync::Arc<[u8]>,
    /// The document's theme part, if any.
    pub theme: Option<std::sync::Arc<[u8]>>,
}

/// A shape or group of shapes (`wps:wsp`, `wpg:wgp`), drawn `width` ×
/// `height` points by the DrawingML renderer slides and sheets use; the
/// text of its text boxes is the document's own.
#[derive(Debug, Clone)]
pub struct Shape {
    pub width: f64,
    pub height: f64,
    /// The part whose root is the shape's `a:graphicData`, with the
    /// pictures it uses.
    pub drawing: Arc<DrawingPart>,
    /// The document theme's colours, fonts and styles.
    pub design: Arc<Design>,
    /// Its text boxes, in the order the renderer meets them.
    pub text_boxes: Vec<TextBox>,
}

/// Shapes are the same when they draw the same part.
impl PartialEq for Shape {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.drawing, &other.drawing)
            && Arc::ptr_eq(&self.design, &other.design)
            && (self.width, self.height) == (other.width, other.height)
            && self.text_boxes == other.text_boxes
    }
}

/// A horizontal rule (VML `o:hr`, as an HTML `<hr>` comes into Word): a
/// bar across a share of the line.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// Share of the line's width, from 0 to 1.
    pub share: f64,
    pub height: f64,
    /// `RRGGBB`.
    pub color: String,
    pub align: RuleAlign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleAlign {
    Left,
    Center,
    Right,
}

/// The content of a text box (`w:txbxContent`).
#[derive(Debug, Clone, PartialEq)]
pub struct TextBox {
    /// Width of the text inside the box's insets, in points.
    pub width: f64,
    pub blocks: Vec<Block>,
}

/// A picture or shape placed relative to its paragraph, the margin or the
/// page.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    pub content: Floating,
    pub horizontal: Position,
    pub vertical: Position,
    /// How text makes way for it; `None` when text runs over or under it.
    pub wrap: Option<Wrap>,
}

/// Text wrapping around a floating picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wrap {
    pub kind: WrapKind,
    pub sides: WrapSides,
    /// Space kept free around the picture (`distT`, `distB`, `distL`,
    /// `distR`), in points.
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapKind {
    /// Lines run beside the picture (square, tight and through wrapping,
    /// all drawn around the picture's rectangle).
    Square,
    /// Text stops above the picture and goes on below it.
    TopAndBottom,
}

/// Which sides of a float text may run on (`wrapText`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WrapSides {
    #[default]
    Both,
    Left,
    Right,
    /// Whichever is wider.
    Largest,
}

impl WrapSides {
    /// A `wrapText` or VML `side` value.
    pub fn read(value: Option<&str>) -> Self {
        match value {
            Some("left") => Self::Left,
            Some("right") => Self::Right,
            Some("largest") => Self::Largest,
            _ => Self::Both,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Floating {
    Image(Image),
    Shape(Shape),
}

impl Floating {
    /// Width and height of the frame, in points.
    pub fn size(&self) -> (f64, f64) {
        match self {
            Self::Image(image) => (image.width, image.height),
            Self::Shape(shape) => (shape.width, shape.height),
        }
    }
}

/// One axis of an anchor's position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub from: PositionFrom,
    /// Offset in points, or an alignment within the reference.
    pub place: Placement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionFrom {
    Page,
    Margin,
    /// The text column (horizontally) or the paragraph (vertically).
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    Offset(f64),
    Start,
    Center,
    End,
}

impl Placement {
    /// Where something `size` long starts on a stretch of `span` points
    /// from `start`.
    pub fn along(self, start: f64, span: f64, size: f64) -> f64 {
        match self {
            Self::Offset(offset) => start + offset,
            Self::Start => start,
            Self::Center => start + (span - size) / 2.0,
            Self::End => start + span - size,
        }
    }
}

impl FrameProps {
    pub fn overlay(&self, over: &Self) -> Self {
        overlay!(
            self,
            over,
            [
                width,
                height,
                height_rule,
                x,
                x_align,
                y,
                y_align,
                h_anchor,
                v_anchor,
                wrap,
                h_space,
                v_space,
                drop_cap,
                lines
            ]
        )
    }

    /// Whether the frame places anything: Word flows a paragraph whose
    /// frame states only its wrapping (or a drop cap of `none`) as a plain
    /// one.
    pub fn places(&self) -> bool {
        let rest = Self {
            wrap: None,
            drop_cap: self.drop_cap.clone().filter(|d| d != "none"),
            ..self.clone()
        };
        rest != Self::default()
    }
}
