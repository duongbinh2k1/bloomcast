//! `docgen` command-line interface. Real subcommands arrive with S5/S8
//! (see `docs/12-development-plan.md`).

use std::process::ExitCode;

fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("--version" | "-V") => {
            println!("docgen {}", docgen_core::ENGINE_VERSION);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: docgen --version  (more commands coming in v0.1)");
            ExitCode::from(2)
        }
    }
}
