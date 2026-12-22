//! What a chart is made of, as read: groups of series on axes, titles,
//! the legend and the plot's layout.

use std::collections::HashMap;

use super::style::{Look, TextStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grouping {
    Standard,
    Clustered,
    Stacked,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Columns (`horizontal: false`) or bars.
    Bar {
        horizontal: bool,
        gap: f64,
        overlap: f64,
    },
    Line,
    Area,
    /// Points at an x and a y value (`c:scatterChart`): the category axis
    /// is a value axis too.
    Scatter,
    /// Categories as spokes around a centre (`c:radarChart`), the series
    /// filled when `filled`.
    Radar {
        filled: bool,
    },
    /// A pie, or a doughnut with its hole (share of the radius).
    Pie {
        hole: f64,
        first_angle: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerShape {
    None,
    Circle,
    Square,
    Diamond,
    Triangle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub shape: MarkerShape,
    pub size: f64,
    pub look: Look,
}

/// Which parts of a data label show (`c:dLbls`/`c:dLbl`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Labels {
    pub value: bool,
    pub percent: bool,
    pub category: bool,
    pub series: bool,
    /// `c:dLblPos`: `outEnd`, `inEnd`, `ctr`, `inBase`, `t`, `b`, `l`, `r`, `bestFit`.
    pub position: Option<String>,
    pub format: Option<String>,
    pub text: TextStyle,
}

impl Labels {
    pub fn any(&self) -> bool {
        self.value || self.percent || self.category || self.series
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub name: String,
    /// `c:idx`: picks the automatic colour.
    pub index: usize,
    pub categories: Vec<String>,
    /// Scatter charts: the x values, when they are numbers (texts put
    /// the points at 1, 2, 3…).
    pub x: Option<Vec<Option<f64>>>,
    pub values: Vec<Option<f64>>,
    pub format: String,
    pub look: Look,
    /// Per-point looks (`c:dPt`), for pies mostly.
    pub points: HashMap<usize, Look>,
    /// Pie slices pulled out from the centre, as a share of the radius:
    /// the series' own (`c:explosion`), and per point.
    pub explosion: f64,
    pub explosions: HashMap<usize, f64>,
    pub marker: Option<Marker>,
    pub labels: Option<Labels>,
    pub smooth: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub kind: Kind,
    pub grouping: Grouping,
    /// One colour per point rather than per series.
    pub vary: bool,
    pub series: Vec<Series>,
    pub labels: Option<Labels>,
    /// Line, scatter and radar charts: markers unless the group or a
    /// series turns them off.
    pub markers: bool,
    /// Line, scatter and radar charts: whether the points are joined
    /// (`c:scatterStyle val="marker"` leaves them alone).
    pub joined: bool,
    /// Plotted against the secondary value axis.
    pub secondary: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub deleted: bool,
    /// `b`, `l`, `t` or `r`.
    pub position: String,
    pub gridlines: Option<Look>,
    pub format: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major: Option<f64>,
    pub reversed: bool,
    pub tick_labels: TickLabels,
    /// Where this axis crosses the other one, in the other's values.
    pub crossing: Crossing,
    /// `c:crossBetween` of a value axis: `true` puts points in the middle
    /// of their category, `false` (`midCat`) on its edges.
    pub between: Option<bool>,
    pub line: Look,
    pub text: TextStyle,
    pub title: Option<Title>,
}

impl Axis {
    /// Whether its tick labels show.
    pub fn labelled(&self) -> bool {
        !self.deleted && self.tick_labels != TickLabels::None
    }
}

/// Where an axis's tick labels go (`c:tickLblPos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickLabels {
    /// Beside the axis line, wherever it crosses.
    NextTo,
    /// At the plot's low (left or bottom) edge.
    Low,
    /// At its high edge.
    High,
    None,
}

/// Where an axis crosses the other (`c:crosses`, `c:crossesAt`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Crossing {
    /// At zero, or the end of the other axis nearest it.
    AutoZero,
    Min,
    Max,
    At(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    pub text: String,
    pub style: TextStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Legend {
    /// `r`, `l`, `t`, `b` or `tr`.
    pub position: String,
    pub text: TextStyle,
    /// Entries removed with `c:legendEntry/c:delete`.
    pub hidden: Vec<usize>,
}

/// A fraction of the chart for the plot area (`c:manualLayout`, edge mode).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// `inner`: the rectangle the series are drawn in, without the axis labels.
    pub inner: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub title: Option<Title>,
    pub groups: Vec<Group>,
    pub category_axis: Option<Axis>,
    pub value_axis: Option<Axis>,
    /// The value axis of groups on the secondary axes.
    pub secondary_axis: Option<Axis>,
    /// 3-D charts: how they are seen.
    pub depth: Option<Depth>,
    pub legend: Option<Legend>,
    pub area: Look,
    pub plot: Look,
    pub plot_layout: Option<Layout>,
    pub text: TextStyle,
    pub date1904: bool,
    pub rounded: bool,
}

/// A 3-D chart's view (`c:view3D`), drawn as an oblique projection: the
/// front face as it is, the depth along a slanted vector.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Depth {
    /// Tilt towards the viewer in degrees (`rotX`): how much of the top shows.
    pub tilt: f64,
    /// Turn about the vertical axis in degrees (`rotY`): how much of the
    /// side shows, and a 3-D pie's first angle.
    pub turn: f64,
    /// Depth of the series as a share of their width (`c:depthPercent`).
    pub depth: f64,
}
