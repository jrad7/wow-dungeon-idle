//! `career`: spec 12 §3.5 (the career report), ADR-0048 D6. Tags: TEST-044,
//! TEST-041, ARCH-050.
//!
//! Plays a fresh guild for `--hours` of game time at 1× per seed and
//! reports how fast it progresses, as aggregates over the seeds. The player
//! is scripted here, not in the sim: it founds the guild with the hero the
//! creation screen offers first, turns auto-pick on (the content policy
//! answers every choice: boons, events, talents, invites), and whenever the
//! hub is idle, after the offline session's rest ([`OfflineConfig`]'s
//! `rest_ticks`), starts the highest-tier dungeon the guild may enter
//! (content order on a tie) with its five highest-level heroes (roster order
//! on a tie). So it repeats a dungeon until the clear unlocks the next one,
//! then repeats the last one. Summaries are acknowledged at once.
//!
//! Seed `i` plays with `run_seed(seed_base, i)` (the `simulate` hash); seeds
//! are independent and sorted by `i` before aggregating, so the report does
//! not depend on `--jobs` (`[TEST-044]`). A time or run count to a goal some
//! seeds never reached is a nearest-rank percentile over every seed with the
//! unreached ones last: a percentile that lands on one is left out of the
//! report (`reached_bp` says how many got there), never guessed.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use idle_content::ContentDb;
use idle_content::common::{Faction, Rarity};
use idle_content::id::{ItemId, RaceId};
use idle_sim::offline::OfflineConfig;
use idle_sim::state::{Appearance, HeroId, RunOutcome, TICKS_PER_SEC};
use idle_sim::{Command, CommandError, EventKind, Game, Phase};
use serde::{Deserialize, Serialize};

use crate::USAGE;
use crate::run::load_content;
use crate::simulate::{ContentInfo, run_seed, utc_now};

/// Ticks in one hour of game time at 1×.
const HOUR_TICKS: u64 = 3600 * TICKS_PER_SEC;

/// The hours the report takes a snapshot at, those within `--hours`, plus
/// `--hours` itself.
const CHECKPOINT_HOURS: [u32; 7] = [1, 2, 4, 8, 12, 16, 24];

/// What one career needs: content, the founding hero, and the sample.
pub(crate) struct CareerSetup {
    pub db: Arc<ContentDb>,
    pub hero: StartingHero,
    pub hours: u32,
    pub seeds: u64,
    pub seed_base: u64,
    pub rest_ticks: u64,
}

/// The created hero: the creation screen's first offer (spec 10 §3.7's form:
/// the first faction with a playable race, its first race, that race's first
/// class with a spec, and that class's first spec).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct StartingHero {
    pub race: String,
    pub class: String,
    pub spec: String,
}

impl StartingHero {
    /// The creation screen's default picks for `db`.
    pub(crate) fn default_for(db: &ContentDb) -> Result<Self> {
        for faction in [Faction::Alliance, Faction::Horde] {
            for (_, race) in db.table::<idle_content::id::kind::Race>().iter() {
                if race.faction != faction {
                    continue;
                }
                let class = race
                    .allowed_classes
                    .iter()
                    .filter_map(|c| db.by_id(c))
                    .find(|c| !c.specs.is_empty());
                if let Some(class) = class {
                    return Ok(Self {
                        race: race.id.as_str().to_owned(),
                        class: class.id.as_str().to_owned(),
                        spec: class.specs[0].id.as_str().to_owned(),
                    });
                }
            }
        }
        bail!("career: content has no race with a class that has a spec")
    }
}

/// One seed's career, as the aggregate needs it.
#[derive(Clone, Debug, Default)]
pub(crate) struct CareerResult {
    pub i: u64,
    /// Per dungeon: the tick of its first clear and the runs started up to
    /// and including that one.
    pub first_clear: BTreeMap<String, (u64, u64)>,
    /// Per dungeon: runs, clears, wipes over the whole career.
    pub per_dungeon: BTreeMap<String, [u64; 3]>,
    /// The tick the created hero reached the level cap.
    pub level_cap_at: Option<u64>,
    /// Per `talent_tiers` level: the tick the created hero reached it.
    pub levels_at: BTreeMap<u8, u64>,
    /// One per checkpoint hour reached, in order.
    pub checkpoints: Vec<(u32, Checkpoint)>,
    /// A choice the policy could not answer stopped the career early.
    pub stalled: bool,
}

