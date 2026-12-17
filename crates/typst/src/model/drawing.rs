//! Pictures, line shapes, anchors and text frames.

use super::Block;

/// Consecutive paragraphs sharing one `w:framePr`. A frame anchored to the
/// text is placed from the paragraph after it.
#[derive(Debug, Clone, PartialEq)]
pub struct TextFrame {
    pub horizontal: Position,
    pub vertical: Position,
    /// `w:w`; `None` sizes the frame to its text.
    pub width: Option<f64>,
    /// `w:h` and whether it is exact (`w:hRule="exact"`) or a minimum.
    pub height: Option<(f64, bool)>,
    pub wrap: FrameWrap,
    /// Gap kept between the frame and text beside it (`w:hSpace`), and
    /// above and below it (`w:vSpace`), in points.
    pub space_x: f64,
    pub space_y: f64,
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

/// A picture or line placed relative to its paragraph, the margin or the page.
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

#[derive(Debug, Clone, PartialEq)]
pub enum Floating {
    Image(Image),
    Line(Line),
}

impl Floating {
    /// Width and height of the frame, in points.
    pub fn size(&self) -> (f64, f64) {
        match self {
            Self::Image(image) => (image.width, image.height),
            Self::Line(line) => (line.width, line.height),
        }
    }
}

/// A straight line shape across its frame (top-left to bottom-right, or
/// the other diagonal when flipped).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub width: f64,
    pub height: f64,
    /// Stroke thickness in points.
    pub stroke: f64,
    /// `RRGGBB`.
    pub color: String,
    /// Runs bottom-left to top-right.
    pub rising: bool,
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
