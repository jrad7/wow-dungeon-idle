//! Policy tests: the rule semantics of `decide`, the content defaults,
//! totality over fuzzed choices, and the request → resolve path through
//! `Game` (player and auto-pick).

use idle_content::common::{ChoiceKind, Rarity, Role};
use idle_content::policy::{PolicyRule, Predicate, Preference};
use idle_content::run::{BoonCategory, Risk};

use super::*;
use crate::commands::Command;
use crate::events::EventKind;
use crate::rng::{Rng, Stream};
use crate::state::{CandidateFacts, KindPolicy, OptionAction, OptionFacts, Phase, Policy, Tick};
use crate::tests::{content, game, put_in};

const KINDS: [ChoiceKind; 7] = [
    ChoiceKind::BoonPick,
    ChoiceKind::EventDecision,
    ChoiceKind::Vendor,
    ChoiceKind::StarterTrait,
    ChoiceKind::Invite,
    ChoiceKind::OfflineRecruit,
    ChoiceKind::TalentPick,
];

fn opt(facts: OptionFacts) -> ChoiceOption {
    ChoiceOption {
        label: String::new(),
        enabled: true,
        facts,
    }
}

fn boon(category: BoonCategory, weight: u32, tags: &[&str]) -> ChoiceOption {
    opt(OptionFacts {
        category: Some(category),
        weight,
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        ..OptionFacts::default()
    })
}

fn decline() -> ChoiceOption {
    opt(OptionFacts {
        action: OptionAction::Decline,
        ..OptionFacts::default()
    })
}

fn recruit(action: OptionAction, rarity: Rarity, role_needed: bool, level: u8) -> ChoiceOption {
    opt(OptionFacts {
        action,
        candidate: Some(CandidateFacts {
            rarity,
            role_needed,
            level,
            trait_count: 1,
        }),
        ..OptionFacts::default()
    })
}

fn choice(kind: ChoiceKind, options: Vec<ChoiceOption>) -> Choice {
    Choice {
        id: ChoiceId(1),
        kind,
        options,
        context: None,
    }
}

/// The content default for `kind`, decided against `facts`.
fn default_pick(kind: ChoiceKind, options: Vec<ChoiceOption>, facts: &DecisionFacts) -> u8 {
    let g = game();
    decide(
        rules_for(&content(), &g.state, kind),
        &choice(kind, options),
        facts,
    )
}

fn full_party() -> DecisionFacts {
    DecisionFacts {
        party_roles: Some(vec![Role::Tank, Role::Healer, Role::Dps]),
        party_avg_hp_bp: Some(10_000),
        ..DecisionFacts::default()
    }
}

// [SIM-041] content ships at least one default rule for every choice kind.
#[test]
fn content_has_a_default_for_every_kind() {
    let g = game();
    for kind in KINDS {
        assert!(
            !rules_for(&content(), &g.state, kind).is_empty(),
            "{kind:?}"
        );
    }
}

// [SIM-040] spec 06 §3.10 boon defaults: cursed avoided unless safe, a missing
// role steers the category, a preference with no match falls through, and
// highest_weight breaks ties by the lowest index.
#[test]
fn boon_defaults_follow_spec_06() {
    use BoonCategory::*;
    let cursed = boon(Cursed, 900, &["cursed"]);
    // Full healthy party: offense wins over a heavier cursed boon.
    let slate = vec![
        cursed.clone(),
        boon(Defense, 50, &[]),
        boon(Offense, 10, &[]),
    ];
    assert_eq!(default_pick(ChoiceKind::BoonPick, slate, &full_party()), 2);
    // No healer: the healing boon.
    let no_healer = DecisionFacts {
        party_roles: Some(vec![Role::Tank, Role::Dps]),
        ..full_party()
    };
    let slate = vec![
        boon(Offense, 10, &[]),
        boon(Healing, 10, &[]),
        boon(Defense, 10, &[]),
    ];
    assert_eq!(
        default_pick(ChoiceKind::BoonPick, slate.clone(), &no_healer),
        1
    );
    // Low HP: defense.
    let hurt = DecisionFacts {
        party_avg_hp_bp: Some(5_999),
        ..full_party()
    };
    assert_eq!(default_pick(ChoiceKind::BoonPick, slate, &hurt), 2);
    // No offense offered: highest weight, ties to the lowest index.
    let slate = vec![
        boon(Utility, 30, &[]),
        boon(Defense, 70, &[]),
        boon(Utility, 70, &[]),
    ];
    assert_eq!(default_pick(ChoiceKind::BoonPick, slate, &full_party()), 1);
    // A safe cursed boon is not avoided.
    let slate = vec![boon(Utility, 1, &[]), boon(Cursed, 99, &["cursed", "safe"])];
    assert_eq!(default_pick(ChoiceKind::BoonPick, slate, &full_party()), 1);
}