/// The guild at one hour mark.
#[derive(Clone, Debug, Default)]
pub(crate) struct Checkpoint {
    pub hero_level: u64,
    /// Sum of roster levels, and roster size.
    pub roster_levels: u64,
    pub roster: u64,
    pub rare_heroes: u64,
    pub guild_level: u64,
    pub gold_copper: u64,
    pub runs: u64,
    pub clears: u64,
    pub wipes: u64,
    /// Items looted so far, by quality name.
    pub items: BTreeMap<String, u64>,
}

/// Running totals while a career plays.
#[derive(Default)]
struct Tally {
    runs: u64,
    clears: u64,
    wipes: u64,
    items: BTreeMap<String, u64>,
}

/// The `StartRun` the scripted player issues now: the highest-tier open
/// dungeon (first in the snapshot's tier-then-content order on a tie) and
/// the five highest-level roster heroes.
fn next_run(game: &Game) -> Option<Command> {
    let snap = game.snapshot();
    let dungeon = snap
        .progress
        .dungeons
        .iter()
        .filter(|d| d.unlocked())
        .fold(
            None,
            |best: Option<&idle_sim::snapshot::DungeonStatusView>, d| match best {
                Some(b) if b.tier >= d.tier => Some(b),
                _ => Some(d),
            },
        )?;
    let mut heroes: Vec<(u8, HeroId)> = snap.roster.iter().map(|h| (h.level, h.id)).collect();
    // Stable: equal levels keep roster order.
    heroes.sort_by_key(|&(level, _)| std::cmp::Reverse(level));
    Some(Command::StartRun {
        dungeon: idle_content::id::DungeonId::new(&dungeon.dungeon).ok()?,
        guild_members: heroes.into_iter().take(5).map(|(_, id)| id).collect(),
        modifiers: Vec::new(),
    })
}

fn quality_name(db: &ContentDb, item: &str) -> String {
    ItemId::new(item)
        .ok()
        .and_then(|id| db.by_id(&id))
        .and_then(|def| serde_json::to_value(def.quality).ok())
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned())
}

fn checkpoint(game: &Game, hero: HeroId, tally: &Tally) -> Checkpoint {
    let snap = game.snapshot();
    let guild = snap.guild.as_ref();
    Checkpoint {
        hero_level: snap
            .roster
            .iter()
            .find(|h| h.id == hero)
            .map_or(0, |h| u64::from(h.level)),
        roster_levels: snap.roster.iter().map(|h| u64::from(h.level)).sum(),
        roster: u64::try_from(snap.roster.len()).unwrap_or(u64::MAX),
        rare_heroes: u64::try_from(
            snap.roster
                .iter()
                .filter(|h| h.rarity >= Rarity::Rare)
                .count(),
        )
        .unwrap_or(u64::MAX),
        guild_level: guild.map_or(0, |g| u64::from(g.level)),
        gold_copper: guild.map_or(0, |g| g.gold_copper),
        runs: tally.runs,
        clears: tally.clears,
        wipes: tally.wipes,
        items: tally.items.clone(),
    }
}

/// The checkpoint hours for a career of `hours`.
fn checkpoint_hours(hours: u32) -> Vec<u32> {
    let mut v: Vec<u32> = CHECKPOINT_HOURS
        .into_iter()
        .filter(|&h| h < hours)
        .collect();
    v.push(hours);
    v
}

