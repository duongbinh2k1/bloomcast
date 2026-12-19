//! Tab stops. Typst has none, so a paragraph with tabs is laid out in a
//! `context`: the text between tabs is measured, and each tab advances the
//! pen to the first stop past it, aligning the next piece of text to the
//! stop (left, centre or right) and filling the gap with the stop's leader.
//! Past the last stop a tab goes to the next default stop. Stops count from
//! the left margin, as Word's do; a hanging indent is a stop too.
//!
//! The pen follows the line: when a piece of text wraps, its end on the last
//! line is found by measuring, and a tab whose stop lies past the line's end
//! starts a new line, as in Word. Each tab carries a zero-width character in
//! its run's font: Typst drops a paragraph's last line when it holds only
//! spacing, where Word keeps a line of tabs.

use std::fmt::Write;

use super::Generator;
use crate::markup::{pt, string_on_one_line};
use crate::model::{Inline, Paragraph, RunProps, TabKind, TabLeader};

/// Typst functions the tab code calls, written once in the preamble.
pub(super) const HELPERS: &str = "\
#let bloomcast-tab(pen, width, stops, interval) = {
  let stop = stops.find(s => s.at(0) > pen + 0.01pt)
  if stop == none {
    return ((calc.floor(pen / interval) + 1) * interval - pen, none)
  }
  let (pos, kind, leader) = stop
  let advance = if kind == \"center\" { pos - pen - width / 2 } else if kind == \"right\" { pos - pen - width } else { pos - pen }
  (calc.max(advance, 0pt), leader)
}
#let bloomcast-pen(pen, piece, left, end) = {
  let width = measure(piece).width
  if pen + width <= end + 0.01pt { return pen + width }
  // Wrapped: the widest box that still fits after it on its last line. The
  // box holds a character: a line with no text in it would have no height.
  let lines(room) = measure(block(width: end - left, par(justify: false, first-line-indent: 0pt, hanging-indent: 0pt)[#h(pen - left)#piece#box(width: room)[\u{200B}]])).height
  let height = lines(0pt)
  let (lo, hi) = (0pt, end - left)
  for _ in range(12) {
    let mid = (lo + hi) / 2
    if lines(mid) > height { hi = mid } else { lo = mid }
  }
  end - lo
}
#let bloomcast-fill(advance, leader, style) = (if leader == none { h(advance) } else { box(width: advance, repeat(style(leader))) }) + style(\"\u{200B}\")
";

impl Generator<'_> {
    /// A paragraph's inlines when it has tabs.
    pub(super) fn tabbed_inlines(&mut self, paragraph: &Paragraph) {
        let props = &paragraph.props;
        let left = props.indent_left.unwrap_or(0.0);
        let first = props.first_line.unwrap_or(0.0);
        // After a list label the text starts at the hanging indent.
        let origin = if paragraph.label.is_some() {
            left
        } else {
            left + first
        };
        let stops = self.stops(paragraph, left, first);
        // The line's right end, from the left margin like the stops.
        let width = self.cell_width.unwrap_or(self.column_width);
        let end = width - props.indent_right.unwrap_or(0.0);
        let _ = writeln!(
            self.out,
            "#context {{\nlet stops = {stops}\nlet out = []\nlet pen = {}\nlet left = {}\nlet end = {}",
            pt(origin),
            pt(left),
            pt(end)
        );
        let mut tab: Option<&RunProps> = None;
        let mut start = 0;
        let inlines = &paragraph.inlines;
        for (index, inline) in inlines.iter().enumerate() {
            match inline {
                Inline::Tab(props) => {
                    self.segment(&inlines[start..index], tab);
                    tab = Some(props);
                    start = index + 1;
                }
                Inline::LineBreak => {
                    self.segment(&inlines[start..index], tab);
                    let _ = writeln!(self.out, "out += linebreak()\npen = {}", pt(left));
                    tab = None;
                    start = index + 1;
                }
                _ => {}
            }
        }
        self.segment(&inlines[start..], tab);
        self.out.push_str("out\n}");
    }

    /// One piece of text between tabs: measured, placed after its tab.
    fn segment(&mut self, inlines: &[Inline], tab: Option<&RunProps>) {
        self.out.push_str("let s = [");
        for inline in inlines {
            self.inline(inline);
        }
        self.out.push_str("]\nlet w = measure(s).width\n");
        if let Some(props) = tab {
            let (family, _) = self.fonts.resolve(props.font.as_deref());
            let _ = writeln!(
                self.out,
                "let t = bloomcast-tab(pen, w, stops, {interval})\nif pen + t.at(0) > end + 0.01pt and pen > left + 0.01pt {{ out += linebreak(); pen = left; t = bloomcast-tab(pen, w, stops, {interval}) }}\nlet (a, l) = t\nout += bloomcast-fill(a, l, text.with(font: {}, size: {})) + s\npen = bloomcast-pen(pen + a, s, left, end)",
                string_on_one_line(&family),
                pt(props.size_or_default()),
                interval = pt(self.page.default_tab),
            );
        } else {
            self.out
                .push_str("out += s\npen = bloomcast-pen(pen, s, left, end)\n");
        }
    }

    /// The paragraph's stops as a Typst array of (position, kind, leader).
    fn stops(&mut self, paragraph: &Paragraph, left: f64, first: f64) -> String {
        let mut stops: Vec<(f64, &str, Option<&str>)> = Vec::new();
        for stop in paragraph.props.tabs.as_deref().unwrap_or_default() {
            let kind = match stop.kind {
                TabKind::Clear => continue,
                TabKind::Left => "left",
                TabKind::Center => "center",
                TabKind::Right => "right",
                TabKind::Decimal => {
                    self.approximations.insert("decimal-tabs");
                    "right"
                }
            };
            let leader = match stop.leader {
                TabLeader::None => None,
                TabLeader::Dot => Some("."),
                TabLeader::Hyphen => Some("-"),
                TabLeader::Underscore => Some("_"),
                TabLeader::MiddleDot => Some("·"),
            };
            stops.push((stop.position, kind, leader));
        }
        if first < 0.0 && !stops.iter().any(|s| (s.0 - left).abs() < 0.01) {
            stops.push((left, "left", None));
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let items: Vec<String> = stops
            .iter()
            .map(|(position, kind, leader)| {
                format!(
                    "({}, \"{kind}\", {})",
                    pt(*position),
                    leader.map_or("none".to_string(), string_on_one_line)
                )
            })
            .collect();
        match items.len() {
            0 => "()".to_string(),
            1 => format!("({},)", items[0]),
            _ => format!("({})", items.join(", ")),
        }
    }
}
