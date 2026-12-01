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
use idle_content::id::{AbilityId, ClassId, DungeonId, ModifierId, RaceId, SpecId, TalentId, kind};
use idle_content::policy::{PolicyRule, Predicate, Preference, check_rules};
use idle_content::progression::Slot;
use idle_content::run::BoonCategory;
use idle_sim::commands::{ChoicePayload, valid_phases};
use idle_sim::hash::event_hash;
use idle_sim::state::{
    Appearance, ChoiceId, HeroId, ItemInstanceId, KindPolicy, MissionId, OfflinePlan, Policy, Speed,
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
        // content/base with every boss kill dropping an ability book
        // (`book_drop_bp` 10000, issue #68), so `ApplyBook` can be accepted.
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
        let mut base = Vec::new();
        read_pack(
            std::path::Path::new(dir),
            std::path::Path::new(dir),
            &mut base,
        );
        for (path, bytes) in &mut base {
            if path == "tuning/loot.json" {
                let mut v: serde_json::Value = serde_json::from_slice(bytes).expect("loot json");
                v["items"][0]["book_drop_bp"] = serde_json::json!(10_000);
                *bytes = serde_json::to_vec(&v).expect("loot json");
            }
        }
        let files: Vec<(&str, &[u8])> = base
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect();
        let layers = [idle_content::PackSource {
            name: "base",
            files: &files,
        }];
        Arc::new(idle_content::load_layers(&layers).expect("content/base loads"))
    })
    .clone()
}

/// Every file under `dir`, as `(path relative to root, bytes)`, in path
/// order. Test-only: the sim never touches the filesystem ([ARCH-020]).
#[allow(clippy::disallowed_methods)]
fn read_pack(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("read pack dir")
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            read_pack(root, &path, out);
        } else {
            let rel = path
                .strip_prefix(root)
                .expect("under root")
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, std::fs::read(&path).expect("read pack file")));
        }
    }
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

const CHOICE_KINDS: [ChoiceKind; 7] = [
    ChoiceKind::BoonPick,
    ChoiceKind::EventDecision,
    ChoiceKind::Vendor,
    ChoiceKind::StarterTrait,
    ChoiceKind::Invite,
    ChoiceKind::OfflineRecruit,
    ChoiceKind::TalentPick,
];

/// Rule lists for `SetPolicy`: some fit every kind, some only a few, some
/// none (empty, a bp threshold out of range), so the command is both
/// accepted and refused.
fn policy_rules() -> Vec<Vec<PolicyRule>> {
    let rule = |prefer| PolicyRule {
        when: None,
        unless: None,
        prefer,
    };
    vec![
        vec![],
        vec![rule(Preference::FirstOption)],
        vec![rule(Preference::Decline)],
        vec![rule(Preference::Category(BoonCategory::Offense))],
        vec![rule(Preference::OptionTag("safe".into()))],
        vec![rule(Preference::AcceptBest), rule(Preference::QueueBest)],
        vec![PolicyRule {
            when: Some(Predicate {
                party_avg_hp_below_bp: Some(10_001),
                ..Predicate::default()
            }),
            ..rule(Preference::HighestWeight)
        }],
    ]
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
    /// A roster hero, one of its learned abilities (or one past them), and a
    /// book in the guild bank (even indices) or any item (issue #68).
    ApplyBook {
        hero: usize,
        ability: usize,
        item: usize,
    },
    /// A roster hero and a slot: even indices one whose worn item has a copy
    /// in the hero's bags, odd ones any slot (issue #71).
    MergeItem {
        hero: usize,
        slot: usize,
    },
    /// A board offer (or one past the board) and roster heroes (issue #61).
    StartMission {
        offer: usize,
        heroes: Vec<usize>,
    },
    Recall {
        mission: usize,
    },
    Collect {
        mission: usize,
    },
    /// A queued candidate (or one past the queue), accept or reject, and
    /// maybe a roster hero to dismiss (issue #65).
    Answer {
        hero: usize,
        accept: bool,
        dismiss: Option<usize>,
    },
    Resolve {
        stale: bool,
        option: usize,
        dismiss: Option<usize>,
    },
    Abandon,
    Acknowledge,
    AutoPick(bool),
    /// No kinds, or one kind (twice with `duplicate`) with the `rules`-th
    /// of `policy_rules()`, valid or not for that kind ([SIM-003]).
    SetPolicy {
        duplicate: bool,
        kind: usize,
        rules: usize,
    },
    SetSpeed(usize),
    SetOfflinePlan(bool),
    SetSkipCombat(bool),
    SetOfflineCap(u16),
    SetAutoEquip(bool),
    SetRepeatRuns(bool),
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
    /// An offline session of this many ticks, played to its end
    /// (`OfflineSession`), so the recruit queue fills (spec 07 §3.7).
    Offline(u32),
    /// Send one command of every kind in a row, so every phase a script
    /// reaches meets the whole `[SIM-031]` row set, invalid kinds included
    /// (short phases such as `Rewarding` and `FinishedChoice` are rarely
    /// hit by single sends).
    /// With `reach`, first tick (at most 3000 times, stopping at a pending
    /// choice) until that phase, so short run phases get swept too.
    Sweep {
        reach: Option<Phase>,
        gens: Vec<Gen>,
    },
    /// Play the run to its summary by hand: tick to the next phase change,
    /// answer each choice with option `option` or else the first enabled
    /// one, as the player would with auto-pick off. Stops at the summary
    /// (its invite left pending, so later steps meet `FinishedChoice`) and
    /// at once outside a run.
    PlayOut {
        option: usize,
    },
}

