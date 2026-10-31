//! Command-matrix property tests: spec 12 §3.1–§3.2 `[TEST-011]`, spec 03
//! §5 `[SIM-003]` `[SIM-031]`, §6 `[SIM-002]`, §15. Tags: TEST-011,
//! SIM-001, SIM-002, SIM-003, SIM-030, SIM-031.
//!
//! proptest generates scripts of abstract steps: tick N times, or send one
//! command of any kind. A command's arguments are indices that resolve
//! against the game when the step runs (the nth roster hero, bank item,
//! choice option, content id), and one index past each list stands for an
//! id that does not exist, so a script mixes commands the `[SIM-031]`
//! matrix accepts, ones it rejects by phase, and ones it rejects by
//! argument, in every phase the script reaches. After every step:
//!
//! - a command sent in a phase the matrix rejects returns `WrongPhase`;
//! - a rejected command leaves the state hash unchanged and emits nothing
//!   (`[SIM-003]`), and an accepted one was sent in a phase the matrix
//!   accepts;
//! - a tick while a choice waits and auto-pick is off changes nothing
//!   (`[SIM-002]`).
//!
//! The concrete commands a script sent are then replayed from JSON on a
//! fresh game, interleaved with the same ticks, and must give the same
//! results, event hash, and state hash (`[SIM-001]`, `[SIM-030]`).
//!
//! The runner is seeded explicitly (proptest is built without `std`, so no
//! OS entropy reaches the sim's graph; Cargo.toml says why), so a failure
//! reproduces on every machine. `PROPTEST_CASES` raises the case count for
//! the nightly run (spec 12 §3.1: 256 by default, 4096 nightly).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::{ClassId, DungeonId, ModifierId, RaceId, SpecId, TalentId, kind};
use idle_content::progression::Slot;
use idle_sim::commands::{ChoicePayload, valid_phases};
use idle_sim::hash::event_hash;
use idle_sim::state::{
    Appearance, ChoiceId, HeroId, ItemInstanceId, KindPolicy, OfflinePlan, Policy, Speed,
};
use idle_sim::{Command, CommandError, CommandKind, Digest, Event, Game, Phase};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use serde::{Deserialize, Serialize};

/// How many tick-or-answer moves one `Step::PlayOut` makes at most.
const PLAY_OUT_STEPS: usize = 400;

/// spec 12 §3.1: 256 cases per `cargo test`.
const DEFAULT_CASES: u32 = 256;

fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
        Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
    })
    .clone()
}

/// The content ids commands draw from, gathered once.
struct Pool {
    /// `(race, class, spec)`: the valid creations first, then some invalid.
    heroes: Vec<(RaceId, ClassId, SpecId)>,
    dungeons: Vec<DungeonId>,
    modifiers: Vec<ModifierId>,
    talents: Vec<TalentId>,
    specs: Vec<SpecId>,
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let content = db();
        let tables = content.tables();
        let mut valid = Vec::new();
        let mut invalid = Vec::new();
        for race in tables.table::<kind::Race>().ids() {
            for (key, _) in tables.table::<kind::Spec>().iter() {
                let class = tables.table::<kind::Class>().id_of(tables.spec_class(key));
                let combo = (
                    RaceId::new(race).expect("race id"),
                    ClassId::new(class).expect("class id"),
                    SpecId::new(tables.table::<kind::Spec>().id_of(key)).expect("spec id"),
                );
                let mut game = Game::new(content.clone(), 1);
                let ok = game
                    .apply(Command::CreateHero {
                        name: "Probe".into(),
                        race: combo.0.clone(),
                        class: combo.1.clone(),
                        spec: combo.2.clone(),
                        appearance: Appearance::default(),
                    })
                    .is_ok();
                if ok { &mut valid } else { &mut invalid }.push(combo);
            }
        }
        assert!(!valid.is_empty(), "no race/spec pair creates a hero");
        invalid.truncate(8);
        // A spec of the wrong class, so not every invalid creation is a
        // forbidden race.
        let (race, _, spec) = valid[0].clone();
        invalid.push((race, ClassId::new("class:nobody").expect("id"), spec));
        valid.extend(invalid);
        Pool {
            heroes: valid,
            dungeons: ids::<kind::Dungeon>(&content),
            modifiers: ids::<kind::Modifier>(&content),
            talents: ids::<kind::Talent>(&content),
            specs: ids::<kind::Spec>(&content),
        }
    })
}

