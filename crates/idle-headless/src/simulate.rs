//! `simulate`: the mass-simulation harness, spec 12 §3.5. Tags: TEST-040,
//! TEST-041, TEST-042, TEST-043.
//!
//! Runs `--runs` independent dungeon runs of one party spec (a
//! `kind: party_spec` preset from `balance/presets/`), each a fresh game
//! seeded from `(seed_base, i)` with auto-pick on, and folds them into a
//! small aggregate report. Runs may be sharded over `--jobs` threads; the
//! results are put back in run order before aggregation, so the report
//! does not depend on the job count (`[TEST-040]`).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use idle_content::ContentDb;
use idle_content::common::{Faction, Role};
use idle_content::id::{CreatureId, DungeonId, ItemId, ModifierId, SpecId};
use idle_content::run::Classification;
use idle_sim::events::UnitSpawn;
use idle_sim::harness::{self, HarnessParty};
use idle_sim::state::RunOutcome;
use idle_sim::state::{Team, Tick, WipeSite};
use idle_sim::{Command, EventKind, Game};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::USAGE;
use crate::run::load_content;

/// A run still going after this many ticks (two hours of game time) is
/// stopped and counted as `unfinished`. Only a guard now: a fight that cannot
/// end is a wipe at `combat_max_ticks` (ADR-0040), so getting here takes a sim
/// bug or a chain of very long fights that do end.
const MAX_RUN_TICKS: u64 = 72_000;

/// One preset of a `kind: party_spec` file (spec 12 §3.5).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartySpec {
    pub id: String,
    /// `"dungeon_min"`, `"dungeon_max"`, or a level: the generation base.
    pub level: Value,
    /// A `tuning:gear_presets` set (`"starter"`: generation's own kit).
    pub gear: String,
    /// `"random_faction_default"`: generated like run randoms.
    #[serde(default)]
    pub members: Option<String>,
    pub faction: Faction,
    /// Specs for the first slots in order; the role fill draws the rest.
    #[serde(default)]
    pub composition: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct PartySpecFile {
    kind: String,
    items: Vec<PartySpec>,
}

/// Reads every preset in `file`.
fn read_presets(file: &Path) -> Result<Vec<PartySpec>> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let parsed: PartySpecFile =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))?;
    if parsed.kind != "party_spec" {
        bail!(
            "{}: kind is `{}`, not `party_spec`",
            file.display(),
            parsed.kind
        );
    }
    Ok(parsed.items)
}

/// `party_spec_hash` of a report: blake3 over the canonical JSON of the
/// preset as read (absent optional fields count as `null`), so an edit to
/// the preset's definition changes it (`[TEST-052]`, task 1.9.8).
pub(crate) fn preset_hash(preset: &PartySpec) -> String {
    idle_sim::hash::digest(preset).to_string()
}

/// `--party-spec X`: a preset file holding one preset, or a preset id
/// (`party_spec:x` or `x`) looked up in every `*.json` of `presets`.
pub(crate) fn find_preset(arg: &str, presets: &Path) -> Result<PartySpec> {
    match lookup_preset(arg, presets)? {
        Some(p) => Ok(p),
        None => bail!("no preset `{}` in {}", preset_id(arg), presets.display()),
    }
}

/// `party_spec:x` for `x` or `party_spec:x`.
fn preset_id(arg: &str) -> String {
    if arg.starts_with("party_spec:") {
        arg.to_owned()
    } else {
        format!("party_spec:{arg}")
    }
}