/// Seed `i`'s career.
pub(crate) fn one_career(setup: &CareerSetup, i: u64) -> Result<CareerResult> {
    let db = &setup.db;
    let mut game = Game::new(db.clone(), run_seed(setup.seed_base, i));
    let id = |text: &str| anyhow::anyhow!("career: bad id `{text}`");
    game.apply(Command::CreateHero {
        name: "Hero".into(),
        race: RaceId::new(&setup.hero.race).map_err(|_| id(&setup.hero.race))?,
        class: idle_content::id::ClassId::new(&setup.hero.class)
            .map_err(|_| id(&setup.hero.class))?,
        spec: idle_content::id::SpecId::new(&setup.hero.spec).map_err(|_| id(&setup.hero.spec))?,
        appearance: Appearance::default(),
    })
    .map_err(|e| anyhow::anyhow!("career: CreateHero rejected: {e:?}"))?;
    game.apply(Command::SetAutoPick { enabled: true })
        .map_err(|e| anyhow::anyhow!("career: SetAutoPick rejected: {e:?}"))?;
    let hero = game
        .snapshot()
        .roster
        .first()
        .map(|h| h.id)
        .context("career: CreateHero founded no guild")?;
    let cap = db.tuning().progression.level_cap;
    let tiers = db.tuning().progression.talent_tiers.clone();
    let end = u64::from(setup.hours) * HOUR_TICKS;
    let mut marks = checkpoint_hours(setup.hours).into_iter().peekable();
    let mut r = CareerResult {
        i,
        ..CareerResult::default()
    };
    let mut tally = Tally::default();
    let mut rest_left = setup.rest_ticks;
    let mut current: Option<String> = None;
    let mut ticks = 0u64;
    while ticks < end {
        match game.phase() {
            Phase::Finished => {
                game.apply(Command::AcknowledgeSummary)
                    .map_err(|e| anyhow::anyhow!("career: AcknowledgeSummary rejected: {e:?}"))?;
                rest_left = setup.rest_ticks;
            }
            Phase::Hub if rest_left == 0 && game.pending_choice().is_none() => {
                if let Some(start) = next_run(&game) {
                    let dungeon = match &start {
                        Command::StartRun { dungeon, .. } => dungeon.as_str().to_owned(),
                        _ => unreachable!(),
                    };
                    match game.apply(start) {
                        Ok(()) => {
                            tally.runs += 1;
                            r.per_dungeon.entry(dungeon.clone()).or_default()[0] += 1;
                            current = Some(dungeon);
                        }
                        // The hub puts the queued recruit up next tick and the
                        // policy answers it; try again after that.
                        Err(CommandError::CandidatesWaiting) => {}
                        Err(e) => bail!("career: seed {i}: StartRun rejected: {e:?}"),
                    }
                }
            }
            _ => {}
        }
        let before = game.now();
        game.tick();
        if game.now() == before {
            // A choice the policy cannot answer: time stops here.
            r.stalled = true;
            break;
        }
        ticks += 1;
        if game.phase() == Phase::Hub {
            rest_left = rest_left.saturating_sub(1);
        }
        for event in game.drain_events() {
            match event.kind {
                EventKind::LootDropped { item, .. } => {
                    *tally.items.entry(quality_name(db, &item)).or_default() += 1;
                }
                EventKind::XpGained {
                    hero: Some(h),
                    level_up: Some(level),
                    ..
                } if h == hero => {
                    if level >= cap && r.level_cap_at.is_none() {
                        r.level_cap_at = Some(ticks);
                    }
                    for &t in tiers.iter().filter(|&&t| level >= t) {
                        r.levels_at.entry(t).or_insert(ticks);
                    }
                }
                EventKind::RunFinished { outcome, .. } => {
                    let dungeon = current.take().unwrap_or_default();
                    let counts = r.per_dungeon.entry(dungeon.clone()).or_default();
                    match outcome {
                        RunOutcome::Cleared => {
                            counts[1] += 1;
                            tally.clears += 1;
                            let runs = counts[0];
                            r.first_clear.entry(dungeon).or_insert((ticks, runs));
                        }
                        RunOutcome::Wiped { .. } | RunOutcome::Abandoned => {
                            counts[2] += 1;
                            tally.wipes += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        while marks
            .peek()
            .is_some_and(|&h| u64::from(h) * HOUR_TICKS == ticks)
        {
            let h = marks.next().unwrap_or_default();
            r.checkpoints.push((h, checkpoint(&game, hero, &tally)));
        }
    }
    Ok(r)
}

/// Every career, in seed order, over `jobs` threads.
pub(crate) fn run_all(setup: &CareerSetup, jobs: usize) -> Result<Vec<CareerResult>> {
    let jobs = u64::try_from(jobs.max(1))
        .unwrap_or(1)
        .min(setup.seeds.max(1));
    let shards: Vec<Result<Vec<CareerResult>>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..jobs)
            .map(|t| {
                s.spawn(move || {
                    (t..setup.seeds)
                        .step_by(usize::try_from(jobs).unwrap_or(1))
                        .map(|i| one_career(setup, i))
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("a career thread panicked")))
            })
            .collect()
    });
    let mut all = Vec::with_capacity(usize::try_from(setup.seeds).unwrap_or(0));
    for shard in shards {
        all.extend(shard?);
    }
    all.sort_by_key(|r| r.i);
    Ok(all)
}

/// Percentiles of a goal not every seed reached: each is present only when
/// it lands on a seed that got there (module docs).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub(crate) struct Reached {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p50: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90: Option<f64>,
}

/// Percentiles of a value every seed has, with its mean.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub(crate) struct Spread {
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
    pub mean: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct DungeonCareer {
    /// Seeds that cleared it at least once, in bp of all seeds.
    pub reached_bp: u64,
    /// Game hours to the first clear.
    pub first_clear_hours: Reached,
    /// Runs of this dungeon started up to and including its first clear.
    pub first_clear_runs: Reached,
    /// Per seed, over the whole career.
    pub runs_mean: f64,
    pub clears_mean: f64,
    pub wipes_mean: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct LevelCap {
    pub level: u8,
    pub reached_bp: u64,
    /// Game hours until the created hero reached `level`.
    pub hours: Reached,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct AtHours {
    /// The created hero's level.
    pub hero_level: Spread,
    /// Mean level over the roster, averaged over seeds.
    pub roster_level_mean: f64,
    pub roster: Spread,
    /// Rare and Epic heroes on the roster.
    pub rare_heroes: Spread,
    pub guild_level: Spread,
    /// Gold in the guild bank.
    pub gold_copper: Spread,
    /// Per seed, so far.
    pub runs_mean: f64,
    pub clears_mean: f64,
    pub wipes_mean: f64,
    /// Items looted so far per seed, by quality.
    pub items_mean: BTreeMap<String, f64>,
}

/// The career report (spec 12 §3.5): aggregates only (`[TEST-041]`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct CareerReport {
    pub kind: String,
    pub generated: String,
    pub content: ContentInfo,
    pub hours: u32,
    pub seeds: u64,
    pub seed_base: u64,
    pub hero: StartingHero,
    pub rest_ticks: u64,
    /// Every dungeon in content, by id.
    pub dungeons: BTreeMap<String, DungeonCareer>,
    pub level_cap: LevelCap,
    /// Per `talent_tiers` level (spec 12 §3.5, issue #31 D8): read by
    /// `career_levels.<n>`, e.g. `career_levels.25.hours.p50`.
    #[serde(default)]
    pub levels: BTreeMap<u8, LevelCap>,
    /// At each checkpoint hour.
    pub at_hours: BTreeMap<u32, AtHours>,
    /// Careers a choice the policy could not answer stopped early.
    pub stalled: u64,
    pub elapsed_wall_ms: u64,
}

#[allow(
    clippy::cast_precision_loss,
    reason = "report-only numbers (spec 12 §3.5)"
)]
fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