// [SIM-041] spec 06 §3.10: avoid that would remove every option is ignored.
#[test]
fn avoiding_everything_is_ignored() {
    let slate = vec![
        boon(BoonCategory::Cursed, 1, &["cursed"]),
        boon(BoonCategory::Cursed, 5, &["cursed"]),
    ];
    assert_eq!(default_pick(ChoiceKind::BoonPick, slate, &full_party()), 1);
}

// [SIM-040] [RUN-012] [RUN-022] event defaults: high risk and costs above half
// the balance are avoided, safe is preferred, greyed options are skipped.
#[test]
fn event_defaults_follow_spec_06() {
    let event = |risk, cost: Option<u64>, tags: &[&str], enabled| ChoiceOption {
        label: String::new(),
        enabled,
        facts: OptionFacts {
            risk: Some(risk),
            gold_cost_copper: cost,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            ..OptionFacts::default()
        },
    };
    let facts = DecisionFacts {
        gold_copper: 1_000,
        ..full_party()
    };
    let options = vec![
        event(Risk::High, None, &["greedy"], true),
        event(Risk::Low, None, &["safe"], false),
        event(Risk::Low, Some(501), &["safe"], true),
        event(Risk::Medium, Some(500), &[], true),
        event(Risk::None, None, &["safe"], true),
    ];
    assert_eq!(
        default_pick(ChoiceKind::EventDecision, options.clone(), &facts),
        4
    );
    // Without the last option nothing safe is left: first remaining option.
    let options = options[..4].to_vec();
    assert_eq!(default_pick(ChoiceKind::EventDecision, options, &facts), 3);
}

// [SIM-040] spec 07 §3.7 invite defaults: a full roster declines, offline
// queues everything else (ADR-0024 (7)), and online a rare needed or an epic
// candidate is accepted by the ranking.
#[test]
fn invite_defaults_follow_spec_07() {
    use OptionAction::{Queue, Take};
    let options = || {
        vec![
            recruit(Take, Rarity::Rare, false, 20),
            recruit(Take, Rarity::Rare, true, 18),
            recruit(Take, Rarity::Rare, true, 19),
            recruit(Queue, Rarity::Uncommon, false, 20),
            recruit(Queue, Rarity::Rare, false, 15),
            decline(),
        ]
    };
    let mut facts = DecisionFacts::default();
    assert_eq!(default_pick(ChoiceKind::Invite, options(), &facts), 2);
    facts.roster_full = true;
    assert_eq!(default_pick(ChoiceKind::Invite, options(), &facts), 5);
    // Nothing rare and needed, nothing epic: online declines, offline queues.
    let plain = || {
        vec![
            recruit(Take, Rarity::Common, true, 20),
            recruit(Queue, Rarity::Common, true, 20),
            recruit(Queue, Rarity::Uncommon, false, 10),
            decline(),
        ]
    };
    let mut facts = DecisionFacts::default();
    assert_eq!(default_pick(ChoiceKind::Invite, plain(), &facts), 3);
    facts.offline = true;
    assert_eq!(default_pick(ChoiceKind::Invite, plain(), &facts), 2);
    // An epic is accepted even when no role needs it.
    let epic = || {
        vec![
            recruit(Take, Rarity::Epic, false, 10),
            recruit(Queue, Rarity::Epic, false, 10),
            decline(),
        ]
    };
    assert_eq!(
        default_pick(ChoiceKind::Invite, epic(), &DecisionFacts::default()),
        0
    );
    // Offline neither an epic nor a needed rare is accepted (ADR-0024 (7)),
    // and a full roster still declines.
    let mut facts = DecisionFacts {
        offline: true,
        ..DecisionFacts::default()
    };
    assert_eq!(default_pick(ChoiceKind::Invite, epic(), &facts), 1);
    assert_eq!(default_pick(ChoiceKind::Invite, options(), &facts), 4);
    // The rule order that lets a needed rare beat an unneeded epic online
    // (ADR-0010) is gone offline: one `queue_best` rule ranks them all, by
    // rarity first, and only the winner of the run is queued.
    let rare_or_epic = || {
        vec![
            recruit(Take, Rarity::Rare, true, 20),
            recruit(Take, Rarity::Epic, false, 10),
            recruit(Queue, Rarity::Rare, true, 20),
            recruit(Queue, Rarity::Epic, false, 10),
            decline(),
        ]
    };
    assert_eq!(
        default_pick(
            ChoiceKind::Invite,
            rare_or_epic(),
            &DecisionFacts::default()
        ),
        0
    );
    assert_eq!(default_pick(ChoiceKind::Invite, rare_or_epic(), &facts), 3);
    facts.roster_full = true;
    assert_eq!(default_pick(ChoiceKind::Invite, epic(), &facts), 2);
}

