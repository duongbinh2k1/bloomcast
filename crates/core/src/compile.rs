//! The compile pipeline: package → normalized parts → parsed tags → IR.

use std::sync::Arc;

use bloomcast_ooxml::{Limits, Package};
use serde::{Deserialize, Serialize};

use crate::comments;
use crate::format::{Formatters, Locale};
use crate::image::{ImageResolver, Media};
use crate::ir::{Node, build_part};
use crate::normalize::{Delimiters, normalize_package, template_parts};
use crate::partial::PartialResolver;
use crate::render::render_part_with;
use crate::syntax::{BUILTIN_FORMATTERS, parse_part};
use crate::{CoreError, Diagnostic, ENGINE_VERSION};

#[derive(Debug, Clone)]
pub struct Options {
    pub delimiters: Delimiters,
    pub limits: Limits,
    /// Formatters supplied by the host, on top of (or replacing) the built-in ones.
    pub formatters: Formatters,
    /// Number, money and date conventions: `vi-VN` (default) or `en-US` (E010 otherwise).
    pub locale: String,
    /// Missing data or a wrong type fails rendering (E011) instead of a warning.
    pub strict: bool,
    /// Remove comments (internal review notes) from the output (default). When
    /// false, a template with comments gets W104.
    pub strip_comments: bool,
    /// Supplies the bytes of `{"ref": "…"}` images; without one such images
    /// get W102 (E011 in strict mode).
    pub image_resolver: Option<Arc<dyn ImageResolver>>,
    /// Supplies sub-templates (`{{> name}}`); without one such tags are E012.
    pub partial_resolver: Option<Arc<dyn PartialResolver>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            delimiters: Delimiters::default(),
            limits: Limits::default(),
            formatters: Formatters::default(),
            locale: Locale::default().tag().to_string(),
            strict: false,
            strip_comments: true,
            image_resolver: None,
            partial_resolver: None,
        }
    }
}

impl Options {
    /// Registers a host formatter (see [`Formatters::insert`]).
    #[must_use]
    pub fn with_formatter(
        mut self,
        name: impl Into<String>,
        formatter: impl Fn(
            Option<&serde_json::Value>,
            &[serde_json::Value],
        ) -> Result<serde_json::Value, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.formatters.insert(name, formatter);
        self
    }

    /// Sets where sub-templates come from: a closure
    /// `|name: &str| -> Option<Vec<u8>>`, or a `BTreeMap<String, Vec<u8>>`.
    #[must_use]
    pub fn with_partials(mut self, resolver: impl PartialResolver + 'static) -> Self {
        self.partial_resolver = Some(Arc::new(resolver));
        self
    }

    /// Sets the resolver for `{"ref": "…"}` images (a closure
    /// `|reference: &str| -> Result<Vec<u8>, String>` works).
    #[must_use]
    pub fn with_image_resolver(mut self, resolver: impl ImageResolver + 'static) -> Self {
        self.image_resolver = Some(Arc::new(resolver));
        self
    }
}

/// A rendered document.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    /// The output package, in the template's format (DOCX, XLSX or PPTX).
    pub document: Vec<u8>,
    /// Data warnings (W101, W102).
    pub diagnostics: Vec<Diagnostic>,
}

/// One template part (document, header, footer) compiled to IR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledPart {
    pub name: String,
    pub nodes: Vec<Node>,
}

/// What a template is, from its package's main part.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentKind {
    /// A Word document (DOCX).
    #[default]
    Document,
    /// A spreadsheet (XLSX).
    Spreadsheet,
    /// A presentation (PPTX).
    Presentation,
}

impl DocumentKind {
    fn of(package: &Package) -> Result<Self, CoreError> {
        let main = package.main_document()?;
        Ok(if main.starts_with("xl/") {
            Self::Spreadsheet
        } else if main.starts_with("ppt/") {
            Self::Presentation
        } else {
            Self::Document
        })
    }
}

