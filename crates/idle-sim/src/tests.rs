//! Unit tests for the `Game` skeleton that need crate-private state: the
//! command matrix in every phase, pause, system order, snapshot purity,
//! autosave. The black-box determinism test is `tests/determinism.rs`.

use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::{ChoiceKind, Faction};
use idle_content::id::{ClassId, DungeonId, RaceId, SpecId, TalentId};
use idle_content::policy::{PolicyRule, Predicate, Preference, RuleProblem};
use idle_content::progression::Slot;
use idle_content::run::BoonCategory;

use super::*;
use crate::commands::{ChoicePayload, valid_phases};
use crate::state::{
    Appearance, ChoiceId, ChoiceOption, Guild, HeroId, ItemInstanceId, KindPolicy, Policy, Run,
    RunId, RunOutcome, RunPhase, Speed,
};

pub(crate) fn content() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
        Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
    })
    .clone()
}

/// A pack in memory: `(path relative to its root with '/', bytes)`.
type PackFiles = Vec<(String, Vec<u8>)>;

/// Every file under `dir`, sorted. Test-only: `ContentDb` is immutable, so
/// edited content is the on-disk pack changed in memory before
/// `load_layers`; sim code never touches the filesystem ([ARCH-020]).
#[allow(clippy::disallowed_methods)]
fn read_pack(root: &std::path::Path, dir: &std::path::Path, out: &mut PackFiles) {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            read_pack(root, &path, out);
        } else {
            let rel = path.strip_prefix(root).unwrap();
            let rel: Vec<_> = rel.iter().map(|c| c.to_string_lossy()).collect();
            out.push((rel.join("/"), std::fs::read(&path).unwrap()));
        }
    }
}

/// An [`edited_packs`] edit that empties every dungeon's `prelude_events`, for
/// unit tests that start at the walk: with auto-pick off the entrance event
/// (spec 06 §3.11, `[RUN-026]`) would wait as a choice, and its aura would
/// change what they measure. `run/tests/prepare.rs` tests the entrance event
/// on the shipped tables.
pub(crate) fn no_preludes(_: &str, v: &mut serde_json::Value) {
    if v["kind"] != "dungeon" {
        return;
    }
    for d in v["items"].as_array_mut().into_iter().flatten() {
        if let Some(d) = d.as_object_mut() {
            d.remove("prelude_events");
        }
    }
}

/// The packs at `dirs` (relative to the crate root), layered in order,
/// with `edit(path, json)` applied to every `.json` file first.
pub(crate) fn edited_packs(
    dirs: &[&str],
    edit: impl Fn(&str, &mut serde_json::Value),
) -> Arc<ContentDb> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let files: Vec<(String, PackFiles)> = dirs
        .iter()
        .map(|rel| {
            let dir = root.join(rel);
            let mut files = Vec::new();
            read_pack(&dir, &dir, &mut files);
            for (path, bytes) in &mut files {
                if !path.ends_with(".json") {
                    continue;
                }
                let mut v: serde_json::Value = serde_json::from_slice(bytes).unwrap();
                edit(path, &mut v);
                *bytes = serde_json::to_vec(&v).unwrap();
            }
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            (name, files)
        })
        .collect();
    let borrowed: Vec<Vec<(&str, &[u8])>> = files
        .iter()
        .map(|(_, f)| f.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect())
        .collect();
    let layers: Vec<idle_content::PackSource<'_>> = files
        .iter()
        .zip(&borrowed)
        .map(|((name, _), files)| idle_content::PackSource { name, files })
        .collect();
    Arc::new(idle_content::load_layers(&layers).expect("edited content loads"))
}

pub(crate) fn game() -> Game {
    Game::new(content(), 7)
}

fn choice(id: u64) -> Choice {
    Choice {
        id: ChoiceId(id),
        kind: ChoiceKind::BoonPick,
        context: None,
        options: vec![
            ChoiceOption {
                label: "a".into(),
                enabled: true,
                facts: Default::default(),
            },
            ChoiceOption {
                label: "b".into(),
                enabled: false,
                facts: Default::default(),
            },
        ],
    }
}