// [SIM-040] ADR-0010: `accept_best` ranks only the candidates its rule
// matched, so rule order is priority: a rare that fills a missing role
// (rule 2) beats an epic nobody needs (rule 3).
#[test]
fn accept_best_ranks_its_rules_match_set() {
    use OptionAction::Take;
    let options = vec![
        recruit(Take, Rarity::Rare, true, 20),
        recruit(Take, Rarity::Epic, false, 20),
        decline(),
    ];
    assert_eq!(
        default_pick(ChoiceKind::Invite, options, &DecisionFacts::default()),
        0
    );
}

// [SIM-040] a kind the player set replaces that kind's content default; other
// kinds keep theirs.
#[test]
fn player_rules_replace_the_kind_default() {
    let mut g = game();
    let mine = vec![PolicyRule {
        when: None,
        unless: None,
        prefer: Preference::Category(BoonCategory::Utility),
    }];
    g.state.settings.policy = Policy {
        kinds: vec![KindPolicy {
            choice: ChoiceKind::BoonPick,
            rules: mine.clone(),
        }],
    };
    let content = content();
    assert_eq!(rules_for(&content, &g.state, ChoiceKind::BoonPick), mine);
    assert_eq!(
        rules_for(&content, &g.state, ChoiceKind::Vendor),
        rules_for(&content, &game().state, ChoiceKind::Vendor)
    );
    // An empty rule list falls back to FirstOption over the enabled options.
    let mut c = choice(ChoiceKind::Vendor, vec![decline(), decline()]);
    c.options[0].enabled = false;
    assert_eq!(decide(&[], &c, &DecisionFacts::default()), 1);
    // A `when` on an option fact restricts what the preference can pick.
    let rule = PolicyRule {
        when: Some(Predicate {
            option_has_tag: Some("x".into()),
            ..Predicate::default()
        }),
        unless: None,
        prefer: Preference::FirstOption,
    };
    let c = choice(
        ChoiceKind::BoonPick,
        vec![
            boon(BoonCategory::Offense, 1, &[]),
            boon(BoonCategory::Offense, 1, &["x"]),
        ],
    );
    assert_eq!(decide(&[rule], &c, &DecisionFacts::default()), 1);
}

/// A random choice of `kind` with 1..=6 options, at least one enabled.
fn fuzzed(rng: &mut Rng, kind: ChoiceKind) -> (Choice, DecisionFacts) {
    const TAGS: [&str; 4] = ["cursed", "safe", "greedy", "crit"];
    use BoonCategory::*;
    let mut pick = |n: u32| rng.range(Stream::Misc, "test", 0..=n);
    let n = pick(5) + 1;
    let mut options: Vec<ChoiceOption> = (0..n)
        .map(|_| ChoiceOption {
            label: String::new(),
            enabled: pick(3) != 0,
            facts: OptionFacts {
                action: [
                    OptionAction::Take,
                    OptionAction::Decline,
                    OptionAction::Queue,
                ][pick(2) as usize],
                tags: TAGS
                    .iter()
                    .filter(|_| pick(2) == 0)
                    .map(|t| (*t).to_owned())
                    .collect(),
                category: [
                    None,
                    Some(Offense),
                    Some(Defense),
                    Some(Healing),
                    Some(Utility),
                    Some(Cursed),
                ][pick(5) as usize],
                risk: [
                    None,
                    Some(Risk::None),
                    Some(Risk::Low),
                    Some(Risk::Medium),
                    Some(Risk::High),
                ][pick(4) as usize],
                weight: pick(200),
                gold_cost_copper: (pick(1) == 0).then(|| u64::from(pick(2_000))),
                candidate: (pick(1) == 0).then(|| CandidateFacts {
                    rarity: [Rarity::Common, Rarity::Uncommon, Rarity::Rare, Rarity::Epic]
                        [pick(3) as usize],
                    role_needed: pick(1) == 0,
                    level: u8::try_from(pick(60)).unwrap(),
                    trait_count: u8::try_from(pick(3)).unwrap(),
                }),
                requires_dismiss: false,
            },
        })
        .collect();
    let forced = pick(n - 1) as usize;
    options[forced].enabled = true;
    let roles = [Role::Tank, Role::Healer, Role::Dps];
    let facts = DecisionFacts {
        party_roles: (pick(1) == 0)
            .then(|| roles.iter().copied().filter(|_| pick(1) == 0).collect()),
        party_avg_hp_bp: (pick(1) == 0).then(|| pick(10_000)),
        gold_copper: u64::from(pick(5_000)),
        roster_full: pick(1) == 0,
        offline: pick(1) == 0,
    };
    (choice(kind, options), facts)
}

