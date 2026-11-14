//! Headless CLI over the simulation: play, run, replay, simulate, validate,
//! schema. Implements spec 01 §4.6; subcommands arrive with Phase 1 tasks
//! 1.1–1.9 (`../planning/backlog/completed/phase-1.md`). Tag: ARCH-050.
//! `run` and `replay` live in [`run`]; `simulate` in [`simulate`]; `career`
//! in [`career`]; the
//! balance tools in [`balance`]; `coverage-tags` in [`coverage`]; `levels`
//! in [`levels`].

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

mod balance;
mod career;
mod content;
mod coverage;
mod inspect;
mod levels;
mod play;
mod run;
mod simulate;

const USAGE: &str = "usage: idle-headless <subcommand>
  play [--seed N] [--load FILE] [--save FILE] [--instant] [--content DIR]
                                   interactive text game: hub, runs, choices, gear, invites,
                                   save/load, offline time (`help` inside lists commands)
  run --seed N [--dungeon ID]... [--race ID --class ID --spec ID] [--max-ticks N]
      [--choices auto|first|wait] [--repeat N] [--offline DUR]
      [--explain] [--quiet] [--content DIR] [--script FILE [--name NAME]] [--snapshot-at TICK]
                                   found a guild, run the dungeons in order (auto-pick on, or
                                   choices answered by first option / left waiting), optionally
                                   then DUR offline; print the events as JSON lines and a hash
                                   line; --script writes the replay script (a golden with --name);
                                   --snapshot-at prints snapshot() at TICK in a `# snapshot ` line;
                                   --repeat N plays up to N more runs as the summary's Repeat the
                                   last run does, `# repeat` lines saying each and any stop
  replay [--events] [--explain] [--update] [--content DIR] SCRIPT...
                                   re-run recorded scripts, print each one's hashes and golden
                                   status (exit 1 on a mismatch); --update rewrites expect
  simulate --dungeon ID --party-spec FILE|ID [--runs N] [--seed-base N] [--modifiers none|ID]
      [--jobs N] [--out FILE] [--table] [--dump-runs FILE] [--presets DIR] [--content DIR]
                                   mass-simulate runs of a party preset, print (or write) the
                                   aggregate balance report; --table prints it as text
  career --hours H --seeds N [--seed-base N] [--jobs N] [--out FILE] [--table]
      [--race ID --class ID --spec ID] [--content DIR]
                                   play a fresh guild H game hours per seed (auto-pick, the
                                   highest open dungeon, the offline rest between runs) and
                                   print (or write) the aggregate career report
  balance-check [--reports DIR] [--career DIR] [--targets FILE] [--content DIR] [--presets DIR]
      [--strict]
                                   compare the latest report per dungeon and preset (and the
                                   latest career report, for `career_*` metrics) to the
                                   targets; exit 1 only with --strict and a miss
  balance-diff A B [--targets FILE] [--content DIR]
                                   per-metric delta of two reports with target bands
  balance-verify REPORT [--presets DIR] [--content DIR] [--jobs N]
                                   re-run a report's simulation and require the same numbers
  schema [--out DIR]               write one JSON Schema per content kind (default: schemas/)
  validate [--strict] PACK_DIR...  load and validate content packs, later packs layered over earlier
  ability ID --vs CREATURE [--class ID] [--level N] [--content DIR]
                                   an ability's resolved numbers from a synthetic caster (the class
                                   its id names, or the creature for `ability:creature.*`)
  aura ID --explain [--class ID] [--level N] [--content DIR]
                                   an aura's definition, its stat changes on a synthetic unit, and
                                   its periodic effects' numbers
  content stats [PACK_DIR...]      a pack's counts by kind, load time, orphaned auras, creatures
                                   without packs, items no class can equip (default: content/base)
  content index PACK_DIR [--out FILE]
                                   the files a page fetches the pack by and the hash they load to,
                                   as JSON: the browser build's index.json (spec 10 §3.11)
  coverage-tags [--specs DIR] [--repo DIR]
                                   list spec requirement tags no test names and code naming a tag
                                   no spec has; exit 1 on a gap in a Phase 1 prefix or an unknown tag
  levels --to N [--write] [--strict] [--content DIR]
                                   what raising the level cap to N needs: each class's base-stat
                                   rows extended to N by its last step (printed; --write inserts
                                   them), then a readiness report (cap, xp_to_next, talent tiers,
                                   gear bands, bracket preset, dungeon bands); --strict exits 1
                                   when anything is missing
  offline --save FILE --elapsed DUR [--content DIR] [--out FILE]
                                   simulate DUR (e.g. 8h, 30m, 90s) away from a save, print the
                                   offline report as JSON, optionally write the resulting save
  export --save FILE [--out FILE]  print (or write) a save file as one `WDI1:` export line
  import TEXT_FILE [--content DIR] [--out FILE]
                                   load a `WDI1:` export, print its preview (guild, level,
                                   heroes, last seen, warnings); --out writes the save JSON";

