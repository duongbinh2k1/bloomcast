//! Rendering (`docs/05-rendering-engine.md` §Render): walking a part's IR with
//! the JSON data, then fixing what repetition breaks (duplicate IDs, empty
//! cells and tables).

mod eval;
mod filters;
mod fixup;
mod text;

use std::borrow::Cow;
use std::collections::HashSet;

use serde_json::Value;

use crate::Options;
use crate::format::{self, Formatters, Locale};
use crate::ir::Node;
use crate::syntax::{Expr, Filter};
use crate::{Diagnostic, Location};
use eval::{Frame, Scope};
use filters::FilterError;

/// Renders one part. `Ok` holds the XML and warnings; `Err` the errors
/// (unsupported features, and data problems in strict mode).
pub fn render_part(
    part: &str,
    nodes: &[Node],
    data: &Value,
    options: &Options,
) -> Result<(Vec<u8>, Vec<Diagnostic>), Vec<Diagnostic>> {
    let locale = Locale::from_tag(&options.locale).ok_or_else(|| {
        let message = format!("unknown locale \"{}\"", options.locale);
        vec![data_diagnostic(part, "E010", message)]
    })?;
    let mut renderer = Renderer {
        part,
        strict: options.strict,
        formatters: &options.formatters,
        locale,
        scope: Scope {
            root: data,
            frames: Vec::new(),
        },
        out: Vec::new(),
        diagnostics: Vec::new(),
        reported: HashSet::new(),
    };
    renderer.nodes(nodes);
    let Renderer {
        out,
        mut diagnostics,
        ..
    } = renderer;
    let xml = fixup::fix(part, &out).map_err(|message| {
        let message = format!("rendered XML is broken (a docgen bug): {message}");
        vec![data_diagnostic(part, "E999", message)]
    })?;
    if diagnostics.iter().any(Diagnostic::is_error) {
        diagnostics.sort_by_key(|d| !d.is_error());
        return Err(diagnostics);
    }
    Ok((xml, diagnostics))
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

struct Renderer<'a, 'd> {
    part: &'a str,
    strict: bool,
    formatters: &'a Formatters,
    locale: Locale,
    scope: Scope<'d>,
    out: Vec<u8>,
    diagnostics: Vec<Diagnostic>,
    /// Messages already reported, so a loop does not repeat a warning per item.
    reported: HashSet<String>,
}

impl<'d> Renderer<'_, 'd> {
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
                ..
            } => {
                let items = self.list(list);
                if items.is_empty() {
                    return self.nodes(empty);
                }
                for (i, value) in items.iter().enumerate() {
                    self.scope.frames.push(Frame {
                        item: value,
                        alias: item.as_deref(),
                        index_alias: index.as_deref(),
                        index: i,
                        length: items.len(),
                    });
                    self.nodes(body);
                    self.scope.frames.pop();
                }
            }
            Node::If {
                branches,
                otherwise,
                ..
            } => match branches.iter().find(|b| self.scope.truthy(&b.cond)) {
                Some(branch) => self.nodes(&branch.body),
                None => self.nodes(otherwise),
            },
            Node::Image { .. } => self.unsupported("image tags ({{%…}}) are not implemented yet"),
            Node::RichText(_) => {
                self.unsupported("rich text tags ({{~…}}) are not implemented yet")
            }
        }
    }

    fn output(&mut self, expr: &Expr, filters: &[Filter]) {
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
                    return self.unsupported(&format!("unknown formatter \"{name}\""));
                }
            }
        }
        let text = match value {
            Some(Value::Array(_) | Value::Object(_)) => {
                self.data_problem(
                    "W102",
                    format!("{expr} is a list or an object, not a value to print"),
                );
                String::new()
            }
            Some(value) => format::plain(&value),
            None => String::new(),
        };
        text::write_text(&mut self.out, &text);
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
