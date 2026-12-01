//! `play`: the interactive text front end, Phase 1's "game" (spec 01 §4.6,
//! `[ARCH-050]`). Tags: ARCH-040, ARCH-050, SIM-003, SIM-040, SIM-060,
//! SAVE-060.
//!
//! The front end only sends `Command`s and reads events and the snapshot,
//! like `idle-app` will (`[ARCH-040]`): every number it prints comes from an
//! event, a view, or a content display string. Time does not pass while it
//! waits for input; a run plays tick by tick (paced by the speed setting,
//! or at once with `speed max` / `--instant`) until the player is needed:
//! a choice the auto-pick policy will not answer, the run summary, or, with
//! `pause on`, the end of each fight. Lines are read from stdin one at a
//! time, so a session can be scripted by piping commands in (with
//! `--instant`: in real time a line that arrives during a run pauses it).
//! With a save file named, the session saves on every spec 11 §3.3 trigger
//! it has: accepted commands, run end, the in-run interval, after offline
//! time, and on quit or end of input (`[SAVE-020]`).

use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use idle_content::common::Rarity;
use idle_content::id::{
    AbilityId, ClassId, DungeonId, MissionDefId, ModifierId, RaceId, SpecId, TalentId, kind,
};
use idle_content::progression::Slot;
use idle_content::run::Node;
use idle_content::{ContentDb, DefOf};
use idle_sim::commands::ChoicePayload;
use idle_sim::events::{LootRollChoice, LootSource, MissionOutcome, ResolvedBy, SettingChange};
use idle_sim::offline::{self, OfflineReport};
use idle_sim::snapshot::{HeroView, ItemView, LootRollView};
use idle_sim::state::{
    Appearance, Choice, ChoiceContext, HeroId, ItemInstanceId, MissionId, OfflinePlan, RunOutcome,
    Speed, TICKS_PER_SEC, Team, UnitId, WipeSite,
};
use idle_sim::{Command, Event, EventKind, Game, Phase};

use crate::USAGE;

const HELP: &str = "commands (ids are the numbers in [brackets]):
  new game   races | classes | create NAME RACE CLASS SPEC
  hub        status | heroes | hero H | bank | item ITEM | history | dungeons
             start [DUNGEON] [H...] [mod=MODIFIER]   (default: the first in `dungeons`, whole roster)
             equip ITEM H | unequip H SLOT | merge H SLOT | sell ITEM | destroy ITEM
             talents H | talent H N | spec H SPEC | dismiss H | rename NAME
             book H N [ITEM]   (an ability book from the bank raises H's Nth ability one quality)
  missions   missions [H...] (the board, odds for H..., active missions)
             mission N|MISSION H... | recall M | collect M (a ready mission)
             wait DUR (hub game time, e.g. 10m)
  recruits   recruit H [replace H2] | reject H   (a queued recruit, any order, any time in the hub)
  choices    N  or  pick N [dismiss H]   (choice reprints the pending one)
  run        enter/continue (next fight, or close the summary) | abandon
  settings   auto on|off | speed 1|2|4|max | log full|fights|quiet | pause on|off
             plan repeat|highest | skip on|off | cap HOURS | autoequip on|off | settings
  time       away DUR   simulate DUR offline (8h, 30m, 90s), as if you left
  files      save [FILE] | load FILE
  quit";

/// How a run is paced on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pace {
    /// `TICKS_PER_SEC` ticks a second, times the `Speed` setting.
    RealTime,
    /// No waiting at all (`speed max`, `--instant`).
    Instant,
}

/// How much of a run is printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Log {
    /// Every action, hit, heal, aura and death.
    Full,
    /// One line per fight start and end, plus deaths (the default).
    Fights,
    /// Only nodes, choices, loot, levels and the run's end.
    Quiet,
}

/// `play [--content DIR] [--seed N] [--load FILE] [--save FILE] [--instant]`.
pub(crate) fn play(args: &[String]) -> Result<()> {
    let mut content = PathBuf::from("content/base");
    let mut seed = None;
    let mut load = None;
    let mut save = None;
    let mut instant = false;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--instant" {
            instant = true;
            continue;
        }
        let value = it
            .next()
            .with_context(|| format!("play: `{flag}` needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--content" => content = PathBuf::from(value),
            "--seed" => seed = Some(value.parse::<u64>().context("play: bad --seed")?),
            "--load" => load = Some(PathBuf::from(value)),
            "--save" => save = Some(PathBuf::from(value)),
            _ => bail!("play: unknown flag `{flag}`\n{USAGE}"),
        }
    }
    let db = crate::run::load_content(&content)?;
    let now = unix_now();
    // A new game's master seed: given, or from the clock (the save keeps it).
    let seed = seed.unwrap_or_else(|| now.unsigned_abs());
    let stdin = std::io::stdin();
    let echo = !stdin.is_terminal();
    let stdout = std::io::stdout();
    let mut session = Session {
        game: Game::new(db.clone(), seed),
        db,
        out: stdout.lock(),
        created_unix: now,
        save_path: save,
        pace: if instant {
            Pace::Instant
        } else {
            Pace::RealTime
        },
        log: Log::Fights,
        pause_fights: false,
        hold: false,
        units: Vec::new(),
        preparing: false,
        party: Vec::new(),
        shown: None,
        input: read_lines(stdin),
        typed: None,
    };
    writeln!(
        session.out,
        "WoW Dungeon Idle (text front end). Type `help`."
    )?;
    if let Some(path) = load {
        let ticks = session.load(&path)?;
        session.save_path.get_or_insert(path);
        session.catch_up(ticks)?;
    } else {
        writeln!(session.out, "new game, seed {seed}")?;
    }
    session.main_loop(echo)
}

/// Feeds stdin to a channel line by line; the channel closes at EOF.
fn read_lines(stdin: std::io::Stdin) -> Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

struct Session<W: Write> {
    db: Arc<ContentDb>,
    game: Game,
    out: W,
    created_unix: i64,
    save_path: Option<PathBuf>,
    pace: Pace,
    log: Log,
    /// Stop after every fight (`pause on`).
    pause_fights: bool,
    /// The run is paused (a fight ended with `pause on`, or the player
    /// typed during a real-time run): wait for `continue`.
    hold: bool,
    /// Lines from stdin, read on their own thread so a real-time run can
    /// notice typing without blocking.
    input: Receiver<String>,
    /// A line typed during a real-time run, handled at the next prompt.
    typed: Option<String>,
    /// Display names of the current fight's units, by `UnitId`.
    units: Vec<String>,
    /// The current fight is the run's preparation (spec 06 §3.11).
    preparing: bool,
    /// The run's party names, by slot (from `RunStarted`).
    party: Vec<String>,
    /// What the last prompt announced (a choice, the summary, a pause), so
    /// the next prompt does not repeat it.
    shown: Option<String>,
}

enum Flow {
    Go,
    Quit,
}

impl<W: Write> Session<W> {
    fn main_loop(&mut self, echo: bool) -> Result<()> {
        loop {
            if self.typed.is_none() {
                self.advance()?;
            }
            self.show_pending()?;
            write!(self.out, "{}> ", self.prompt_tag())?;
            self.out.flush()?;
            let line = match self.typed.take() {
                Some(line) => line,
                None => match self.input.recv() {
                    Ok(line) => line,
                    Err(_) => {
                        self.persist()?;
                        writeln!(self.out, "\nbye")?;
                        return Ok(());
                    }
                },
            };
            if echo {
                writeln!(self.out, "{}", line.trim_end())?;
            }
            match self.handle(line.trim()) {
                Ok(Flow::Go) => {}
                Ok(Flow::Quit) => {
                    self.persist()?;
                    writeln!(self.out, "bye")?;
                    return Ok(());
                }
                Err(err) => writeln!(self.out, "error: {err:#}")?,
            }
        }
    }

