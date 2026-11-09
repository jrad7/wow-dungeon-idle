//! `vmangos-export --dump <mangos.sql> --inputs <dir> --pack <dir> --report <file> [--check]`.
//! Spec 09 §6. `--inputs` holds the hand-authored files (ADR-0045). `--report` names the
//! report file, outside the pack.
//! With `--check`, writes nothing and fails if the pack's `generated/` or the report
//! differs from what the dump exports.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, bail};
use vmangos_export::abilities::check_ability_visuals;
use vmangos_export::creature_stats::read_conversion;
use vmangos_export::dump::Dump;
use vmangos_export::inputs::Inputs;
use vmangos_export::items::check_authored_items;
use vmangos_export::output::{Difference, GeneratedDir, ReportFile};
use vmangos_export::{build_plan, source};

const USAGE: &str = "usage: vmangos-export --dump <mangos.sql> --inputs <dir> --pack <dir> --report <file> [--check]";

struct Args {
    dump: PathBuf,
    inputs: PathBuf,
    pack: PathBuf,
    report: PathBuf,
    check: bool,
}

fn parse_args() -> Result<Args> {
    let (mut dump, mut inputs, mut pack, mut report, mut check) = (None, None, None, None, false);
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--dump") => dump = args.next().map(PathBuf::from),
            Some("--inputs") => inputs = args.next().map(PathBuf::from),
            Some("--pack") => pack = args.next().map(PathBuf::from),
            Some("--report") => report = args.next().map(PathBuf::from),
            Some("--check") => check = true,
            _ => bail!("unexpected argument {}\n{USAGE}", arg.to_string_lossy()),
        }
    }
    match (dump, inputs, pack, report) {
        (Some(dump), Some(inputs), Some(pack), Some(report)) => Ok(Args {
            dump,
            inputs,
            pack,
            report,
            check,
        }),
        _ => bail!("{USAGE}"),
    }
}

fn run() -> Result<bool> {
    let args = parse_args()?;
    let generated = GeneratedDir::new(&args.pack)?;
    let report_file = ReportFile::new(&args.report, &args.pack)?;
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
    let authored = check_authored_items(&dump, &args.pack)?;
    println!("hand-written items checked against the dump: {authored}");
    let mut export = build_plan(&dump, &inputs)?;
    let abilities = check_ability_visuals(
        &dump,
        &inputs.ability_spells,
        &args.pack,
        &mut export.report,
    )?;
    println!(
        "hand-written abilities checked against the dump: {} with a spell, {} without",
        abilities.with_spell, abilities.without
    );
    let plan = export.plan;
    for (list, count) in export.report.counts() {
        println!("{list}: {count}");
    }
    let report_text = export
        .report
        .render_file(&dump, &plan, &inputs.dungeon_scales);
    let mut differences = if args.check {
        generated.check(&plan)?
    } else {
        generated.commit(&plan)?
    };
    differences.extend(if args.check {
        report_file.check(&report_text)?
    } else {
        report_file.commit(&report_text)?
    });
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
