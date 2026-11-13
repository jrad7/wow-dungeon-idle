//! `path-author --data DIR --content DIR --out DIR --reports DIR [--dungeon NAME] [--check]
//! [--from-recorded FILE]`
//!
//! Writes `<out>/<dungeon>/path.json` and `<reports>/<dungeon>.md` for every dungeon in
//! `tools/path-author/dungeons.json`, or the one named. `--check` writes nothing and fails if a file
//! would change, which is how `just path-author-check` proves a run reproduces itself byte for byte.
//! `--orders` writes nothing and prints each dungeon's boss-order survey (spec 13 Q3).
//!
//! `--from-recorded FILE` (with `--dungeon`) re-bakes a recorded walk in `path.json`'s format instead of
//! walking the grid ([`path_author::from_recorded`], ADR-0048 D9): its waypoints kept, arenas kept or
//! placed, the report and `length_ticks` as for a generated walk. Once written (not under `--check`),
//! the dungeon is locked in: `"recorded": true` set in the config ([`path_author::lock`]). A dungeon
//! `dungeons.json` marks
//! `recorded` is re-baked from its own `<out>/<dungeon>/path.json` on every run, so `--check` proves a
//! recorded path as it proves a generated one.
//!
//! Before any walk, an encounter-free segment over 150 ticks but the entrance is split in
//! `<content>/dungeons/<dungeon>/dungeon.json` ([`path_author::split`], ADR-0048 D2); `--check` counts a
//! split still to make as a file that would change.
//!
//! `path-author --content DIR --dungeon NAME --hall-view FILE` does only this: writes the view
//! `record --view` kept (`K`) into `<content>/dungeons/<NAME>/dungeon.json` as the item's `hall_view`
//! ([`path_author::hall_view`], issue #21 round 2), and nothing else; no client is read.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use benilla_formats::{Chain, load_map_catalog};

use path_author::{
    Config, dungeon, from_recorded, generate, plan, read_spawns, split, survey_orders,
};

struct Args {
    data: PathBuf,
    content: PathBuf,
    config: PathBuf,
    out: PathBuf,
    reports: PathBuf,
    only: Option<String>,
    check: bool,
    orders: bool,
    from_recorded: Option<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut args = std::env::args().skip(1);
    let (mut data, mut content, mut out, mut reports, mut only) = (None, None, None, None, None);
    let mut from_recorded = None;
    let mut config = PathBuf::from("tools/path-author/dungeons.json");
    let (mut check, mut orders) = (false, false);
    while let Some(flag) = args.next() {
        if flag == "--check" {
            check = true;
            continue;
        }
        if flag == "--orders" {
            orders = true;
            continue;
        }
        let value = args
            .next()
            .with_context(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--data" => data = Some(PathBuf::from(value)),
            "--content" => content = Some(PathBuf::from(value)),
            "--config" => config = PathBuf::from(value),
            "--out" => out = Some(PathBuf::from(value)),
            "--reports" => reports = Some(PathBuf::from(value)),
            "--dungeon" => only = Some(value),
            "--from-recorded" => from_recorded = Some(PathBuf::from(value)),
            other => bail!("unknown flag {other}"),
        }
    }
    if from_recorded.is_some() && only.is_none() {
        bail!("--from-recorded needs --dungeon: the folder the recording is for");
    }
    Ok(Args {
        from_recorded,
        data: data.context("--data: the client's Data folder")?,
        content: content.context("--content: the content pack")?,
        config,
        out: out.context("--out: where each <dungeon>/path.json goes")?,
        reports: reports.context("--reports: where each <dungeon>.md goes")?,
        only,
        check,
        orders,
    })
}

/// Write `text` to `path`, or with `check`, say whether it would change.
fn put(path: &Path, text: &str, check: bool) -> Result<bool> {
    if check {
        let old = std::fs::read_to_string(path).unwrap_or_default();
        return Ok(old == text);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
    Ok(true)
}

/// A bake from `--from-recorded` is always kept: `"recorded": true` set for the dungeon in the
/// config ([`path_author::lock`]), when it is not already. True when the file changed.
fn lock_recorded(config: &Path, dungeon: &str) -> Result<bool> {
    let old =
        std::fs::read_to_string(config).with_context(|| format!("reading {}", config.display()))?;
    let Some(new) = path_author::lock::apply(&old, dungeon)? else {
        return Ok(false);
    };
    put(config, &new, false)?;
    Ok(true)
}

/// `--content DIR --dungeon NAME --hall-view FILE`: the view into the dungeon's file, alone.
fn hall_view_only() -> Result<bool> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(at) = args.iter().position(|a| a == "--hall-view") else {
        return Ok(false);
    };
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .with_context(|| format!("--hall-view needs {flag}"))
    };
    let file = PathBuf::from(
        args.get(at + 1)
            .context("--hall-view needs the kept view's file")?,
    );
    let content = PathBuf::from(value("--content")?);
    let dungeon = value("--dungeon")?;
    let kept =
        std::fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
    let view = path_author::hall_view::read(&kept)?;
    let target = content.join("dungeons").join(dungeon).join("dungeon.json");
    let old = std::fs::read_to_string(&target)
        .with_context(|| format!("reading {}", target.display()))?;
    let new = path_author::hall_view::apply(&old, &view)?;
    put(&target, &new, false)?;
    if let Err(errors) = idle_content::load_dir(&content) {
        put(&target, &old, false)?;
        bail!(
            "content refuses the view, so {} is left as it was: {errors:?}",
            target.display()
        );
    }
    println!(
        "{dungeon}: hall_view written to {} (map {}, {}); then just asset-derive and just golden-update --all",
        target.display(),
        view.map_id,
        view.wmo
    );
    Ok(true)
}