    fn prompt_tag(&self) -> &'static str {
        if self.hold {
            return "paused";
        }
        match self.game.phase() {
            Phase::NoGuild => "new",
            Phase::Hub => "hub",
            Phase::HubChoice | Phase::AwaitingChoice | Phase::FinishedChoice => "choice",
            Phase::Finished => "summary",
            Phase::Walking | Phase::InCombat | Phase::Rewarding => "run",
        }
    }

    /// Ticks while the game can move on its own: a run in progress, or a
    /// choice the auto-pick policy answers. Stops when `tick()` stands
    /// still (a choice waits for the player, `[SIM-040]`), at the summary,
    /// in the hub, or after a fight with `pause on`.
    fn advance(&mut self) -> Result<()> {
        loop {
            if self.hold {
                return Ok(());
            }
            let phase = self.game.phase();
            let moving = match phase {
                Phase::Walking
                | Phase::InCombat
                | Phase::Rewarding
                | Phase::AwaitingChoice
                | Phase::HubChoice
                | Phase::FinishedChoice => true,
                // With auto-pick on, an idle hub answers queued run recruits
                // on its next tick (spec 07 §3.7, issue #65).
                // So does a mission board that is due (spec 07 §3.10), so
                // `missions` lists offers right after `create`.
                Phase::Hub => {
                    let snap = self.game.snapshot();
                    let auto = snap.settings.auto_pick;
                    snap.guild.is_some_and(|g| {
                        (auto && g.pending_invites.iter().any(|c| c.source_run.is_some()))
                            || g.mission_board.ticks_to_refresh == 0
                    })
                }
                Phase::NoGuild | Phase::Finished => false,
            };
            if !moving {
                return Ok(());
            }
            let before = self.game.now();
            self.game.tick();
            let events = self.game.drain_events();
            let mut finished = false;
            for event in &events {
                finished |= matches!(event.kind, EventKind::RunFinished { .. });
                self.show(event)?;
            }
            // [SAVE-020] the interval during a run, and the run's end.
            if self.game.autosave_due() || finished {
                self.persist()?;
            }
            // The hub waits after one tick; so does a choice nobody
            // answers (`[SIM-040]`).
            if self.game.now() == before || self.game.phase() == Phase::Hub {
                return Ok(());
            }
            let in_run = matches!(
                self.game.phase(),
                Phase::Walking | Phase::InCombat | Phase::Rewarding
            );
            // Every tick takes its share of real time, events or not.
            if self.pace == Pace::RealTime && in_run {
                // A line typed while the run plays pauses it and is
                // handled at the prompt.
                if let Ok(line) = self.input.try_recv() {
                    self.typed = Some(line);
                    self.hold = true;
                    return Ok(());
                }
                self.out.flush()?;
                let mult = match self.game.snapshot().settings.speed {
                    Speed::X1 => 1,
                    Speed::X2 => 2,
                    Speed::X4 => 4,
                };
                std::thread::sleep(Duration::from_millis(1000 / TICKS_PER_SEC / mult));
            }
        }
    }

    /// Prints the pending choice once, and the summary hint.
    fn show_pending(&mut self) -> Result<()> {
        let choice = self.game.pending_choice().cloned();
        let key = match (&choice, self.hold, self.game.phase()) {
            (Some(c), _, _) => format!("choice {}", c.id.0),
            (None, true, _) => "hold".to_owned(),
            (None, false, phase) => format!("{phase:?}"),
        };
        if self.shown.as_deref() == Some(key.as_str()) {
            return Ok(());
        }
        self.shown = Some(key);
        if let Some(choice) = choice {
            self.print_choice(&choice)?;
        } else if self.hold {
            writeln!(
                self.out,
                "(paused: enter to go on, `abandon` to leave the run)"
            )?;
        } else if self.game.phase() == Phase::Finished {
            writeln!(self.out, "(run over: enter to return to the guild hall)")?;
        } else if self.game.phase() == Phase::NoGuild {
            writeln!(
                self.out,
                "no guild yet: `create NAME RACE CLASS SPEC` (see `races`, `classes`)"
            )?;
        }
        Ok(())
    }

    /// The choice's title, naming what it is for from its context (a
    /// talent pick's hero and tier, spec 02 §4.12).
    fn choice_heading(&self, choice: &Choice) -> String {
        let mut title = choice_title(choice).to_owned();
        if let Some(ChoiceContext::TalentPick { hero, tier }) = &choice.context {
            let name = self
                .game
                .snapshot()
                .roster
                .into_iter()
                .find(|h| h.id == *hero)
                .map(|h| h.name)
                .unwrap_or_default();
            title += &format!(" for {name} [{}] (tier {tier})", hero.0);
        }
        title
    }

    fn print_choice(&mut self, choice: &Choice) -> Result<()> {
        let title = self.choice_heading(choice);
        writeln!(self.out, "choice: {title}")?;
        if choice.kind == idle_content::common::ChoiceKind::LootRoll {
            let snap = self.game.snapshot();
            let held = snap.run.as_ref().map_or(&[][..], |r| &r.loot_rolls[..]);
            for line in loot_roll_lines(held) {
                writeln!(self.out, "  {line}")?;
            }
        }
        for (i, option) in choice.options.iter().enumerate() {
            let mut line = format!("  {}. {}", i + 1, option.label);
            if let Some(c) = &option.facts.candidate {
                line += &format!(
                    " ({:?}, level {}, {} trait(s){})",
                    c.rarity,
                    c.level,
                    c.trait_count,
                    if c.role_needed {
                        ", a role the guild lacks"
                    } else {
                        ""
                    }
                );
            }
            if let Some(cost) = option.facts.gold_cost_copper {
                line += &format!(" [{}]", money(cost));
            }
            if option.facts.requires_dismiss {
                line += " (roster full: `pick N dismiss H`)";
            }
            if !option.enabled {
                line += " (unavailable)";
            }
            writeln!(self.out, "{line}")?;
        }
        Ok(())
    }

    /// Saves to the named file, if any (spec 11 §3.3 triggers).
    fn persist(&mut self) -> Result<()> {
        if let Some(path) = self.save_path.clone() {
            self.write_save(&path)?;
        }
        Ok(())
    }

    fn write_save(&mut self, path: &std::path::Path) -> Result<()> {
        let bytes = idle_sim::save::encode(
            &self.game,
            self.created_unix,
            unix_now(),
            idle_sim::save::Style::Pretty,
        );
        // [SAVE-012] temp file + rename, so a crash never leaves half a save.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))?;
        self.game.mark_saved();
        Ok(())
    }

    /// Loads a save; returns the ticks to catch up for the time since it
    /// was last seen (`[SAVE-060]`), which the caller plays with
    /// [`catch_up`](Self::catch_up) once the save path is settled.
    fn load(&mut self, path: &std::path::Path) -> Result<u64> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let loaded = idle_sim::save::decode(self.db.clone(), &bytes)
            .with_context(|| format!("loading {}", path.display()))?;
        self.game = loaded.game;
        self.created_unix = loaded.created_unix;
        self.hold = false;
        self.shown = None;
        self.units.clear();
        self.party.clear();
        writeln!(self.out, "loaded {}", path.display())?;
        if let Some(v) = loaded.migrated_from {
            writeln!(self.out, "  (migrated from save format {v})")?;
        }
        for w in &loaded.warnings {
            writeln!(self.out, "  warning: {w:?}")?;
        }
        for event in self.game.drain_events() {
            self.show(&event)?;
        }
        Ok(offline::catch_up_ticks(
            &self.game,
            loaded.last_seen_unix,
            unix_now(),
        ))
    }

    /// The offline catch-up after a load (spec 03 §8); none below
    /// `offline_min_seconds`.
    fn catch_up(&mut self, ticks: u64) -> Result<()> {
        if ticks > 0 {
            self.away(ticks)?;
        }
        Ok(())
    }

    /// Plays `ticks` offline and prints the report (spec 03 §8).
    fn away(&mut self, ticks: u64) -> Result<()> {
        self.hold = false;
        offline::simulate(&mut self.game, ticks, Default::default());
        for event in self.game.drain_events() {
            self.show(&event)?;
        }
        // [SAVE-020] after the offline catch-up.
        self.persist()
    }

    fn apply(&mut self, command: Command) -> Result<bool> {
        let result = self.game.apply(command);
        for event in self.game.drain_events() {
            self.show(&event)?;
        }
        match result {
            Ok(()) => {
                // [SAVE-020] hub changes and run starts are save triggers.
                self.persist()?;
                Ok(true)
            }
            // [SIM-003] a rejected command changed nothing; say why.
            Err(e) => {
                writeln!(self.out, "rejected: {e}")?;
                Ok(false)
            }
        }
    }

    fn handle(&mut self, line: &str) -> Result<Flow> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some((&cmd, args)) = words.split_first() else {
            self.go_on()?;
            return Ok(Flow::Go);
        };
        if let Ok(n) = cmd.parse::<usize>() {
            self.pick(n, args)?;
            return Ok(Flow::Go);
        }
        match (cmd, args) {
            ("help" | "?", _) => writeln!(self.out, "{HELP}")?,
            ("quit" | "exit" | "q", _) => return Ok(Flow::Quit),
            ("continue" | "c", []) => self.go_on()?,
            ("pick", [n, rest @ ..]) => self.pick(n.parse().context("pick N")?, rest)?,
            ("choice", []) => {
                self.shown = None;
                if self.game.pending_choice().is_none() {
                    writeln!(self.out, "no choice is pending")?;
                }
            }
            ("abandon", []) => {
                self.hold = false;
                self.apply(Command::AbandonRun)?;
            }
            ("status" | "s", []) => self.status()?,
            ("heroes" | "h", []) => self.heroes()?,
            ("hero", [h]) => self.hero(hero_arg(h)?)?,
            ("bank" | "b", []) => self.bank()?,
            ("item", [item]) => self.item(item_arg(item)?)?,
            ("history", []) => self.history()?,
            ("settings", []) => self.settings()?,
            ("dungeons", []) => self.dungeons()?,
            ("races", []) => self.races()?,
            ("classes", []) => self.classes()?,
            ("create", [name, race, class, spec]) => self.create(name, race, class, spec)?,
            ("start", rest) => self.start(rest)?,
            ("equip", [item, h]) => {
                let item = item_arg(item)?;
                self.apply(Command::Equip {
                    hero: hero_arg(h)?,
                    item,
                })?;
            }
            ("unequip", [h, slot]) => {
                let slot: Slot = serde_json::from_value(serde_json::Value::from(*slot))
                    .with_context(|| {
                        format!("no slot `{slot}` (e.g. main_hand, chest, finger1)")
                    })?;
                self.apply(Command::Unequip {
                    hero: hero_arg(h)?,
                    slot,
                })?;
            }
            ("merge", [h, slot]) => {
                let slot: Slot = serde_json::from_value(serde_json::Value::from(*slot))
                    .with_context(|| {
                        format!("no slot `{slot}` (e.g. main_hand, chest, finger1)")
                    })?;
                self.apply(Command::MergeItem {
                    hero: hero_arg(h)?,
                    slot,
                })?;
            }
            ("sell", [item]) => {
                self.apply(Command::SellItem {
                    item: item_arg(item)?,
                })?;
            }
            ("destroy", [item]) => {
                self.apply(Command::DestroyItem {
                    item: item_arg(item)?,
                })?;
            }
            ("talents", [h]) => self.talents(hero_arg(h)?)?,
            ("talent", [h, n]) => self.pick_talent(hero_arg(h)?, n)?,
            ("book", [h, n, item @ ..]) if item.len() <= 1 => {
                self.apply_book(hero_arg(h)?, n, item.first().copied())?;
            }
            ("spec", [h, spec]) => {
                let hero = hero_arg(h)?;
                let spec = self.hero_spec(hero, spec)?;
                self.apply(Command::ChangeSpec { hero, spec })?;
            }
            ("missions", heroes) => {
                let heroes = heroes
                    .iter()
                    .map(|h| hero_arg(h))
                    .collect::<Result<Vec<_>>>()?;
                self.missions(&heroes)?;
            }
            ("mission", [m, heroes @ ..]) if !heroes.is_empty() => {
                let mission = self.find_mission(m)?;
                let heroes = heroes
                    .iter()
                    .map(|h| hero_arg(h))
                    .collect::<Result<Vec<_>>>()?;
                self.apply(Command::StartMission { mission, heroes })?;
            }
            ("recall", [m]) => {
                let id = mission_arg(m)?;
                self.apply(Command::RecallMission { mission: id })?;
            }
            ("collect", [m]) => {
                let id = mission_arg(m)?;
                self.apply(Command::CollectMission { mission: id })?;
            }
            ("wait", [dur]) => {
                let secs = crate::parse_duration(dur)?;
                self.wait(secs.saturating_mul(TICKS_PER_SEC))?;
            }
            ("dismiss", [h]) => {
                self.apply(Command::DismissHero { hero: hero_arg(h)? })?;
            }
            // A queued recruit, answered whenever the player likes (spec 07
            // §3.7, issue #65): `replace` names the hero a full roster lets go.
            ("recruit", [h]) => {
                self.apply(Command::AnswerCandidate {
                    hero: hero_arg(h)?,
                    accept: true,
                    dismiss: None,
                })?;
            }
            ("recruit", [h, "replace", out]) => {
                self.apply(Command::AnswerCandidate {
                    hero: hero_arg(h)?,
                    accept: true,
                    dismiss: Some(hero_arg(out)?),
                })?;
            }
            ("reject", [h]) => {
                self.apply(Command::AnswerCandidate {
                    hero: hero_arg(h)?,
                    accept: false,
                    dismiss: None,
                })?;
            }
            ("rename", name) if !name.is_empty() => {
                self.apply(Command::RenameGuild {
                    name: name.join(" "),
                })?;
            }
            ("auto", [on]) => {
                let enabled = on_off(on)?;
                self.apply(Command::SetAutoPick { enabled })?;
                writeln!(self.out, "auto-pick {}", if enabled { "on" } else { "off" })?;
            }
            ("speed", [s]) => self.speed(s)?,
            ("log", [level]) => {
                self.log = match *level {
                    "full" => Log::Full,
                    "fights" => Log::Fights,
                    "quiet" => Log::Quiet,
                    _ => bail!("log full|fights|quiet"),
                };
            }
            ("pause", [on]) => self.pause_fights = on_off(on)?,
            ("plan", [p]) => {
                let plan = match *p {
                    "repeat" => OfflinePlan::RepeatLast,
                    "highest" => OfflinePlan::HighestCleared,
                    _ => bail!("plan repeat|highest"),
                };
                self.apply(Command::SetOfflinePlan { plan })?;
            }
            ("skip", [on]) => {
                self.apply(Command::SetSkipCombat {
                    enabled: on_off(on)?,
                })?;
            }
            ("cap", [hours]) => {
                self.apply(Command::SetOfflineCap {
                    hours: hours.parse().context("cap HOURS")?,
                })?;
            }
            ("autoequip", [on]) => {
                self.apply(Command::SetAutoEquip {
                    enabled: on_off(on)?,
                })?;
            }
            ("away", [dur]) => {
                let secs = crate::parse_duration(dur)?;
                self.away(secs.saturating_mul(TICKS_PER_SEC))?;
            }
            ("save", []) => {
                let path = self
                    .save_path
                    .clone()
                    .context("save FILE (no file named yet)")?;
                self.write_save(&path)?;
                writeln!(self.out, "saved {}", path.display())?;
            }
            ("save", [file]) => {
                let path = PathBuf::from(file);
                self.write_save(&path)?;
                writeln!(self.out, "saved {}", path.display())?;
                self.save_path = Some(path);
            }
            ("load", [file]) => {
                let path = PathBuf::from(file);
                let ticks = self.load(&path)?;
                self.save_path = Some(path);
                self.catch_up(ticks)?;
            }
            _ => writeln!(self.out, "unknown command `{line}` (try `help`)")?,
        }
        Ok(Flow::Go)
    }

    /// `missions [H...]`: the board's offers (numbered for `mission N`), with
    /// the odds for the heroes given, then the active missions.
    fn missions(&mut self, heroes: &[HeroId]) -> Result<()> {
        let snap = self.game.snapshot();
        let Some(g) = snap.guild.as_ref() else {
            bail!("no guild yet");
        };
        writeln!(
            self.out,
            "mission board (new offers in {} of game time):",
            clock(g.mission_board.ticks_to_refresh)
        )?;
        if g.mission_board.offers.is_empty() {
            writeln!(self.out, "  no offers left")?;
        }
        for (i, o) in g.mission_board.offers.iter().enumerate() {
            let odds = MissionDefId::new(&o.def)
                .ok()
                .filter(|_| !heroes.is_empty())
                .and_then(|id| idle_sim::mission_odds(&self.db, self.game.state(), &id, heroes))
                .map(|o| {
                    format!(
                        "  success {}% crit {}% fail {}%",
                        o.success_bp / 100,
                        o.crit_bp / 100,
                        o.fail_bp / 100
                    )
                })
                .unwrap_or_default();
            writeln!(
                self.out,
                "  {}. {} ({}, {:?}) level {}+, {}-{} heroes, {}{odds}",
                i + 1,
                o.name,
                o.def,
                o.category,
                o.min_level,
                o.min_heroes,
                o.max_heroes,
                clock(u64::from(o.duration_ticks)),
            )?;
        }
        if g.missions.is_empty() {
            writeln!(self.out, "no missions under way")?;
        }
        for m in &g.missions {
            let who: Vec<String> = m.heroes.iter().map(|h| format!("[{}]", h.0)).collect();
            if m.ticks_left == 0 {
                writeln!(
                    self.out,
                    "  m{} {} with {}: ready: collect with `collect m{}`",
                    m.id.0,
                    m.name,
                    who.join(" "),
                    m.id.0
                )?;
            } else {
                writeln!(
                    self.out,
                    "  m{} {} with {}: {} left",
                    m.id.0,
                    m.name,
                    who.join(" "),
                    clock(m.ticks_left)
                )?;
            }
        }
        Ok(())
    }

    /// A board offer by its number in `missions`, or a mission by id or name.
    fn find_mission(&self, text: &str) -> Result<MissionDefId> {
        let snap = self.game.snapshot();
        let offers = snap
            .guild
            .as_ref()
            .map(|g| g.mission_board.offers.clone())
            .unwrap_or_default();
        if let Ok(n) = text.parse::<usize>() {
            let o = n
                .checked_sub(1)
                .and_then(|i| offers.get(i))
                .with_context(|| format!("the board has offers 1..{}", offers.len()))?;
            return MissionDefId::new(&o.def).map_err(|e| anyhow::anyhow!("{e}"));
        }
        let found = self
            .db
            .table::<kind::Mission>()
            .iter()
            .map(|(_, d)| d)
            .find(|d| matches_text(d.id.as_str(), &d.name, text))
            .with_context(|| format!("no mission `{text}`"))?;
        Ok(found.id.clone())
    }

    /// `wait DUR`: ticks the hub for `ticks` of game time, printing what
    /// happens (missions finish, the board refreshes). Stops early when a
    /// choice waits for the player or the game leaves the hub.
    fn wait(&mut self, ticks: u64) -> Result<()> {
        if !matches!(self.game.phase(), Phase::Hub) {
            bail!("wait works in the hub with no choice pending");
        }
        for _ in 0..ticks {
            let before = self.game.now();
            self.game.tick();
            for event in self.game.drain_events() {
                self.show(&event)?;
            }
            if self.game.now() == before || self.game.phase() != Phase::Hub {
                break;
            }
        }
        if self.game.autosave_due() {
            self.persist()?;
        }
        Ok(())
    }

    /// Enter: resume after a paused fight, or close the run summary.
    fn go_on(&mut self) -> Result<()> {
        if self.hold {
            self.hold = false;
            // The next pause prints its hint again.
            self.shown = None;
        } else if self.game.phase() == Phase::Finished {
            self.apply(Command::AcknowledgeSummary)?;
        }
        Ok(())
    }

    fn pick(&mut self, n: usize, rest: &[&str]) -> Result<()> {
        let Some(choice) = self.game.pending_choice().cloned() else {
            writeln!(self.out, "no choice is pending")?;
            return Ok(());
        };
        if n == 0 || n > choice.options.len() {
            bail!("pick 1..{}", choice.options.len());
        }
        let payload = match rest {
            [] => None,
            ["dismiss", h] => Some(ChoicePayload::Dismiss(hero_arg(h)?)),
            _ => bail!("pick N [dismiss H]"),
        };
        self.apply(Command::ResolveChoice {
            choice: choice.id,
            option: u8::try_from(n - 1).context("option number")?,
            payload,
        })?;
        Ok(())
    }

    fn speed(&mut self, s: &str) -> Result<()> {
        let speed = match s {
            "max" => {
                self.pace = Pace::Instant;
                return Ok(());
            }
            "1" | "x1" => Speed::X1,
            "2" | "x2" => Speed::X2,
            "4" | "x4" => Speed::X4,
            _ => bail!("speed 1|2|4|max"),
        };
        self.pace = Pace::RealTime;
        self.apply(Command::SetSpeed { speed })?;
        Ok(())
    }

    // --- views ----------------------------------------------------------

    fn status(&mut self) -> Result<()> {
        let snap = self.game.snapshot();
        let Some(g) = &snap.guild else {
            writeln!(self.out, "no guild yet")?;
            return Ok(());
        };
        writeln!(
            self.out,
            "{} ({:?}), guild level {} ({} xp), {}; roster {}/{}; held {} item(s)",
            g.name,
            g.faction,
            g.level,
            g.xp,
            money(g.gold_copper),
            snap.roster.len(),
            g.roster_cap,
            snap.inventory.items.len()
        )?;
        let s = &snap.settings;
        writeln!(
            self.out,
            "auto-pick {}, speed {}, log {:?}, pause {}, offline plan {:?}, tick {}",
            if s.auto_pick { "on" } else { "off" },
            match (self.pace, s.speed) {
                (Pace::Instant, _) => "max",
                (_, Speed::X1) => "1",
                (_, Speed::X2) => "2",
                (_, Speed::X4) => "4",
            },
            self.log,
            if self.pause_fights { "on" } else { "off" },
            s.offline_plan,
            snap.tick.0
        )?;
        if let Some(run) = &snap.run {
            writeln!(
                self.out,
                "in {}: segment {}, {} kill(s), {} so far, {} item(s) in the bag",
                run.dungeon_name,
                run.segment_index + 1,
                run.kills,
                money(run.gold_copper),
                run.loot_bag.len()
            )?;
        }
        if !g.pending_invites.is_empty() {
            writeln!(
                self.out,
                "{} recruit(s) queued (recruit H [replace H2] | reject H):",
                g.pending_invites.len()
            )?;
            for c in &g.pending_invites {
                let from = match (&c.mission, c.source_run) {
                    (Some(m), _) => format!("from {m}"),
                    (None, Some(run)) => format!("from run {}", run.0),
                    (None, None) => String::new(),
                };
                writeln!(self.out, "  {} {from}", self.hero_line(&c.hero))?;
            }
        }
        Ok(())
    }

    fn hero_line(&self, h: &HeroView) -> String {
        let mut line = format!(
            "[{}] {} — level {} {} {} {} ({:?})",
            h.id.0,
            h.name,
            h.level,
            self.name(&h.race),
            self.name(&h.spec),
            self.name(&h.class),
            h.rarity
        );
        if !h.pending_talent_tiers.is_empty() {
            line += " — talent to pick";
        }
        if let Some(m) = h.busy {
            line += &format!(" — on mission m{}", m.0);
        }
        line
    }

    fn heroes(&mut self) -> Result<()> {
        let snap = self.game.snapshot();
        for h in &snap.roster {
            let line = self.hero_line(h);
            writeln!(self.out, "{line}")?;
        }
        if snap.roster.is_empty() {
            writeln!(self.out, "no heroes")?;
        }
        Ok(())
    }

    fn hero(&mut self, id: HeroId) -> Result<()> {
        let snap = self.game.snapshot();
        let h = snap
            .roster
            .iter()
            .find(|h| h.id == id)
            .with_context(|| format!("no hero [{}] in the roster", id.0))?;
        let mut text = self.hero_line(h);
        text += &format!("\n  xp {}", h.xp);
        text += &format!("\n  stats: {}", nonzero_fields(&h.stats));
        let traits: Vec<String> = h.traits.iter().map(|t| self.name(t)).collect();
        text += &format!("\n  traits: {}", list_or_none(&traits));
        let talents: Vec<String> = h
            .talents
            .iter()
            .map(|t| format!("tier {} {}", t.tier, self.name(&t.talent)))
            .collect();
        text += &format!("\n  talents: {}", list_or_none(&talents));
        // Issue #68: learned abilities in learn order, with their quality.
        let abilities: Vec<String> = h
            .abilities
            .iter()
            .map(|a| format!("{} ({:?})", self.name(&a.ability), a.quality))
            .collect();
        text += &format!("\n  abilities: {}", list_or_none(&abilities));
        if !h.pending_talent_tiers.is_empty() {
            text += &format!(
                "\n  talent tiers to pick: {:?} (`talents {}`)",
                h.pending_talent_tiers, h.id.0
            );
        }
        text += "\n  equipment:";
        for e in &h.equipment {
            text += &format!(
                "\n    {:<9} [{}] {}",
                slot_name(e.slot),
                e.item.id.0,
                item_text(&e.item)
            );
        }
        // [PROG-058] the hero's own bags, as `bank` lists items.
        text += "\n  inventory:";
        let held: Vec<&ItemView> = snap
            .inventory
            .items
            .iter()
            .filter(|i| i.holder == Some(h.id))
            .collect();
        if held.is_empty() {
            text += " (empty)";
        }
        for item in held {
            text += &format!("\n    {}", held_line(item));
        }
        let l = &h.lifetime;
        text += &format!(
            "\n  lifetime: {} run(s), {} clear(s), {} kill(s), {} death(s)",
            l.runs, l.clears, l.kills, l.deaths
        );
        writeln!(self.out, "{text}")?;
        Ok(())
    }

    fn bank(&mut self) -> Result<()> {
        let snap = self.game.snapshot();
        let gold = snap.guild.as_ref().map_or(0, |g| g.gold_copper);
        writeln!(self.out, "guild bank, {}:", money(gold))?;
        // The legacy bank only (spec 08 §4.4); heroes' bags are on `hero H`.
        let banked: Vec<&ItemView> = snap
            .inventory
            .items
            .iter()
            .filter(|i| i.holder.is_none())
            .collect();
        if banked.is_empty() {
            writeln!(self.out, "  (empty)")?;
        }
        for item in banked {
            let mut line = format!("  {}", held_line(item));
            for up in &item.upgrades {
                let who = snap
                    .roster
                    .iter()
                    .find(|h| h.id == up.hero)
                    .map_or_else(|| format!("[{}]", up.hero.0), |h| h.name.clone());
                line += &format!(", upgrade for {who} (+{})", up.delta);
            }
            writeln!(self.out, "{line}")?;
        }
        Ok(())
    }

    /// One item as a tooltip has it, from the bank or off a roster hero.
    fn item(&mut self, id: ItemInstanceId) -> Result<()> {
        let snap = self.game.snapshot();
        let item = snap
            .inventory
            .items
            .iter()
            .chain(
                snap.roster
                    .iter()
                    .flat_map(|h| h.equipment.iter().map(|e| &e.item)),
            )
            .find(|i| i.id == id)
            .with_context(|| {
                format!(
                    "no item [{}] in a hero's bags, the bank or on the roster",
                    id.0
                )
            })?;
        writeln!(self.out, "[{}] {}", item.id.0, item_text(item))?;
        if let Some(icon) = &item.icon {
            writeln!(self.out, "  icon {icon}")?;
        }
        if let Some(raw) = &item.raw {
            writeln!(self.out, "  raw: {}", nonzero_fields(raw))?;
            if raw.speed_ms != 0 {
                writeln!(
                    self.out,
                    "  weapon: {}.{:02} damage per second, {}.{:02} s a swing",
                    raw.dps_x100 / 100,
                    raw.dps_x100 % 100,
                    raw.speed_ms / 1000,
                    raw.speed_ms % 1000 / 10,
                )?;
            }
        }
        for c in &item.contributions {
            let who = snap
                .roster
                .iter()
                .find(|h| h.id == c.hero)
                .map_or_else(|| format!("[{}]", c.hero.0), |h| h.name.clone());
            writeln!(self.out, "  for {who}: {}", nonzero_fields(&c.adds))?;
        }
        for a in &item.auras {
            writeln!(
                self.out,
                "  {:?}: {} ({})",
                a.when,
                a.name,
                a.lines.join(", ")
            )?;
        }
        Ok(())
    }

    fn history(&mut self) -> Result<()> {
        let snap = self.game.snapshot();
        let Some(g) = &snap.guild else {
            writeln!(self.out, "no guild yet")?;
            return Ok(());
        };
        let t = &g.totals;
        writeln!(
            self.out,
            "{} run(s): {} clear(s), {} wipe(s), {} abandoned, {} kill(s), {}",
            t.runs,
            t.clears,
            t.wipes,
            t.abandons,
            t.kills,
            money(t.gold_copper),
        )?;
        for r in &g.history {
            let mut line = format!(
                "  {} {:?}, {} ticks, {} kill(s), {} item(s), {}",
                r.dungeon_name,
                r.record.outcome,
                r.record.duration_ticks,
                r.record.kills,
                r.record.loot_count,
                money(r.record.gold_copper),
            );
            if let Some(m) = &r.modifier_name {
                line += &format!(", {m}");
            }
            if !r.boon_names.is_empty() {
                line += &format!(", boons: {}", r.boon_names.join(", "));
            }
            if let Some(name) = &r.recruited_name {
                line += &format!(", recruited {name}");
            }
            writeln!(self.out, "{line}")?;
        }
        Ok(())
    }

    fn settings(&mut self) -> Result<()> {
        let s = self.game.snapshot().settings;
        writeln!(
            self.out,
            "auto-pick {}, speed {:?}, skip combat {}, offline cap {} h, plan {:?}, auto-equip {}",
            on_off_text(s.auto_pick),
            s.speed,
            on_off_text(s.skip_combat),
            s.offline_cap_hours,
            s.offline_plan,
            on_off_text(s.auto_equip),
        )?;
        Ok(())
    }

    fn dungeons(&mut self) -> Result<()> {
        // What `StartRun` accepts (`[PROG-060]`, `[PROG-061]`).
        let progress = self.game.snapshot().progress;
        let mut lines = Vec::new();
        for (i, d) in self.dungeon_list().into_iter().enumerate() {
            let cleared = progress
                .cleared
                .iter()
                .find(|c| c.dungeon == d.id.as_str())
                .map_or(String::new(), |c| format!(", cleared {}×", c.count));
            lines.push(format!(
                "  {}. {} ({}), levels {}–{}{cleared}",
                i + 1,
                d.name,
                d.id.as_str(),
                d.level_range[0],
                d.level_range[1]
            ));
        }
        for (_, m) in self.db.table::<kind::Modifier>().iter() {
            let id = m.id.as_str();
            let locked = if progress.modifiers.iter().any(|o| o == id) {
                ""
            } else {
                " (locked)"
            };
            lines.push(format!("  modifier: {} (mod={id}){locked}", m.name));
        }
        writeln!(self.out, "{}", lines.join("\n"))?;
        Ok(())
    }

    fn races(&mut self) -> Result<()> {
        let mut lines = Vec::new();
        for (_, r) in self.db.table::<kind::Race>().iter() {
            let classes: Vec<String> = r
                .allowed_classes
                .iter()
                .map(|c| self.name(c.as_str()))
                .collect();
            lines.push(format!(
                "  {} ({:?}): {}",
                r.name,
                r.faction,
                classes.join(", ")
            ));
        }
        writeln!(self.out, "{}", lines.join("\n"))?;
        Ok(())
    }

    fn classes(&mut self) -> Result<()> {
        let mut lines = Vec::new();
        for (_, c) in self.db.table::<kind::Class>().iter() {
            let specs: Vec<String> = c
                .specs
                .iter()
                .map(|s| format!("{} ({:?})", s.name, s.role))
                .collect();
            lines.push(format!("  {}: {}", c.name, specs.join(", ")));
        }
        writeln!(self.out, "{}", lines.join("\n"))?;
        Ok(())
    }

    fn talents(&mut self, id: HeroId) -> Result<()> {
        let snap = self.game.snapshot();
        let h = snap
            .roster
            .iter()
            .find(|h| h.id == id)
            .with_context(|| format!("no hero [{}] in the roster", id.0))?;
        let Some(&tier) = h.pending_talent_tiers.first() else {
            writeln!(self.out, "{} has no talent tier to pick", h.name)?;
            return Ok(());
        };
        writeln!(self.out, "{}, tier {tier} (`talent {} N`):", h.name, h.id.0)?;
        for (i, t) in self.tier_talents(&h.spec, tier).iter().enumerate() {
            writeln!(self.out, "  {}. {} — {}", i + 1, t.name, t.description)?;
        }
        Ok(())
    }

    fn tier_talents(&self, spec: &str, tier: u8) -> Vec<idle_content::TalentDef> {
        self.db
            .table::<kind::Talent>()
            .iter()
            .map(|(_, t)| t)
            .filter(|t| t.spec.as_str() == spec && t.tier == tier)
            .cloned()
            .collect()
    }

    fn pick_talent(&mut self, id: HeroId, n: &str) -> Result<()> {
        let snap = self.game.snapshot();
        let h = snap
            .roster
            .iter()
            .find(|h| h.id == id)
            .with_context(|| format!("no hero [{}] in the roster", id.0))?;
        let talent = if let Ok(i) = n.parse::<usize>() {
            let tier = h
                .pending_talent_tiers
                .first()
                .with_context(|| format!("{} has no talent tier to pick", h.name))?;
            let list = self.tier_talents(&h.spec, *tier);
            list.get(i.wrapping_sub(1))
                .with_context(|| format!("talent 1..{}", list.len()))?
                .id
                .clone()
        } else {
            TalentId::new(n).map_err(|_| anyhow::anyhow!("no talent `{n}`"))?
        };
        self.apply(Command::PickTalent { hero: id, talent })?;
        Ok(())
    }

    /// `book H N [ITEM]` (`[PROG-073]`, `[ARCH-050]`): N is the hero's Nth
    /// learned ability (1-based, as `hero H` lists them) or an ability id;
    /// ITEM defaults to the first ability book in the guild bank.
    fn apply_book(&mut self, id: HeroId, n: &str, item: Option<&str>) -> Result<()> {
        let snap = self.game.snapshot();
        let h = snap
            .roster
            .iter()
            .find(|h| h.id == id)
            .with_context(|| format!("no hero [{}] in the roster", id.0))?;
        let ability = if let Ok(i) = n.parse::<usize>() {
            h.abilities
                .get(i.wrapping_sub(1))
                .with_context(|| format!("{} knows abilities 1..{}", h.name, h.abilities.len()))?
                .ability
                .clone()
        } else {
            n.to_owned()
        };
        let ability =
            AbilityId::new(&ability).map_err(|_| anyhow::anyhow!("no ability `{ability}`"))?;
        let item = match item {
            Some(item) => item_arg(item)?,
            None => snap
                .inventory
                .items
                .iter()
                .filter(|i| i.holder.is_none())
                .find(|i| {
                    self.db
                        .table::<kind::Item>()
                        .key_str(&i.item)
                        .is_some_and(|k| self.db.get(k).ability_book.is_some())
                })
                .map(|i| i.id)
                .context("the guild bank has no ability book")?,
        };
        self.apply(Command::ApplyBook {
            hero: id,
            ability,
            item,
        })?;
        Ok(())
    }

    fn hero_spec(&self, id: HeroId, text: &str) -> Result<SpecId> {
        let snap = self.game.snapshot();
        let h = snap
            .roster
            .iter()
            .find(|h| h.id == id)
            .with_context(|| format!("no hero [{}] in the roster", id.0))?;
        self.find_spec(&h.class, text)
    }

    fn find_spec(&self, class: &str, text: &str) -> Result<SpecId> {
        let class = self
            .db
            .table::<kind::Class>()
            .iter()
            .map(|(_, c)| c)
            .find(|c| c.id.as_str() == class)
            .with_context(|| format!("no class `{class}`"))?;
        class
            .specs
            .iter()
            .find(|s| matches_text(s.id.as_str(), &s.name, text))
            .map(|s| s.id.clone())
            .with_context(|| format!("{} has no spec `{text}`", class.name))
    }

    fn create(&mut self, name: &str, race: &str, class: &str, spec: &str) -> Result<()> {
        let race = self
            .db
            .table::<kind::Race>()
            .iter()
            .map(|(_, r)| r)
            .find(|r| matches_text(r.id.as_str(), &r.name, race))
            .with_context(|| format!("no race `{race}` (see `races`)"))?
            .id
            .clone();
        let class: ClassId = self
            .db
            .table::<kind::Class>()
            .iter()
            .map(|(_, c)| c)
            .find(|c| matches_text(c.id.as_str(), &c.name, class))
            .with_context(|| format!("no class `{class}` (see `classes`)"))?
            .id
            .clone();
        let spec = self.find_spec(class.as_str(), spec)?;
        let race: RaceId = race;
        self.apply(Command::CreateHero {
            name: name.to_owned(),
            race,
            class,
            spec,
            appearance: Appearance::default(),
        })?;
        Ok(())
    }

    /// `start [DUNGEON] [H...] [mod=MODIFIER]`.
    fn start(&mut self, args: &[&str]) -> Result<()> {
        let mut dungeon = None;
        let mut heroes = Vec::new();
        let mut modifiers = Vec::new();
        for arg in args {
            if let Some(m) = arg.strip_prefix("mod=") {
                let id = self
                    .db
                    .table::<kind::Modifier>()
                    .iter()
                    .map(|(_, d)| d)
                    .find(|d| matches_text(d.id.as_str(), &d.name, m))
                    .with_context(|| format!("no modifier `{m}` (see `dungeons`)"))?
                    .id
                    .clone();
                modifiers.push(id);
            } else if let Ok(h) = arg.parse::<u64>()
                && dungeon.is_some()
            {
                heroes.push(HeroId(h));
            } else if dungeon.is_none() {
                dungeon = Some(self.find_dungeon(arg)?);
            } else {
                bail!("start [DUNGEON] [H...] [mod=MODIFIER]");
            }
        }
        let dungeon = match dungeon {
            Some(d) => d,
            None => self
                .dungeon_list()
                .first()
                .context("the content has no dungeon")?
                .id
                .clone(),
        };
        if heroes.is_empty() {
            heroes = self
                .game
                .snapshot()
                .roster
                .iter()
                .take(5)
                .map(|h| h.id)
                .collect();
        }
        let modifiers: Vec<ModifierId> = modifiers;
        self.apply(Command::StartRun {
            dungeon,
            guild_members: heroes,
            modifiers,
        })?;
        Ok(())
    }

    /// The dungeons in ladder order (tier, then content order): what
    /// `dungeons` numbers and `start` defaults to (the first, the root of
    /// the unlock chain).
    fn dungeon_list(&self) -> Vec<&idle_content::run::DungeonDef> {
        let mut list: Vec<_> = self
            .db
            .table::<kind::Dungeon>()
            .iter()
            .map(|(_, d)| d)
            .collect();
        list.sort_by_key(|d| d.tier);
        list
    }

    fn find_dungeon(&self, text: &str) -> Result<DungeonId> {
        let list = self.dungeon_list();
        if let Ok(n) = text.parse::<usize>() {
            return list
                .get(n.wrapping_sub(1))
                .map(|d| d.id.clone())
                .with_context(|| format!("dungeon 1..{}", list.len()));
        }
        list.into_iter()
            .find(|d| matches_text(d.id.as_str(), &d.name, text) || abbreviates(text, &d.name))
            .map(|d| d.id.clone())
            .with_context(|| format!("no dungeon `{text}` (see `dungeons`)"))
    }

    // --- event text -----------------------------------------------------

    /// A content id's display name (`ability:…` → its `name`), or the id.
    fn name(&self, id: &str) -> String {
        fn def<'a, K: DefOf>(db: &'a ContentDb, id: &str) -> Option<&'a K::Def> {
            db.table::<K>().key_str(id).map(|k| db.get(k))
        }
        let db = &*self.db;
        let found = match id.split(':').next().unwrap_or("") {
            "ability" => def::<kind::Ability>(db, id).map(|d| d.name.clone()),
            "aura" => def::<kind::Aura>(db, id).map(|d| d.name.clone()),
            "boon" => def::<kind::Boon>(db, id).map(|d| d.name.clone()),
            "class" => def::<kind::Class>(db, id).map(|d| d.name.clone()),
            "creature" => def::<kind::Creature>(db, id).map(|d| d.name.clone()),
            "dungeon" => def::<kind::Dungeon>(db, id).map(|d| d.name.clone()),
            "event" => def::<kind::Event>(db, id).map(|d| d.name.clone()),
            "item" => def::<kind::Item>(db, id).map(|d| d.name.clone()),
            "mission" => def::<kind::Mission>(db, id).map(|d| d.name.clone()),
            "modifier" => def::<kind::Modifier>(db, id).map(|d| d.name.clone()),
            "pack" => def::<kind::Pack>(db, id).and_then(|d| d.name.clone()),
            "race" => def::<kind::Race>(db, id).map(|d| d.name.clone()),
            "spec" => def::<kind::Spec>(db, id).map(|d| d.name.clone()),
            "talent" => def::<kind::Talent>(db, id).map(|d| d.name.clone()),
            "trait" => def::<kind::Trait>(db, id).map(|d| d.name.clone()),
            _ => None,
        };
        found.unwrap_or_else(|| id.rsplit(['.', ':']).next().unwrap_or(id).to_owned())
    }

    fn unit(&self, unit: UnitId) -> String {
        self.units
            .get(unit.0 as usize)
            .cloned()
            .unwrap_or_else(|| format!("unit {}", unit.0))
    }

    fn slot_name(&self, slot: u8, hero: Option<HeroId>) -> String {
        self.party
            .get(usize::from(slot))
            .cloned()
            .or_else(|| hero.map(|h| format!("[{}]", h.0)))
            .unwrap_or_else(|| format!("slot {slot}"))
    }

    /// A roster hero's name, else `[id]`.
    fn hero_label(&self, hero: HeroId) -> String {
        self.game
            .snapshot()
            .roster
            .iter()
            .find(|h| h.id == hero)
            .map_or_else(|| format!("[{}]", hero.0), |h| h.name.clone())
    }

    /// An item's text, from a hero's bags, the bank or a roster hero's
    /// equipment.
    fn item_name(&self, id: ItemInstanceId) -> String {
        let snap = self.game.snapshot();
        let worn = snap
            .roster
            .iter()
            .flat_map(|h| h.equipment.iter().map(|e| &e.item));
        snap.inventory
            .items
            .iter()
            .chain(worn)
            .find(|i| i.id == id)
            .map_or_else(|| format!("item [{}]", id.0), item_text)
    }

    /// Prints one event at the current log level.
    fn show(&mut self, event: &Event) -> Result<()> {
        let full = self.log == Log::Full;
        let fights = self.log != Log::Quiet;
        let text = match &event.kind {
            EventKind::HeroCreated { name, guild, hero } => {
                Some(format!("{name} [{}] founds {guild}", hero.0))
            }
            EventKind::TraitGained { hero, r#trait } => Some(format!(
                "[{}] gains the trait {}",
                hero.0,
                self.name(r#trait)
            )),
            // With auto-pick on the policy answers before any prompt, so
            // the request is shown from its event; with it off the prompt
            // lists the choice and its options.
            EventKind::ChoiceRequested { choice } if self.game.snapshot().settings.auto_pick => {
                Some(format!("asked: {}", self.choice_heading(choice)))
            }
            EventKind::ChoiceResolved { option, by, .. } => match by {
                ResolvedBy::Policy => Some(format!("  (auto-pick chose option {})", option + 1)),
                ResolvedBy::Player => None,
            },
            // No answer comes for a request already shown (ADR-0025 (1c)).
            EventKind::ChoiceWithdrawn { .. } => Some(
                "(the pending question is set aside; the hub asks again once you are back)"
                    .to_owned(),
            ),
            EventKind::RunStarted {
                dungeon,
                party,
                modifiers,
                ..
            } => {
                self.party = party.iter().map(|m| m.name.clone()).collect();
                let members: Vec<String> = party
                    .iter()
                    .map(|m| {
                        format!(
                            "{}{} ({} {} {}{})",
                            m.name,
                            m.hero.map_or(String::new(), |h| format!(" [{}]", h.0)),
                            m.level,
                            self.name(&m.race),
                            self.name(&m.spec),
                            if m.rarity == Rarity::Common {
                                String::new()
                            } else {
                                format!(", {:?}", m.rarity)
                            }
                        )
                    })
                    .collect();
                let mods: Vec<String> = modifiers.iter().map(|m| self.name(m)).collect();
                Some(format!(
                    "== {} begins{}\n   party: {}",
                    self.name(dungeon),
                    if mods.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", mods.join(", "))
                    },
                    members.join("; ")
                ))
            }
            EventKind::SegmentEntered { zone, .. } if fights => Some(format!("-- walking: {zone}")),
            EventKind::NodeReached { node, .. } => Some(match node {
                Node::Boss(_) => "-- a boss bars the way".to_owned(),
                Node::Event(_) => "-- something stirs ahead".to_owned(),
                Node::Shrine(_) => "-- a shrine".to_owned(),
                Node::Chest(_) => "-- a chest".to_owned(),
                Node::Exit => "-- the exit".to_owned(),
            }),
            EventKind::CombatStarted {
                pack,
                units,
                prepare,
            } => {
                self.preparing = *prepare;
                self.units = units
                    .iter()
                    .map(|u| match u.team {
                        Team::Party => self
                            .party
                            .get(usize::from(u.index))
                            .cloned()
                            .unwrap_or_else(|| self.name(&u.source)),
                        _ => self.name(&u.source),
                    })
                    .collect();
                let foes: Vec<String> = units
                    .iter()
                    .filter(|u| u.team != Team::Party)
                    .map(|u| {
                        format!(
                            "{} (lvl {}, {} hp)",
                            self.name(&u.source),
                            u.level,
                            u.hp_max
                        )
                    })
                    .collect();
                // Spec 06 §3.11: the party alone, buffing up.
                fights.then(|| {
                    if *prepare {
                        "-- the party prepares".to_owned()
                    } else {
                        format!("fight: {} — {}", self.name(pack), foes.join(", "))
                    }
                })
            }
            EventKind::AbilityUsed {
                unit,
                ability,
                targets,
            } if full => {
                let on: Vec<String> = targets.iter().map(|t| self.unit(*t)).collect();
                Some(format!(
                    "  {} uses {}{}",
                    self.unit(*unit),
                    self.name(ability),
                    if on.is_empty() {
                        String::new()
                    } else {
                        format!(" on {}", on.join(", "))
                    }
                ))
            }
            EventKind::CastStarted { unit, ability, .. } if full => Some(format!(
                "  {} begins casting {}",
                self.unit(*unit),
                self.name(ability)
            )),
            EventKind::CastInterrupted { unit } if full => {
                Some(format!("  {}'s cast is interrupted", self.unit(*unit)))
            }
            EventKind::Damage {
                source,
                target,
                amount,
                crit,
                absorbed,
                hp,
                ..
            } if full => Some(format!(
                "    {} hits {} for {amount}{}{} ({hp} hp left)",
                self.unit(*source),
                self.unit(*target),
                if *crit { " (crit)" } else { "" },
                if *absorbed > 0 {
                    format!(", {absorbed} absorbed")
                } else {
                    String::new()
                }
            )),
            EventKind::Heal {
                source,
                target,
                amount,
                crit,
                hp,
                ..
            } if full => Some(format!(
                "    {} heals {} for {amount}{} ({hp} hp)",
                self.unit(*source),
                self.unit(*target),
                if *crit { " (crit)" } else { "" }
            )),
            EventKind::AuraApplied { target, aura, .. } if full => Some(format!(
                "    {} gains {}",
                self.unit(*target),
                self.name(aura)
            )),
            EventKind::UnitDied { unit, .. } if fights => {
                Some(format!("  {} dies", self.unit(*unit)))
            }
            EventKind::UnitFled { unit } if fights => Some(format!("  {} flees", self.unit(*unit))),
            EventKind::UnitResurrected { unit, hp } if fights => Some(format!(
                "  {} is back on their feet ({hp} hp)",
                self.unit(*unit)
            )),
            EventKind::CombatEnded { victory, .. } => {
                // The preparation is no fight: no `pause on` stop after it.
                let preparing = std::mem::take(&mut self.preparing);
                if *victory && self.pause_fights && !preparing {
                    self.hold = true;
                }
                (fights || !*victory).then(|| {
                    if preparing {
                        "-- the party is ready".to_owned()
                    } else if *victory {
                        "fight won".to_owned()
                    } else {
                        "the party falls".to_owned()
                    }
                })
            }
            EventKind::XpGained {
                slot,
                hero: Some(hero),
                amount,
                level_up,
            } => match level_up {
                Some(level) => Some(format!(
                    "{} reaches level {level}!",
                    self.slot_name(*slot, Some(*hero))
                )),
                None if full => Some(format!(
                    "  {} gains {amount} xp",
                    self.slot_name(*slot, Some(*hero))
                )),
                None => None,
            },
            EventKind::TalentTierUnlocked {
                slot,
                hero: Some(hero),
                tier,
            } => Some(format!(
                "{} can pick a tier {tier} talent",
                self.slot_name(*slot, Some(*hero))
            )),
            EventKind::AbilityUpgraded {
                hero,
                ability,
                quality,
            } => Some(format!(
                "[{}]'s {} is now {quality:?}",
                hero.0,
                self.name(ability)
            )),
            EventKind::ItemRanked {
                hero,
                merged,
                rank_before,
                rank,
                consumed,
                ..
            } => Some(format!(
                "[{}] merges {} stack{} into its item: {merged} merged, rank {rank_before} -> {rank}",
                hero.0,
                consumed.len(),
                if consumed.len() == 1 { "" } else { "s" }
            )),
            EventKind::TalentPicked { hero, talent, tier } => Some(format!(
                "[{}] learns {} (tier {tier})",
                hero.0,
                self.name(talent)
            )),
            EventKind::LootRollsHeld { items } if full => Some(format!(
                "  held for loot rolls: {} item{}",
                items.len(),
                if items.len() == 1 { "" } else { "s" }
            )),
            EventKind::LootRolled {
                item,
                rolls,
                winner,
                assigned,
                ..
            } => {
                let won = rolls
                    .iter()
                    .find(|r| Some(r.slot) == *winner)
                    .map(|r| (self.slot_name(r.slot, r.hero), r.hero.is_some()));
                let rolls: Vec<(String, LootRollChoice, Option<u8>)> = rolls
                    .iter()
                    .map(|r| (self.slot_name(r.slot, r.hero), r.choice, r.roll))
                    .collect();
                let to = assigned.map(|h| self.hero_label(h));
                Some(rolled_line(&self.name(item), &rolls, won, to.as_deref()))
            }
            // [PROG-059] the quiet roll at run end: "ITEM goes to NAME (rolls ...)".
            EventKind::LootAssigned {
                item, hero, rolls, ..
            } => {
                let rolls: Vec<(String, LootRollChoice, Option<u8>)> = rolls
                    .iter()
                    .map(|r| (self.slot_name(r.slot, r.hero), r.choice, r.roll))
                    .collect();
                Some(assigned_line(
                    &self.name(item),
                    &self.hero_label(*hero),
                    &rolls,
                ))
            }
            EventKind::LootDropped {
                item, count, from, ..
            } => Some(format!(
                "loot: {}{}{}",
                self.name(item),
                if *count > 1 {
                    format!(" x{count}")
                } else {
                    String::new()
                },
                match from {
                    LootSource::Kill { creature, .. } | LootSource::SequenceKill { creature } => {
                        format!(" from {}", self.name(creature))
                    }
                    LootSource::Chest { .. } => " from a chest".to_owned(),
                    LootSource::Event { .. } => String::new(),
                }
            )),
            EventKind::GoldGained { amount } if full => Some(format!("  +{}", money(*amount))),
            EventKind::GoldSpent { amount } => Some(format!("spent {}", money(*amount))),
            EventKind::ConsumableUsed { item, count, .. } => Some(format!(
                "used: {}{}",
                self.name(item),
                if *count > 1 {
                    format!(" x{count}")
                } else {
                    String::new()
                },
            )),
            EventKind::ItemBought { item, price, .. } => {
                Some(format!("bought {} for {}", self.name(item), money(*price)))
            }
            EventKind::BoonTaken { boon, stacks } => Some(format!(
                "boon: {}{}",
                self.name(boon),
                if *stacks > 1 {
                    format!(" (x{stacks})")
                } else {
                    String::new()
                }
            )),
            EventKind::EventTriggered { event } => Some(format!("event: {}", self.name(event))),
            EventKind::PartyHpChanged {
                slot,
                delta,
                hp,
                hp_max,
                ..
            } => Some(format!(
                "  {} {} {} hp ({hp}/{hp_max})",
                self.slot_name(*slot, None),
                if *delta < 0 { "loses" } else { "gains" },
                delta.unsigned_abs()
            )),
            EventKind::DungeonCleared { dungeon } => {
                Some(format!("** {} cleared! **", self.name(dungeon)))
            }
            EventKind::ModifierUnlocked { modifier } => {
                Some(format!("   modifier unlocked: {}", self.name(modifier)))
            }
            EventKind::DungeonUnlocked { dungeon } => {
                Some(format!("   dungeon unlocked: {}", self.name(dungeon)))
            }
            EventKind::RunFinished { outcome, summary } => {
                let how = match outcome {
                    RunOutcome::Cleared => "cleared".to_owned(),
                    RunOutcome::Wiped { at } => format!("wiped at {}", self.wipe_site(at)),
                    RunOutcome::Abandoned => "abandoned".to_owned(),
                };
                let mut text = format!(
                    "== run over: {} {how} in {}\n   {} fight(s), {} kill(s), {} item(s), {}, {} guild xp",
                    self.name(summary.dungeon.as_str()),
                    clock(summary.duration_ticks),
                    summary.fights,
                    summary.kills,
                    summary.loot_count,
                    money(summary.gold_copper),
                    summary.guild_xp
                );
                for m in &summary.party {
                    text += &format!(
                        "\n   {:<14} lvl {:>2}  dmg {:>6}  heal {:>6}  taken {:>6}  deaths {}",
                        self.slot_name(m.slot, m.hero),
                        m.level,
                        m.totals.damage,
                        m.totals.healing,
                        m.totals.taken,
                        m.totals.deaths
                    );
                }
                Some(text)
            }
            EventKind::GuildXpGained { amount, xp } => {
                Some(format!("guild gains {amount} xp ({xp})"))
            }
            EventKind::GuildLevelUp { level, roster_cap } => Some(format!(
                "guild reaches level {level}! roster cap {roster_cap}"
            )),
            EventKind::InviteOffered { .. } => {
                Some("the run went well: you may invite one of the party".to_owned())
            }
            EventKind::HeroRecruited { hero, name, .. } => {
                Some(format!("{name} [{}] joins the guild", hero.0))
            }
            EventKind::CandidateQueued { hero, .. } => {
                Some(format!("recruit [{}] queued for your return", hero.0))
            }
            EventKind::CandidateDropped { hero, name, reason } => Some(format!(
                "recruit {name} [{}] left the queue ({reason:?})",
                hero.0
            )),
            EventKind::HeroDismissed { hero, .. } => Some(format!("[{}] leaves the guild", hero.0)),
            EventKind::GuildRenamed { name } => Some(format!("the guild is now {name}")),
            EventKind::SettingChanged { setting } => Some(match setting {
                SettingChange::SkipCombat { enabled } => {
                    format!("skip combat {}", on_off_text(*enabled))
                }
                SettingChange::OfflineCapHours { hours } => format!("offline cap {hours} h"),
                SettingChange::AutoEquip { enabled } => {
                    format!("auto-equip {}", on_off_text(*enabled))
                }
            }),
            EventKind::ItemEquipped {
                hero, slot, item, ..
            } => Some(format!(
                "[{}] equips {} [{}] ({})",
                hero.0,
                self.item_name(*item),
                item.0,
                slot_name(*slot)
            )),
            EventKind::ItemUnequipped { hero, slot, item } => Some(format!(
                "[{}] takes off {} [{}] ({})",
                hero.0,
                self.item_name(*item),
                item.0,
                slot_name(*slot)
            )),
            EventKind::ItemSold { copper, .. } => Some(format!("sold for {}", money(*copper))),
            EventKind::ItemDestroyed { item } => Some(format!("item [{}] destroyed", item.0)),
            EventKind::OfflineSimulated { report } => Some(self.offline_text(report)),
            EventKind::MissionBoardRefreshed { offers, .. } => Some(format!(
                "the mission board has {} new offers (`missions`)",
                offers.len()
            )),
            EventKind::MissionStarted {
                mission,
                def,
                heroes,
                ends,
            } => {
                let who: Vec<String> = heroes.iter().map(|h| format!("[{}]", h.0)).collect();
                Some(format!(
                    "{} set out on {} (m{}), back in {}",
                    who.join(" "),
                    self.name(def),
                    mission.0,
                    clock(ends.since(event.tick))
                ))
            }
            EventKind::MissionFinished {
                mission,
                def,
                outcome,
                xp,
                gold_copper,
                items,
                recruit,
                ..
            } => {
                let how = match outcome {
                    MissionOutcome::Failed => "failed",
                    MissionOutcome::Success => "succeeded",
                    MissionOutcome::Critical => "was a critical success",
                };
                let mut parts: Vec<String> = xp
                    .iter()
                    .map(|x| match x.levels.last() {
                        Some(l) => format!("[{}] +{} xp, level {l}!", x.hero.0, x.amount),
                        None => format!("[{}] +{} xp", x.hero.0, x.amount),
                    })
                    .collect();
                if *gold_copper > 0 {
                    parts.push(money(*gold_copper));
                }
                parts.extend(
                    items
                        .iter()
                        .map(|i| format!("{} [{}]", self.item_name(*i), i.0)),
                );
                if let Some(h) = recruit {
                    parts.push(format!("recruit [{}] queued", h.0));
                }
                Some(format!(
                    "mission m{} {} {how}: {}",
                    mission.0,
                    self.name(def),
                    list_or_none(&parts)
                ))
            }
            EventKind::MissionRecalled { mission, heroes } => {
                let who: Vec<String> = heroes.iter().map(|h| format!("[{}]", h.0)).collect();
                Some(format!(
                    "mission m{} recalled: {} are back",
                    mission.0,
                    who.join(" ")
                ))
            }
            _ => None,
        };
        if let Some(text) = text {
            writeln!(self.out, "{text}")?;
        }
        Ok(())
    }

    fn wipe_site(&self, at: &WipeSite) -> String {
        match at {
            WipeSite::Boss { pack } => self.name(pack.as_str()),
            WipeSite::Random { pack } => self.name(pack.as_str()),
            WipeSite::Event { event } => self.name(event.as_str()),
        }
    }

    fn offline_text(&self, r: &OfflineReport) -> String {
        let mut text = format!(
            "== while you were away ({}{}): {} run(s), {} clear(s), {} wipe(s), {}",
            clock(r.simulated_ticks),
            if r.truncated { ", capped" } else { "" },
            r.runs,
            r.clears,
            r.wipes.len(),
            money(r.gold_copper)
        );
        let snap = self.game.snapshot();
        for p in &r.heroes {
            let name = snap
                .roster
                .iter()
                .find(|h| h.id == p.hero)
                .map_or_else(|| format!("[{}]", p.hero.0), |h| h.name.clone());
            text += &format!(
                "\n   {name}: +{} xp{}",
                p.xp,
                if p.level_ups > 0 {
                    format!(", +{} level(s)", p.level_ups)
                } else {
                    String::new()
                }
            );
        }
        if !r.loot.is_empty() {
            // Items still held, per hero in roster order ([PROG-058]), then
            // any left in the legacy bank, grouped by name; the rest were
            // sold or equipped on the way.
            let mut held: Vec<(String, std::collections::BTreeMap<String, usize>)> = Vec::new();
            for id in &r.loot {
                let Some(item) = snap.inventory.items.iter().find(|i| i.id == *id) else {
                    continue;
                };
                let who = item.holder.map_or_else(
                    || "bank".to_owned(),
                    |h| {
                        snap.roster
                            .iter()
                            .find(|x| x.id == h)
                            .map_or_else(|| format!("[{}]", h.0), |x| x.name.clone())
                    },
                );
                let name = item.name.clone().unwrap_or_else(|| item.item.clone());
                let at = match held.iter().position(|(w, _)| *w == who) {
                    Some(at) => at,
                    None => {
                        held.push((who, Default::default()));
                        held.len() - 1
                    }
                };
                *held[at].1.entry(name).or_default() += 1;
            }
            let kept: Vec<String> = held
                .iter()
                .map(|(who, counts)| {
                    let items: Vec<String> = counts
                        .iter()
                        .map(|(name, n)| {
                            if *n > 1 {
                                format!("{name} x{n}")
                            } else {
                                name.clone()
                            }
                        })
                        .collect();
                    format!("{who}: {}", items.join(", "))
                })
                .collect();
            text += &format!(
                "\n   loot: {} item(s); held now: {}",
                r.loot.len(),
                if kept.is_empty() {
                    "none".to_owned()
                } else {
                    kept.join("; ")
                }
            );
        }
        // The report lists every candidate queued; overflow may have dropped
        // the oldest since ([GUILD-024]), so what waits is read from the queue.
        let queued = r.candidates_queued.len();
        let waiting = snap.guild.as_ref().map_or(0, |g| g.pending_invites.len());
        let max = usize::from(self.db.tuning().guild.pending_invites_max);
        if queued > 0 && waiting >= max {
            text += &format!(
                "\n   {waiting} recruit(s) waiting ({queued} queued; the queue keeps the latest {waiting})"
            );
        } else if queued > 0 {
            text += &format!("\n   {waiting} recruit(s) waiting ({queued} queued)");
        } else if waiting > 0 {
            text += &format!("\n   {waiting} recruit(s) waiting");
        }
        text
    }
}

