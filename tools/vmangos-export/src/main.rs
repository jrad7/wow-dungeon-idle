//! `vmangos-export --dump <mangos.sql> --inputs <dir> --pack <dir> [--check]`. Spec 09 §6.
//! `--inputs` holds the hand-authored files (ADR-0045).
//! With `--check`, writes nothing and fails if the pack's `generated/` differs
//! from what the dump exports.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, bail};
use vmangos_export::creature_stats::read_conversion;
use vmangos_export::dump::Dump;
use vmangos_export::inputs::Inputs;
use vmangos_export::output::{Difference, GeneratedDir};
use vmangos_export::{build_plan, source};

const USAGE: &str =
    "usage: vmangos-export --dump <mangos.sql> --inputs <dir> --pack <dir> [--check]";

struct Args {
    dump: PathBuf,
    inputs: PathBuf,
    pack: PathBuf,
    check: bool,
}

fn parse_args() -> Result<Args> {
    let (mut dump, mut inputs, mut pack, mut check) = (None, None, None, false);
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--dump") => dump = args.next().map(PathBuf::from),
            Some("--inputs") => inputs = args.next().map(PathBuf::from),
            Some("--pack") => pack = args.next().map(PathBuf::from),
            Some("--check") => check = true,
            _ => bail!("unexpected argument {}\n{USAGE}", arg.to_string_lossy()),
        }
    }
    match (dump, inputs, pack) {
        (Some(dump), Some(inputs), Some(pack)) => Ok(Args {
            dump,
            inputs,
            pack,
            check,
        }),
        _ => bail!("{USAGE}"),
    }
}

fn run() -> Result<bool> {
    let args = parse_args()?;
    let generated = GeneratedDir::new(&args.pack)?;
    let inputs = Inputs::read(&args.inputs, read_conversion(&args.pack)?)?;
    let dump = Dump::read_file(&args.dump, source::TABLES)?;
    for table in dump.tables() {
        println!(
            "{:<26} {:>7} rows read, {:>7} at patch {}",
            table.name,
            table.rows_read,
            table.len(),
            source::TARGET_PATCH
        );
    }
    let export = build_plan(&dump, &inputs)?;
    let plan = export.plan;
    print!("{}", export.report.render());
    let differences = if args.check {
        generated.check(&plan)?
    } else {
        generated.commit(&plan)?
    };
    for difference in &differences {
        match difference {
            Difference::Missing(path) => println!("missing  {}", path.display()),
            Difference::Changed(path) => println!("changed  {}", path.display()),
            Difference::Stale(path) => println!("stale    {}", path.display()),
        }
    }
    println!(
        "{}: {} planned files, {} differences",
        generated.root().display(),
        plan.render().len(),
        differences.len()
    );
    Ok(!args.check || differences.is_empty())
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("vmangos-export: {error:#}");
            ExitCode::FAILURE
        }
    }
}