/// Puts `game` into `phase` by setting the state directly; the commands
/// that reach these phases arrive with later tasks.
pub(crate) fn put_in(game: &mut Game, phase: Phase) {
    let s = &mut game.state;
    s.guild = (phase != Phase::NoGuild).then(|| {
        let mut g = Guild::new("Test Company".into(), Faction::Horde, Tick::ZERO);
        let mut hero = crate::state::Hero::stand_in("spec:warrior.protection", 13);
        hero.id = HeroId(1);
        hero.race = RaceId::new("race:orc").unwrap();
        hero.faction = Faction::Horde;
        hero.origin = crate::state::Origin::Created;
        g.roster = vec![hero.id];
        g.heroes.insert(hero.id, hero);
        g
    });
    let run_phase = match phase {
        Phase::NoGuild | Phase::Hub | Phase::HubChoice => None,
        Phase::Walking => Some(RunPhase::Walking),
        Phase::InCombat => Some(RunPhase::InCombat),
        Phase::Rewarding => Some(RunPhase::Rewarding),
        Phase::AwaitingChoice => Some(RunPhase::AwaitingChoice(ChoiceId(1))),
        Phase::Finished | Phase::FinishedChoice => Some(RunPhase::Finished(RunOutcome::Cleared)),
    };
    s.run = run_phase.map(|phase| {
        let mut run = Run::new(
            RunId(1),
            DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            crate::rng::run_seed(s.master_seed, RunId(1)),
            Vec::new(),
            Tick::ZERO,
        );
        run.phase = phase;
        run.combat = None;
        run
    });
    let pending = matches!(
        phase,
        Phase::HubChoice | Phase::AwaitingChoice | Phase::FinishedChoice
    );
    s.pending_choice = pending.then(|| choice(1));
    assert_eq!(s.phase(), phase);
}

/// One well-formed command of each kind.
fn sample(kind: CommandKind) -> Command {
    match kind {
        CommandKind::CreateHero => Command::CreateHero {
            name: "Grom".into(),
            race: RaceId::new("race:orc").unwrap(),
            class: ClassId::new("class:warrior").unwrap(),
            spec: SpecId::new("spec:warrior.protection").unwrap(),
            appearance: Appearance::default(),
        },
        CommandKind::StartRun => Command::StartRun {
            dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            guild_members: vec![HeroId(1)],
            modifiers: vec![],
        },
        CommandKind::Equip => Command::Equip {
            hero: HeroId(1),
            item: ItemInstanceId(1),
        },
        CommandKind::Unequip => Command::Unequip {
            hero: HeroId(1),
            slot: Slot::Chest,
        },
        CommandKind::SellItem => Command::SellItem {
            item: ItemInstanceId(1),
        },
        CommandKind::DestroyItem => Command::DestroyItem {
            item: ItemInstanceId(1),
        },
        CommandKind::PickTalent => Command::PickTalent {
            hero: HeroId(1),
            talent: TalentId::new("talent:warrior.protection.t10a").unwrap(),
        },
        CommandKind::ApplyBook => Command::ApplyBook {
            hero: HeroId(1),
            ability: idle_content::id::AbilityId::new("ability:warrior.taunt").unwrap(),
            item: ItemInstanceId(1),
        },
        CommandKind::MergeItem => Command::MergeItem {
            hero: HeroId(1),
            slot: idle_content::progression::Slot::MainHand,
        },
        CommandKind::ChangeSpec => Command::ChangeSpec {
            hero: HeroId(1),
            spec: SpecId::new("spec:warrior.protection").unwrap(),
        },
        CommandKind::DismissHero => Command::DismissHero { hero: HeroId(1) },
        CommandKind::RenameGuild => Command::RenameGuild {
            name: "New Name".into(),
        },
        CommandKind::StartMission => Command::StartMission {
            mission: idle_content::id::MissionDefId::new("mission:bounty_board").unwrap(),
            heroes: vec![HeroId(1)],
        },
        CommandKind::RecallMission => Command::RecallMission {
            mission: crate::state::MissionId(1),
        },
        CommandKind::CollectMission => Command::CollectMission {
            mission: crate::state::MissionId(1),
        },
        CommandKind::AnswerCandidate => Command::AnswerCandidate {
            hero: HeroId(1),
            accept: true,
            dismiss: Some(HeroId(2)),
        },
        CommandKind::ResolveChoice => Command::ResolveChoice {
            choice: ChoiceId(1),
            option: 0,
            payload: Some(ChoicePayload::Dismiss(HeroId(1))),
        },
        CommandKind::AbandonRun => Command::AbandonRun,
        CommandKind::AcknowledgeSummary => Command::AcknowledgeSummary,
        CommandKind::SetAutoPick => Command::SetAutoPick { enabled: true },
        CommandKind::SetSkipCombat => Command::SetSkipCombat { enabled: true },
        CommandKind::SetOfflineCap => Command::SetOfflineCap { hours: 8 },
        CommandKind::SetAutoEquip => Command::SetAutoEquip { enabled: false },
        CommandKind::SetRepeatRuns => Command::SetRepeatRuns { enabled: true },
        CommandKind::SetPolicy => Command::SetPolicy {
            policy: Policy {
                kinds: vec![KindPolicy {
                    choice: ChoiceKind::Vendor,
                    rules: vec![first_option()],
                }],
            },
        },
        CommandKind::SetSpeed => Command::SetSpeed { speed: Speed::X4 },
        CommandKind::SetOfflinePlan => Command::SetOfflinePlan {
            plan: crate::state::OfflinePlan::HighestCleared,
        },
    }
}

