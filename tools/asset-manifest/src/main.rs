//! `asset-manifest derive --data <dir> --content <dir> [--manifest <file>] [--preload <file>] [--check]`:
//! writes the list of client files the game can ask for, and the preload list, from content and the
//! client's tables; `--check` writes nothing and fails if either would change.
//! `asset-manifest list [--manifest <file>] [--data <dir>]`: prints the names, with each file's size
//! and the total when given the client's `Data` folder.
//! `asset-manifest export --data <dir> --out <dir> [--manifest <file>] [--preload <file>]`: writes the
//! static export.
//! `asset-manifest record --data <dir> --page <dir> [--manifest <file>] [--port <n>]`: logs the names
//! a browser asks for, to check the derived list against. README.md says how they fit together.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use asset_manifest::derive::{Derived, Family, Wanted, derive};
use asset_manifest::{export, parse_manifest, record, render_manifest, sizes};
use benilla_formats::Chain;

const USAGE: &str = "usage: asset-manifest derive --data <dir> --content <dir> [--manifest <file>] [--preload <file>] [--check]
       asset-manifest list [--manifest <file>] [--data <dir>]
       asset-manifest export --data <dir> --out <dir> [--manifest <file>] [--preload <file>]
       asset-manifest record --data <dir> --page <dir> [--manifest <file>] [--port <n>]";
const DEFAULT_MANIFEST: &str = "tools/asset-manifest/files.txt";
const DEFAULT_PRELOAD: &str = "tools/asset-manifest/preload.txt";
const DEFAULT_RECORDING: &str = "target/recorded-files.txt";
const DEFAULT_PORT: u16 = 8766;
const MEBIBYTE: u64 = 1024 * 1024;

const MANIFEST_HEADER: &str =
    "Client files the game can ask for, derived from content by `just asset-derive`.
Names only, nothing from the client. Do not edit: tools/asset-manifest/README.md says how.";
const PRELOAD_HEADER: &str =
    "What the engine reads before any scene, fetched under the page's loader bar on a first run.
Derived with files.txt by `just asset-derive`; do not edit.";

