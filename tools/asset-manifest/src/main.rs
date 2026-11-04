//! `asset-manifest list [--manifest <file>] [--data <dir>]`: prints the names, with each file's size
//! and the total when given the client's `Data` folder.
//! `asset-manifest export --data <dir> --out <dir> [--manifest <file>]`: writes the static export.
//! `asset-manifest record --data <dir> --page <dir> [--manifest <file>] [--port <n>]`: adds to the
//! list from a browser's requests. README.md says how they fit together.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use asset_manifest::{export, parse_manifest, record, sizes};
use benilla_formats::Chain;

const USAGE: &str = "usage: asset-manifest list [--manifest <file>] [--data <dir>]
       asset-manifest export --data <dir> --out <dir> [--manifest <file>]
       asset-manifest record --data <dir> --page <dir> [--manifest <file>] [--port <n>]";
const DEFAULT_MANIFEST: &str = "tools/asset-manifest/spike-files.txt";
const DEFAULT_PORT: u16 = 8766;
const MEBIBYTE: u64 = 1024 * 1024;

#[derive(Default)]
struct Args {
    manifest: Option<PathBuf>,
    data: Option<PathBuf>,
    out: Option<PathBuf>,
    page: Option<PathBuf>,
    port: Option<u16>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut parsed = Args::default();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("{flag} needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--manifest" => parsed.manifest = Some(value.into()),
            "--data" => parsed.data = Some(value.into()),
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

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args.next().with_context(|| USAGE.to_owned())?;
    let parsed = parse_args(args)?;
    let manifest = parsed
        .manifest
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_MANIFEST));
    match command.as_str() {
        "list" => list(&manifest, parsed.data),
        "export" => {
            let out = parsed
                .out
                .clone()
                .with_context(|| format!("--out is needed\n{USAGE}"))?;
            let done = export(&open_chain(parsed.data)?, &names(&manifest)?, &out)?;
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
