//! Rendering (`docs/en/DESIGN.md` §Render): walking a part's IR with
//! the JSON data, then fixing what repetition breaks (duplicate IDs, empty
//! cells and tables).

mod eval;
mod filters;
mod fixup;
mod merge;
mod sheet;
mod text;

pub(crate) use sheet::render_sheet;

pub(crate) use text::write_text;

use std::borrow::Cow;
use std::collections::HashSet;

use serde_json::Value;

use crate::Options;
use crate::format::{self, Formatters, Locale};
use crate::image::{self, CodeKind, Media, Sample, Size};
use crate::ir::Node;
use crate::richtext;
use crate::syntax::{Expr, Filter, Path, TagOption};
use crate::{Diagnostic, Location};
use eval::{Frame, Scope};
use filters::FilterError;

/// Renders one part on its own. `Ok` holds the XML and warnings; `Err` the
/// errors (unsupported features, and data problems in strict mode). Images
/// need the package (media parts, relationships): use `Engine::render`.
pub fn render_part(
    part: &str,
    nodes: &[Node],
    data: &Value,
    options: &Options,
) -> Result<(Vec<u8>, Vec<Diagnostic>), Vec<Diagnostic>> {
    let mut media = Media::default();
    let rendered = render_part_with(part, nodes, data, options, &mut media)?;
    if media.has_links() {
        let message = "images and links can only be rendered with Engine::render".to_string();
        return Err(vec![data_diagnostic(part, "E999", message)]);
    }
    Ok(rendered)
}

/// [`render_part`], collecting the images it shows into `media`.
pub(crate) fn render_part_with(
    part: &str,
    nodes: &[Node],
    data: &Value,
    options: &Options,
    media: &mut Media,
) -> Result<(Vec<u8>, Vec<Diagnostic>), Vec<Diagnostic>> {
    let locale = locale_of(part, options)?;
    let mut renderer = Renderer::new(part, data, options, locale, media);
    renderer.nodes(nodes);
    let Renderer {
        out,
        mut diagnostics,
        ..
    } = renderer;
    let xml = fixup::fix(part, &out).map_err(|message| {
        let message = format!("rendered XML is broken (a bloomcast bug): {message}");
        vec![data_diagnostic(part, "E999", message)]
    })?;
    if diagnostics.iter().any(Diagnostic::is_error) {
        diagnostics.sort_by_key(|d| !d.is_error());
        return Err(diagnostics);
    }
    Ok((xml, diagnostics))
}

/// Rendered copies of a slide, and warnings.
pub(crate) type SlideCopies = (Vec<Vec<u8>>, Vec<Diagnostic>);

/// Renders a slide whose IR is one block with `scope="slide"`: one XML per
/// copy (a loop's items; one or none for a condition).
pub(crate) fn render_slide_copies(
    part: &str,
    block: &Node,
    data: &Value,
    options: &Options,
    media: &mut Media,
) -> Result<SlideCopies, Vec<Diagnostic>> {
    let locale = locale_of(part, options)?;
    let mut renderer = Renderer::new(part, data, options, locale, media);
    let mut copies = Vec::new();
    match block {
        Node::Each {
            list,
            item,
            index,
            body,
            ..
        } => {
            let items = renderer.list(list);
            renderer.flush_problems(false);
            for (i, value) in items.iter().enumerate() {
                if !renderer.iteration() {
                    break;
                }
                renderer.scope.frames.push(Frame {
                    item: value,
                    alias: item.as_deref(),
                    index_alias: index.as_deref(),
                    index: i,
                    length: items.len(),
                });
                renderer.nodes(body);
                renderer.scope.frames.pop();
                copies.push(std::mem::take(&mut renderer.out));
            }
        }
        Node::If { branches, .. } => {
            let branch = branches.iter().find(|b| renderer.scope.truthy(&b.cond));
            renderer.flush_problems(false);
            if let Some(branch) = branch {
                renderer.nodes(&branch.body);
                copies.push(std::mem::take(&mut renderer.out));
            }
        }
        other => {
            renderer.node(other);
            copies.push(std::mem::take(&mut renderer.out));
        }
    }
    let mut diagnostics = renderer.diagnostics;
    if diagnostics.iter().any(Diagnostic::is_error) {
        diagnostics.sort_by_key(|d| !d.is_error());
        return Err(diagnostics);
    }
    let copies = copies
        .iter()
        .map(|xml| fixup::fix(part, xml))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|message| {
            let message = format!("rendered XML is broken (a bloomcast bug): {message}");
            vec![data_diagnostic(part, "E999", message)]
        })?;
    Ok((copies, diagnostics))
}

