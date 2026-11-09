//! `run` and `replay`: spec 01 §4.6, spec 03 §9, spec 12 §3.3–§3.4. Tags:
//! ARCH-050, SIM-051, SIM-070, TEST-030, TEST-031, COMBAT-092.
//!
//! Both print events as JSON lines (`[SIM-051]`) and end with one JSON
//! hash line. With `--explain`, each tick's gambit traces print before
//! that tick's events, every line prefixed `# ` so a JSON-lines reader can
//! skip them.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::{ClassId, DungeonId, RaceId, SpecId};
use idle_sim::replay::{self, Script};
use idle_sim::state::Appearance;
use idle_sim::state::TICKS_PER_SEC;
use idle_sim::{Command, Event, EventKind, Game, Phase, Tick};

use crate::{EXIT_USAGE, USAGE};

/// How `run` answers choices (`--choices`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choices {
    /// Auto-pick on: the content policy answers.
    Auto,
    /// Auto-pick off; each choice gets its first enabled option.
    First,
    /// Auto-pick off; nothing is answered.
    Wait,
}

/// What `run` has played so far: what its hash line reports.
struct Tally {
    hasher: idle_sim::hash::EventHasher,
    outcome: &'static str,
    ticks: u64,
    events: usize,
    /// `--snapshot-at`: the game tick to print a snapshot at.
    snapshot_at: Option<Tick>,
}

impl Default for Tally {
    fn default() -> Self {
        Self {
            hasher: idle_sim::hash::EventHasher::default(),
            outcome: "none",
            ticks: 0,
            events: 0,
            snapshot_at: None,
        }
    }
}

impl Tally {
    /// One `tick()`: hashes (and unless `quiet` prints) its events.
    fn step(&mut self, game: &mut Game, out: &mut impl Write, quiet: bool) -> Result<()> {
        game.tick();
        self.ticks += 1;
        let tick_events = game.drain_events();
        for event in &tick_events {
            if let EventKind::RunFinished { outcome, .. } = &event.kind {
                self.outcome = replay::outcome_name(outcome);
            }
            self.hasher.add(event);
        }
        self.events += tick_events.len();
        if quiet {
            game.drain_explain();
        } else {
            print_tick(out, game, &tick_events)?;
        }
        // `# `-prefixed like a trace, so a JSON-lines reader skips it and
        // the hash line does not move; printed under `--quiet` too.
        if self.snapshot_at == Some(game.now()) {
            write!(out, "# snapshot ")?;
            serde_json::to_writer(&mut *out, &game.snapshot())?;
            out.write_all(b"\n")?;
        }
        Ok(())
    }
}

/// Two hours of game time: far longer than any v1 run.
const DEFAULT_MAX_TICKS: u64 = 72_000;

pub(crate) fn load_content(dir: &Path) -> Result<Arc<ContentDb>> {
    idle_content::load_dir(dir)
        .map(Arc::new)
        .map_err(|errors| anyhow::anyhow!("{} content error(s) in {}", errors.len(), dir.display()))
}