#[allow(
    clippy::cast_precision_loss,
    reason = "report-only numbers (spec 12 §3.5)"
)]
fn mean(sum: u64, n: u64) -> f64 {
    if n == 0 {
        0.0
    } else {
        round3(sum as f64 / n as f64)
    }
}

fn bp(part: u64, total: u64) -> u64 {
    if total == 0 {
        0
    } else {
        u64::try_from(u128::from(part) * 10_000 / u128::from(total)).unwrap_or(u64::MAX)
    }
}

/// Nearest rank of `pct` among `n`, 0-based.
fn rank(pct: usize, n: usize) -> usize {
    (pct * n).div_ceil(100).max(1) - 1
}

/// [`Reached`] of `values` (one per seed; `None` = never reached), each
/// mapped through `f` (ticks to hours, or a run count as is).
fn reached(values: &[Option<u64>], f: impl Fn(u64) -> f64) -> Reached {
    let mut v: Vec<u64> = values.iter().map(|x| x.unwrap_or(u64::MAX)).collect();
    v.sort_unstable();
    let at = |pct| {
        v.get(rank(pct, v.len()))
            .copied()
            .filter(|&x| x != u64::MAX)
            .map(&f)
    };
    Reached {
        p10: at(10),
        p50: at(50),
        p90: at(90),
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "report-only numbers (spec 12 §3.5)"
)]
fn spread(mut v: Vec<u64>) -> Spread {
    v.sort_unstable();
    let n = v.len();
    let at = |pct| v.get(rank(pct, n)).map_or(0.0, |&x| x as f64);
    Spread {
        p10: at(10),
        p50: at(50),
        p90: at(90),
        mean: mean(v.iter().sum(), u64::try_from(n).unwrap_or(u64::MAX)),
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "report-only numbers (spec 12 §3.5)"
)]
fn hours(ticks: u64) -> f64 {
    ((ticks as f64 / HOUR_TICKS as f64) * 100.0).round() / 100.0
}

