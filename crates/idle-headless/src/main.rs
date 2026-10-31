//! Headless CLI over the simulation: play, run, replay, simulate, validate,
//! schema. Implements spec 01 §4.6; subcommands arrive with Phase 1 tasks
//! 1.1–1.9 (`../planning/backlog/phase-1.md`). Tag: ARCH-050.

use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => {
            println!("idle-headless {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some(cmd) => {
            eprintln!("idle-headless: unknown subcommand `{cmd}`");
            ExitCode::from(2)
        }
        None => {
            eprintln!("usage: idle-headless <subcommand>  (none implemented yet)");
            ExitCode::from(2)
        }
    }
}