/// The locale named by the options, or E010.
pub(super) fn locale_of(part: &str, options: &Options) -> Result<Locale, Vec<Diagnostic>> {
    Locale::from_tag(&options.locale).ok_or_else(|| {
        let message = format!("unknown locale \"{}\"", options.locale);
        vec![data_diagnostic(part, "E010", message)]
    })
}

pub(crate) fn data_diagnostic(part: &str, code: &'static str, message: String) -> Diagnostic {
    let location = Location {
        part: part.to_string(),
        paragraph: 0,
        table: None,
        snippet: String::new(),
    };
    Diagnostic {
        code,
        message,
        location,
    }
}

/// Loop items one render may go through, nested loops counted each time:
/// a template's loops, one inside another over the same list, would
/// otherwise multiply the work without bound.
pub const MAX_ITERATIONS: usize = 1_000_000;

struct Renderer<'a, 'd> {
    part: &'a str,
    strict: bool,
    formatters: &'a Formatters,
    locale: Locale,
    media: &'a mut Media,
    scope: Scope<'d>,
    out: Vec<u8>,
    diagnostics: Vec<Diagnostic>,
    /// Messages already reported, so a loop does not repeat a warning per item.
    reported: HashSet<String>,
    /// Values are written as plain text (spreadsheet cells), not Word runs.
    plain: bool,
    /// Loop items gone through so far (see `MAX_ITERATIONS`).
    iterations: usize,
}

impl<'a, 'd> Renderer<'a, 'd> {
    pub(super) fn new(
        part: &'a str,
        data: &'d Value,
        options: &'a Options,
        locale: Locale,
        media: &'a mut Media,
    ) -> Self {
        Renderer {
            part,
            strict: options.strict,
            formatters: &options.formatters,
            locale,
            media,
            scope: Scope {
                root: data,
                frames: Vec::new(),
                problems: std::cell::RefCell::new(Vec::new()),
            },
            out: Vec::new(),
            diagnostics: Vec::new(),
            reported: HashSet::new(),
            plain: false,
            iterations: 0,
        }
    }

    /// Counts a loop item; `false`, with E007 once, past `MAX_ITERATIONS`:
    /// the loop stops there.
    fn iteration(&mut self) -> bool {
        if self.iterations == MAX_ITERATIONS {
            let message = format!(
                "the loops would go through more than {MAX_ITERATIONS} items; rendering stopped"
            );
            self.report("E007", message);
            return false;
        }
        self.iterations += 1;
        true
    }

    fn nodes(&mut self, nodes: &'d [Node]) {
        for node in nodes {
            self.node(node);
        }
    }