/// Prints one tick: its traces (`# `-prefixed), then its events.
fn print_tick(out: &mut impl Write, game: &mut Game, events: &[Event]) -> Result<()> {
    for (_, text) in game.drain_explain() {
        for line in text.lines() {
            writeln!(out, "# {line}")?;
        }
    }
    for event in events {
        serde_json::to_writer(&mut *out, event)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

/// `run --seed N ...`: founds a guild with one created hero (default an
/// orc protection warrior; randoms fill the party), sets how choices are
/// answered (`--choices`, default `auto`), starts the dungeon as soon as
/// the hub is idle, and ticks until the summary is up (or `--max-ticks`).
/// `--dungeon` may repeat: the runs go in order, each summary acknowledged
/// before the next starts (a later dungeon is often locked until the one
/// before it is cleared). `--offline DUR` then acknowledges the last
/// summary and plays DUR offline (spec 03 §8). `--choices first` turns
/// auto-pick off and answers every choice with its first enabled option by
/// a recorded `ResolveChoice` (as a player would; an `Invite`'s first
/// option accepts the first random); `--choices wait` turns auto-pick off
/// and answers nothing, so the game pauses at the first choice until
/// `--max-ticks` (`[SIM-041]`). Every command is recorded with the tick it
/// was applied at, so `--script` writes a replay that reproduces the run
/// exactly; with `--name` the script is a golden (spec 12 §3.4).
/// `--snapshot-at TICK` also prints `snapshot()` as that tick ends, its
/// `combat` included (`[ARCH-050]`, `[PRES-040]`), in a `# snapshot ` line.
/// `--repeat N` then plays up to N more runs as the app's summary does with
/// "Repeat the last run" on (ADR-0048 D7, `[PRES-112]`, headless first): at
/// each summary it acknowledges and starts `Snapshot.repeat.run`, the sim's
/// `repeat_last` rule, unless `Snapshot.repeat.stop` holds or a talent pick
/// was answered by hand (`--choices first`). Each repeat prints a
/// `# repeat K/N: <dungeon>` line and a stop a `# repeat stopped: <why>` one,
/// so the hash line does not move.
pub(crate) fn run(args: &[String]) -> Result<()> {
    let mut seed = None;
    let mut dungeons: Vec<String> = Vec::new();
    let mut choices = Choices::Auto;
    let mut away = None;
    let mut race = "race:orc".to_owned();
    let mut class = "class:warrior".to_owned();
    let mut spec = "spec:warrior.protection".to_owned();
    let mut max_ticks = DEFAULT_MAX_TICKS;
    let mut explain = false;
    let mut quiet = false;
    let mut content = PathBuf::from("content/base");
    let mut script_out = None;
    let mut name = String::new();
    let mut snapshot_at = None;
    let mut repeat: u32 = 0;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--explain" => {
                explain = true;
                continue;
            }
            "--quiet" => {
                quiet = true;
                continue;
            }
            _ => {}
        }
        let value = it
            .next()
            .with_context(|| format!("run: `{flag}` needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--seed" => seed = Some(value.parse::<u64>().context("run: bad --seed")?),
            "--dungeon" => dungeons.push(value.clone()),
            "--choices" => {
                choices = match value.as_str() {
                    "auto" => Choices::Auto,
                    "first" => Choices::First,
                    "wait" => Choices::Wait,
                    _ => bail!("run: `--choices` is auto, first, or wait\n{USAGE}"),
                }
            }
            "--offline" => away = Some(crate::parse_duration(value)? * TICKS_PER_SEC),
            "--race" => race.clone_from(value),
            "--class" => class.clone_from(value),
            "--spec" => spec.clone_from(value),
            "--max-ticks" => max_ticks = value.parse().context("run: bad --max-ticks")?,
            "--content" => content = PathBuf::from(value),
            "--script" => script_out = Some(PathBuf::from(value)),
            "--name" => name.clone_from(value),
            "--repeat" => repeat = value.parse().context("run: bad --repeat")?,
            "--snapshot-at" => {
                snapshot_at = Some(Tick(value.parse().context("run: bad --snapshot-at")?));
            }
            _ => bail!("run: unknown flag `{flag}`\n{USAGE}"),
        }
    }
    let Some(seed) = seed else {
        bail!("run: expected `--seed N`\n{USAGE}");
    };
    let db = load_content(&content)?;
    let id = |kind: &str, text: &str| format!("run: bad {kind} id `{text}`");
    let create = Command::CreateHero {
        name: "Hero".into(),
        race: RaceId::new(&race).map_err(|_| anyhow::anyhow!(id("race", &race)))?,
        class: ClassId::new(&class).map_err(|_| anyhow::anyhow!(id("class", &class)))?,
        spec: SpecId::new(&spec).map_err(|_| anyhow::anyhow!(id("spec", &spec)))?,
        appearance: Appearance::default(),
    };
    if dungeons.is_empty() {
        dungeons.push("dungeon:ragefire_chasm".to_owned());
    }
    let dungeons = dungeons
        .iter()
        .map(|d| DungeonId::new(d).map_err(|_| anyhow::anyhow!(id("dungeon", d))))
        .collect::<Result<Vec<_>>>()?;
    let mut game = Game::new(db.clone(), seed);
    game.set_explain(explain);
    let mut commands: Vec<(Tick, Command)> = Vec::new();
    let mut record = |game: &mut Game, command: Command| -> Result<()> {
        let at = game.now();
        game.apply(command.clone())
            .map_err(|e| anyhow::anyhow!("run: {:?} rejected: {e:?}", command.kind()))?;
        commands.push((at, command));
        Ok(())
    };
    record(&mut game, create)?;
    // The created hero runs; randoms fill the other four slots.
    let hero = game
        .snapshot()
        .roster
        .first()
        .map(|h| h.id)
        .context("run: CreateHero founded no guild")?;
    record(
        &mut game,
        Command::SetAutoPick {
            enabled: choices == Choices::Auto,
        },
    )?;

    let stdout = std::io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let mut runs = dungeons.iter();
    let mut started = false;
    let mut offline = Vec::new();
    let mut t = Tally {
        snapshot_at,
        ..Tally::default()
    };
    let mut finished = false;
    let mut ran = false;
    let mut repeated: u32 = 0;
    // A talent pick answered by hand since the run started: a player's pick,
    // which stops the repeat (ADR-0048 D7).
    let mut talent_by_hand = false;
    while t.ticks < max_ticks {
        // `wait` answers the hub's choices before the first run (the
        // starter trait) like `first`, then nothing.
        let answer = match choices {
            Choices::Auto => false,
            Choices::First => true,
            Choices::Wait => !ran,
        };
        if answer && let Some(choice) = game.pending_choice() {
            let option = choice.options.iter().position(|o| o.enabled);
            let resolve = Command::ResolveChoice {
                choice: choice.id,
                option: option.map_or(0, |i| u8::try_from(i).unwrap_or(0)),
                payload: None,
            };
            let answered = choice.id;
            talent_by_hand |= choice.kind == ChoiceKind::TalentPick;
            record(&mut game, resolve)?;
            // Another choice waiting at the same moment is answered before the
            // tick, as a replay applies every command stamped with one tick
            // before ticking; ticking between them would leave the script's
            // `ticks` ahead of the game's clock.
            if game
                .pending_choice()
                .is_some_and(|next| next.id != answered)
            {
                continue;
            }
            // A tick follows the answers, so their events are hashed as a
            // replay hashes them.
            t.step(&mut game, &mut out, quiet)?;
            continue;
        }
        match game.phase() {
            Phase::Hub if !started => {
                let Some(dungeon) = runs.next() else { break };
                let start = Command::StartRun {
                    dungeon: dungeon.clone(),
                    guild_members: vec![hero],
                    modifiers: vec![],
                };
                record(&mut game, start)?;
                started = true;
                ran = true;
                talent_by_hand = false;
            }
            Phase::Finished if started => {
                if runs.len() == 0 {
                    if repeated == repeat {
                        finished = true;
                        break;
                    }
                    let view = game.snapshot().repeat;
                    let stop = if talent_by_hand {
                        Some("TalentPick".to_owned())
                    } else {
                        view.stop.map(|s| format!("{s:?}"))
                    };
                    let next = match (stop, view.run) {
                        (None, Some(next)) => next,
                        (stop, _) => {
                            let why = stop.unwrap_or_else(|| "NothingToRun".to_owned());
                            writeln!(out, "# repeat stopped: {why}")?;
                            finished = true;
                            break;
                        }
                    };
                    record(&mut game, Command::AcknowledgeSummary)?;
                    repeated += 1;
                    if let Command::StartRun { dungeon, .. } = &next {
                        writeln!(out, "# repeat {repeated}/{repeat}: {}", dungeon.as_str())?;
                    }
                    record(&mut game, next)?;
                    talent_by_hand = false;
                    continue;
                }
                record(&mut game, Command::AcknowledgeSummary)?;
                started = false;
                continue;
            }
            _ => {}
        }
        t.step(&mut game, &mut out, quiet)?;
    }
    if let Some(elapsed) = away {
        if !finished {
            bail!("run: `--offline` needs the last run to finish within --max-ticks");
        }
        record(&mut game, Command::AcknowledgeSummary)?;
        offline.push((game.now(), elapsed));
        let report = idle_sim::offline::simulate(&mut game, elapsed, Default::default());
        if report.runs > 0 {
            t.outcome = replay::last_run_outcome(&game).unwrap_or(t.outcome);
        }
        t.step(&mut game, &mut out, quiet)?;
    }
    let event_hash = t.hasher.finish();
    let state_hash = game.state_hash();
    writeln!(
        out,
        "{}",
        serde_json::json!({
            "ticks": t.ticks,
            "events": t.events,
            "outcome": t.outcome,
            "event_hash": event_hash.to_string(),
            "state_hash": state_hash.to_string(),
        })
    )?;
    out.flush()?;
    drop(out);

    if let Some(path) = script_out {
        let mut script = Script {
            name: name.clone(),
            content_hash: replay::content_hash(&db),
            seed,
            commands,
            offline,
            ticks: t.ticks,
            expect: None,
        };
        if !name.is_empty() {
            script.expect = Some(replay::run(&db, &script, |_, _| {}).expect());
        }
        crate::write_json(&path, &script)?;
        eprintln!("wrote {}", path.display());
    }
    Ok(())
}