/// [`find_preset`], but `Ok(None)` when no preset has the id; a directory or
/// preset file that cannot be read or parsed is still an error.
pub(crate) fn lookup_preset(arg: &str, presets: &Path) -> Result<Option<PartySpec>> {
    let path = Path::new(arg);
    if path.is_file() {
        let mut items = read_presets(path)?;
        if items.len() != 1 {
            bail!(
                "{arg} holds {} presets; name one by id instead (they are looked up in {})",
                items.len(),
                presets.display()
            );
        }
        return Ok(Some(items.remove(0)));
    }
    let id = preset_id(arg);
    let mut files: Vec<PathBuf> = std::fs::read_dir(presets)
        .with_context(|| format!("reading {}", presets.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for file in files {
        if let Some(p) = read_presets(&file)?.into_iter().find(|p| p.id == id) {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

/// What one simulation is: everything a report records to be reproduced
/// (`[TEST-052]`).
pub(crate) struct Setup {
    pub db: Arc<ContentDb>,
    pub dungeon: DungeonId,
    pub preset: PartySpec,
    pub party: HarnessParty,
    pub modifier: Option<ModifierId>,
    pub runs: u64,
    pub seed_base: u64,
}

impl Setup {
    pub(crate) fn new(
        db: Arc<ContentDb>,
        dungeon: &str,
        preset: PartySpec,
        modifier: Option<&str>,
        runs: u64,
        seed_base: u64,
    ) -> Result<Setup> {
        let dungeon_id =
            DungeonId::new(dungeon).map_err(|_| anyhow::anyhow!("bad dungeon id `{dungeon}`"))?;
        let def = db
            .by_id(&dungeon_id)
            .with_context(|| format!("no {dungeon} in the content pack"))?;
        let [lo, hi] = def.level_range;
        let level = match &preset.level {
            Value::String(s) if s == "dungeon_min" => lo,
            Value::String(s) if s == "dungeon_max" => hi,
            Value::Number(n) => n
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .with_context(|| format!("{}: bad level {n}", preset.id))?,
            other => bail!(
                "{}: level must be dungeon_min, dungeon_max or a number, not {other}",
                preset.id
            ),
        };
        let sets = &db.tuning().gear_presets.sets;
        if !sets.contains_key(&preset.gear) {
            bail!(
                "{}: no gear set `{}` in tuning:gear_presets (sets: {})",
                preset.id,
                preset.gear,
                sets.keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if let Some(m) = preset.members.as_deref()
            && m != "random_faction_default"
        {
            bail!(
                "{}: members `{m}` is not `random_faction_default`",
                preset.id
            );
        }
        let specs = preset
            .composition
            .iter()
            .flatten()
            .map(|s| {
                SpecId::new(s).map_err(|_| anyhow::anyhow!("{}: bad spec id `{s}`", preset.id))
            })
            .collect::<Result<Vec<_>>>()?;
        let modifier = modifier
            .map(|m| ModifierId::new(m).map_err(|_| anyhow::anyhow!("bad modifier id `{m}`")))
            .transpose()?;
        let party = HarnessParty {
            faction: preset.faction,
            level,
            specs,
            gear: preset.gear.clone(),
        };
        Ok(Setup {
            db,
            dungeon: dungeon_id,
            preset,
            party,
            modifier,
            runs,
            seed_base,
        })
    }
}

/// Run `i`'s master seed: `hash(seed_base, i)` (spec 12 §3.5), splitmix64
/// over both, so neighbouring runs and bases share no stream.
pub(crate) fn run_seed(seed_base: u64, i: u64) -> u64 {
    splitmix(seed_base ^ splitmix(i.wrapping_add(0x5EED)))
}

fn splitmix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// One run's numbers (a `--dump-runs` row).
#[derive(Serialize, Clone, Debug, Default)]
pub(crate) struct RunResult {
    pub i: u64,
    pub seed: u64,
    pub outcome: &'static str,
    /// The wipe's pack (boss or random) or event id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wipe_at: Option<String>,
    pub ticks: u64,
    /// Ticks the party walked (one `WalkProgress` each, `[SIM-053]`); a wiped
    /// run stops short of the whole path.
    pub walk_ticks: u64,
    /// Per party slot: spec, role, damage, healing, deaths.
    pub members: Vec<(String, Role, u64, u64, u32)>,
    pub boons: Vec<String>,
    pub items: u64,
    pub items_by_quality: BTreeMap<String, u64>,
    pub gold_copper: u64,
    pub xp: u64,
    /// Every finished fight's length in ticks, and whether a boss was in it.
    /// Goes into the report only (`[TEST-041]`), so a `--dump-runs` row stays short.
    #[serde(skip)]
    pub fights: Vec<(bool, u64)>,
}

/// Whether a fight's spawn list holds a creature classified `Boss`.
fn has_boss(setup: &Setup, units: &[UnitSpawn]) -> bool {
    units.iter().any(|u| {
        u.team == Team::Enemy
            && CreatureId::new(&u.source)
                .ok()
                .and_then(|id| setup.db.by_id(&id))
                .is_some_and(|c| c.classification == Classification::Boss)
    })
}

/// Plays run `i` to its summary.
pub(crate) fn one_run(setup: &Setup, i: u64) -> Result<RunResult> {
    let seed = run_seed(setup.seed_base, i);
    let mut game = Game::new(setup.db.clone(), seed);
    game.apply(Command::SetAutoPick { enabled: true })
        .map_err(|e| anyhow::anyhow!("SetAutoPick rejected: {e}"))?;
    harness::start_run(
        &mut game,
        &setup.dungeon,
        &setup.party,
        setup.modifier.as_ref(),
    )
    .with_context(|| {
        format!(
            "{}: cannot start {}",
            setup.preset.id,
            setup.dungeon.as_str()
        )
    })?;
    let mut r = RunResult {
        i,
        seed,
        outcome: "unfinished",
        ..RunResult::default()
    };
    let started = game.now();
    let mut fight: Option<(bool, Tick)> = None;
    for _ in 0..MAX_RUN_TICKS {
        game.tick();
        let now = game.now();
        for event in game.drain_events() {
            match event.kind {
                EventKind::WalkProgress { .. } => r.walk_ticks += 1,
                // Spec 12 §3.6: a run's preparation fight (spec 06 §3.11) is
                // not a fight here; its ticks stay in the run's duration.
                EventKind::CombatStarted { prepare: true, .. } => fight = None,
                EventKind::CombatStarted { units, .. } => {
                    fight = Some((has_boss(setup, &units), now));
                }
                EventKind::CombatEnded { .. } => {
                    if let Some((boss, from)) = fight.take() {
                        r.fights.push((boss, now.since(from)));
                    }
                }
                EventKind::LootDropped { item, .. } => {
                    r.items += 1;
                    let quality = ItemId::new(&item)
                        .ok()
                        .and_then(|id| setup.db.by_id(&id))
                        .and_then(|def| serde_json::to_value(def.quality).ok())
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_else(|| "unknown".to_owned());
                    *r.items_by_quality.entry(quality).or_default() += 1;
                }
                EventKind::XpGained { amount, .. } => r.xp += amount,
                EventKind::RunFinished { outcome, summary } => {
                    r.outcome = idle_sim::replay::outcome_name(&outcome);
                    if let RunOutcome::Wiped { at } = &outcome {
                        r.wipe_at = Some(match at {
                            WipeSite::Boss { pack } | WipeSite::Random { pack } => {
                                pack.as_str().to_owned()
                            }
                            WipeSite::Event { event } => event.as_str().to_owned(),
                        });
                    }
                    r.ticks = summary.duration_ticks;
                    r.gold_copper = summary.gold_copper;
                    r.boons = summary
                        .boons
                        .iter()
                        .map(|b| b.as_str().to_owned())
                        .collect();
                    r.members = summary
                        .party
                        .iter()
                        .map(|m| {
                            let role = setup.db.by_id(&m.spec).map_or(Role::Dps, |s| s.role);
                            let t = m.totals;
                            (
                                m.spec.as_str().to_owned(),
                                role,
                                t.damage,
                                t.healing,
                                t.deaths,
                            )
                        })
                        .collect();
                    return Ok(r);
                }
                _ => {}
            }
        }
    }
    r.ticks = game.now().since(started);
    Ok(r)
}

/// Every run, in run order, over `jobs` threads.
pub(crate) fn run_all(setup: &Setup, jobs: usize) -> Result<Vec<RunResult>> {
    let jobs = u64::try_from(jobs.max(1))
        .unwrap_or(1)
        .min(setup.runs.max(1));
    let shards: Vec<Result<Vec<RunResult>>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..jobs)
            .map(|t| {
                s.spawn(move || {
                    (t..setup.runs)
                        .step_by(usize::try_from(jobs).unwrap_or(1))
                        .map(|i| one_run(setup, i))
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("a simulation thread panicked")))
            })
            .collect()
    });
    let mut all = Vec::with_capacity(usize::try_from(setup.runs).unwrap_or(0));
    for shard in shards {
        all.extend(shard?);
    }
    all.sort_by_key(|r| r.i);
    Ok(all)
}

/// The report (spec 12 §3.5): aggregates only (`[TEST-041]`). Shares are
/// basis points of the total; means are per run. Field order is the spec's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Report {
    pub generated: String,
    pub content: ContentInfo,
    pub dungeon: String,
    pub party_spec: String,
    /// [`preset_hash`] of the preset the report was made with; absent in
    /// reports made before task 1.9.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party_spec_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
    pub runs: u64,
    pub seed_base: u64,
    pub clear_rate_bp: u64,
    /// `cleared`, `wiped`, `abandoned`, and `unfinished` when any run hit
    /// the tick cap.
    pub outcomes: BTreeMap<String, u64>,
    pub wipe_by_node: BTreeMap<String, u64>,
    pub run_ticks: Percentiles,
    /// Ticks walked per run (fights, choices and events not counted). Absent
    /// in reports made before task 5.0.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk_ticks: Option<Percentiles>,
    /// Absent in reports made before task 2.3.3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fight_ticks: Option<FightTicks>,
    /// Finished fights per run, trash and boss apart as in `fight_ticks`.
    /// Absent in reports made before task 5.0.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fights_per_run: Option<FightsPerRun>,
    pub damage_share_bp: Shares,
    pub healing_share_bp: Shares,
    pub deaths_per_run: PerRole,
    /// Per boon: runs that took it, in bp of all runs.
    pub boon_pick_bp: BTreeMap<String, u64>,
    pub loot_per_run: Loot,
    pub xp_per_run_mean: f64,
    pub elapsed_wall_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct ContentInfo {
    pub pack: String,
    pub version: u32,
    pub hash: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Percentiles {
    pub p10: u64,
    pub p50: u64,
    pub p90: u64,
    pub mean: f64,
}

/// Fight lengths over all runs, split by whether a boss was in the fight.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct FightTicks {
    pub trash: Percentiles,
    pub boss: Percentiles,
    /// The longest fight of any kind.
    pub max: u64,
    /// Fights that reached `combat_max_ticks` (ADR-0040).
    pub at_cap: u64,
}

/// Fights per run, split as [`FightTicks`] splits them (ADR-0048 D1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct FightsPerRun {
    pub trash: Percentiles,
    pub boss: Percentiles,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Shares {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_role: BTreeMap<String, u64>,
    pub by_spec: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct PerRole {
    pub by_role: BTreeMap<String, f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Loot {
    pub items_mean: f64,
    pub gold_copper_mean: f64,
    pub by_quality: BTreeMap<String, f64>,
}

fn role_name(role: Role) -> String {
    serde_json::to_value(role)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// `part / total` in bp, rounded down (0 when nothing happened).
fn bp(part: u64, total: u64) -> u64 {
    if total == 0 {
        0
    } else {
        u64::try_from(u128::from(part) * 10_000 / u128::from(total)).unwrap_or(u64::MAX)
    }
}

/// `sum / n`, to 3 decimals so the report stays readable.
#[allow(
    clippy::cast_precision_loss,
    reason = "report-only means (spec 12 §3.5)"
)]
fn mean(sum: u64, n: u64) -> f64 {
    if n == 0 {
        return 0.0;
    }
    ((sum as f64 / n as f64) * 1000.0).round() / 1000.0
}

/// Nearest-rank percentile of sorted `v`.
fn percentile(v: &[u64], pct: usize) -> u64 {
    if v.is_empty() {
        return 0;
    }
    let rank = (pct * v.len()).div_ceil(100).max(1);
    v[rank - 1]
}

fn shares(parts: BTreeMap<String, u64>) -> BTreeMap<String, u64> {
    let total: u64 = parts.values().sum();
    parts.into_iter().map(|(k, v)| (k, bp(v, total))).collect()
}

/// [`Percentiles`] of `v`, which it sorts.
fn percentiles(v: &mut [u64]) -> Percentiles {
    v.sort_unstable();
    Percentiles {
        p10: percentile(v, 10),
        p50: percentile(v, 50),
        p90: percentile(v, 90),
        mean: mean(v.iter().sum(), u64::try_from(v.len()).unwrap_or(u64::MAX)),
    }
}

fn fight_ticks(setup: &Setup, runs: &[RunResult]) -> FightTicks {
    let cap = u64::from(setup.db.tuning().combat.combat_max_ticks);
    let (mut boss, mut trash) = (Vec::new(), Vec::new());
    let (mut max, mut at_cap) = (0, 0);
    for &(is_boss, ticks) in runs.iter().flat_map(|r| &r.fights) {
        if is_boss { &mut boss } else { &mut trash }.push(ticks);
        max = max.max(ticks);
        at_cap += u64::from(ticks >= cap);
    }
    FightTicks {
        trash: percentiles(&mut trash),
        boss: percentiles(&mut boss),
        max,
        at_cap,
    }
}

fn fights_per_run(runs: &[RunResult]) -> FightsPerRun {
    let count = |boss: bool| -> Vec<u64> {
        runs.iter()
            .map(|r| {
                u64::try_from(r.fights.iter().filter(|(b, _)| *b == boss).count())
                    .unwrap_or(u64::MAX)
            })
            .collect()
    };
    FightsPerRun {
        trash: percentiles(&mut count(false)),
        boss: percentiles(&mut count(true)),
    }
}

/// Folds the runs into the report (`generated` and `elapsed_wall_ms` are
/// the caller's).
pub(crate) fn aggregate(setup: &Setup, runs: &[RunResult]) -> Report {
    let n = u64::try_from(runs.len()).unwrap_or(u64::MAX);
    let mut outcomes: BTreeMap<String, u64> = ["cleared", "wiped", "abandoned"]
        .into_iter()
        .map(|k| (k.to_owned(), 0))
        .collect();
    let mut wipes: BTreeMap<String, u64> = BTreeMap::new();
    let mut ticks: Vec<u64> = Vec::with_capacity(runs.len());
    let mut dmg_role: BTreeMap<String, u64> = BTreeMap::new();
    let mut dmg_spec: BTreeMap<String, u64> = BTreeMap::new();
    let mut heal_spec: BTreeMap<String, u64> = BTreeMap::new();
    let mut deaths: BTreeMap<String, u64> = [Role::Tank, Role::Healer, Role::Dps]
        .into_iter()
        .map(|r| (role_name(r), 0))
        .collect();
    let mut boons: BTreeMap<String, u64> = BTreeMap::new();
    let mut quality: BTreeMap<String, u64> = BTreeMap::new();
    let (mut items, mut gold, mut xp) = (0u64, 0u64, 0u64);
    for r in runs {
        *outcomes.entry(r.outcome.to_owned()).or_default() += 1;
        if let Some(at) = &r.wipe_at {
            *wipes.entry(at.clone()).or_default() += 1;
        }
        ticks.push(r.ticks);
        for (spec, role, damage, healing, d) in &r.members {
            *dmg_role.entry(role_name(*role)).or_default() += damage;
            *dmg_spec.entry(spec.clone()).or_default() += damage;
            if *healing > 0 {
                *heal_spec.entry(spec.clone()).or_default() += healing;
            }
            *deaths.entry(role_name(*role)).or_default() += u64::from(*d);
        }
        let mut seen: Vec<&String> = Vec::new();
        for b in &r.boons {
            if !seen.contains(&b) {
                seen.push(b);
                *boons.entry(b.clone()).or_default() += 1;
            }
        }
        for (q, c) in &r.items_by_quality {
            *quality.entry(q.clone()).or_default() += c;
        }
        items += r.items;
        gold += r.gold_copper;
        xp += r.xp;
    }
    ticks.sort_unstable();
    let ticks_sum: u64 = ticks.iter().sum();
    let pack = setup.db.packs().first();
    Report {
        generated: String::new(),
        content: ContentInfo {
            pack: pack.map(|p| p.id.clone()).unwrap_or_default(),
            version: pack.map_or(0, |p| p.version),
            hash: idle_sim::replay::content_hash(&setup.db),
        },
        dungeon: setup.dungeon.as_str().to_owned(),
        party_spec: setup.preset.id.clone(),
        party_spec_hash: Some(preset_hash(&setup.preset)),
        modifiers: setup
            .modifier
            .iter()
            .map(|m| m.as_str().to_owned())
            .collect(),
        runs: n,
        seed_base: setup.seed_base,
        clear_rate_bp: bp(outcomes["cleared"], n),
        outcomes,
        wipe_by_node: wipes,
        run_ticks: Percentiles {
            p10: percentile(&ticks, 10),
            p50: percentile(&ticks, 50),
            p90: percentile(&ticks, 90),
            mean: mean(ticks_sum, n),
        },
        walk_ticks: Some(percentiles(
            &mut runs.iter().map(|r| r.walk_ticks).collect::<Vec<_>>(),
        )),
        fight_ticks: Some(fight_ticks(setup, runs)),
        fights_per_run: Some(fights_per_run(runs)),
        damage_share_bp: Shares {
            by_role: shares(dmg_role),
            by_spec: shares(dmg_spec),
        },
        healing_share_bp: Shares {
            by_role: BTreeMap::new(),
            by_spec: shares(heal_spec),
        },
        deaths_per_run: PerRole {
            by_role: deaths.into_iter().map(|(k, v)| (k, mean(v, n))).collect(),
        },
        boon_pick_bp: boons.into_iter().map(|(k, v)| (k, bp(v, n))).collect(),
        loot_per_run: Loot {
            items_mean: mean(items, n),
            gold_copper_mean: mean(gold, n),
            by_quality: quality.into_iter().map(|(k, v)| (k, mean(v, n))).collect(),
        },
        xp_per_run_mean: mean(xp, n),
        elapsed_wall_ms: 0,
    }
}

/// Runs the whole simulation and stamps the report with the wall clock.
pub(crate) fn simulate_report(setup: &Setup, jobs: usize) -> Result<(Report, Vec<RunResult>)> {
    let start = Instant::now();
    let runs = run_all(setup, jobs)?;
    let mut report = aggregate(setup, &runs);
    report.generated = utc_now();
    report.elapsed_wall_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok((report, runs))
}

/// `YYYY-MM-DDTHH:MM:SSZ` now.
pub(crate) fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d) = civil(i64::try_from(secs / 86_400).unwrap_or(0));
    let t = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

/// Days since 1970-01-01 to (year, month, day) (Howard Hinnant's
/// `civil_from_days`).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// `simulate --dungeon ID --party-spec FILE|ID [--runs N] [--seed-base N]
/// [--modifiers none|ID] [--jobs N] [--out FILE] [--table] [--dump-runs
/// FILE] [--presets DIR] [--content DIR]`.
pub(crate) fn simulate(args: &[String]) -> Result<()> {
    let mut dungeon = None;
    let mut preset = None;
    let mut runs = 10_000u64;
    let mut seed_base = 1u64;
    let mut modifier: Option<String> = None;
    let mut jobs = std::thread::available_parallelism().map_or(1, usize::from);
    let mut out = None;
    let mut table = false;
    let mut dump = None;
    let mut presets = PathBuf::from("balance/presets");
    let mut content = PathBuf::from("content/base");
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--table" {
            table = true;
            continue;
        }
        let value = it
            .next()
            .with_context(|| format!("simulate: `{flag}` needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--dungeon" => dungeon = Some(value.clone()),
            "--party-spec" => preset = Some(value.clone()),
            "--runs" => runs = value.parse().context("simulate: bad --runs")?,
            "--seed-base" => seed_base = value.parse().context("simulate: bad --seed-base")?,
            "--modifiers" => modifier = (value != "none").then(|| value.clone()),
            "--jobs" => jobs = value.parse().context("simulate: bad --jobs")?,
            "--out" => out = Some(PathBuf::from(value)),
            "--dump-runs" => dump = Some(PathBuf::from(value)),
            "--presets" => presets = PathBuf::from(value),
            "--content" => content = PathBuf::from(value),
            _ => bail!("simulate: unknown flag `{flag}`\n{USAGE}"),
        }
    }
    let (Some(dungeon), Some(preset)) = (dungeon, preset) else {
        bail!("simulate: expected `--dungeon ID --party-spec FILE|ID`\n{USAGE}");
    };
    if modifier.as_deref().is_some_and(|m| m.contains(',')) {
        bail!("simulate: at most one run modifier");
    }
    let db = load_content(&content)?;
    let preset = find_preset(&preset, &presets)?;
    let setup = Setup::new(db, &dungeon, preset, modifier.as_deref(), runs, seed_base)?;
    let (report, rows) = simulate_report(&setup, jobs)?;
    if let Some(path) = dump {
        let mut f = std::io::BufWriter::new(
            std::fs::File::create(&path).with_context(|| format!("writing {}", path.display()))?,
        );
        for row in &rows {
            serde_json::to_writer(&mut f, row)?;
            f.write_all(b"\n")?;
        }
        f.flush()?;
    }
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

/// `--table` (`[TEST-042]`): the report as aligned text.
#[allow(clippy::cast_precision_loss, reason = "display only")]
pub(crate) fn render_table(r: &Report) -> String {
    let pct = |bp: u64| format!("{:.1} %", bp as f64 / 100.0);
    let mut s = String::new();
    let mut line = |label: &str, text: String| {
        s.push_str(&format!("{label:<16} {text}\n"));
    };
    line(
        "simulation",
        format!(
            "{} with {}{}, {} runs from seed base {}",
            r.dungeon,
            r.party_spec,
            if r.modifiers.is_empty() {
                String::new()
            } else {
                format!(" + {}", r.modifiers.join(", "))
            },
            r.runs,
            r.seed_base
        ),
    );
    line(
        "content",
        format!(
            "{} v{} {}",
            r.content.pack, r.content.version, r.content.hash
        ),
    );
    let outcomes: Vec<String> = r.outcomes.iter().map(|(k, v)| format!("{k} {v}")).collect();
    line(
        "clear rate",
        format!("{} ({})", pct(r.clear_rate_bp), outcomes.join(", ")),
    );
    let spread = |t: &Percentiles| {
        format!(
            "p10 {}  p50 {}  p90 {}  mean {:.1}",
            t.p10, t.p50, t.p90, t.mean
        )
    };
    line("run ticks", spread(&r.run_ticks));
    if let Some(w) = &r.walk_ticks {
        line("walk ticks", spread(w));
    }
    if let Some(f) = &r.fights_per_run {
        line("trash per run", spread(&f.trash));
        line("bosses per run", spread(&f.boss));
    }
    if let Some(f) = &r.fight_ticks {
        line("trash fights", spread(&f.trash));
        line("boss fights", spread(&f.boss));
        line(
            "longest fight",
            format!("{} ({} at the cap)", f.max, f.at_cap),
        );
    }
    let wipes: u64 = r.wipe_by_node.values().sum();
    let mut by_count: Vec<(&String, &u64)> = r.wipe_by_node.iter().collect();
    by_count.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (i, (node, count)) in by_count.iter().enumerate() {
        line(
            if i == 0 { "wipes by node" } else { "" },
            format!("{node:<40} {count:>7}  {}", pct(bp(**count, wipes))),
        );
    }
    let block = |s: &mut String, label: &str, map: &BTreeMap<String, u64>| {
        for (i, (k, v)) in map.iter().enumerate() {
            s.push_str(&format!(
                "{:<16} {k:<40} {:>9}\n",
                if i == 0 { label } else { "" },
                pct(*v)
            ));
        }
    };
    block(&mut s, "damage by role", &r.damage_share_bp.by_role);
    block(&mut s, "damage by spec", &r.damage_share_bp.by_spec);
    block(&mut s, "healing by spec", &r.healing_share_bp.by_spec);
    let deaths: Vec<String> = r
        .deaths_per_run
        .by_role
        .iter()
        .map(|(k, v)| format!("{k} {v:.2}"))
        .collect();
    s.push_str(&format!("{:<16} {}\n", "deaths per run", deaths.join("  ")));
    block(&mut s, "boons taken", &r.boon_pick_bp);
    let quality: Vec<String> = r
        .loot_per_run
        .by_quality
        .iter()
        .map(|(k, v)| format!("{k} {v:.2}"))
        .collect();
    s.push_str(&format!(
        "{:<16} items {:.2}  copper {:.0}  {}\n",
        "loot per run",
        r.loot_per_run.items_mean,
        r.loot_per_run.gold_copper_mean,
        quality.join("  ")
    ));
    s.push_str(&format!("{:<16} {:.1}\n", "xp per run", r.xp_per_run_mean));
    s.push_str(&format!("{:<16} {} ms\n", "elapsed", r.elapsed_wall_ms));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_392), (2025, 10, 31));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn nearest_rank_percentiles() {
        let v: Vec<u64> = (1..=10).collect();
        assert_eq!(percentile(&v, 10), 1);
        assert_eq!(percentile(&v, 50), 5);
        assert_eq!(percentile(&v, 90), 9);
        assert_eq!(percentile(&[7], 90), 7);
        assert_eq!(percentile(&[], 50), 0);
    }

    #[test]
    fn run_seeds_differ() {
        assert_ne!(run_seed(1, 0), run_seed(1, 1));
        assert_ne!(run_seed(1, 0), run_seed(2, 0));
        assert_eq!(run_seed(5, 9), run_seed(5, 9));
    }
}