#[allow(
    clippy::cast_precision_loss,
    reason = "report-only numbers (spec 12 §3.5)"
)]
fn as_f64(x: u64) -> f64 {
    x as f64
}

pub(crate) fn aggregate(setup: &CareerSetup, results: &[CareerResult]) -> CareerReport {
    let db = &setup.db;
    let n = u64::try_from(results.len()).unwrap_or(u64::MAX);
    let mut dungeons = BTreeMap::new();
    for (_, def) in db.table::<idle_content::id::kind::Dungeon>().iter() {
        let id = def.id.as_str();
        let firsts: Vec<Option<(u64, u64)>> = results
            .iter()
            .map(|r| r.first_clear.get(id).copied())
            .collect();
        let sum = |k: usize| -> u64 {
            results
                .iter()
                .map(|r| r.per_dungeon.get(id).map_or(0, |c| c[k]))
                .sum()
        };
        dungeons.insert(
            id.to_owned(),
            DungeonCareer {
                reached_bp: bp(
                    u64::try_from(firsts.iter().flatten().count()).unwrap_or(0),
                    n,
                ),
                first_clear_hours: reached(
                    &firsts.iter().map(|f| f.map(|(t, _)| t)).collect::<Vec<_>>(),
                    hours,
                ),
                first_clear_runs: reached(
                    &firsts.iter().map(|f| f.map(|(_, r)| r)).collect::<Vec<_>>(),
                    as_f64,
                ),
                runs_mean: mean(sum(0), n),
                clears_mean: mean(sum(1), n),
                wipes_mean: mean(sum(2), n),
            },
        );
    }
    let caps: Vec<Option<u64>> = results.iter().map(|r| r.level_cap_at).collect();
    let level_cap = LevelCap {
        level: db.tuning().progression.level_cap,
        reached_bp: bp(u64::try_from(caps.iter().flatten().count()).unwrap_or(0), n),
        hours: reached(&caps, hours),
    };
    let levels = db
        .tuning()
        .progression
        .talent_tiers
        .iter()
        .map(|&t| {
            let at: Vec<Option<u64>> = results
                .iter()
                .map(|r| r.levels_at.get(&t).copied())
                .collect();
            let row = LevelCap {
                level: t,
                reached_bp: bp(u64::try_from(at.iter().flatten().count()).unwrap_or(0), n),
                hours: reached(&at, hours),
            };
            (t, row)
        })
        .collect();
    let mut at_hours = BTreeMap::new();
    for h in checkpoint_hours(setup.hours) {
        let cps: Vec<&Checkpoint> = results
            .iter()
            .filter_map(|r| r.checkpoints.iter().find(|(x, _)| *x == h).map(|(_, c)| c))
            .collect();
        if cps.is_empty() {
            continue;
        }
        let m = u64::try_from(cps.len()).unwrap_or(u64::MAX);
        let col = |f: fn(&Checkpoint) -> u64| cps.iter().map(|c| f(c)).collect::<Vec<u64>>();
        let roster_level_mean = round3(
            cps.iter()
                .map(|c| {
                    if c.roster == 0 {
                        0.0
                    } else {
                        as_f64(c.roster_levels) / as_f64(c.roster)
                    }
                })
                .sum::<f64>()
                / as_f64(m),
        );
        let mut items: BTreeMap<String, u64> = BTreeMap::new();
        for c in &cps {
            for (q, k) in &c.items {
                *items.entry(q.clone()).or_default() += k;
            }
        }
        at_hours.insert(
            h,
            AtHours {
                hero_level: spread(col(|c| c.hero_level)),
                roster_level_mean,
                roster: spread(col(|c| c.roster)),
                rare_heroes: spread(col(|c| c.rare_heroes)),
                guild_level: spread(col(|c| c.guild_level)),
                gold_copper: spread(col(|c| c.gold_copper)),
                runs_mean: mean(col(|c| c.runs).iter().sum(), m),
                clears_mean: mean(col(|c| c.clears).iter().sum(), m),
                wipes_mean: mean(col(|c| c.wipes).iter().sum(), m),
                items_mean: items.into_iter().map(|(q, k)| (q, mean(k, m))).collect(),
            },
        );
    }
    let pack = db.packs().first();
    CareerReport {
        kind: "career_report".to_owned(),
        generated: String::new(),
        content: ContentInfo {
            pack: pack.map(|p| p.id.clone()).unwrap_or_default(),
            version: pack.map_or(0, |p| p.version),
            hash: idle_sim::replay::content_hash(db),
        },
        hours: setup.hours,
        seeds: setup.seeds,
        seed_base: setup.seed_base,
        hero: setup.hero.clone(),
        rest_ticks: setup.rest_ticks,
        dungeons,
        level_cap,
        levels,
        at_hours,
        stalled: u64::try_from(results.iter().filter(|r| r.stalled).count()).unwrap_or(0),
        elapsed_wall_ms: 0,
    }
}