// [SIM-031] the valid-command matrix, written out: rows are command kinds,
// columns are Phase::ALL (NoGuild Hub HubChoice Walking InCombat Rewarding
// AwaitingChoice Finished FinishedChoice).
#[test]
fn command_matrix_matches_spec() {
    let expected: &[(CommandKind, &str)] = &[
        (CommandKind::CreateHero, "X........"),
        (CommandKind::StartRun, ".X......."),
        (CommandKind::Equip, ".XX......"),
        (CommandKind::Unequip, ".XX......"),
        (CommandKind::SellItem, ".XX......"),
        (CommandKind::DestroyItem, ".XX......"),
        (CommandKind::PickTalent, ".XX......"),
        (CommandKind::ApplyBook, ".XX......"),
        (CommandKind::MergeItem, ".XX......"),
        (CommandKind::ChangeSpec, ".XX......"),
        (CommandKind::DismissHero, ".XX......"),
        (CommandKind::RenameGuild, ".XX......"),
        (CommandKind::StartMission, ".XX......"),
        (CommandKind::RecallMission, ".XX......"),
        (CommandKind::CollectMission, ".XX......"),
        (CommandKind::AnswerCandidate, ".XX......"),
        (CommandKind::ResolveChoice, "..X...X.X"),
        (CommandKind::AbandonRun, "...XXXX.."),
        (CommandKind::AcknowledgeSummary, ".......X."),
        (CommandKind::SetAutoPick, "XXXXXXXXX"),
        (CommandKind::SetPolicy, "XXXXXXXXX"),
        (CommandKind::SetSpeed, "XXXXXXXXX"),
        (CommandKind::SetOfflinePlan, "XXXXXXXXX"),
        (CommandKind::SetSkipCombat, "XXXXXXXXX"),
        (CommandKind::SetOfflineCap, "XXXXXXXXX"),
        (CommandKind::SetAutoEquip, "XXXXXXXXX"),
        (CommandKind::SetRepeatRuns, "XXXXXXXXX"),
    ];
    assert_eq!(
        expected.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        CommandKind::ALL
    );
    for (kind, row) in expected {
        let actual: String = Phase::ALL
            .iter()
            .map(|p| {
                if valid_phases(*kind).contains(p) {
                    'X'
                } else {
                    '.'
                }
            })
            .collect();
        assert_eq!(&actual, row, "{kind:?}");
        assert_eq!(sample(*kind).kind(), *kind);
    }
}

