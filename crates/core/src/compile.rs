//! The compile pipeline: package → normalized parts → parsed tags → IR.

use docgen_ooxml::{Limits, Package};
use serde::{Deserialize, Serialize};

use crate::ir::{Node, build_part};
use crate::normalize::{Delimiters, normalize_package};
use crate::syntax::{BUILTIN_FORMATTERS, parse_part};
use crate::{CoreError, Diagnostic, ENGINE_VERSION};

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub delimiters: Delimiters,
    pub limits: Limits,
    /// Formatter names registered by the host, on top of the built-in ones.
    pub formatters: Vec<String>,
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
}