#[derive(Default)]
struct Args {
    manifest: Option<PathBuf>,
    preload: Option<PathBuf>,
    data: Option<PathBuf>,
    content: Option<PathBuf>,
    out: Option<PathBuf>,
    page: Option<PathBuf>,
    port: Option<u16>,
    check: bool,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut parsed = Args::default();
    while let Some(flag) = args.next() {
        if flag == "--check" {
            parsed.check = true;
            continue;
        }
        let value = args
            .next()
            .with_context(|| format!("{flag} needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--manifest" => parsed.manifest = Some(value.into()),
            "--preload" => parsed.preload = Some(value.into()),
            "--data" => parsed.data = Some(value.into()),
            "--content" => parsed.content = Some(value.into()),
            "--out" => parsed.out = Some(value.into()),
            "--page" => parsed.page = Some(value.into()),
            "--port" => parsed.port = Some(value.parse().context("--port")?),
            _ => bail!("unexpected argument {flag}\n{USAGE}"),
        }
    }
    Ok(parsed)
}

fn names(manifest: &Path) -> Result<BTreeSet<String>> {
    let text =
        fs::read_to_string(manifest).with_context(|| format!("reading {}", manifest.display()))?;
    parse_manifest(&text).with_context(|| format!("in {}", manifest.display()))
}

fn open_chain(data: Option<PathBuf>) -> Result<Chain> {
    let data = data.with_context(|| format!("--data is needed\n{USAGE}"))?;
    Chain::open(&data).with_context(|| format!("opening {}", data.display()))
}

fn list(manifest: &Path, data: Option<PathBuf>) -> Result<()> {
    let names = names(manifest)?;
    let Some(data) = data else {
        for name in &names {
            println!("{name}");
        }
        println!("{} files", names.len());
        return Ok(());
    };
    let found = sizes(&open_chain(Some(data))?, &names)?;
    let mut total = 0;
    let mut missing = 0;
    for file in &found {
        match file.bytes {
            Some(bytes) => {
                total += bytes;
                println!("{bytes:>10} {}", file.name);
            }
            None => {
                missing += 1;
                println!("   MISSING {}", file.name);
            }
        }
    }
    println!(
        "{} files, {total} bytes ({} MiB), {missing} missing",
        found.len(),
        total / MEBIBYTE
    );
    if missing > 0 {
        bail!("{missing} names are not in the client");
    }
    Ok(())
}

/// The derivation's summary: names by family, and what the client lacks, which the engine will ask
/// for and not get.
fn report(derived: &Derived) {
    for family in Family::ALL {
        println!("{:>14}: {} files", family.label(), derived.count(family));
    }
    println!(
        "{:>14}: {} files, {} to preload",
        "total",
        derived.names.len(),
        derived.preload.len()
    );
    println!(
        "{} references the client has no file for (each costs a failed request when drawn):",
        derived.absent.len()
    );
    for (name, by) in &derived.absent {
        println!("  {name}  (from {by})");
    }
}

/// Writes `text` to `path`, or with `check` says whether it would change.
fn write_or_check(path: &Path, text: &str, check: bool) -> Result<bool> {
    if check {
        let current = fs::read_to_string(path).unwrap_or_default();
        return Ok(current == text);
    }
    fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
    Ok(true)
}

fn derive_lists(parsed: Args, manifest: &Path, preload: &Path) -> Result<()> {
    let content = parsed
        .content
        .clone()
        .with_context(|| format!("--content is needed\n{USAGE}"))?;
    let db = idle_content::load_dir(&content).map_err(|errors| {
        let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
        anyhow::anyhow!("{}: {}", content.display(), lines.join("\n"))
    })?;
    let wanted = Wanted::from_content(&db, &content)?;
    let mut chain = open_chain(parsed.data)?;
    let derived = derive(&mut chain, &wanted)?;
    report(&derived);
    let all: BTreeSet<String> = derived.names.keys().cloned().collect();
    let mut same = write_or_check(
        manifest,
        &render_manifest(MANIFEST_HEADER, &all),
        parsed.check,
    )?;
    same &= write_or_check(
        preload,
        &render_manifest(PRELOAD_HEADER, &derived.preload),
        parsed.check,
    )?;
    if parsed.check && !same {
        bail!(
            "{} or {} differs from what content derives: run `just asset-derive`",
            manifest.display(),
            preload.display()
        );
    }
    println!(
        "asset-manifest: {} {} and {}",
        if parsed.check { "checked" } else { "wrote" },
        manifest.display(),
        preload.display()
    );
    Ok(())
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args.next().with_context(|| USAGE.to_owned())?;
    let parsed = parse_args(args)?;
    let default_manifest = if command == "record" {
        DEFAULT_RECORDING
    } else {
        DEFAULT_MANIFEST
    };
    let manifest = parsed
        .manifest
        .clone()
        .unwrap_or_else(|| PathBuf::from(default_manifest));
    let preload = parsed
        .preload
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_PRELOAD));
    match command.as_str() {
        "derive" => derive_lists(parsed, &manifest, &preload),
        "list" => list(&manifest, parsed.data),
        "export" => {
            let out = parsed
                .out
                .clone()
                .with_context(|| format!("--out is needed\n{USAGE}"))?;
            let done = export(
                &open_chain(parsed.data)?,
                &names(&manifest)?,
                &names(&preload)?,
                &out,
            )?;
            println!(
                "asset-manifest: {} files, {} bytes ({} MiB) in {}",
                done.files,
                done.bytes,
                done.bytes / MEBIBYTE,
                out.display()
            );
            Ok(())
        }
        "record" => {
            let data = parsed
                .data
                .with_context(|| format!("--data is needed\n{USAGE}"))?;
            let page = parsed
                .page
                .with_context(|| format!("--page is needed\n{USAGE}"))?;
            let port = parsed.port.unwrap_or(DEFAULT_PORT);
            record::run(&data, &page, &manifest, port)
        }
        _ => bail!("unknown command {command}\n{USAGE}"),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("asset-manifest: {error:#}");
            ExitCode::FAILURE
        }
    }
}