fn main() -> Result<()> {
    if hall_view_only()? {
        return Ok(());
    }
    let args = parse_args()?;
    let config = Config::read(&args.config)?;
    let load = || {
        idle_content::load_dir(&args.content)
            .map_err(|errors| anyhow::anyhow!("content does not load: {errors:?}"))
    };
    let mut db = load()?;
    let mut stale = Vec::new();
    let mut unsplit = Vec::new();
    let mut wrote = false;
    for entry in &config.dungeons {
        if args
            .only
            .as_ref()
            .is_some_and(|only| only != &entry.dungeon)
        {
            continue;
        }
        let def = dungeon(&db, &entry.dungeon)?;
        let splits = split::splits(def)?;
        if splits.is_empty() {
            continue;
        }
        let file = args
            .content
            .join("dungeons")
            .join(&entry.dungeon)
            .join("dungeon.json");
        let old = std::fs::read_to_string(&file)
            .with_context(|| format!("reading {}", file.display()))?;
        let new = split::apply(&old, def, &splits)?;
        for s in &splits {
            println!("{}: split {s:?}", entry.dungeon);
        }
        if args.check || args.orders {
            stale.push(file.display().to_string());
            unsplit.push(entry.dungeon.clone());
        } else {
            put(&file, &new, false)?;
            wrote = true;
        }
    }
    if wrote {
        db = load()?;
    }
    let mut chain =
        Chain::open(&args.data).with_context(|| format!("opening {}", args.data.display()))?;
    let maps = load_map_catalog(&mut chain)?;
    for entry in &config.dungeons {
        if args
            .only
            .as_ref()
            .is_some_and(|only| only != &entry.dungeon)
            || unsplit.contains(&entry.dungeon)
        {
            continue;
        }
        let def = dungeon(&db, &entry.dungeon)?;
        let spawns = read_spawns(
            &args
                .content
                .join(format!("generated/spawns/{}.json", entry.dungeon)),
        )?;
        let plan = plan(&db, def, entry, &spawns)?;
        let dir = maps
            .directory(def.interior.map_id)
            .with_context(|| format!("the client has no map {}", def.interior.map_id))?
            .to_owned();
        if args.orders {
            print!("{}", survey_orders(&mut chain, &dir, &plan, &spawns)?);
            continue;
        }
        let path = args.out.join(&entry.dungeon).join("path.json");
        let speed = config.run_speed_yards_per_second;
        let recording = match &args.from_recorded {
            Some(file) => Some(file.clone()),
            None if entry.recorded => Some(path.clone()),
            None => None,
        };
        let out = match recording {
            Some(file) => {
                let text = std::fs::read_to_string(&file)
                    .with_context(|| format!("reading {}", file.display()))?;
                let recorded = idle_render::DungeonPath::parse(&text)
                    .map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
                from_recorded(
                    &mut chain, &dir, &def.name, &plan, &spawns, speed, &recorded,
                )?
            }
            None => generate(&mut chain, &dir, &def.name, &plan, &spawns, speed)?,
        };
        let report = args.reports.join(format!("{}.md", entry.dungeon));
        for (file, text) in [(&path, &out.path_json), (&report, &out.report)] {
            if !put(file, text, args.check)? {
                stale.push(file.display().to_string());
            }
        }
        let locked = if args.from_recorded.is_some() && !args.check {
            lock_recorded(&args.config, &entry.dungeon)?
        } else {
            false
        };
        println!(
            "{}: {}{}",
            entry.dungeon,
            if args.check { "checked" } else { "written" },
            if locked {
                "; locked in: `\"recorded\": true` set in dungeons.json, so later runs keep these waypoints"
            } else {
                ""
            }
        );
    }
    if !stale.is_empty() {
        bail!("would change: {}", stale.join(", "));
    }
    Ok(())
}