/// `validate` exit codes ([CONTENT-020], [CONTENT-023]): success, content
/// errors (or warnings under `--strict`), bad usage.
const EXIT_INVALID: u8 = 1;
pub(crate) const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("idle-headless {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("schema") => schema(&args[1..]),
        Some("validate") => return validate(&args[1..]),
        Some("offline") => offline(&args[1..]),
        Some("export") => export(&args[1..]),
        Some("import") => import(&args[1..]),
        Some("play") => play::play(&args[1..]),
        Some("run") => run::run(&args[1..]),
        Some("replay") => return run::replay(&args[1..]),
        Some("simulate") => simulate::simulate(&args[1..]),
        Some("career") => career::career(&args[1..]),
        Some("balance-check") => return balance::check(&args[1..]),
        Some("balance-diff") => balance::diff(&args[1..]),
        Some("balance-verify") => return balance::verify(&args[1..]),
        Some("ability") => inspect::ability(&args[1..]),
        Some("aura") => inspect::aura(&args[1..]),
        Some("content") => content::content(&args[1..]),
        Some("coverage-tags") => return coverage::coverage_tags(&args[1..]),
        Some("levels") => return levels::levels(&args[1..]),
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
    let mut names = vec!["pack.json.schema.json".to_owned()];
    let mut result = Ok(());
    idle_content::for_each_file_schema(|kind, schema| {
        if result.is_ok() {
            let name = format!("{kind}.schema.json");
            result = write_json(&out.join(&name), &schema);
            names.push(name);
        }
    });
    result?;
    write_json(
        &out.join("pack.json.schema.json"),
        &idle_content::manifest_schema(),
    )?;
    // A schema left behind by a removed kind is stale: delete it, so
    // `just schema` sees the change ([CONTENT-022]).
    let mut removed = Vec::new();
    for entry in std::fs::read_dir(&out).with_context(|| format!("reading {}", out.display()))? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".schema.json") && !names.iter().any(|n| n == name) {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
            removed.push(name.to_owned());
        }
    }
    removed.sort();
    println!(
        "wrote {} schemas ({} kinds + pack.json) to {}",
        names.len(),
        names.len() - 1,
        out.display()
    );
    for name in removed {
        println!("removed stale {name}");
    }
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

/// `offline --save FILE --elapsed DUR [--content DIR] [--out FILE]`
/// (spec 01 §4.6, spec 03 §8): loads the save against the content
/// (default `content/base`), simulates `DUR` offline with the save's
/// plan and cap, prints the `OfflineReport`, and writes the save (pretty,
/// `last_seen_unix` moved on by `DUR`) to `--out` if given.
fn offline(args: &[String]) -> Result<()> {
    let mut save = None;
    let mut elapsed = None;
    let mut content = PathBuf::from("content/base");
    let mut out = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .with_context(|| format!("offline: `{flag}` needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--save" => save = Some(PathBuf::from(value)),
            "--elapsed" => elapsed = Some(parse_duration(value)?),
            "--content" => content = PathBuf::from(value),
            "--out" => out = Some(PathBuf::from(value)),
            _ => bail!("offline: unknown flag `{flag}`\n{USAGE}"),
        }
    }
    let (Some(save), Some(secs)) = (save, elapsed) else {
        bail!("offline: expected `--save FILE --elapsed DUR`\n{USAGE}");
    };
    let db = idle_content::load_dir(&content).map_err(|errors| {
        anyhow::anyhow!("{} content error(s) in {}", errors.len(), content.display())
    })?;
    let bytes = std::fs::read(&save).with_context(|| format!("reading {}", save.display()))?;
    let loaded = idle_sim::save::decode(std::sync::Arc::new(db), &bytes)
        .with_context(|| format!("loading {}", save.display()))?;
    for w in &loaded.warnings {
        eprintln!("warning: {w:?}");
    }
    let mut game = loaded.game;
    let ticks = secs.saturating_mul(idle_sim::state::TICKS_PER_SEC);
    let report = idle_sim::offline::simulate(&mut game, ticks, Default::default());
    println!("{}", serde_json::to_string_pretty(&report)?);
    if let Some(out) = out {
        let seen = loaded
            .last_seen_unix
            .saturating_add(i64::try_from(secs).unwrap_or(i64::MAX));
        let bytes = idle_sim::save::encode(
            &game,
            loaded.created_unix,
            seen,
            idle_sim::save::Style::Pretty,
        );
        std::fs::write(&out, bytes).with_context(|| format!("writing {}", out.display()))?;
    }
    Ok(())
}