// [SIM-031] [SIM-003] apply enforces the matrix in every phase, and a
// rejected command leaves the state hash and the event buffer unchanged.
#[test]
fn apply_enforces_matrix_and_rejections_change_nothing() {
    for phase in Phase::ALL {
        for kind in CommandKind::ALL {
            let mut g = game();
            put_in(&mut g, phase);
            let before = g.state_hash();
            let result = g.apply(sample(kind));
            if valid_phases(kind).contains(&phase) {
                assert!(
                    !matches!(result, Err(CommandError::WrongPhase { .. })),
                    "{kind:?} in {phase:?}: {result:?}"
                );
            } else {
                assert_eq!(
                    result,
                    Err(CommandError::WrongPhase {
                        command: kind,
                        phase
                    })
                );
            }
            if result.is_err() {
                assert_eq!(g.state_hash(), before, "{kind:?} in {phase:?}");
                assert!(g.drain_events().is_empty());
            }
        }
    }
}

// [SIM-003] argument validation rejects without mutating.
#[test]
fn resolve_choice_validates_id_and_option() {
    let mut g = game();
    put_in(&mut g, Phase::AwaitingChoice);
    let before = g.state_hash();
    let resolve = |choice, option| Command::ResolveChoice {
        choice: ChoiceId(choice),
        option,
        payload: None,
    };
    assert_eq!(
        g.apply(resolve(2, 0)),
        Err(CommandError::NoSuchChoice(ChoiceId(2)))
    );
    assert_eq!(
        g.apply(resolve(1, 2)),
        Err(CommandError::NoSuchOption {
            choice: ChoiceId(1),
            option: 2
        })
    );
    // [RUN-012] a greyed option is listed but not accepted.
    assert_eq!(
        g.apply(resolve(1, 1)),
        Err(CommandError::OptionDisabled {
            choice: ChoiceId(1),
            option: 1
        })
    );
    assert_eq!(
        g.apply(Command::ResolveChoice {
            choice: ChoiceId(1),
            option: 0,
            payload: Some(ChoicePayload::Dismiss(HeroId(1))),
        }),
        Err(CommandError::UnexpectedPayload(ChoiceId(1)))
    );
    assert_eq!(g.state_hash(), before);
    assert!(g.drain_events().is_empty());
    g.apply(resolve(1, 0)).unwrap();
    assert_eq!(g.state().pending_choice, None);
}

// [SIM-003] a policy naming a choice kind twice is rejected whole.
#[test]
fn set_policy_rejects_duplicate_kinds() {
    let mut g = game();
    let before = g.state_hash();
    let entry = KindPolicy {
        choice: ChoiceKind::Invite,
        rules: vec![],
    };
    let policy = Policy {
        kinds: vec![entry.clone(), entry],
    };
    assert_eq!(
        g.apply(Command::SetPolicy { policy }),
        Err(CommandError::DuplicatePolicyKind(ChoiceKind::Invite))
    );
    assert_eq!(g.state_hash(), before);
}

fn first_option() -> PolicyRule {
    PolicyRule {
        when: None,
        unless: None,
        prefer: Preference::FirstOption,
    }
}