/// `replay [--events] [--explain] [--update] [--content DIR] SCRIPT...`:
/// plays each script (with `--events`, printing its events, and with
/// `--explain` also its gambit traces) and prints one JSON line with its hashes and, for a
/// golden, its status (`match`, `mismatch`, `stale`; `[TEST-031]`: a stale
/// golden is reported, not run and not failed). `--update` instead
/// re-records each script's `content_hash` and `expect` (`just
/// golden-update`, `[TEST-030]`). Exit 1 if any golden mismatched.
pub(crate) fn replay(args: &[String]) -> ExitCode {
    match replay_inner(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("idle-headless: {err:#}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

fn replay_inner(args: &[String]) -> Result<bool> {
    let mut print_events = false;
    let mut explain = false;
    let mut update = false;
    let mut content = PathBuf::from("content/base");
    let mut files = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--events" => print_events = true,
            "--explain" => explain = true,
            "--update" => update = true,
            "--content" => {
                content = PathBuf::from(it.next().context("replay: `--content` needs a value")?);
            }
            flag if flag.starts_with('-') => bail!("replay: unknown flag `{flag}`\n{USAGE}"),
            file => files.push(PathBuf::from(file)),
        }
    }
    if files.is_empty() {
        bail!("replay: expected at least one SCRIPT\n{USAGE}");
    }
    let db = load_content(&content)?;
    let stdout = std::io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let mut ok = true;
    for file in &files {
        let text =
            std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        let mut script: Script =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))?;
        if update {
            script.content_hash = replay::content_hash(&db);
            script.expect = Some(replay::run(&db, &script, |_, _| {}).expect());
            crate::write_json(file, &script)?;
            writeln!(out, "updated {}", file.display())?;
            continue;
        }
        let stale = script.content_hash != replay::content_hash(&db);
        // [TEST-031] a stale golden is reported, not run.
        let result = if stale && script.expect.is_some() {
            None
        } else {
            let mut printed = Ok(());
            let mut first = true;
            let got = replay::run(&db, &script, |game, events| {
                if std::mem::take(&mut first) && explain {
                    game.set_explain(true);
                }
                if print_events && printed.is_ok() {
                    printed = print_tick(&mut out, game, events);
                } else {
                    game.drain_explain();
                }
            });
            printed?;
            Some(got)
        };
        let mut failed = None;
        let status = match (&result, &script.expect) {
            (None, _) => "stale",
            (Some(_), None) => "",
            (Some(got), Some(expect)) if got.expect() == *expect => "match",
            (Some(_), Some(expect)) => {
                failed = Some(expect.clone());
                "mismatch"
            }
        };
        let mut line = serde_json::json!({ "script": file.display().to_string() });
        if let Some(got) = &result {
            line["outcome"] = got.outcome.into();
            line["event_hash"] = got.event_hash.to_string().into();
            line["state_hash"] = got.state_hash.to_string().into();
            line["events"] = got.events.into();
            // Spec 03 change log 1.9.1 (1): a rejected command is part of
            // the outcome; say so, and name any the script never reached.
            let rejected = got
                .results
                .iter()
                .filter(|r| matches!(r, Some(Err(_))))
                .count();
            let unapplied = got.results.iter().filter(|r| r.is_none()).count();
            if rejected > 0 {
                line["rejected"] = rejected.into();
            }
            if unapplied > 0 {
                line["unapplied"] = unapplied.into();
            }
        }
        if !status.is_empty() {
            line["golden"] = status.into();
        }
        if stale {
            line["content_hash"] = script.content_hash.clone().into();
            eprintln!(
                "warning: {} was recorded against other content ({}); refresh with `just golden-update`",
                file.display(),
                script.content_hash
            );
        }
        if let Some(expect) = failed {
            line["expected"] = serde_json::to_value(expect)?;
            ok = false;
        }
        writeln!(out, "{line}")?;
    }
    out.flush()?;
    Ok(ok)
}
