//! The compile pipeline: package → normalized parts → parsed tags → IR.

use docgen_ooxml::{Limits, Package};
use serde::{Deserialize, Serialize};

use crate::comments;
use crate::ir::{Node, build_part};
use crate::normalize::{Delimiters, normalize_package, template_parts};
use crate::render::render_part;
use crate::syntax::{BUILTIN_FORMATTERS, parse_part};
use crate::{CoreError, Diagnostic, ENGINE_VERSION};

#[derive(Debug, Clone)]
pub struct Options {
    pub delimiters: Delimiters,
    pub limits: Limits,
    /// Formatter names registered by the host, on top of the built-in ones.
    pub formatters: Vec<String>,
    /// Missing data or a wrong type fails rendering (E011) instead of a warning.
    pub strict: bool,
    /// Remove comments (internal review notes) from the output (default). When
    /// false, a template with comments gets W104.
    pub strip_comments: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            delimiters: Delimiters::default(),
            limits: Limits::default(),
            formatters: Vec::new(),
            strict: false,
            strip_comments: true,
        }
    }
}

/// A rendered document.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub docx: Vec<u8>,
    /// Data warnings (W101, W102).
    pub diagnostics: Vec<Diagnostic>,
}

/// One template part (document, header, footer) compiled to IR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledPart {
    pub name: String,
    pub nodes: Vec<Node>,
}

/// A template ready to render many times. Serializable, to cache it by
/// `sha256(template) + engine version + options`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledTemplate {
    pub engine_version: String,
    /// The original package; parts without tags are copied from it when rendering.
    pub template: Vec<u8>,
    pub parts: Vec<CompiledPart>,
    /// Warnings (errors fail compilation instead).
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Default)]
pub struct Engine {
    options: Options,
}

impl Engine {
    pub fn new(options: Options) -> Self {
        Self { options }
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    /// Compiles a DOCX template. Fails with [`CoreError::Template`] listing every
    /// error (then the warnings) when the template has errors.
    pub fn compile(&self, template: &[u8]) -> Result<CompiledTemplate, CoreError> {
        let package = Package::read(template, &self.options.limits)?;
        let delimiters = &self.options.delimiters;
        let formatters: Vec<&str> = BUILTIN_FORMATTERS
            .iter()
            .copied()
            .chain(self.options.formatters.iter().map(String::as_str))
            .collect();
        let mut diagnostics: Vec<Diagnostic> = Vec::new();
        let mut parts = Vec::new();
        for normalized in normalize_package(&package, delimiters)? {
            let parsed = parse_part(&normalized, delimiters, &formatters);
            let part_diagnostics: Vec<Diagnostic> = normalized
                .diagnostics
                .iter()
                .chain(&parsed.diagnostics)
                .cloned()
                .collect();
            let has_errors = part_diagnostics.iter().any(Diagnostic::is_error);
            diagnostics.extend(part_diagnostics);
            if has_errors {
                continue;
            }
            match build_part(&normalized, &parsed) {
                Ok(nodes) => parts.push(CompiledPart {
                    name: normalized.part.clone(),
                    nodes,
                }),
                Err(errors) => diagnostics.extend(errors),
            }
        }
        if !self.options.strip_comments {
            diagnostics.extend(comments::comment_parts(&package)?.into_iter().take(1).map(|part| {
                let message = "the template has comments; they stay in every document generated (use the strip_comments option to remove them)".to_string();
                crate::render::data_diagnostic(&part, "W104", message)
            }));
        }
        let (errors, warnings): (Vec<Diagnostic>, Vec<Diagnostic>) =
            diagnostics.into_iter().partition(Diagnostic::is_error);
        if !errors.is_empty() {
            return Err(CoreError::Template(
                errors.into_iter().chain(warnings).collect(),
            ));
        }
        Ok(CompiledTemplate {
            engine_version: ENGINE_VERSION.to_string(),
            template: template.to_vec(),
            parts,
            diagnostics: warnings,
        })
    }

    /// Fills `data` into a compiled template. Parts without tags are copied byte
    /// for byte. Fails with [`CoreError::Template`] on data errors (strict mode)
    /// or unsupported features.
    pub fn render(
        &self,
        compiled: &CompiledTemplate,
        data: &serde_json::Value,
    ) -> Result<Rendered, CoreError> {
        let mut package = Package::read(&compiled.template, &self.options.limits)?;
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        for part in &compiled.parts {
            match render_part(&part.name, &part.nodes, data, self.options.strict) {
                Ok((xml, part_warnings)) => {
                    package.set_part(&part.name, xml)?;
                    warnings.extend(part_warnings);
                }
                Err(part_errors) => errors.extend(part_errors),
            }
        }
        if !errors.is_empty() {
            return Err(CoreError::Template(
                errors.into_iter().chain(warnings).collect(),
            ));
        }
        if self.options.strip_comments {
            let story_parts = template_parts(&package)?;
            comments::strip(&mut package, &story_parts)?;
        }
        Ok(Rendered {
            docx: package.write()?,
            diagnostics: warnings,
        })
    }
}