// [SIM-003] [SIM-041] SetPolicy is held to the content rules: no empty
// rule list, no preference that never fits the kind, no bp threshold above
// 10000. Each is rejected whole, before anything changes.
#[test]
fn set_policy_rejects_what_content_validation_rejects() {
    let hp = |bp| PolicyRule {
        when: Some(Predicate {
            party_avg_hp_below_bp: Some(bp),
            ..Predicate::default()
        }),
        ..first_option()
    };
    let gold = |bp| PolicyRule {
        unless: Some(Predicate {
            option_requires_gold_above_bp_of_balance: Some(bp),
            ..Predicate::default()
        }),
        ..first_option()
    };
    let prefer = |prefer| PolicyRule {
        prefer,
        ..first_option()
    };
    let cases: Vec<(ChoiceKind, Vec<PolicyRule>, RuleProblem)> = vec![
        (ChoiceKind::Vendor, vec![], RuleProblem::NoRules),
        (
            ChoiceKind::EventDecision,
            vec![first_option(), prefer(Preference::Decline)],
            RuleProblem::PreferDoesNotFit {
                rule: 1,
                prefer: Preference::Decline,
            },
        ),
        (
            ChoiceKind::OfflineRecruit,
            vec![prefer(Preference::QueueBest)],
            RuleProblem::PreferDoesNotFit {
                rule: 0,
                prefer: Preference::QueueBest,
            },
        ),
        (
            ChoiceKind::Invite,
            vec![prefer(Preference::Category(BoonCategory::Offense))],
            RuleProblem::PreferDoesNotFit {
                rule: 0,
                prefer: Preference::Category(BoonCategory::Offense),
            },
        ),
        (
            ChoiceKind::TalentPick,
            vec![prefer(Preference::AcceptBest)],
            RuleProblem::PreferDoesNotFit {
                rule: 0,
                prefer: Preference::AcceptBest,
            },
        ),
        // Only boon and event options carry tags (`OptionFacts::tags`).
        (
            ChoiceKind::Vendor,
            vec![prefer(Preference::OptionTag("safe".into()))],
            RuleProblem::PreferDoesNotFit {
                rule: 0,
                prefer: Preference::OptionTag("safe".into()),
            },
        ),
        (
            ChoiceKind::BoonPick,
            vec![hp(10_001)],
            RuleProblem::ThresholdOutOfRange {
                rule: 0,
                side: "when",
                field: "party_avg_hp_below_bp",
                bp: 10_001,
            },
        ),
        (
            ChoiceKind::EventDecision,
            vec![gold(u32::MAX)],
            RuleProblem::ThresholdOutOfRange {
                rule: 0,
                side: "unless",
                field: "option_requires_gold_above_bp_of_balance",
                bp: u32::MAX,
            },
        ),
    ];
    for (kind, rules, problem) in cases {
        let mut g = game();
        let before = g.state_hash();
        // A valid kind ahead of the bad one: the whole policy is refused.
        let policy = Policy {
            kinds: vec![
                KindPolicy {
                    choice: ChoiceKind::StarterTrait,
                    rules: vec![first_option()],
                },
                KindPolicy {
                    choice: kind,
                    rules: rules.clone(),
                },
            ],
        };
        assert_eq!(
            g.apply(Command::SetPolicy { policy }),
            Err(CommandError::InvalidPolicy { kind, problem }),
            "{kind:?} {rules:?}"
        );
        assert_eq!(g.state_hash(), before);
        assert!(g.drain_events().is_empty());
    }
    // The edges are in range, and every preference fits some kind.
    let mut g = game();
    let policy = Policy {
        kinds: vec![
            KindPolicy {
                choice: ChoiceKind::BoonPick,
                rules: vec![
                    hp(10_000),
                    gold(10_000),
                    prefer(Preference::Decline),
                    prefer(Preference::Category(BoonCategory::Healing)),
                    prefer(Preference::OptionTag("holy".into())),
                ],
            },
            KindPolicy {
                choice: ChoiceKind::Invite,
                rules: vec![
                    prefer(Preference::QueueBest),
                    prefer(Preference::AcceptBest),
                ],
            },
            KindPolicy {
                choice: ChoiceKind::EventDecision,
                rules: vec![
                    prefer(Preference::Avoid),
                    prefer(Preference::OptionTag("safe".into())),
                    prefer(Preference::HighestWeight),
                ],
            },
        ],
    };
    g.apply(Command::SetPolicy {
        policy: policy.clone(),
    })
    .unwrap();
    assert_eq!(g.snapshot().settings.policy, policy);
}