fn ids<K: idle_content::db::DefOf>(content: &ContentDb) -> Vec<idle_content::id::Id<K>> {
    content
        .tables()
        .table::<K>()
        .ids()
        .map(|id| idle_content::id::Id::new(id).expect("content id"))
        .collect()
}

/// The `i`th entry of `list`, or `missing` for the one index past it (and
/// for an empty list): every pick can name something that does not exist.
fn pick<T: Clone>(list: &[T], i: usize, missing: T) -> T {
    list.get(i % (list.len() + 1)).cloned().unwrap_or(missing)
}

const NAMES: &[&str] = &[
    "Grom",
    "Thrall",
    "",
    " ",
    "Averyveryveryverylongnamethatgoesonandon",
    "Bad\nName",
];

const SLOTS: &[Slot] = &[
    Slot::Head,
    Slot::Shoulder,
    Slot::Chest,
    Slot::Wrist,
    Slot::Hands,
    Slot::Waist,
    Slot::Legs,
    Slot::Feet,
    Slot::Neck,
    Slot::Back,
    Slot::Finger1,
    Slot::Finger2,
    Slot::Trinket1,
    Slot::Trinket2,
    Slot::MainHand,
    Slot::OffHand,
    Slot::Ranged,
];

/// One command, its arguments still indices.
#[derive(Clone, Debug)]
enum Gen {
    CreateHero {
        hero: usize,
        name: usize,
        odd_look: bool,
    },
    StartRun {
        dungeon: usize,
        members: Vec<usize>,
        modifiers: Vec<usize>,
    },
    Equip {
        hero: usize,
        item: usize,
    },
    Unequip {
        hero: usize,
        slot: usize,
    },
    Sell {
        item: usize,
    },
    Destroy {
        item: usize,
    },
    PickTalent {
        hero: usize,
        talent: usize,
        own_spec: bool,
    },
    ChangeSpec {
        hero: usize,
        spec: usize,
    },
    Dismiss {
        hero: usize,
    },
    Rename {
        name: usize,
    },
    Resolve {
        stale: bool,
        option: usize,
        dismiss: Option<usize>,
    },
    Abandon,
    Acknowledge,
    AutoPick(bool),
    SetPolicy {
        duplicate: bool,
    },
    SetSpeed(usize),
    SetOfflinePlan(bool),
}

#[derive(Clone, Debug)]
enum Step {
    /// Tick up to `n` times; with `until_change`, stop once the phase
    /// differs from the one the step started in, so the next command
    /// lands in short phases such as `Rewarding`.
    Ticks {
        n: u16,
        until_change: bool,
    },
    Send(Gen),
    /// Play the run to its summary by hand: tick to the next phase change,
    /// answer each choice (the summary's invite included) with option
    /// `option` or else the first enabled one, as the player would with
    /// auto-pick off. Stops at once outside a run.
    PlayOut {
        option: usize,
    },
}

/// True one time in `n` (proptest's `weighted` takes a float, which the
/// float fence bans here too).
fn one_in(n: u8) -> impl Strategy<Value = bool> {
    (0..n).prop_map(|x| x == 0)
}

fn gen_strategy() -> impl Strategy<Value = Gen> {
    let i = || 0usize..64;
    prop_oneof![
        4 => (i(), i(), one_in(5))
            .prop_map(|(hero, name, odd_look)| Gen::CreateHero { hero, name, odd_look }),
        4 => (i(), prop::collection::vec(i(), 0..7), prop::collection::vec(i(), 0..3))
            .prop_map(|(dungeon, members, modifiers)| Gen::StartRun { dungeon, members, modifiers }),
        2 => (i(), i()).prop_map(|(hero, item)| Gen::Equip { hero, item }),
        1 => (i(), i()).prop_map(|(hero, slot)| Gen::Unequip { hero, slot }),
        1 => i().prop_map(|item| Gen::Sell { item }),
        1 => i().prop_map(|item| Gen::Destroy { item }),
        1 => (i(), i(), any::<bool>())
            .prop_map(|(hero, talent, own_spec)| Gen::PickTalent { hero, talent, own_spec }),
        1 => (i(), i()).prop_map(|(hero, spec)| Gen::ChangeSpec { hero, spec }),
        1 => i().prop_map(|hero| Gen::Dismiss { hero }),
        1 => i().prop_map(|name| Gen::Rename { name }),
        6 => (one_in(7), i(), prop_oneof![4 => Just(None), 1 => i().prop_map(Some)])
            .prop_map(|(stale, option, dismiss)| Gen::Resolve { stale, option, dismiss }),
        1 => Just(Gen::Abandon),
        2 => Just(Gen::Acknowledge),
        2 => any::<bool>().prop_map(Gen::AutoPick),
        1 => any::<bool>().prop_map(|duplicate| Gen::SetPolicy { duplicate }),
        1 => i().prop_map(Gen::SetSpeed),
        1 => any::<bool>().prop_map(Gen::SetOfflinePlan),
    ]
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => gen_strategy().prop_map(Step::Send),
        3 => (1u16..30).prop_map(|n| Step::Ticks { n, until_change: false }),
        2 => (300u16..3000).prop_map(|n| Step::Ticks { n, until_change: false }),
        3 => (1u16..3000).prop_map(|n| Step::Ticks { n, until_change: true }),
        1 => (0usize..4).prop_map(|option| Step::PlayOut { option }),
    ]
}