fn choice_title(choice: &Choice) -> &'static str {
    use idle_content::common::ChoiceKind as K;
    match choice.kind {
        K::BoonPick => "pick a boon",
        K::EventDecision => "what do you do?",
        K::Vendor => "a vendor",
        K::StarterTrait => "pick your hero's starting trait",
        K::Invite => "invite one of the party to the guild",
        K::OfflineRecruit => "a recruit waits from your time away",
        K::TalentPick => "pick a talent",
        K::LootRoll => "boss loot: need, greed or pass?",
    }
}

/// A mission id as `m3`, `[3]`, `#3` or `3`.
fn mission_arg(text: &str) -> Result<MissionId> {
    text.trim_start_matches(['[', '#', 'm', 'M'])
        .trim_end_matches(']')
        .parse()
        .map(MissionId)
        .with_context(|| format!("expected a mission id, got `{text}`"))
}

fn hero_arg(text: &str) -> Result<HeroId> {
    text.trim_start_matches(['[', '#'])
        .trim_end_matches(']')
        .parse()
        .map(HeroId)
        .with_context(|| format!("expected a hero id, got `{text}`"))
}

fn item_arg(text: &str) -> Result<ItemInstanceId> {
    text.trim_start_matches(['[', '#'])
        .trim_end_matches(']')
        .parse()
        .map(ItemInstanceId)
        .with_context(|| format!("expected an item id, got `{text}`"))
}