// [SIM-040] [SIM-041] [RUN-022] policy totality: for every kind and fuzzed
// choices, the default policy picks an enabled option, the same one every
// time.
#[test]
fn default_policy_is_total_on_fuzzed_choices() {
    let content = content();
    let g = game();
    let mut rng = Rng::new(0x5EED);
    for kind in KINDS {
        let rules = rules_for(&content, &g.state, kind);
        for _ in 0..2_000 {
            let (c, facts) = fuzzed(&mut rng, kind);
            let i = decide(rules, &c, &facts);
            let option = c.options.get(usize::from(i)).expect("index in range");
            assert!(
                option.enabled,
                "{kind:?} picked greyed {i}: {c:?} {facts:?}"
            );
            assert_eq!(decide(rules, &c, &facts), i);
        }
    }
}

fn boon_slate() -> Vec<ChoiceOption> {
    vec![
        boon(BoonCategory::Defense, 10, &[]),
        boon(BoonCategory::Offense, 10, &[]),
        decline(),
    ]
}

// [SIM-002] a request pauses the run and emits ChoiceRequested; the player's
// answer emits ChoiceResolved { by: Player } and the run walks on.
#[test]
fn player_resolves_a_requested_choice() {
    let mut g = game();
    put_in(&mut g, Phase::Walking);
    g.state.pending_choice = None;
    let id = request(&mut g.ctx(), ChoiceKind::BoonPick, boon_slate(), None);
    assert_eq!(g.state.phase(), Phase::AwaitingChoice);
    assert_eq!(g.pending_choice().map(|c| c.id), Some(id));
    let before = g.state_hash();
    for _ in 0..10 {
        g.tick();
    }
    assert_eq!((g.now(), g.state_hash()), (Tick::ZERO, before));
    g.apply(Command::ResolveChoice {
        choice: id,
        option: 2,
        payload: None,
    })
    .unwrap();
    let kinds: Vec<EventKind> = g.drain_events().into_iter().map(|e| e.kind).collect();
    assert!(matches!(&kinds[0], EventKind::ChoiceRequested { choice } if choice.id == id));
    assert_eq!(
        kinds[1],
        EventKind::ChoiceResolved {
            choice: id,
            option: 2,
            by: ResolvedBy::Player
        }
    );
    assert_eq!(kinds.len(), 2);
    assert_eq!(g.state.phase(), Phase::Walking);
    assert!(g.pending_choice().is_none());
}

// [SIM-002] with auto-pick on, step 2 of the next tick resolves the choice by
// policy and the tick goes on.
#[test]
fn auto_pick_resolves_inside_the_tick() {
    let mut g = game();
    put_in(&mut g, Phase::Walking);
    g.state.pending_choice = None;
    g.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let id = request(&mut g.ctx(), ChoiceKind::BoonPick, boon_slate(), None);
    g.drain_events();
    g.tick();
    assert_eq!(g.now(), Tick(1));
    // The walk then goes on in the same tick (`WalkProgress`).
    let events: Vec<_> = g
        .drain_events()
        .into_iter()
        // The mission board's first draw (spec 07 §3.10) is not the walk's.
        .filter(|e| {
            !matches!(
                e.kind,
                EventKind::WalkProgress { .. } | EventKind::MissionBoardRefreshed { .. }
            )
        })
        .collect();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].tick, Tick(1));
    // The test run's party is empty: it lacks a healer (no healing boon on
    // the slate) and a tank, so the defense preference picks option 0.
    assert_eq!(
        events[0].kind,
        EventKind::ChoiceResolved {
            choice: id,
            option: 0,
            by: ResolvedBy::Policy
        }
    );
    assert_eq!(g.state.phase(), Phase::Walking);
}

// [SIM-002] auto-pick never lets time run past a choice it cannot resolve:
// with no enabled option the tick stays a no-op.
#[test]
fn auto_pick_without_a_valid_option_stays_paused() {
    let mut g = game();
    put_in(&mut g, Phase::AwaitingChoice);
    g.state.settings.auto_pick = true;
    for o in &mut g.state.pending_choice.as_mut().unwrap().options {
        o.enabled = false;
    }
    let before = g.state_hash();
    g.tick();
    assert_eq!((g.now(), g.state_hash()), (Tick::ZERO, before));
    assert!(g.drain_events().is_empty());
}