/// Most scripts start by founding a guild and entering Ragefire Chasm
/// (some with auto-pick on), so the random steps after them land in the
/// run phases often enough; the rest start from a new save.
fn script_strategy() -> impl Strategy<Value = (u64, Vec<Step>)> {
    let steps =
        (0u8..4, prop::collection::vec(step_strategy(), 1..48)).prop_map(|(start, steps)| {
            if start == 0 {
                return steps;
            }
            let rfc = pool()
                .dungeons
                .iter()
                .position(|d| d.as_str() == "dungeon:ragefire_chasm")
                .expect("content has Ragefire Chasm");
            let mut script = vec![
                // Index 0 is a valid creation (`Pool::heroes`).
                Step::Send(Gen::CreateHero {
                    hero: 0,
                    name: 0,
                    odd_look: false,
                }),
                // The starter-trait choice.
                Step::Send(Gen::Resolve {
                    stale: false,
                    option: 0,
                    dismiss: None,
                }),
                Step::Send(Gen::StartRun {
                    dungeon: rfc,
                    members: vec![0],
                    modifiers: vec![],
                }),
            ];
            if start == 2 {
                script.push(Step::PlayOut { option: 0 });
            }
            if start == 3 {
                // Auto-pick plays the run out and takes the default invite
                // policy, so later steps meet a summary and, after a clear,
                // a recruit that can be dismissed.
                script.push(Step::Send(Gen::AutoPick(true)));
                script.push(Step::Ticks {
                    n: 12_000,
                    until_change: false,
                });
            }
            script.extend(steps);
            script
        });
    // The master seed varies too: runs (and so recruits, loot, and level
    // ups) differ between scripts that send the same commands.
    (any::<u64>(), steps)
}