/// True one time in `n` (proptest's `weighted` takes a float, which the
/// float fence bans here too).
fn one_in(n: u8) -> impl Strategy<Value = bool> {
    (0..n).prop_map(|x| x == 0)
}

/// One strategy per command kind, with its weight in a random step: a
/// `Step::Sweep` sends one of each, a `Step::Send` one of them.
fn kind_strategies() -> Vec<(u32, BoxedStrategy<Gen>)> {
    let i = || 0usize..64;
    vec![
        // The hero pool is longer than 64 (the valid creations, then the
        // invalid ones), so its index needs a wider range to reach the tail.
        (
            4,
            (0usize..1024, i(), one_in(5))
                .prop_map(|(hero, name, odd_look)| Gen::CreateHero {
                    hero,
                    name,
                    odd_look,
                })
                .boxed(),
        ),
        (
            4,
            (
                i(),
                prop::collection::vec(i(), 0..7),
                prop::collection::vec(i(), 0..3),
            )
                .prop_map(|(dungeon, members, modifiers)| Gen::StartRun {
                    dungeon,
                    members,
                    modifiers,
                })
                .boxed(),
        ),
        (
            2,
            (i(), i())
                .prop_map(|(hero, item)| Gen::Equip { hero, item })
                .boxed(),
        ),
        (
            1,
            (i(), i())
                .prop_map(|(hero, slot)| Gen::Unequip { hero, slot })
                .boxed(),
        ),
        (1, i().prop_map(|item| Gen::Sell { item }).boxed()),
        (1, i().prop_map(|item| Gen::Destroy { item }).boxed()),
        (
            1,
            (i(), i(), any::<bool>())
                .prop_map(|(hero, talent, own_spec)| Gen::PickTalent {
                    hero,
                    talent,
                    own_spec,
                })
                .boxed(),
        ),
        (
            1,
            (i(), i())
                .prop_map(|(hero, spec)| Gen::ChangeSpec { hero, spec })
                .boxed(),
        ),
        (1, i().prop_map(|hero| Gen::Dismiss { hero }).boxed()),
        (1, i().prop_map(|name| Gen::Rename { name }).boxed()),
        (
            2,
            (i(), prop::collection::vec(i(), 0..5))
                .prop_map(|(offer, heroes)| Gen::StartMission { offer, heroes })
                .boxed(),
        ),
        (1, i().prop_map(|mission| Gen::Recall { mission }).boxed()),
        (1, i().prop_map(|mission| Gen::Collect { mission }).boxed()),
        (
            2,
            (
                i(),
                any::<bool>(),
                prop_oneof![3 => Just(None), 1 => i().prop_map(Some)],
            )
                .prop_map(|(hero, accept, dismiss)| Gen::Answer {
                    hero,
                    accept,
                    dismiss,
                })
                .boxed(),
        ),
        (
            6,
            (
                one_in(7),
                i(),
                prop_oneof![4 => Just(None), 1 => i().prop_map(Some)],
            )
                .prop_map(|(stale, option, dismiss)| Gen::Resolve {
                    stale,
                    option,
                    dismiss,
                })
                .boxed(),
        ),
        (1, Just(Gen::Abandon).boxed()),
        (2, Just(Gen::Acknowledge).boxed()),
        (2, any::<bool>().prop_map(Gen::AutoPick).boxed()),
        (
            1,
            (any::<bool>(), i(), i())
                .prop_map(|(duplicate, kind, rules)| Gen::SetPolicy {
                    duplicate,
                    kind,
                    rules,
                })
                .boxed(),
        ),
        (1, i().prop_map(Gen::SetSpeed).boxed()),
        (1, any::<bool>().prop_map(Gen::SetOfflinePlan).boxed()),
        (1, any::<bool>().prop_map(Gen::SetSkipCombat).boxed()),
        (1, (0u16..400).prop_map(Gen::SetOfflineCap).boxed()),
        (1, any::<bool>().prop_map(Gen::SetAutoEquip).boxed()),
        (1, any::<bool>().prop_map(Gen::SetRepeatRuns).boxed()),
        (
            1,
            (i(), i(), i())
                .prop_map(|(hero, ability, item)| Gen::ApplyBook {
                    hero,
                    ability,
                    item,
                })
                .boxed(),
        ),
        (
            1,
            (i(), i())
                .prop_map(|(hero, slot)| Gen::MergeItem { hero, slot })
                .boxed(),
        ),
    ]
}

