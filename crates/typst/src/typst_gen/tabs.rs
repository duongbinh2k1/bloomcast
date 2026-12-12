//! Tab stops. Typst has none, so a paragraph with tabs is laid out in a
//! `context`: the text between tabs is measured, and each tab advances the
//! pen to the first stop past it, aligning the next piece of text to the
//! stop (left, centre or right) and filling the gap with the stop's leader.
//! Past the last stop a tab goes to the next default stop. Stops count from
//! the left margin, as Word's do; a hanging indent is a stop too.

use std::fmt::Write;

use super::{Generator, pt, string};
use crate::model::{Inline, Paragraph, RunProps, TabKind, TabLeader};

/// Typst functions the tab code calls, written once in the preamble.
pub(super) const HELPERS: &str = "\
#let docgen-tab(pen, width, stops, interval) = {
  let stop = stops.find(s => s.at(0) > pen + 0.01pt)
  if stop == none {
    return ((calc.floor(pen / interval) + 1) * interval - pen, none)
  }
  let (pos, kind, leader) = stop
  let advance = if kind == \"center\" { pos - pen - width / 2 } else if kind == \"right\" { pos - pen - width } else { pos - pen }
  (calc.max(advance, 0pt), leader)
}
#let docgen-fill(advance, leader, style) = if leader == none { h(advance) } else { box(width: advance, repeat(style(leader))) }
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
        let _ = writeln!(
            self.out,
            "#context {{\nlet stops = {stops}\nlet out = []\nlet pen = {}",
            pt(origin)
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
                "let (a, l) = docgen-tab(pen, w, stops, {})\nout += docgen-fill(a, l, text.with(font: {}, size: {})) + s\npen += a + w",
                pt(self.page.default_tab),
                string(&family),
                pt(props.size_or_default()),
            );
        } else {
            self.out.push_str("out += s\npen += w\n");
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
                    leader.map_or("none".to_string(), string)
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
