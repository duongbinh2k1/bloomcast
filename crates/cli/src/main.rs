//! `docgen` command-line interface.

use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use docgen_core::{CoreError, Diagnostic, Engine, Options};

#[derive(Parser)]
#[command(name = "docgen", version, about = "Fill JSON data into DOCX templates")]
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
        /// Data (.json).
        #[arg(short, long)]
        data: PathBuf,
        /// Output (.docx).
        #[arg(short, long)]
        out: PathBuf,
        /// Fail on missing data instead of warning.
        #[arg(long)]
        strict: bool,
        /// Keep the template's comments (review notes) in the output.
        #[arg(long)]
        keep_comments: bool,
        /// Folder for `{"ref": "logo.png"}` images (only files inside it are read).
        #[arg(long)]
        image_dir: Option<PathBuf>,
    },
    /// Compile a template and report errors and warnings.
    Check {
        /// Template (.docx).
        template: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Render {
            template,
            data,
            out,
            strict,
            keep_comments,
            image_dir,
        } => {
            let mut options = Options {
                strict,
                strip_comments: !keep_comments,
                ..Options::default()
            };
            if let Some(dir) = image_dir {
                let root = dir
                    .canonicalize()
                    .map_err(|e| format!("{}: {e}", dir.display()))?;
                options = options
                    .with_image_resolver(move |reference: &str| read_image(&root, reference));
            }
            let engine = Engine::new(options);
            let bytes = read(&template)?;
            let data: serde_json::Value = serde_json::from_slice(&read(&data)?)
                .map_err(|e| format!("{}: invalid JSON: {e}", data.display()))?;
            let compiled = engine.compile(&bytes).map_err(report)?;
            print_all(&compiled.diagnostics);
            let rendered = engine.render(&compiled, &data).map_err(report)?;
            print_all(&rendered.diagnostics);
            std::fs::write(&out, rendered.docx).map_err(|e| format!("{}: {e}", out.display()))
        }
        Command::Check { template } => {
            let compiled = Engine::default()
                .compile(&read(&template)?)
                .map_err(report)?;
            print_all(&compiled.diagnostics);
            Ok(())
        }
    }
}

fn read(path: &PathBuf) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn print_all(diagnostics: &[Diagnostic]) {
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