fn gen_strategy() -> impl Strategy<Value = Gen> {
    prop::strategy::Union::new_weighted(kind_strategies())
}

/// One command of every kind. The kinds that can move the phase go last
/// (`AbandonRun` after `AcknowledgeSummary`), so the rest of the sweep is
/// sent in the phase the sweep started in.
fn sweep_strategy() -> impl Strategy<Value = Vec<Gen>> {
    // Indices into `kind_strategies`: hub management, settings, then
    // ResolveChoice, CreateHero, StartRun, AcknowledgeSummary, AbandonRun.
    const ORDER: [usize; 27] = [
        2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 25, 26, 17, 18, 19, 20, 21, 22, 23, 24, 14, 0, 1,
        16, 15,
    ];
    let mut kinds: Vec<Option<BoxedStrategy<Gen>>> = kind_strategies()
        .into_iter()
        .map(|(_, s)| Some(s))
        .collect();
    assert_eq!(kinds.len(), ORDER.len(), "a sweep sends every kind once");
    ORDER
        .iter()
        .map(|&k| kinds[k].take().expect("each kind once"))
        .collect::<Vec<_>>()
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => gen_strategy().prop_map(Step::Send),
        2 => (
            prop::sample::select(vec![
                None,
                Some(Phase::Walking),
                Some(Phase::InCombat),
                Some(Phase::Rewarding),
            ]),
            sweep_strategy(),
        )
            .prop_map(|(reach, gens)| Step::Sweep { reach, gens }),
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
        (0u8..5, prop::collection::vec(step_strategy(), 1..48)).prop_map(|(start, steps)| {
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
            if start == 4 {
                // Time away: the session plays runs and queues their best
                // random, so later steps meet a recruit queue to answer.
                script.push(Step::Offline(40_000));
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
        Gen::ApplyBook {
            hero,
            ability,
            item,
        } => {
            let id = pick(&roster, *hero, no_hero);
            let learned: Vec<AbilityId> = snap
                .roster
                .iter()
                .find(|h| h.id == id)
                .map(|h| {
                    h.abilities
                        .iter()
                        .filter_map(|a| AbilityId::new(&a.ability).ok())
                        .collect()
                })
                .unwrap_or_default();
            let content = db();
            let books: Vec<ItemInstanceId> = snap
                .inventory
                .items
                .iter()
                .filter(|i| i.holder.is_none())
                .filter(|i| {
                    content
                        .table::<kind::Item>()
                        .key_str(&i.item)
                        .is_some_and(|k| content.get(k).ability_book.is_some())
                })
                .map(|i| i.id)
                .collect();
            Command::ApplyBook {
                hero: id,
                ability: pick(
                    &learned,
                    *ability,
                    AbilityId::new("ability:none").expect("id"),
                ),
                item: if item % 2 == 0 {
                    pick(&books, item / 2, no_item)
                } else {
                    pick(&bank, item / 2, no_item)
                },
            }
        }
        Gen::MergeItem { hero, slot } => {
            // Even indices: a (hero, slot) whose worn item has a bag copy.
            let ready: Vec<(HeroId, Slot)> = snap
                .roster
                .iter()
                .flat_map(|h| {
                    h.equipment
                        .iter()
                        .filter(|e| {
                            snap.inventory
                                .items
                                .iter()
                                .any(|i| i.holder == Some(h.id) && i.item == e.item.item)
                        })
                        .map(|e| (h.id, e.slot))
                        .collect::<Vec<_>>()
                })
                .collect();
            match ready.get((hero / 2) % ready.len().max(1)) {
                Some(&(id, s)) if hero % 2 == 0 => Command::MergeItem { hero: id, slot: s },
                _ => Command::MergeItem {
                    hero: pick(&roster, *hero, no_hero),
                    slot: SLOTS[slot % SLOTS.len()],
                },
            }
        }
        Gen::Rename { name } => Command::RenameGuild {
            name: NAMES[name % NAMES.len()].to_owned(),
        },
        Gen::StartMission { offer, heroes } => {
            let offers: Vec<idle_content::id::MissionDefId> = snap
                .guild
                .iter()
                .flat_map(|g| g.mission_board.offers.iter())
                .map(|o| idle_content::id::Id::new(&o.def).expect("content id"))
                .collect();
            Command::StartMission {
                mission: pick(
                    &offers,
                    *offer,
                    idle_content::id::Id::new("mission:nowhere").expect("id"),
                ),
                heroes: heroes.iter().map(|&h| pick(&roster, h, no_hero)).collect(),
            }
        }
        Gen::Recall { mission } => {
            let active: Vec<MissionId> = snap
                .guild
                .iter()
                .flat_map(|g| g.missions.iter().map(|m| m.id))
                .collect();
            Command::RecallMission {
                mission: pick(&active, *mission, MissionId(9_999)),
            }
        }
        Gen::Collect { mission } => {
            let active: Vec<MissionId> = snap
                .guild
                .iter()
                .flat_map(|g| g.missions.iter().map(|m| m.id))
                .collect();
            Command::CollectMission {
                mission: pick(&active, *mission, MissionId(9_999)),
            }
        }
        Gen::Answer {
            hero,
            accept,
            dismiss,
        } => {
            let queued: Vec<HeroId> = snap
                .guild
                .iter()
                .flat_map(|g| g.pending_invites.iter().map(|c| c.hero.id))
                .collect();
            // Even dismiss indices name a hero that may be dismissed, odd
            // ones anyone.
            let recruits: Vec<HeroId> = snap
                .roster
                .iter()
                .filter(|h| h.dismissable)
                .map(|h| h.id)
                .collect();
            Command::AnswerCandidate {
                hero: pick(&queued, *hero, no_hero),
                accept: *accept,
                dismiss: dismiss.map(|d| {
                    let list = if d % 2 == 0 && !recruits.is_empty() {
                        &recruits
                    } else {
                        &roster
                    };
                    pick(list, d / 2, no_hero)
                }),
            }
        }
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
        Gen::SetPolicy {
            duplicate,
            kind,
            rules,
        } => {
            let sets = policy_rules();
            let entry = KindPolicy {
                choice: CHOICE_KINDS[kind % CHOICE_KINDS.len()],
                rules: sets[rules % sets.len()].clone(),
            };
            let kinds = match (*duplicate, rules % (sets.len() + 1)) {
                (true, _) => vec![entry.clone(), entry],
                (false, 0) => vec![],
                (false, _) => vec![entry],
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
        Gen::SetSkipCombat(enabled) => Command::SetSkipCombat { enabled: *enabled },
        Gen::SetOfflineCap(hours) => Command::SetOfflineCap { hours: *hours },
        Gen::SetAutoEquip(enabled) => Command::SetAutoEquip { enabled: *enabled },
        Gen::SetRepeatRuns(enabled) => Command::SetRepeatRuns { enabled: *enabled },
    }
}

/// What a script sent, concretely: the replay of a generated script.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum Action {
    Apply(Command),
    /// How many times `tick()` was called.
    Ticks(u32),
    /// An offline session of this many ticks, played to its end.
    Offline(u32),
}

/// Plays an offline session of `ticks` to its end and returns its events.
fn offline(game: &mut Game, ticks: u32) -> Vec<Event> {
    use idle_sim::offline::{OfflineConfig, OfflineSession};
    let mut session = OfflineSession::start(game, u64::from(ticks), OfflineConfig::default());
    while !session.simulate_chunk(game, 10_000) {}
    session.finish(game);
    game.drain_events()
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
    /// Error variants `CreateHero` was refused with, outside `WrongPhase`.
    create_refusals: BTreeSet<String>,
    /// `SetPolicy` answers seen: accepted, duplicate kind, invalid rules.
    policy_answers: BTreeSet<&'static str>,
    /// Phases a command was accepted in.
    accepted_in: BTreeSet<Phase>,
    /// (kind, phase) pairs the matrix rejected.
    wrong_phase: BTreeSet<(CommandKind, Phase)>,
}

/// [TEST-010] the spec 12 §3.2 invariants hold after `after` (a command or
/// a tick). Needs the `sim-debug` feature, which `just test` turns on.
/// `start` is [`step_start`] before the step and `events` what it emitted:
/// INV-IDS across the step and INV-EVENT-REF need them.
fn invariants(
    game: &Game,
    start: &StepStart,
    events: &[Event],
    after: &dyn std::fmt::Debug,
) -> Result<(), TestCaseError> {
    #[cfg(feature = "sim-debug")]
    {
        let mut broken = game.check_invariants();
        broken.extend(game.check_step(start, events));
        prop_assert!(broken.is_empty(), "after {:?}: {:?}", after, broken);
    }
    #[cfg(not(feature = "sim-debug"))]
    let _ = (game, start, events, after);
    Ok(())
}

/// What `Game::check_step` needs from before a step (`sim-debug` only).
#[cfg(feature = "sim-debug")]
type StepStart = idle_sim::invariants::StepStart;
#[cfg(not(feature = "sim-debug"))]
struct StepStart;

fn step_start(game: &Game) -> StepStart {
    #[cfg(feature = "sim-debug")]
    return game.step_start();
    #[cfg(not(feature = "sim-debug"))]
    {
        let _ = game;
        StepStart
    }
}

/// [SIM-003] [SIM-041] What `SetPolicy` must answer: a repeated kind
/// first, then the first content-rule problem of the first bad kind.
fn policy_verdict(policy: &Policy) -> Result<(), CommandError> {
    for (i, entry) in policy.kinds.iter().enumerate() {
        if policy.kinds[..i].iter().any(|e| e.choice == entry.choice) {
            return Err(CommandError::DuplicatePolicyKind(entry.choice));
        }
    }
    for entry in &policy.kinds {
        if let Some(problem) = check_rules(entry.choice, &entry.rules).into_iter().next() {
            return Err(CommandError::InvalidPolicy {
                kind: entry.choice,
                problem,
            });
        }
    }
    Ok(())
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
    let start = step_start(game);
    let result = game.apply(command.clone());
    let emitted = game.drain_events();
    invariants(game, &start, &emitted, &command)?;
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
    if let (Command::SetPolicy { policy }, true) = (&command, valid_here) {
        let expected = policy_verdict(policy);
        prop_assert_eq!(&result, &expected, "{:?}", command);
        cov.policy_answers.insert(match expected {
            Ok(()) => "accepted",
            Err(CommandError::DuplicatePolicyKind(_)) => "duplicate",
            Err(_) => "invalid",
        });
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
            if kind == CommandKind::CreateHero && valid_here {
                let name = format!("{e:?}");
                let variant = name.split(|c: char| !c.is_alphanumeric()).next();
                cov.create_refusals
                    .insert(variant.unwrap_or_default().to_owned());
            }
        }
        Ok(()) => {
            prop_assert!(valid_here, "{:?} accepted in {:?}", command, phase);
            cov.accepted.insert(kind);
            cov.accepted_in.insert(phase);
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
        let pending = game.pending_choice().map(|c| c.id);
        let must_pause = pending.is_some() && !game.snapshot().settings.auto_pick;
        // Hashing every tick is slow; only a pending choice needs it.
        let before = pending.map(|_| (game.state_hash(), game.now()));
        let step = step_start(game);
        game.tick();
        let emitted = game.drain_events();
        invariants(game, &step, &emitted, &"tick")?;
        let still_pending = before.filter(|_| game.pending_choice().map(|c| c.id) == pending);
        if must_pause {
            prop_assert!(still_pending.is_some(), "a paused tick resolved the choice");
        }
        // Time never passes while a choice stays pending: with auto-pick
        // off, or on with no policy decision, the tick is a no-op.
        if let Some((hash, now)) = still_pending {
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
            Step::Offline(n) => {
                events.extend(offline(&mut game, *n));
                actions.push(Action::Offline(*n));
            }
            Step::Sweep { reach, gens } => {
                if let Some(target) = reach {
                    let mut called = 0;
                    for _ in 0..3_000 {
                        if game.phase() == *target || game.pending_choice().is_some() {
                            break;
                        }
                        called += ticks(&mut game, 1, false, &mut events)?;
                    }
                    actions.push(Action::Ticks(called));
                }
                for g in gens {
                    let command = resolve(&game, g);
                    results.push(send(&mut game, command.clone(), &mut events, cov)?);
                    actions.push(Action::Apply(command));
                }
            }
            Step::PlayOut { option } => {
                for _ in 0..PLAY_OUT_STEPS {
                    if !matches!(
                        game.phase(),
                        Phase::Walking | Phase::InCombat | Phase::Rewarding | Phase::AwaitingChoice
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
            Action::Offline(n) => events.extend(offline(&mut game, *n)),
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
    // A set but malformed value fails loudly rather than running 256.
    env.ok().map_or(DEFAULT_CASES, |v| {
        v.trim()
            .parse()
            .unwrap_or_else(|_| panic!("PROPTEST_CASES={v:?} is not a case count"))
    })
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
        // proptest without `std` does not catch panics, so a sim panic on a
        // generated command would abort without shrinking or naming the
        // script; turn it into a test failure here.
        let case = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (actions, first) = play(seed, &steps, &mut cov.borrow_mut())?;
            let json = serde_json::to_string(&actions).expect("actions serialize");
            let parsed: Vec<Action> = serde_json::from_str(&json).expect("actions parse");
            prop_assert_eq!(&parsed, &actions);
            prop_assert_eq!(replay(seed, &parsed), first, "the replay diverged");
            Ok(())
        }));
        case.unwrap_or_else(|panic| {
            let msg = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("(non-string panic)");
            Err(TestCaseError::fail(format!("panicked: {msg}")))
        })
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
        CommandKind::SetSkipCombat,
        CommandKind::SetAutoEquip,
        CommandKind::SetRepeatRuns,
    ];
    let rejectable: BTreeSet<CommandKind> = all_kinds
        .iter()
        .copied()
        .filter(|k| !never_wrong.contains(k))
        .collect();
    assert_eq!(cov.rejected, rejectable, "kinds never rejected");
    // Valid and invalid commands in every phase (backlog 1.2.4): some
    // command was accepted in each phase, and every (kind, phase) pair the
    // matrix rejects was sent and refused with WrongPhase.
    assert_eq!(
        cov.accepted_in, all_phases,
        "phases no command was accepted in"
    );
    let invalid_pairs: BTreeSet<(CommandKind, Phase)> = CommandKind::ALL
        .into_iter()
        .flat_map(|k| Phase::ALL.into_iter().map(move |p| (k, p)))
        .filter(|(k, p)| !valid_phases(*k).contains(p))
        .collect();
    let missed: Vec<_> = invalid_pairs.difference(&cov.wrong_phase).collect();
    assert!(
        missed.is_empty(),
        "matrix-invalid pairs never sent: {missed:?}"
    );
    // Invalid creations by content, not only by name or look: the pool's
    // forbidden race/class pairs are reached.
    // SetPolicy is accepted and refused for each reason.
    assert_eq!(
        cov.policy_answers,
        BTreeSet::from(["accepted", "duplicate", "invalid"]),
        "SetPolicy answers"
    );
    for variant in ["ClassNotAllowed", "InvalidName", "InvalidAppearance"] {
        assert!(
            cov.create_refusals.contains(variant),
            "CreateHero never refused with {variant}: {:?}",
            cov.create_refusals
        );
    }
}