    fn node(&mut self, node: &'d Node) {
        match node {
            Node::Static(bytes) => self.out.extend_from_slice(bytes),
            Node::Output { expr, filters } => self.output(expr, filters),
            Node::Each {
                list,
                item,
                index,
                body,
                empty,
                merge,
                ..
            } => {
                let items = self.list(list);
                self.flush_problems(false);
                if items.is_empty() {
                    return self.nodes(empty);
                }
                let mut copies = Vec::new();
                for (i, value) in items.iter().enumerate() {
                    if !self.iteration() {
                        break;
                    }
                    self.scope.frames.push(Frame {
                        item: value,
                        alias: item.as_deref(),
                        index_alias: index.as_deref(),
                        index: i,
                        length: items.len(),
                    });
                    let start = self.out.len();
                    let key = merge.as_ref().and_then(|m| {
                        self.scope
                            .eval(&m.key)
                            .map(std::borrow::Cow::into_owned)
                            .filter(|v| !v.is_null())
                    });
                    self.flush_problems(false);
                    self.nodes(body);
                    self.scope.frames.pop();
                    copies.push(merge::Copy {
                        range: start..self.out.len(),
                        key,
                    });
                }
                if let Some(m) = merge {
                    merge::apply(self.part, &mut self.out, &copies, &m.cells);
                }
            }
            Node::If {
                branches,
                otherwise,
                ..
            } => {
                let branch = branches.iter().find(|b| self.scope.truthy(&b.cond));
                self.flush_problems(false);
                match branch {
                    Some(branch) => self.nodes(&branch.body),
                    None => self.nodes(otherwise),
                }
            }
            Node::Image {
                path,
                options,
                sample,
                code,
            } => self.image(path, options, sample.as_ref(), *code),
            Node::RichText {
                path,
                run,
                paragraph,
                links,
                width,
            } => {
                let place = richtext::Place {
                    run,
                    paragraph: paragraph.as_deref(),
                    links: *links,
                    width: *width,
                };
                self.rich_text(path, &place);
            }
        }
    }

    /// Reports what evaluating arithmetic found. Missing fields count only
    /// where a value is printed: tests and loops accept them, as elsewhere.
    fn flush_problems(&mut self, report_missing: bool) {
        let problems = std::mem::take(&mut *self.scope.problems.borrow_mut());
        for (code, message) in problems {
            if code != "W101" || report_missing {
                self.data_problem(code, message);
            }
        }
    }

    fn output(&mut self, expr: &Expr, filters: &[Filter]) {
        self.output_value(expr, filters);
        self.flush_problems(true);
    }

    fn output_value(&mut self, expr: &Expr, filters: &[Filter]) {
        let Some(value) = self.filtered(expr, filters) else {
            return;
        };
        let text = self.printable(expr, value);
        if self.plain {
            text::write_plain(&mut self.out, &text);
        } else {
            text::write_text(&mut self.out, &text);
        }
    }

    /// The value after its formatters; `None` when a formatter is unknown
    /// (reported).
    fn filtered(&mut self, expr: &Expr, filters: &[Filter]) -> Option<Option<Value>> {
        let mut value = self.scope.eval(expr).map(|v| v.into_owned());
        let defaulted = filters.iter().any(|f| f.name == "default");
        if value.is_none() && !defaulted {
            self.missing(expr);
        }
        for filter in filters {
            match filters::apply(
                &self.scope,
                filter,
                value.clone(),
                self.formatters,
                &self.locale,
            ) {
                Ok(next) => value = next,
                Err(FilterError::Input(message)) => {
                    // Print the value as it is, so the problem shows in the document too.
                    self.data_problem("W102", format!("{{{{{expr} | {filter}}}}}: {message}"));
                    break;
                }
                Err(FilterError::Unknown(name)) => {
                    self.unsupported(&format!("unknown formatter \"{name}\""));
                    return None;
                }
            }
        }
        Some(value)
    }

    /// A value as text; lists and objects are a data problem and print nothing.
    fn printable(&mut self, expr: &Expr, value: Option<Value>) -> String {
        match value {
            Some(Value::Array(_) | Value::Object(_)) => {
                self.data_problem(
                    "W102",
                    format!("{expr} is a list or an object, not a value to print"),
                );
                String::new()
            }
            Some(value) => format::plain(&value),
            None => String::new(),
        }
    }

