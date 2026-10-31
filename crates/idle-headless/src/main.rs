//! Headless CLI over the simulation: play, run, replay, simulate, validate,
//! schema. Implements spec 01 §4.6; subcommands arrive with Phase 1 tasks
//! 1.1–1.9 (`../planning/backlog/phase-1.md`). Tag: ARCH-050.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

const USAGE: &str = "usage: idle-headless <subcommand>
  schema [--out DIR]   write one JSON Schema per content kind (default: schemas/)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("idle-headless {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("schema") => schema(&args[1..]),
        Some(cmd) => {
            eprintln!("idle-headless: unknown subcommand `{cmd}`\n{USAGE}");
            return ExitCode::from(2);
        }
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("idle-headless: {err:#}");
            ExitCode::FAILURE
        }
    }
}

/// `schema [--out DIR]`: `<kind>.schema.json` per content kind plus
/// `pack.json.schema.json` for the manifest ([CONTENT-022]).
fn schema(args: &[String]) -> Result<()> {
    let out = match args {
        [] => PathBuf::from("schemas"),
        [flag, dir] if flag == "--out" => PathBuf::from(dir),
        _ => bail!("schema: expected `[--out DIR]`\n{USAGE}"),
    };
    std::fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;
    let mut written = 0;
    let mut result = Ok(());
    idle_content::for_each_file_schema(|kind, schema| {
        if result.is_ok() {
            result = write_json(&out.join(format!("{kind}.schema.json")), &schema);
            written += 1;
        }
    });
    result?;
    write_json(
        &out.join("pack.json.schema.json"),
        &idle_content::manifest_schema(),
    )?;
    println!(
        "wrote {} schemas ({written} kinds + pack.json) to {}",
        written + 1,
        out.display()
    );
    Ok(())
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}