pub(crate) fn career_report(setup: &CareerSetup, jobs: usize) -> Result<CareerReport> {
    let start = Instant::now();
    let results = run_all(setup, jobs)?;
    let mut report = aggregate(setup, &results);
    report.generated = utc_now();
    report.elapsed_wall_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(report)
}

/// `--table`: the report as text.
pub(crate) fn render_table(r: &CareerReport) -> String {
    use std::fmt::Write as _;
    let opt = |v: Option<f64>| v.map_or("-".to_owned(), |v| format!("{v}"));
    let mut s = String::new();
    let _ = writeln!(
        s,
        "career: {} h x {} seeds (base {}), {} {}, content {}",
        r.hours, r.seeds, r.seed_base, r.hero.race, r.hero.spec, r.content.hash
    );
    let _ = writeln!(
        s,
        "{:<26} {:>8} {:>21} {:>15} {:>6} {:>6} {:>6}",
        "first clear", "reached", "hours p10/p50/p90", "runs p10/50/90", "runs", "clears", "wipes"
    );
    for (d, c) in &r.dungeons {
        let h = &c.first_clear_hours;
        let n = &c.first_clear_runs;
        let _ = writeln!(
            s,
            "{:<26} {:>6.1} % {:>21} {:>15} {:>6} {:>6} {:>6}",
            d,
            as_f64(c.reached_bp) / 100.0,
            format!("{}/{}/{}", opt(h.p10), opt(h.p50), opt(h.p90)),
            format!("{}/{}/{}", opt(n.p10), opt(n.p50), opt(n.p90)),
            c.runs_mean,
            c.clears_mean,
            c.wipes_mean
        );
    }
    let l = &r.level_cap;
    let _ = writeln!(
        s,
        "level cap {}: reached {:.1} %, hours p10/p50/p90 {}/{}/{}",
        l.level,
        as_f64(l.reached_bp) / 100.0,
        opt(l.hours.p10),
        opt(l.hours.p50),
        opt(l.hours.p90)
    );
    for l in r.levels.values().filter(|l| l.level < r.level_cap.level) {
        let _ = writeln!(
            s,
            "level {}: reached {:.1} %, hours p10/p50/p90 {}/{}/{}",
            l.level,
            as_f64(l.reached_bp) / 100.0,
            opt(l.hours.p10),
            opt(l.hours.p50),
            opt(l.hours.p90)
        );
    }
    let _ = writeln!(
        s,
        "{:>5} {:>11} {:>9} {:>11} {:>9} {:>8} {:>11} {:>6} {:>6} {:>6}",
        "hours",
        "hero p50",
        "roster lv",
        "roster p50",
        "rares",
        "guild",
        "gold p50",
        "runs",
        "clears",
        "wipes"
    );
    for (h, a) in &r.at_hours {
        let _ = writeln!(
            s,
            "{:>5} {:>11} {:>9} {:>11} {:>9} {:>8} {:>11} {:>6} {:>6} {:>6}",
            h,
            a.hero_level.p50,
            a.roster_level_mean,
            a.roster.p50,
            a.rare_heroes.mean,
            a.guild_level.p50,
            a.gold_copper.p50,
            a.runs_mean,
            a.clears_mean,
            a.wipes_mean
        );
    }
    if r.stalled > 0 {
        let _ = writeln!(
            s,
            "stalled: {} career(s) stopped at a choice the policy left",
            r.stalled
        );
    }
    s
}