fn on_off(text: &str) -> Result<bool> {
    match text {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => bail!("expected on|off"),
    }
}

/// `text` names an entry: its full id, the id without the kind prefix, or
/// its display name, ignoring case and `_`/space.
fn matches_text(id: &str, name: &str, text: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().replace(['_', ' ', '-'], "");
    let t = norm(text);
    let short = id.split_once(':').map_or(id, |(_, rest)| rest);
    let leaf = short.rsplit('.').next().unwrap_or(short);
    norm(id) == t || norm(short) == t || norm(leaf) == t || norm(name) == t
}

/// `text` is an abbreviation of `name`: its letters appear in order and it
/// starts with the name's first letter (`rfc` for Ragefire Chasm).
fn abbreviates(text: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    let mut rest = name.chars().filter(|c| c.is_alphanumeric());
    let text = text.to_lowercase();
    let mut wanted = text.chars();
    match (wanted.next(), rest.next()) {
        (Some(a), Some(b)) if a == b => {}
        _ => return false,
    }
    wanted.all(|w| rest.any(|c| c == w))
}

fn list_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "none".to_owned()
    } else {
        items.join(", ")
    }
}

fn slot_name(slot: Slot) -> String {
    serde_json::to_value(slot)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{slot:?}"))
}

fn on_off_text(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// A struct of numbers as `name value` pairs, leaving out the zeros.
fn nonzero_fields<T: serde::Serialize>(value: &T) -> String {
    let value = serde_json::to_value(value).unwrap_or_default();
    let fields: Vec<String> = value
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| v.as_i64() != Some(0))
        .map(|(k, v)| format!("{k} {v}"))
        .collect();
    list_or_none(&fields)
}

