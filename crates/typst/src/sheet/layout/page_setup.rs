//! A sheet's page: its print scale, size, margins, header and footer.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt::Write;

use bloomcast_convert::InputFormat;

use super::Gen;
use crate::markup::{family, pt};
use crate::sheet::Sheet;
use crate::sheet::formula::Book;
use crate::sheet::hf::{Fields, HeaderFooter};
use crate::sheet::numfmt;
use crate::sheet::style::Font;

/// The family header and footer text falls back to when none resolves.
const FALLBACK_FAMILY: &str = "\"Liberation Sans\"";

/// How `&D` and `&T` show the date and time of printing: Excel takes the
/// system's short formats; these are United States English ones.
const DATE_FORMAT: &str = "m/d/yyyy";
const TIME_FORMAT: &str = "h:mm AM/PM";

impl Gen<'_> {
    /// The scale a sheet prints at: its own, or what fits it to its pages.
    pub(super) fn sheet_scale(&self, sheet: &Sheet, blocks: &[(Vec<u32>, Vec<u32>)]) -> f64 {
        let page = sheet.page;
        let avail_w = (page.width - page.left - page.right).max(36.0);
        let avail_h = (page.height - page.top - page.bottom).max(36.0);
        let headings = super::headings(self.book, sheet, blocks);
        let (w, h) = headings.map_or((0.0, 0.0), |h| (h.width, h.height));
        self.scale(sheet, blocks, (avail_w, w), (avail_h, h))
    }

    /// Print scale: the sheet's percentage, or what fits the pages asked
    /// for (whole percent, at most 100, at least 10). The page's
    /// printable width and height come each with the room headings take on
    /// every page.
    fn scale(
        &self,
        sheet: &Sheet,
        blocks: &[(Vec<u32>, Vec<u32>)],
        (w, heading_w): (f64, f64),
        (h, heading_h): (f64, f64),
    ) -> f64 {
        let page = sheet.page;
        let Some((fit_w, fit_h)) = page.fit else {
            return page.scale / 100.0;
        };
        let width = blocks
            .iter()
            .map(|(cols, _)| cols.iter().map(|c| sheet.col(*c).width).sum::<f64>())
            .fold(0.0, f64::max);
        let height: f64 = blocks
            .iter()
            .map(|(_, rows)| {
                rows.iter()
                    .map(|r| super::row_height(sheet, *r))
                    .sum::<f64>()
            })
            .sum();
        let mut s: f64 = 1.0;
        // Each page holds the headings too, at the same scale.
        if fit_w > 0 && width > 0.0 {
            let fit_w = f64::from(fit_w);
            s = s.min(fit_w * w / (width + fit_w * heading_w));
        }
        if fit_h > 0 && height > 0.0 {
            let fit_h = f64::from(fit_h);
            s = s.min(fit_h * h / (height + fit_h * heading_h));
        }
        ((s * 100.0).floor() / 100.0).clamp(0.1, 1.0)
    }

    /// Writes the sheet's `#set page(…)`, with its header and footer, and
    /// its first page number.
    pub(super) fn page_setup(&mut self, sheet: &Sheet) {
        let page = sheet.page;
        let base = self.book.styles.default_font().clone();
        let mut header = String::from("none");
        let mut footer = String::from("none");
        let mut ascent = 0.0;
        let mut descent = 0.0;
        if let Some((markup, line)) =
            self.header_footer(sheet, sheet.header.as_deref(), &base, "bottom")
        {
            header = markup;
            ascent = (page.top - page.header - line).max(0.0);
        }
        if let Some((markup, line)) =
            self.header_footer(sheet, sheet.footer.as_deref(), &base, "top")
        {
            footer = markup;
            descent = (page.bottom - page.footer - line).max(0.0);
        }
        if header.contains("counter(page)") || footer.contains("counter(page)") {
            self.page_numbers = true;
        }
        self.setup = format!(
            "#set page(width: {}, height: {}, margin: (left: {}, right: {}, top: {}, bottom: {}), header: {header}, footer: {footer}, header-ascent: {}, footer-descent: {})\n",
            pt(page.width),
            pt(page.height),
            pt(page.left),
            pt(page.right),
            pt(page.top),
            pt(page.bottom),
            pt(ascent),
            pt(descent),
        );
        self.out.push_str(&self.setup);
        if let Some(first) = page.first_page_number {
            let _ = writeln!(self.out, "#counter(page).update({first})");
        }
    }

    /// A header or footer's markup, its text aligned at `vertical`, and the
    /// height of its tallest line; `None` when it prints nothing.
    fn header_footer(
        &mut self,
        sheet: &Sheet,
        text: Option<&str>,
        base: &Font,
        vertical: &str,
    ) -> Option<(String, f64)> {
        let text = text?;
        let hf = HeaderFooter::parse(text, base);
        if hf.unsupported {
            self.unsupported.insert("header-fields");
        }
        if hf.is_empty() {
            return None;
        }
        let line = hf.line_height(base.size);
        let families = self.header_families(text, base);
        let lookup = |name: Option<&str>| {
            families
                .get(&name.map(str::to_string))
                .or_else(|| families.get(&base.name))
                .cloned()
                .unwrap_or_else(|| FALLBACK_FAMILY.to_string())
        };
        let shown = |code: &str| {
            numfmt::number(self.book.now(), code, self.book.date1904)
                .map_or(String::new(), |s| s.text)
        };
        let (date, time) = (shown(DATE_FORMAT), shown(TIME_FORMAT));
        // The name every backend gives a converted document.
        let file = InputFormat::Xlsx.file_name();
        let fields = Fields {
            sheet: &sheet.name,
            file: &file,
            date: &date,
            time: &time,
        };
        Some((hf.markup(1.0, &fields, &lookup, vertical), line))
    }

    /// The quoted family of every font a header or footer uses, by name,
    /// resolved first: the markup writer takes a plain closure.
    fn header_families(&mut self, text: &str, base: &Font) -> HashMap<Option<String>, String> {
        let mut families: HashMap<Option<String>, String> = HashMap::new();
        let mut names: Vec<Option<String>> = vec![base.name.clone()];
        names.extend(font_names(text));
        for name in names {
            if let Entry::Vacant(slot) = families.entry(name) {
                let quoted = family(&self.family(slot.key().as_deref()));
                slot.insert(quoted);
            }
        }
        families
    }
}

/// Font names a header or footer asks for with `&"Name,Style"`.
fn font_names(text: &str) -> Vec<Option<String>> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("&\"") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('"') else { break };
        let spec = &after[..end];
        let name = spec.split(',').next().unwrap_or_default();
        if !name.is_empty() && name != "-" {
            names.push(Some(name.to_string()));
        }
        rest = &after[end + 1..];
    }
    names
}