    /// A picture in place of the tag (closing and reopening the `<w:t>` around
    /// it), or the sample picture with its image swapped. When the image is
    /// missing or unusable, the sample stays as it is and a tag prints nothing.
    fn image(
        &mut self,
        path: &Path,
        options: &[TagOption],
        sample: Option<&Sample>,
        code: Option<CodeKind>,
    ) {
        let expr = Expr::Path(path.clone());
        let keep_sample = |out: &mut Vec<u8>| {
            if let Some(sample) = sample {
                out.extend_from_slice(&sample.xml);
            }
        };
        let Some(value) = self.scope.eval(&expr).map(Cow::into_owned) else {
            self.missing(&expr);
            return keep_sample(&mut self.out);
        };
        if value.is_null() {
            return keep_sample(&mut self.out); // no image, like null text prints nothing
        }
        let loaded = match code {
            None => self.media.load(&value),
            Some(kind) => match &value {
                Value::Array(_) | Value::Object(_) => {
                    Err("expected text for the code, found a list or an object".to_string())
                }
                value => match format::plain(value) {
                    text if text.is_empty() => return keep_sample(&mut self.out),
                    text => image::draw_code(kind, &text, options)
                        .and_then(|png| self.media.add_bytes(png)),
                },
            },
        };
        let index = match loaded {
            Ok(index) => index,
            Err(message) => {
                let tag = match code {
                    Some(kind) => format!("{{{{%{} {path}}}}}", kind.name()),
                    None => format!("{{{{%{path}}}}}"),
                };
                self.data_problem("W102", format!("{tag}: {message}"));
                return keep_sample(&mut self.out);
            }
        };
        let sizes: Vec<TagOption> = options
            .iter()
            .filter(|o| matches!(o.name.as_str(), "width" | "height"))
            .cloned()
            .collect();
        let size = Size::from_options(&sizes).unwrap_or_default(); // checked when compiling
        let rel_id = self.media.link(self.part, index);
        let image = self.media.image(index);
        let extent = size.fit(image.pixels, sample.map(|s| s.size));
        match sample {
            Some(sample) => self.out.extend_from_slice(&sample.render(&rel_id, extent)),
            None => {
                let name = image
                    .name
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_string();
                let id = self.media.next_drawing_id();
                let drawing = image::inline(&rel_id, extent, &name, id);
                self.out.extend_from_slice(b"</w:t>");
                self.out.extend_from_slice(drawing.as_bytes());
                self.out.extend_from_slice(br#"<w:t xml:space="preserve">"#);
            }
        }
    }

    /// HTML as formatted text (`{{~path}}`). A missing, null or unusable
    /// value shows nothing (a replaced paragraph stays, empty).
    fn rich_text(&mut self, path: &Path, place: &richtext::Place) {
        let expr = Expr::Path(path.clone());
        let value = self.scope.eval(&expr).map(Cow::into_owned);
        let html = match value {
            None => {
                self.missing(&expr);
                String::new()
            }
            Some(Value::String(html)) => html,
            Some(Value::Null) => String::new(),
            Some(Value::Array(_) | Value::Object(_)) => {
                let message =
                    format!("{{{{~{path}}}}}: expected HTML text, found a list or an object");
                self.data_problem("W102", message);
                String::new()
            }
            Some(value) => richtext::escape(&format::plain(&value)),
        };
        let part = self.part;
        let media = &mut *self.media;
        let xml = richtext::render(&html, place, &mut |url: &str| media.link_url(part, url));
        self.out.extend(xml);
    }

    fn list(&mut self, expr: &Expr) -> &'d [Value] {
        let Some(value) = self.scope.eval(expr) else {
            self.missing(expr);
            return &[];
        };
        match value {
            Cow::Borrowed(Value::Array(items)) => items,
            value if value.is_null() => &[],
            _ => {
                self.data_problem(
                    "W102",
                    format!("{expr} is not a list; the loop renders as empty"),
                );
                &[]
            }
        }
    }

    fn missing(&mut self, expr: &Expr) {
        if matches!(expr, Expr::Path(_)) {
            self.data_problem("W101", format!("{expr} is missing from the data"));
        }
    }

    /// A warning in lenient mode, an E011 error in strict mode.
    fn data_problem(&mut self, code: &'static str, message: String) {
        let code = if self.strict { "E011" } else { code };
        self.report(code, message);
    }

    fn unsupported(&mut self, message: &str) {
        self.report("E999", message.to_string());
    }

    fn report(&mut self, code: &'static str, message: String) {
        if self.reported.insert(format!("{code} {message}")) {
            self.diagnostics
                .push(data_diagnostic(self.part, code, message));
        }
    }
}
