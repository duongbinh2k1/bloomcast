//! Dev tool: `cargo run -p bloomcast-core --example compile -- file.docx [--ir]`
//! Compiles a template, prints diagnostics and a summary of the IR, and checks
//! that expanding the IR (loops twice, first branch, `X` for values) gives
//! well-formed XML. `--ir` prints the full IR dump.

use std::process::ExitCode;

use bloomcast_core::ir::{Node, dump};
use bloomcast_core::{Engine, Options};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let full = args.iter().any(|a| a == "--ir");
    let mut failed = false;
    for path in args.iter().filter(|a| !a.starts_with("--")) {
        if let Err(message) = run(path, full) {
            eprintln!("{path}: {message}");
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run(path: &str, full: bool) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let compiled = Engine::new(Options::default())
        .compile(&bytes)
        .map_err(|e| match e {
            bloomcast_core::CoreError::Template(diagnostics) => diagnostics
                .iter()
                .map(|d| format!("\n  ! {d}"))
                .collect::<String>(),
            other => format!("{} {other}", other.code()),
        })?;
    println!("{path}");
    for diagnostic in &compiled.diagnostics {
        println!("  ! {diagnostic}");
    }
    for part in &compiled.parts {
        let mut counts = Counts::default();
        counts.add(&part.nodes);
        let mut expanded = Vec::new();
        expand(&part.nodes, &mut expanded);
        let check = well_formed(&expanded).map_or_else(
            |e| format!("NOT WELL-FORMED: {e}"),
            |()| "well-formed".into(),
        );
        println!(
            "  {}: {} outputs, blocks {:?}, expanded {} bytes {check}",
            part.name,
            counts.outputs,
            counts.blocks,
            expanded.len()
        );
        if full {
            print!("{}", dump(&part.nodes));
        }
    }
    Ok(())
}

#[derive(Default)]
struct Counts {
    outputs: usize,
    blocks: Vec<String>,
}

impl Counts {
    fn add(&mut self, nodes: &[Node]) {
        for node in nodes {
            match node {
                Node::Static(_) => {}
                Node::Output { .. } | Node::Image { .. } | Node::RichText { .. } => {
                    self.outputs += 1
                }
                Node::Each {
                    scope, body, empty, ..
                } => {
                    self.blocks.push(format!("each:{}", scope.name()));
                    self.add(body);
                    self.add(empty);
                }
                Node::If {
                    scope,
                    branches,
                    otherwise,
                } => {
                    self.blocks.push(format!("if:{}", scope.name()));
                    branches.iter().for_each(|b| self.add(&b.body));
                    self.add(otherwise);
                }
            }
        }
    }
}

fn expand(nodes: &[Node], out: &mut Vec<u8>) {
    for node in nodes {
        match node {
            Node::Static(bytes) => out.extend_from_slice(bytes),
            Node::Output { .. } | Node::Image { .. } | Node::RichText { .. } => out.push(b'X'),
            Node::Each { body, empty, .. } => {
                expand(body, out);
                expand(body, out);
                expand(empty, out);
            }
            Node::If {
                branches,
                otherwise,
                ..
            } => {
                branches.iter().for_each(|b| expand(&b.body, out));
                expand(otherwise, out);
            }
        }
    }
}

fn well_formed(xml: &[u8]) -> Result<(), String> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    reader.config_mut().check_end_names = true;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}