/// One unworn item's line: `[id] text`, the count over 1, and the sell price.
fn held_line(item: &ItemView) -> String {
    let mut line = format!("[{}] {}", item.id.0, item_text(item));
    if item.count > 1 {
        line += &format!(" x{}", item.count);
    }
    line + &format!(", sells for {}", money(u64::from(item.sell_price_copper)))
}

fn item_text(item: &ItemView) -> String {
    let name = item.name.clone().unwrap_or_else(|| item.item.clone());
    let mut text = match item.quality {
        Some(q) => format!("{name} ({q:?}, ilvl {})", item.item_level),
        None => name,
    };
    if item.required_level > 1 {
        text += &format!(", req {}", item.required_level);
    }
    if item.quarantined {
        text += " (content missing)";
    }
    text
}

/// A pending `LootRoll` batch (spec 08 §3.7): the item up now, who may roll on it (guild heroes
/// with an upgrade marker), and how many items follow. Need is option 1, Greed 2, Pass 3.
fn loot_roll_lines(held: &[LootRollView]) -> Vec<String> {
    let Some(first) = held.first() else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    let mut item = item_text(&first.item);
    if let Some(kind) = first.item.slot_kind {
        item += &format!(", {kind:?}");
    }
    lines.push(format!("item: {item}"));
    let rollers: Vec<String> = first
        .rollers
        .iter()
        .map(|r| {
            let mut who = r.name.clone();
            if r.is_guild {
                who += " (guild";
                if let Some(up) = r.upgrade {
                    who += &format!(", upgrade +{up}");
                }
                who += ")";
            }
            who
        })
        .collect();
    lines.push(format!("may roll: {}", list_or_none(&rollers)));
    // Issue #11: what each guild roller wears in the slots the item would fill or empty.
    for r in first.rollers.iter().filter(|r| !r.worn.is_empty()) {
        let worn: Vec<String> = r
            .worn
            .iter()
            .map(|w| {
                let item = w
                    .item
                    .as_ref()
                    .map_or_else(|| "nothing".to_owned(), item_text);
                format!("{:?} {item}", w.slot)
            })
            .collect();
        lines.push(format!("{} wears: {}", r.name, worn.join(", ")));
    }
    if !first.guild_can_roll {
        lines.push("none of your heroes can use it: pass".to_owned());
    }
    if held.len() > 1 {
        lines.push(format!(
            "{} more item(s) to roll on after this",
            held.len() - 1
        ));
    }
    lines
}