/// `career --hours H --seeds N [--seed-base N] [--jobs N] [--out FILE]
/// [--table] [--race ID --class ID --spec ID] [--content DIR]`.
pub(crate) fn career(args: &[String]) -> Result<()> {
    let mut hours = None;
    let mut seeds = None;
    let mut seed_base = 1u64;
    let mut jobs = std::thread::available_parallelism().map_or(1, usize::from);
    let mut out: Option<PathBuf> = None;
    let mut table = false;
    let mut content = PathBuf::from("content/base");
    let (mut race, mut class, mut spec) = (None, None, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--table" {
            table = true;
            continue;
        }
        let value = it
            .next()
            .with_context(|| format!("career: `{flag}` needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--hours" => hours = Some(value.parse::<u32>().context("career: bad --hours")?),
            "--seeds" => seeds = Some(value.parse::<u64>().context("career: bad --seeds")?),
            "--seed-base" => seed_base = value.parse().context("career: bad --seed-base")?,
            "--jobs" => jobs = value.parse().context("career: bad --jobs")?,
            "--out" => out = Some(PathBuf::from(value)),
            "--content" => content = PathBuf::from(value),
            "--race" => race = Some(value.clone()),
            "--class" => class = Some(value.clone()),
            "--spec" => spec = Some(value.clone()),
            _ => bail!("career: unknown flag `{flag}`\n{USAGE}"),
        }
    }
    let (Some(hours), Some(seeds)) = (hours, seeds) else {
        bail!("career: expected `--hours H --seeds N`\n{USAGE}");
    };
    if hours == 0 || seeds == 0 {
        bail!("career: `--hours` and `--seeds` must be at least 1");
    }
    let db = load_content(&content)?;
    let mut hero = StartingHero::default_for(&db)?;
    match (race, class, spec) {
        (None, None, None) => {}
        (Some(race), Some(class), Some(spec)) => hero = StartingHero { race, class, spec },
        _ => bail!("career: `--race`, `--class` and `--spec` go together"),
    }
    let setup = CareerSetup {
        db,
        hero,
        hours,
        seeds,
        seed_base,
        rest_ticks: OfflineConfig::default().rest_ticks,
    };
    let report = career_report(&setup, jobs)?;
    if let Some(path) = &out {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        crate::write_json(path, &report)?;
        eprintln!("wrote {}", path.display());
    }
    if table {
        print!("{}", render_table(&report));
    } else if out.is_none() {
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    Ok(())
}
