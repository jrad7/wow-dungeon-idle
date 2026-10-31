//! Headless CLI over the simulation: play, run, replay, simulate, validate,
//! schema. Implements spec 01 §4.6; subcommands arrive with Phase 1 tasks
//! 1.1–1.9 (`../planning/backlog/phase-1.md`). Tag: ARCH-050.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

const USAGE: &str = "usage: idle-headless <subcommand>
  schema [--out DIR]               write one JSON Schema per content kind (default: schemas/)
  validate [--strict] PACK_DIR...  load and validate content packs, later packs layered over earlier";

/// `validate` exit codes ([CONTENT-020], [CONTENT-023]): success, content
/// errors (or warnings under `--strict`), bad usage.
const EXIT_INVALID: u8 = 1;
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("idle-headless {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("schema") => schema(&args[1..]),
        Some("validate") => return validate(&args[1..]),
        Some(cmd) => {
            eprintln!("idle-headless: unknown subcommand `{cmd}`\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(EXIT_USAGE);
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

/// `validate [--strict] PACK_DIR...`: prints every error and warning, then a
/// summary. Exit 0 if the pack loads (and, with `--strict`, has no
/// warnings), 1 otherwise, 2 on bad usage ([CONTENT-020], [CONTENT-023]).
fn validate(args: &[String]) -> ExitCode {
    let strict = args.iter().any(|a| a == "--strict");
    let dirs: Vec<&Path> = args
        .iter()
        .filter(|a| *a != "--strict")
        .map(Path::new)
        .collect();
    if dirs.is_empty() || dirs.iter().any(|d| d.to_string_lossy().starts_with('-')) {
        eprintln!("validate: expected `[--strict] PACK_DIR...`\n{USAGE}");
        return ExitCode::from(EXIT_USAGE);
    }
    match idle_content::load_dirs(&dirs) {
        Ok(db) => {
            for w in db.warnings() {
                println!("{w}");
            }
            let warnings = db.warnings().len();
            let packs: Vec<String> = db
                .packs()
                .iter()
                .map(|p| format!("{} v{}", p.id, p.version))
                .collect();
            println!(
                "ok: {} ({warnings} warning(s)), content hash {}",
                packs.join(" + "),
                db.content_hash()
            );
            if strict && warnings > 0 {
                println!("failed: --strict treats warnings as errors");
                return ExitCode::from(EXIT_INVALID);
            }
            ExitCode::SUCCESS
        }
        Err(list) => {
            for e in &list {
                println!("{e}");
            }
            let errors = list.iter().filter(|e| e.is_error()).count();
            println!(
                "failed: {errors} error(s), {} warning(s)",
                list.len() - errors
            );
            ExitCode::from(EXIT_INVALID)
        }
    }
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}
