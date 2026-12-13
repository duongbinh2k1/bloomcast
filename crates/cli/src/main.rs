//! `bloomcast` command-line interface (`docs/en/guide/api.md` §CLI).
//!
//! Exit codes: 0 success, 1 template/data/IO error (or warnings with
//! `--deny-warnings`), 2 invalid command line.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use bloomcast_core::{CoreError, Diagnostic, Engine, Options};
use clap::{Parser, Subcommand, ValueEnum};

/// Path meaning standard input/output.
const STDIO: &str = "-";

#[derive(Parser)]
#[command(
    name = "bloomcast",
    version,
    about = "Fill JSON data into DOCX templates"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render a template with JSON data into a DOCX file.
    Render {
        /// Template (.docx).
        #[arg(short, long)]
        template: PathBuf,
        /// Data (.json), or "-" for standard input.
        #[arg(short, long)]
        data: PathBuf,
        /// Output (.docx), or "-" for standard output.
        #[arg(short, long)]
        out: PathBuf,
        /// Fail on missing or wrong data instead of warning.
        #[arg(long)]
        strict: bool,
        /// Keep the template's comments (review notes) in the output.
        #[arg(long)]
        keep_comments: bool,
        /// Folder for `{"ref": "logo.png"}` images (only files inside it are read).
        #[arg(long)]
        image_dir: Option<PathBuf>,
        /// Number, money and date conventions (vi-VN, en-US).
        #[arg(long, default_value = "vi-VN")]
        locale: String,
        /// Folder of sub-templates: `{{> terms}}` reads `DIR/terms.docx`
        /// (default: the template's folder).
        #[arg(long, value_name = "DIR")]
        partials: Option<PathBuf>,
    },
    /// Check a template: syntax, block structure and scope errors, warnings.
    #[command(visible_alias = "check")]
    Lint {
        /// Template (.docx).
        template: PathBuf,
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
        /// Fail (exit 1) on warnings too.
        #[arg(long)]
        deny_warnings: bool,
        /// Also check this data (.json, or "-" for standard input) against
        /// what the template expects, including tags a condition would skip.
        #[arg(short, long)]
        data: Option<PathBuf>,
        /// With --data: report data problems as errors (E011).
        #[arg(long, requires = "data")]
        strict: bool,
        /// Folder of sub-templates: `{{> terms}}` reads `DIR/terms.docx`
        /// (default: the template's folder).
        #[arg(long, value_name = "DIR")]
        partials: Option<PathBuf>,
    },
    /// Print the JSON Schema of the data a template expects.
    Schema {
        /// Template (.docx).
        template: PathBuf,
        /// Folder of sub-templates: `{{> terms}}` reads `DIR/terms.docx`
        /// (default: the template's folder).
        #[arg(long, value_name = "DIR")]
        partials: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// `Ok(passed)`, or a message for standard error.
fn run(command: Command) -> Result<bool, String> {
    match command {
        Command::Render {
            template,
            data,
            out,
            strict,
            keep_comments,
            image_dir,
            locale,
            partials,
        } => {
            let mut options = with_partials(
                Options {
                    strict,
                    strip_comments: !keep_comments,
                    locale,
                    ..Options::default()
                },
                &template,
                partials,
            );
            if let Some(dir) = image_dir {
                let root = dir
                    .canonicalize()
                    .map_err(|e| format!("{}: {e}", dir.display()))?;
                options = options
                    .with_image_resolver(move |reference: &str| read_image(&root, reference));
            }
            render(&Engine::new(options), &template, &data, &out).map(|()| true)
        }
        Command::Lint {
            template,
            format,
            deny_warnings,
            data,
            strict,
            partials,
        } => {
            let engine = Engine::new(with_partials(
                Options {
                    strict,
                    ..Options::default()
                },
                &template,
                partials,
            ));
            lint(&engine, &template, data.as_deref(), format, deny_warnings)
        }
        Command::Schema { template, partials } => {
            let engine = Engine::new(with_partials(Options::default(), &template, partials));
            let compiled = engine.compile(&read(&template)?).map_err(report)?;
            let schema =
                serde_json::to_string_pretty(&compiled.schema()).map_err(|e| e.to_string())?;
            write(Path::new(STDIO), format!("{schema}\n").as_bytes()).map(|()| true)
        }
    }
}

/// Sub-templates come from `dir`, or the template's folder: `{{> name}}`
/// reads `name.docx` there (the parser allows only letters, digits, `.`,
/// `_` and `-` in a name, so it cannot leave the folder).
fn with_partials(options: Options, template: &Path, dir: Option<PathBuf>) -> Options {
    let dir = dir.unwrap_or_else(|| {
        template
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    });
    options.with_partials(move |name: &str| std::fs::read(dir.join(format!("{name}.docx"))).ok())
}

fn render(engine: &Engine, template: &Path, data: &Path, out: &Path) -> Result<(), String> {
    let is_pdf = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if is_pdf {
        return Err(format!(
            "{}: PDF output is not available yet; render to .docx (PDF converters come with the server)",
            out.display()
        ));
    }
    let bytes = read(template)?;
    let data: serde_json::Value = serde_json::from_slice(&read(data)?)
        .map_err(|e| format!("{}: invalid JSON: {e}", name(data)))?;
    let compiled = engine.compile(&bytes).map_err(report)?;
    print_to_stderr(&compiled.diagnostics);
    let rendered = engine.render(&compiled, &data).map_err(report)?;
    print_to_stderr(&rendered.diagnostics);
    write(out, &rendered.document)
}

fn lint(
    engine: &Engine,
    template: &Path,
    data: Option<&Path>,
    format: Format,
    deny_warnings: bool,
) -> Result<bool, String> {
    let data = match data {
        Some(path) => Some(
            serde_json::from_slice::<serde_json::Value>(&read(path)?)
                .map_err(|e| format!("{}: invalid JSON: {e}", name(path)))?,
        ),
        None => None,
    };
    let diagnostics = match engine.compile(&read(template)?) {
        Ok(compiled) => {
            let mut diagnostics = compiled.diagnostics.clone();
            if let Some(data) = &data {
                diagnostics.extend(engine.validate(&compiled, data));
            }
            diagnostics
        }
        Err(CoreError::Template(diagnostics)) => diagnostics,
        Err(other) => return Err(report(other)),
    };
    let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
        diagnostics.iter().partition(|d| d.is_error());
    let passed = errors.is_empty() && !(deny_warnings && !warnings.is_empty());
    let output = match format {
        Format::Text => {
            let mut lines: Vec<String> = diagnostics.iter().map(ToString::to_string).collect();
            lines.push(format!(
                "{}: {}, {}",
                template.display(),
                count(errors.len(), "error"),
                count(warnings.len(), "warning")
            ));
            lines.join("\n") + "\n"
        }
        Format::Json => {
            let report = serde_json::json!({
                "template": template.display().to_string(),
                "ok": passed,
                "errors": errors,
                "warnings": warnings,
            });
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n"
        }
    };
    std::io::stdout()
        .write_all(output.as_bytes())
        .map_err(|e| format!("standard output: {e}"))?;
    Ok(passed)
}

fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

fn name(path: &Path) -> String {
    if path.as_os_str() == STDIO {
        "standard input".to_string()
    } else {
        path.display().to_string()
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    if path.as_os_str() == STDIO {
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|e| format!("standard input: {e}"))?;
        return Ok(bytes);
    }
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.as_os_str() == STDIO {
        let mut stdout = std::io::stdout().lock();
        return stdout
            .write_all(bytes)
            .and_then(|()| stdout.flush())
            .map_err(|e| format!("standard output: {e}"));
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn print_to_stderr(diagnostics: &[Diagnostic]) {
    for diagnostic in diagnostics {
        eprintln!("{diagnostic}");
    }
}

fn report(error: CoreError) -> String {
    match error {
        CoreError::Template(diagnostics) => diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
        other => format!("{} {other}", other.code()),
    }
}

/// Reads `reference` inside `root`, refusing paths that leave it (`..`,
/// absolute paths, symlinks pointing elsewhere).
fn read_image(root: &Path, reference: &str) -> Result<Vec<u8>, String> {
    let relative = Path::new(reference);
    if !relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("must be a file name or relative path inside the image folder".to_string());
    }
    let path = root
        .join(relative)
        .canonicalize()
        .map_err(|e| format!("cannot open: {e}"))?;
    if !path.starts_with(root) {
        return Err("points outside the image folder".to_string());
    }
    std::fs::read(&path).map_err(|e| format!("cannot read: {e}"))
}