/// Each Need or Greed and its roll ("-" for a Greed beaten by a Need).
fn roll_parts(rolls: &[(String, LootRollChoice, Option<u8>)]) -> Vec<String> {
    rolls
        .iter()
        .map(|(n, c, r)| {
            let verb = match c {
                LootRollChoice::Need => "needs",
                LootRollChoice::Greed => "greeds",
                LootRollChoice::Pass => "passes",
            };
            let roll = r.map_or_else(|| "-".to_owned(), |r| r.to_string());
            format!("{n} {verb} {roll}")
        })
        .collect()
}

/// A `LootRolled`: each Need or Greed and its roll, then who wins (a guild hero, or a random
/// who takes it away), or, when no one rolled, the hero the quiet roll gave it to
/// ([PROG-059]); with no guild hero (a harness) it goes to the guild bank.
fn rolled_line(
    item: &str,
    rolls: &[(String, LootRollChoice, Option<u8>)],
    winner: Option<(String, bool)>,
    assigned: Option<&str>,
) -> String {
    let mut parts = roll_parts(rolls);
    parts.push(match (winner, assigned) {
        (Some((name, true)), _) => format!("{name} wins {item}"),
        (Some((name, false)), _) => format!("{name} wins {item} and takes it away"),
        (None, Some(name)) => format!("{item} goes to {name}"),
        (None, None) => format!("{item} goes to the guild bank"),
    });
    format!("loot roll: {}", parts.join(", "))
}