/// `export --save FILE [--out FILE]` (spec 11 §3.4, [SAVE-030]): the save
/// file's bytes as one `WDI1:` line, compacted; a file that is not JSON
/// exports as it is ([SAVE-070]).
fn export(args: &[String]) -> Result<()> {
    let mut save = None;
    let mut out = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .with_context(|| format!("export: `{flag}` needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--save" => save = Some(PathBuf::from(value)),
            "--out" => out = Some(PathBuf::from(value)),
            _ => bail!("export: unknown flag `{flag}`\n{USAGE}"),
        }
    }
    let Some(save) = save else {
        bail!("export: expected `--save FILE`\n{USAGE}");
    };
    let bytes = std::fs::read(&save).with_context(|| format!("reading {}", save.display()))?;
    let text = idle_sim::save::export_bytes(&bytes);
    match out {
        Some(out) => std::fs::write(&out, format!("{text}\n"))
            .with_context(|| format!("writing {}", out.display())),
        None => {
            println!("{text}");
            Ok(())
        }
    }
}

/// `import TEXT_FILE [--content DIR] [--out FILE]` (spec 11 §3.4,
/// [SAVE-030], [SAVE-031]): reads a `WDI1:` export, loads it against the
/// content (migrate, reconcile), and prints the preview as JSON. Nothing
/// is written unless `--out` names where the save JSON goes.
fn import(args: &[String]) -> Result<()> {
    let mut file = None;
    let mut content = PathBuf::from("content/base");
    let mut out = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--content" | "--out" => {
                let value = it
                    .next()
                    .with_context(|| format!("import: `{arg}` needs a value\n{USAGE}"))?;
                if arg == "--content" {
                    content = PathBuf::from(value);
                } else {
                    out = Some(PathBuf::from(value));
                }
            }
            flag if flag.starts_with("--") => bail!("import: unknown flag `{flag}`\n{USAGE}"),
            _ if file.is_none() => file = Some(PathBuf::from(arg)),
            _ => bail!("import: one TEXT_FILE only\n{USAGE}"),
        }
    }
    let Some(file) = file else {
        bail!("import: expected `TEXT_FILE`\n{USAGE}");
    };
    let db = idle_content::load_dir(&content).map_err(|errors| {
        anyhow::anyhow!("{} content error(s) in {}", errors.len(), content.display())
    })?;
    let text =
        std::fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
    let imported = idle_sim::save::import(std::sync::Arc::new(db), &text)
        .with_context(|| format!("importing {}", file.display()))?;
    let p = imported.preview();
    let preview = serde_json::json!({
        "guild_name": p.summary.guild_name,
        "guild_level": p.summary.guild_level,
        "hero_count": p.summary.hero_count,
        "playtime_ticks": p.summary.playtime_ticks,
        "in_run": p.summary.in_run,
        "last_seen_unix": p.last_seen_unix,
        "migrated_from": p.migrated_from,
        "warnings": p.warnings,
    });
    println!("{}", serde_json::to_string_pretty(&preview)?);
    if let Some(out) = out {
        std::fs::write(&out, &imported.bytes)
            .with_context(|| format!("writing {}", out.display()))?;
    }
    Ok(())
}

/// `8h`, `30m`, `90s`, or plain seconds, to seconds.
pub(crate) fn parse_duration(text: &str) -> Result<u64> {
    let (num, unit) = match text.char_indices().last() {
        Some((i, 'h')) => (&text[..i], 3600),
        Some((i, 'm')) => (&text[..i], 60),
        Some((i, 's')) => (&text[..i], 1),
        _ => (text, 1),
    };
    let n: u64 = num
        .parse()
        .with_context(|| format!("offline: bad duration `{text}` (e.g. 8h, 30m, 90s)"))?;
    Ok(n.saturating_mul(unit))
}

pub(crate) fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}