/// A template ready to render many times. Serializable, to cache it by
/// `sha256(template) + engine version + options`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledTemplate {
    pub engine_version: String,
    /// What the template is, whether or not it has tags.
    #[serde(default)]
    pub kind: DocumentKind,
    /// The original package; parts without tags are copied from it when rendering.
    pub template: Vec<u8>,
    pub parts: Vec<CompiledPart>,
    /// Warnings (errors fail compilation instead).
    pub diagnostics: Vec<Diagnostic>,
    /// Sub-templates inserted (`{{> name}}`), each once, in first-use order:
    /// the compiled template holds them, so it must be compiled again when
    /// one of them changes.
    #[serde(default)]
    pub partials: Vec<String>,
    /// Worksheets with tags, for a spreadsheet template (`parts` is then empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<crate::sheet::Sheet>,
}

impl CompiledTemplate {
    /// The JSON Schema (draft 2020-12) of the data the template expects,
    /// inferred from its tags (`docs/en/guide/templates.md` §10).
    pub fn schema(&self) -> serde_json::Value {
        crate::schema::to_json_schema(&self.shape())
    }

    fn shape(&self) -> crate::schema::Shape {
        let sheets: Vec<Vec<Node>> = self.sheets.iter().map(crate::sheet::Sheet::nodes).collect();
        crate::schema::infer(
            self.parts
                .iter()
                .map(|p| p.nodes.as_slice())
                .chain(sheets.iter().map(Vec::as_slice)),
        )
    }

    /// Whether the template is a presentation (PPTX).
    pub fn is_presentation(&self) -> bool {
        self.kind == DocumentKind::Presentation
    }