/// A `LootAssigned` ([PROG-059]): "ITEM goes to NAME (rolls: ...)".
fn assigned_line(item: &str, hero: &str, rolls: &[(String, LootRollChoice, Option<u8>)]) -> String {
    format!(
        "loot: {item} goes to {hero} (rolls: {})",
        roll_parts(rolls).join(", ")
    )
}

/// Copper as `1g 2s 3c`.
fn money(copper: u64) -> String {
    let (g, s, c) = (copper / 10_000, copper / 100 % 100, copper % 100);
    match (g, s) {
        (0, 0) => format!("{c}c"),
        (0, _) => format!("{s}s {c}c"),
        _ => format!("{g}g {s}s {c}c"),
    }
}

/// Ticks as `m:ss` of game time.
fn clock(ticks: u64) -> String {
    let secs = ticks / TICKS_PER_SEC;
    if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, secs / 60 % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-050] [PROG-054] A pending `LootRoll` prints the item up now, who may roll (guild heroes
    // flagged, with an upgrade marker), and what follows; a `LootRolled` each roll and the outcome.
    #[test]
    fn loot_roll_lines_and_rolled_line() {
        use idle_content::progression::{ArmorType, Quality, Slot, SlotKind};
        use idle_sim::snapshot::{RollerView, WornView};
        let item = ItemView {
            id: ItemInstanceId(7),
            item: "item:chanting_blade".into(),
            name: Some("Chanting Blade".into()),
            icon: None,
            quality: Some(Quality::Uncommon),
            slot_kind: Some(SlotKind::OneHand),
            armor_type: Some(ArmorType::None),
            weapon_type: None,
            raw: None,
            required_level: 13,
            item_level: 18,
            count: 1,
            sell_price_copper: 0,
            bound_to: None,
            holder: None,
            quarantined: false,
            upgrades: Vec::new(),
            contributions: Vec::new(),
            auras: Vec::new(),
            ability_book: None,
            merged: 0,
            rank: 0,
            rank_progress: (0, 0),
            copies_ready: 0,
            copy_of_worn: false,
        };
        let roller = |slot, name: &str, guild: bool, upgrade| RollerView {
            slot,
            hero: guild.then_some(HeroId(1)),
            name: name.into(),
            class: "class:rogue".into(),
            is_guild: guild,
            upgrade,
            worn: Vec::new(),
        };
        // [PRES-113] issue #11: a guild roller's worn slots get their own line.
        let mut grom = roller(0, "Grom", true, Some(42));
        grom.worn = vec![
            WornView {
                slot: Slot::MainHand,
                item: Some(ItemView {
                    name: Some("Worn Axe".into()),
                    quality: Some(Quality::Common),
                    required_level: 1,
                    item_level: 5,
                    ..item.clone()
                }),
            },
            WornView {
                slot: Slot::OffHand,
                item: None,
            },
        ];
        let held = vec![
            LootRollView {
                item: item.clone(),
                rollers: vec![grom, roller(3, "Edric", false, None)],
                guild_can_roll: true,
            },
            LootRollView {
                item,
                rollers: vec![roller(3, "Edric", false, None)],
                guild_can_roll: false,
            },
        ];
        assert_eq!(
            loot_roll_lines(&held),
            [
                "item: Chanting Blade (Uncommon, ilvl 18), req 13, OneHand",
                "may roll: Grom (guild, upgrade +42), Edric",
                "Grom wears: MainHand Worn Axe (Common, ilvl 5), OffHand nothing",
                "1 more item(s) to roll on after this",
            ]
        );
        assert_eq!(
            loot_roll_lines(&held[1..])[1..],
            ["may roll: Edric", "none of your heroes can use it: pass"]
        );
        assert!(loot_roll_lines(&[]).is_empty());
        let rolls = [
            ("Grom".to_owned(), LootRollChoice::Need, Some(74)),
            ("Gar".to_owned(), LootRollChoice::Greed, None),
            ("Edric".to_owned(), LootRollChoice::Need, Some(88)),
        ];
        assert_eq!(
            rolled_line(
                "Chanting Blade",
                &rolls,
                Some(("Edric".into(), false)),
                None
            ),
            "loot roll: Grom needs 74, Gar greeds -, Edric needs 88, Edric wins Chanting Blade and \
             takes it away"
        );
        assert_eq!(
            rolled_line(
                "Chanting Blade",
                &rolls[..1],
                Some(("Grom".into(), true)),
                None
            ),
            "loot roll: Grom needs 74, Grom wins Chanting Blade"
        );
        assert_eq!(
            rolled_line("Chanting Blade", &[], None, None),
            "loot roll: Chanting Blade goes to the guild bank"
        );
        // [PROG-059] everyone passed: the quiet roll names who gets it.
        assert_eq!(
            rolled_line("Chanting Blade", &[], None, Some("Grom")),
            "loot roll: Chanting Blade goes to Grom"
        );
        assert_eq!(
            assigned_line("Chanting Blade", "Grom", &rolls[..2]),
            "loot: Chanting Blade goes to Grom (rolls: Grom needs 74, Gar greeds -)"
        );
    }

    #[test]
    fn money_and_clock_format() {
        assert_eq!(money(5), "5c");
        assert_eq!(money(1_538), "15s 38c");
        assert_eq!(money(11_538), "1g 15s 38c");
        assert_eq!(clock(6330), "10:33");
        assert_eq!(clock(8 * 3600 * 10), "8h 00m");
    }

    #[test]
    fn names_match_ids_and_display_names() {
        assert!(matches_text("race:orc", "Orc", "orc"));
        assert!(matches_text("race:night_elf", "Night Elf", "night elf"));
        assert!(matches_text(
            "spec:warrior.protection",
            "Protection",
            "protection"
        ));
        assert!(matches_text(
            "dungeon:ragefire_chasm",
            "Ragefire Chasm",
            "ragefire_chasm"
        ));
        assert!(!matches_text("race:orc", "Orc", "troll"));
        assert!(abbreviates("rfc", "Ragefire Chasm"));
        assert!(abbreviates("RFC", "Ragefire Chasm"));
        assert!(!abbreviates("dm", "Ragefire Chasm"));
    }
}