// [SIM-041] every shipped default policy passes the same check SetPolicy
// applies, so a player can set the defaults back.
#[test]
fn content_default_policies_pass_the_set_policy_check() {
    let content = content();
    let kinds: Vec<KindPolicy> = content
        .table::<idle_content::id::kind::Policy>()
        .iter()
        .map(|(_, def)| KindPolicy {
            choice: def.choice,
            rules: def.rules.clone(),
        })
        .collect();
    assert_eq!(kinds.len(), 8);
    game()
        .apply(Command::SetPolicy {
            policy: Policy { kinds },
        })
        .unwrap();
}

// Settings commands are accepted and change the state.
#[test]
fn settings_commands_apply() {
    let mut g = game();
    let before = g.state_hash();
    g.apply(Command::SetSpeed { speed: Speed::X2 }).unwrap();
    g.apply(Command::SetAutoPick { enabled: true }).unwrap();
    g.apply(Command::SetOfflinePlan {
        plan: crate::state::OfflinePlan::HighestCleared,
    })
    .unwrap();
    let s = g.snapshot().settings;
    assert_eq!((s.speed, s.auto_pick), (Speed::X2, true));
    assert_eq!(s.offline_plan, crate::state::OfflinePlan::HighestCleared);
    assert_ne!(g.state_hash(), before);
}

// [SIM-002] while a choice waits for the player, tick changes nothing and
// emits nothing.
#[test]
fn tick_is_a_no_op_while_awaiting_input() {
    let mut g = game();
    put_in(&mut g, Phase::AwaitingChoice);
    let before = g.state_hash();
    for _ in 0..50 {
        g.tick();
    }
    assert_eq!(g.state_hash(), before);
    assert_eq!(g.now(), Tick::ZERO);
    assert!(g.drain_events().is_empty());
}

// [SIM-010] the system order of spec 03 §3 lives in one table.
#[test]
fn system_order_matches_spec() {
    let names: Vec<&str> = SYSTEMS.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        ["clock", "policy", "run", "missions", "hub", "autosave"]
    );
    let mut g = game();
    g.tick();
    g.tick();
    assert_eq!(g.now(), Tick(2));
}

// [SIM-054] snapshot reads without mutating and resolves display strings.
#[test]
fn snapshot_is_pure_and_resolves_names() {
    let mut g = game();
    let empty = g.snapshot();
    assert_eq!(empty.phase, Phase::NoGuild);
    assert!(empty.guild.is_none() && empty.run.is_none() && empty.roster.is_empty());
    put_in(&mut g, Phase::Walking);
    let before = g.state_hash();
    let snap = g.snapshot();
    assert_eq!(g.state_hash(), before);
    assert_eq!(snap, g.snapshot());
    assert_eq!(snap.phase, Phase::Walking);
    assert_eq!(snap.roster.len(), 1);
    let run = snap.run.expect("run view");
    assert_eq!(run.dungeon, "dungeon:ragefire_chasm");
    assert_eq!(run.dungeon_name, "Ragefire Chasm");
}

// Tick step 5: autosave is due after the tuning interval; saving resets it
// and does not touch the state hash.
#[test]
fn autosave_due_after_interval() {
    let mut g = game();
    let interval = g.content().tuning().save.autosave_interval_ticks;
    for _ in 1..interval {
        g.tick();
    }
    assert!(!g.autosave_due());
    g.tick();
    assert!(g.autosave_due());
    let before = g.state_hash();
    g.mark_saved();
    assert!(!g.autosave_due());
    assert_eq!(g.state_hash(), before);
}

// [DOM-031] [SIM-051] the state is serde data and round-trips through JSON.
#[test]
fn state_round_trips_through_json() {
    let mut g = game();
    put_in(&mut g, Phase::FinishedChoice);
    let json = serde_json::to_string(g.state()).unwrap();
    let back: GameState = serde_json::from_str(&json).unwrap();
    assert_eq!(&back, g.state());
}