    /// Whether the template is a spreadsheet (XLSX).
    pub fn is_spreadsheet(&self) -> bool {
        self.kind == DocumentKind::Spreadsheet
    }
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
        let mut package = Package::read(template, &self.options.limits)?;
        let delimiters = &self.options.delimiters;
        if Locale::from_tag(&self.options.locale).is_none() {
            return Err(CoreError::InvalidOption(format!(
                "unknown locale \"{}\" (supported: vi-VN, en-US)",
                self.options.locale
            )));
        }
        let formatters: Vec<&str> = BUILTIN_FORMATTERS
            .iter()
            .copied()
            .chain(self.options.formatters.names())
            .collect();
        if let Some(workbook) = spreadsheet(&package)? {
            return self.compile_workbook(template, &package, &workbook, &formatters);
        }
        let mut partials = Vec::new();
        if let Some((document, used)) = crate::partial::expand(
            &package,
            self.options.partial_resolver.as_ref(),
            delimiters,
            &formatters,
            &self.options.limits,
        )? {
            let main = package.main_document()?;
            package.set_part(&main, document)?;
            partials = used;
        }
        let mut diagnostics: Vec<Diagnostic> = Vec::new();
        let mut parts = Vec::new();
        for normalized in normalize_package(&package, delimiters)? {
            let mut normalized = normalized;
            let mut parsed = parse_part(&normalized, delimiters, &formatters);
            let mut slide_block = None;
            if crate::normalize::drawingml(&normalized.part) {
                let clean = !normalized
                    .diagnostics
                    .iter()
                    .chain(&parsed.diagnostics)
                    .any(Diagnostic::is_error);
                match clean.then(|| crate::slide::take_block(&normalized, &parsed)) {
                    Some(Ok(Some((block, xml)))) => {
                        normalized =
                            crate::normalize::normalize_part(&normalized.part, &xml, delimiters)?;
                        parsed = parse_part(&normalized, delimiters, &formatters);
                        slide_block = Some(block);
                    }
                    Some(Err(errors)) => {
                        diagnostics.extend(errors);
                        continue;
                    }
                    Some(Ok(None)) | None => {}
                }
                parsed
                    .diagnostics
                    .extend(crate::slide::unsupported(&normalized, &parsed));
            }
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
                    nodes: match slide_block {
                        Some(block) => vec![block.wrap(nodes)],
                        None => nodes,
                    },
                }),
                Err(errors) => diagnostics.extend(errors),
            }
        }
        diagnostics.extend(crate::track_changes::warnings(&package)?);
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
            kind: DocumentKind::of(&package)?,
            template: template.to_vec(),
            parts,
            diagnostics: warnings,
            partials,
            sheets: Vec::new(),
        })
    }

    fn compile_workbook(
        &self,
        template: &[u8],
        package: &Package,
        workbook: &str,
        formatters: &[&str],
    ) -> Result<CompiledTemplate, CoreError> {
        let (sheets, diagnostics) =
            crate::sheet::compile(package, workbook, &self.options.delimiters, formatters)?;
        let (errors, warnings): (Vec<Diagnostic>, Vec<Diagnostic>) =
            diagnostics.into_iter().partition(Diagnostic::is_error);
        if !errors.is_empty() {
            return Err(CoreError::Template(
                errors.into_iter().chain(warnings).collect(),
            ));
        }
        Ok(CompiledTemplate {
            engine_version: ENGINE_VERSION.to_string(),
            kind: DocumentKind::Spreadsheet,
            template: template.to_vec(),
            parts: Vec::new(),
            diagnostics: warnings,
            partials: Vec::new(),
            sheets,
        })
    }

    fn render_workbook(
        &self,
        compiled: &CompiledTemplate,
        data: &serde_json::Value,
    ) -> Result<Rendered, CoreError> {
        let mut package = Package::read(&compiled.template, &self.options.limits)?;
        let workbook = package.main_document()?;
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut rendered = Vec::new();
        for sheet in &compiled.sheets {
            match crate::render::render_sheet(sheet, data, &self.options) {
                Ok((xml, map, sheet_warnings)) => {
                    package.set_part(&sheet.part, xml)?;
                    rendered.push((sheet.name.clone(), sheet.part.clone(), map));
                    warnings.extend(sheet_warnings);
                }
                Err(sheet_errors) => errors.extend(sheet_errors),
            }
        }
        if !errors.is_empty() {
            return Err(CoreError::Template(
                errors.into_iter().chain(warnings).collect(),
            ));
        }
        let mut strings: Vec<usize> = compiled
            .sheets
            .iter()
            .flat_map(|s| s.strings.iter().copied())
            .collect();
        strings.sort_unstable();
        strings.dedup();
        crate::sheet::finish(&mut package, &workbook, &rendered, &strings)?;
        Ok(Rendered {
            document: package.write()?,
            diagnostics: warnings,
        })
    }

    /// Checks `data` against what the template expects, without rendering:
    /// missing fields (W101) and values of the wrong type (W102), E011 in
    /// strict mode, located by JSON Pointer. Unlike rendering, it also
    /// checks tags a condition would skip with this data.
    pub fn validate(
        &self,
        compiled: &CompiledTemplate,
        data: &serde_json::Value,
    ) -> Vec<Diagnostic> {
        crate::schema::validate(&compiled.shape(), data, self.options.strict)
    }

    /// Fills `data` into a compiled template. Parts without tags are copied byte
    /// for byte. Fails with [`CoreError::Template`] on data errors (strict mode)
    /// or unsupported features.
    pub fn render(
        &self,
        compiled: &CompiledTemplate,
        data: &serde_json::Value,
    ) -> Result<Rendered, CoreError> {
        if compiled.is_spreadsheet() {
            return self.render_workbook(compiled, data);
        }
        let mut package = Package::read(&compiled.template, &self.options.limits)?;
        let part_names: Vec<String> = compiled.parts.iter().map(|p| p.name.clone()).collect();
        let mut media = Media::new(self.options.image_resolver.clone(), &package, &part_names)?;
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut slide_copies = Vec::new();
        for part in &compiled.parts {
            if let Some(block) = crate::slide::block_of(&part.nodes) {
                match crate::render::render_slide_copies(
                    &part.name,
                    block,
                    data,
                    &self.options,
                    &mut media,
                ) {
                    Ok((copies, part_warnings)) => {
                        slide_copies.push((part.name.clone(), copies));
                        warnings.extend(part_warnings);
                    }
                    Err(part_errors) => errors.extend(part_errors),
                }
                continue;
            }
            match render_part_with(&part.name, &part.nodes, data, &self.options, &mut media) {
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
        media.apply(&mut package)?;
        if !slide_copies.is_empty() {
            let presentation = package.main_document()?;
            for (slide, copies) in slide_copies {
                crate::slide::place_copies(&mut package, &presentation, &slide, copies)?;
            }
        }
        if self.options.strip_comments {
            let story_parts = template_parts(&package)?;
            comments::strip(&mut package, &story_parts)?;
        }
        Ok(Rendered {
            document: package.write()?,
            diagnostics: warnings,
        })
    }
}

/// The workbook part when the package is a spreadsheet.
fn spreadsheet(package: &Package) -> Result<Option<String>, CoreError> {
    let main = package.main_document()?;
    Ok(main.starts_with("xl/").then_some(main))
}