/// Turns a generated command into a real one against the game as it is.
fn resolve(game: &Game, g: &Gen) -> Command {
    let p = pool();
    let snap = game.snapshot();
    let roster: Vec<HeroId> = snap.roster.iter().map(|h| h.id).collect();
    let bank: Vec<ItemInstanceId> = snap.inventory.items.iter().map(|i| i.id).collect();
    let no_hero = HeroId(9_999);
    let no_item = ItemInstanceId(9_999);
    match g {
        Gen::CreateHero {
            hero,
            name,
            odd_look,
        } => {
            let (race, class, spec) = p.heroes[hero % p.heroes.len()].clone();
            let appearance = if *odd_look {
                Appearance {
                    gender: 9,
                    skin: 250,
                    face: 250,
                    hair_style: 250,
                    hair_color: 250,
                    facial_feature: 250,
                }
            } else {
                Appearance::default()
            };
            Command::CreateHero {
                name: NAMES[name % NAMES.len()].to_owned(),
                race,
                class,
                spec,
                appearance,
            }
        }
        Gen::StartRun {
            dungeon,
            members,
            modifiers,
        } => Command::StartRun {
            dungeon: pick(
                &p.dungeons,
                *dungeon,
                DungeonId::new("dungeon:nowhere").expect("id"),
            ),
            guild_members: members.iter().map(|&m| pick(&roster, m, no_hero)).collect(),
            modifiers: modifiers
                .iter()
                .map(|&m| {
                    pick(
                        &p.modifiers,
                        m,
                        ModifierId::new("modifier:none").expect("id"),
                    )
                })
                .collect(),
        },
        Gen::Equip { hero, item } => Command::Equip {
            hero: pick(&roster, *hero, no_hero),
            // Even indices name the newest bank item (often the one just
            // unequipped, which fits), odd ones any item.
            item: match bank.last() {
                Some(last) if item % 2 == 0 => *last,
                _ => pick(&bank, *item / 2, no_item),
            },
        },
        Gen::Unequip { hero, slot } => {
            let id = pick(&roster, *hero, no_hero);
            // Even indices name one of the hero's filled slots, odd ones
            // any slot (most of them empty).
            let worn: Vec<Slot> = snap
                .roster
                .iter()
                .find(|h| h.id == id)
                .map(|h| h.equipment.iter().map(|e| e.slot).collect())
                .unwrap_or_default();
            let slot = match worn.get((slot / 2) % worn.len().max(1)) {
                Some(s) if slot % 2 == 0 => *s,
                _ => SLOTS[slot % SLOTS.len()],
            };
            Command::Unequip { hero: id, slot }
        }
        Gen::Sell { item } => Command::SellItem {
            item: pick(&bank, *item, no_item),
        },
        Gen::Destroy { item } => Command::DestroyItem {
            item: pick(&bank, *item, no_item),
        },
        Gen::PickTalent {
            hero,
            talent,
            own_spec,
        } => {
            let id = pick(&roster, *hero, no_hero);
            // Mostly talents of the hero's own spec at a tier it has
            // pending, so a pick can actually be accepted.
            let content = db();
            let own: Vec<TalentId> = snap
                .roster
                .iter()
                .find(|h| h.id == id)
                .filter(|_| *own_spec)
                .map(|h| {
                    let prefix = h.spec.replacen("spec:", "talent:", 1);
                    p.talents
                        .iter()
                        .filter(|t| t.as_str().starts_with(&prefix))
                        .filter(|t| {
                            content
                                .by_id(*t)
                                .is_some_and(|d| h.pending_talent_tiers.contains(&d.tier))
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_else(|| p.talents.clone());
            Command::PickTalent {
                hero: id,
                talent: pick(&own, *talent, TalentId::new("talent:none").expect("id")),
            }
        }
        Gen::ChangeSpec { hero, spec } => Command::ChangeSpec {
            hero: pick(&roster, *hero, no_hero),
            spec: p.specs[spec % p.specs.len()].clone(),
        },
        Gen::Dismiss { hero } => {
            // Even indices name a hero that may be dismissed (a recruit),
            // odd ones anyone (the created hero is refused).
            let recruits: Vec<HeroId> = snap
                .roster
                .iter()
                .filter(|h| h.dismissable)
                .map(|h| h.id)
                .collect();
            let list = if hero % 2 == 0 && !recruits.is_empty() {
                &recruits
            } else {
                &roster
            };
            Command::DismissHero {
                hero: pick(list, hero / 2, no_hero),
            }
        }
        Gen::Rename { name } => Command::RenameGuild {
            name: NAMES[name % NAMES.len()].to_owned(),
        },
        Gen::Resolve {
            stale,
            option,
            dismiss,
        } => {
            let pending = game.pending_choice();
            let choice = match pending {
                Some(c) if !stale => c.id,
                Some(c) => ChoiceId(c.id.0 + 1),
                None => ChoiceId(9_999),
            };
            let options = pending.map_or(1, |c| c.options.len());
            Command::ResolveChoice {
                choice,
                // One past the last option is out of range.
                option: u8::try_from(option % (options + 1)).unwrap_or(u8::MAX),
                payload: dismiss.map(|d| ChoicePayload::Dismiss(pick(&roster, d, no_hero))),
            }
        }
        Gen::Abandon => Command::AbandonRun,
        Gen::Acknowledge => Command::AcknowledgeSummary,
        Gen::AutoPick(enabled) => Command::SetAutoPick { enabled: *enabled },
        Gen::SetPolicy { duplicate } => {
            let entry = KindPolicy {
                choice: ChoiceKind::BoonPick,
                rules: vec![],
            };
            let kinds = if *duplicate {
                vec![entry.clone(), entry]
            } else {
                vec![]
            };
            Command::SetPolicy {
                policy: Policy { kinds },
            }
        }
        Gen::SetSpeed(s) => Command::SetSpeed {
            speed: [Speed::X1, Speed::X2, Speed::X4][s % 3],
        },
        Gen::SetOfflinePlan(highest) => Command::SetOfflinePlan {
            plan: if *highest {
                OfflinePlan::HighestCleared
            } else {
                OfflinePlan::RepeatLast
            },
        },
    }
}

/// What a script sent, concretely: the replay of a generated script.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum Action {
    Apply(Command),
    /// How many times `tick()` was called.
    Ticks(u32),
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    results: Vec<Result<(), CommandError>>,
    event_hash: Digest,
    state_hash: Digest,
}

/// What the generated scripts reached, over the whole property run.
#[derive(Default)]
struct Coverage {
    /// Phases a command was sent in.
    phases: BTreeSet<Phase>,
    accepted: BTreeSet<CommandKind>,
    rejected: BTreeSet<CommandKind>,
    /// (kind, phase) pairs the matrix rejected.
    wrong_phase: BTreeSet<(CommandKind, Phase)>,
}

/// Sends one command and checks the `[SIM-003]`/`[SIM-031]` properties.
fn send(
    game: &mut Game,
    command: Command,
    events: &mut Vec<Event>,
    cov: &mut Coverage,
) -> Result<Result<(), CommandError>, TestCaseError> {
    let kind = command.kind();
    let phase = game.phase();
    let before = game.state_hash();
    let result = game.apply(command.clone());
    let emitted = game.drain_events();
    cov.phases.insert(phase);
    let valid_here = valid_phases(kind).contains(&phase);
    if !valid_here {
        prop_assert_eq!(
            &result,
            &Err(CommandError::WrongPhase {
                command: kind,
                phase
            }),
            "{:?} in {:?}",
            command,
            phase
        );
        cov.wrong_phase.insert((kind, phase));
    }
    match &result {
        Err(e) => {
            prop_assert_eq!(
                game.state_hash(),
                before,
                "rejected {:?} ({}) changed the state",
                command,
                e
            );
            prop_assert!(
                emitted.is_empty(),
                "rejected {:?} ({}) emitted {:?}",
                command,
                e,
                emitted
            );
            cov.rejected.insert(kind);
        }
        Ok(()) => {
            prop_assert!(valid_here, "{:?} accepted in {:?}", command, phase);
            cov.accepted.insert(kind);
        }
    }
    events.extend(emitted);
    Ok(result)
}

/// Ticks up to `n` times, checking the `[SIM-002]` pause on each tick;
/// returns how many times it called `tick()`.
fn ticks(
    game: &mut Game,
    n: u16,
    until_change: bool,
    events: &mut Vec<Event>,
) -> Result<u32, TestCaseError> {
    let start = game.phase();
    let mut called = 0;
    for _ in 0..n {
        called += 1;
        let paused = game.pending_choice().is_some() && !game.snapshot().settings.auto_pick;
        let before = paused.then(|| (game.state_hash(), game.now()));
        game.tick();
        let emitted = game.drain_events();
        if let Some((hash, now)) = before {
            prop_assert_eq!(game.state_hash(), hash, "a paused tick changed the state");
            prop_assert_eq!(game.now(), now, "a paused tick moved the clock");
            prop_assert!(emitted.is_empty(), "a paused tick emitted {:?}", emitted);
            // Nothing will change until a command arrives.
            break;
        }
        events.extend(emitted);
        if until_change && game.phase() != start {
            break;
        }
    }
    Ok(called)
}

/// Plays a generated script, checking every step; returns what it sent.
fn play(
    seed: u64,
    steps: &[Step],
    cov: &mut Coverage,
) -> Result<(Vec<Action>, Outcome), TestCaseError> {
    let mut game = Game::new(db(), seed);
    let mut events = Vec::new();
    let mut actions = Vec::new();
    let mut results = Vec::new();
    for step in steps {
        match step {
            Step::Ticks { n, until_change } => {
                let called = ticks(&mut game, *n, *until_change, &mut events)?;
                actions.push(Action::Ticks(called));
            }
            Step::Send(g) => {
                let command = resolve(&game, g);
                results.push(send(&mut game, command.clone(), &mut events, cov)?);
                actions.push(Action::Apply(command));
            }
            Step::PlayOut { option } => {
                for _ in 0..PLAY_OUT_STEPS {
                    if !matches!(
                        game.phase(),
                        Phase::Walking
                            | Phase::InCombat
                            | Phase::Rewarding
                            | Phase::AwaitingChoice
                            | Phase::FinishedChoice
                    ) {
                        break;
                    }
                    if let Some(choice) = game.pending_choice() {
                        let len = choice.options.len().max(1);
                        let wanted = option % len;
                        let pick = if choice.options.get(wanted).is_some_and(|o| o.enabled) {
                            wanted
                        } else {
                            choice.options.iter().position(|o| o.enabled).unwrap_or(0)
                        };
                        let command = Command::ResolveChoice {
                            choice: choice.id,
                            option: u8::try_from(pick).unwrap_or(u8::MAX),
                            payload: None,
                        };
                        results.push(send(&mut game, command.clone(), &mut events, cov)?);
                        actions.push(Action::Apply(command));
                    } else {
                        let called = ticks(&mut game, 3_000, true, &mut events)?;
                        actions.push(Action::Ticks(called));
                    }
                }
            }
        }
    }
    let outcome = Outcome {
        results,
        event_hash: event_hash(&events),
        state_hash: game.state_hash(),
    };
    Ok((actions, outcome))
}

/// Replays the concrete actions on a fresh game, no checks.
fn replay(seed: u64, actions: &[Action]) -> Outcome {
    let mut game = Game::new(db(), seed);
    let mut events = Vec::new();
    let mut results = Vec::new();
    for action in actions {
        match action {
            Action::Apply(command) => {
                results.push(game.apply(command.clone()));
                events.extend(game.drain_events());
            }
            Action::Ticks(n) => {
                for _ in 0..*n {
                    game.tick();
                    events.extend(game.drain_events());
                }
            }
        }
    }
    Outcome {
        results,
        event_hash: event_hash(&events),
        state_hash: game.state_hash(),
    }
}

fn cases() -> u32 {
    // Test-only knob for the nightly run (spec 12 §3.1), never sim code.
    #[allow(clippy::disallowed_methods)]
    let env = std::env::var("PROPTEST_CASES");
    env.ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_CASES)
}

// [TEST-011] [SIM-003] [SIM-031] [SIM-002] [SIM-001] [SIM-030] Random
// scripts over the command matrix: invalid commands return Err with an
// unchanged state hash and no events; a script replays to equal hashes.
// The scripts must also reach every phase and send every command kind both
// accepted and rejected, or the property says little.
#[test]
fn prop_command_matrix() {
    let config = Config {
        cases: cases(),
        ..Config::default()
    };
    let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &[7; 32]);
    let mut runner = TestRunner::new_with_rng(config, rng);
    let cov = RefCell::new(Coverage::default());
    let result = runner.run(&script_strategy(), |(seed, steps)| {
        let (actions, first) = play(seed, &steps, &mut cov.borrow_mut())?;
        let json = serde_json::to_string(&actions).expect("actions serialize");
        let parsed: Vec<Action> = serde_json::from_str(&json).expect("actions parse");
        prop_assert_eq!(&parsed, &actions);
        prop_assert_eq!(replay(seed, &parsed), first, "the replay diverged");
        Ok(())
    });
    if let Err(e) = result {
        panic!("{e}");
    }

    let cov = cov.into_inner();
    let all_phases: BTreeSet<Phase> = Phase::ALL.into_iter().collect();
    assert_eq!(cov.phases, all_phases, "phases no script sent a command in");
    let all_kinds: BTreeSet<CommandKind> = CommandKind::ALL.into_iter().collect();
    // ChangeSpec is reserved (spec 03 §5): it is never accepted.
    let acceptable: BTreeSet<CommandKind> = all_kinds
        .iter()
        .copied()
        .filter(|k| *k != CommandKind::ChangeSpec)
        .collect();
    assert_eq!(cov.accepted, acceptable, "kinds never accepted");
    // Settings with nothing to get wrong: valid in every phase, and every
    // value of their argument is legal.
    let never_wrong = [
        CommandKind::SetAutoPick,
        CommandKind::SetSpeed,
        CommandKind::SetOfflinePlan,
    ];
    let rejectable: BTreeSet<CommandKind> = all_kinds
        .iter()
        .copied()
        .filter(|k| !never_wrong.contains(k))
        .collect();
    assert_eq!(cov.rejected, rejectable, "kinds never rejected");
    // Every kind was refused by the matrix in at least one phase where it
    // is invalid (settings are valid everywhere).
    for kind in CommandKind::ALL {
        let invalid_somewhere = valid_phases(kind).len() < Phase::ALL.len();
        let seen = cov.wrong_phase.iter().any(|(k, _)| *k == kind);
        assert_eq!(seen, invalid_somewhere, "{kind:?}: WrongPhase coverage");
    }
}
