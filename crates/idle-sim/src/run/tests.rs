//! Spec 06 §3.3–§3.4 tests (task 1.5.1): the walk, the encounter roll and
//! its statistics, pack choice by zone, boss and approach segments, Exit,
//! and what a fight carries into the next one. Content is `content/base`
//! plus the `tests/packs/combat` layer.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::Role;
use idle_content::id::{DungeonId, PackId, SpecId};
use idle_content::run::{BossNode, Node};

use super::walk;
use crate::Game;
use crate::combat::unit::{FightResult, UnitState};
use crate::events::{Event, EventKind};
use crate::rng::{Rng, Stream};
use crate::state::{PartyMember, RunOutcome, RunPhase, Tick, Vitals, WipeSite};

const RFC: &str = "dungeon:ragefire_chasm";

fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let layer = root.join("tests/packs/combat");
        Arc::new(idle_content::load_dirs(&[&base, &layer]).expect("base + combat layer loads"))
    })
    .clone()
}

fn member(spec: &str, level: u8) -> PartyMember {
    PartyMember {
        hero: None,
        spec: SpecId::new(spec).unwrap(),
        level,
        items: Vec::new(),
        talents: Vec::new(),
        traits: Vec::new(),
        vitals: None,
    }
}

/// Tank, healer, three damage dealers (the specs `content/base` has).
fn party(level: u8) -> Vec<PartyMember> {
    vec![
        member("spec:warrior.protection", level),
        member("spec:priest.holy", level),
        member("spec:mage.fire", level),
        member("spec:mage.fire", level),
        member("spec:warrior.protection", level),
    ]
}

/// A game with an RFC run just started.
fn started(seed: u64, level: u8) -> Game {
    let mut game = Game::new(db(), seed);
    start_in(&mut game, level);
    game
}

fn start_in(game: &mut Game, level: u8) {
    let dungeon = game
        .content
        .key(&DungeonId::new(RFC).unwrap())
        .expect("RFC");
    super::start(&mut game.ctx(), dungeon, party(level), None);
}

fn phase(game: &Game) -> RunPhase {
    game.state.run.as_ref().unwrap().phase.clone()
}

/// Ends the fight in progress as a victory with no damage done: the walk
/// statistics do not depend on how fights go.
fn win_instantly(game: &mut Game) {
    let run = game.state.run.as_mut().unwrap();
    let combat = run.combat.as_mut().unwrap();
    combat.result = Some(FightResult::Victory);
    run.phase = RunPhase::Rewarding;
}

/// Walks a run to its end with every fight won on the spot; returns the
/// random fights and the walk ticks taken, and every event.
fn walk_only(game: &mut Game) -> (u32, u32, Vec<Event>) {
    let mut random = 0;
    let mut ticks = 0;
    let mut events = Vec::new();
    while !matches!(phase(game), RunPhase::Finished(_)) {
        game.tick();
        ticks += 1;
        assert!(ticks < 10_000, "the walk never ends");
        if phase(game) == RunPhase::InCombat {
            if game
                .state
                .run
                .as_ref()
                .unwrap()
                .combat
                .as_ref()
                .unwrap()
                .site
                == WipeSite::Random
            {
                random += 1;
            }
            win_instantly(game);
        }
        events.extend(game.drain_events());
    }
    (random, ticks, events)
}

// [RUN-004] [RUN-005] [RUN-021] Over 10 000 fuzzed walks of one long
// encounter segment, no fight comes before `min_steps_between_fights` and
// every gap ends by `max_steps_between_fights`; below `min` the roll draws
// nothing.
#[test]
fn encounter_roll_obeys_min_max_and_cap() {
    let db = db();
    let t = &db.tuning().run;
    let mut rng = Rng::new(11);
    rng.begin_run(11);
    let mut gaps = 0u64;
    let mut sum = 0u64;
    for _ in 0..10_000 {
        let mut steps = 0;
        loop {
            steps += 1;
            if walk::roll(t, &mut rng, steps) {
                break;
            }
            assert!(steps < t.max_steps_between_fights);
        }
        assert!(steps >= t.min_steps_between_fights, "fight after {steps}");
        assert!(steps <= t.max_steps_between_fights, "fight after {steps}");
        gaps += 1;
        sum += u64::from(steps);
    }
    // Spec 06 §3.3: "a fight roughly every 9–12 s of walking".
    let mean = sum / gaps;
    assert!((80..=110).contains(&mean), "mean gap {mean} ticks");

    let mut quiet = Rng::new(3);
    quiet.begin_run(3);
    let before = quiet.clone();
    for steps in 0..t.min_steps_between_fights {
        assert!(!walk::roll(t, &mut quiet, steps));
    }
    assert_eq!(quiet, before, "no draw below min_steps");
    assert!(walk::roll(t, &mut quiet, t.max_steps_between_fights));
    assert_eq!(quiet, before, "no draw at max_steps: the fight is certain");
}

// Done (1.5.1): encounter rate statistics within the tuning band. ADR-0009:
// with the shipped RFC layout and `tuning/run.json` the walk averages
// ≈12.5 trash fights (11–15); 2000 seeded runs land in 12–13 on average,
// and every run walks exactly its 1 650 segment ticks (plus one reward
// tick per fight).
#[test]
fn rfc_trash_fight_rate_within_band() {
    let walk_ticks: u32 = db()
        .by_id(&DungeonId::new(RFC).unwrap())
        .unwrap()
        .segments
        .iter()
        .map(|s| s.length_ticks)
        .sum();
    let runs = 2000u32;
    let mut total = 0;
    let (mut lo, mut hi) = (u32::MAX, 0);
    for seed in 0..u64::from(runs) {
        let mut game = started(seed, 15);
        let (random, ticks, events) = walk_only(&mut game);
        // One reward tick per fight, and one more tick for a node reached
        // after a fight on its segment's last tick (rare).
        let fights = events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::CombatStarted { .. }))
            .count();
        let extra = ticks - walk_ticks - u32::try_from(fights).unwrap();
        assert!(extra <= 3, "{ticks} ticks, {fights} fights");
        total += random;
        lo = lo.min(random);
        hi = hi.max(random);
    }
    let mean_x100 = total * 100 / runs;
    assert!(
        (1200..=1300).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per RFC run"
    );
    println!("RFC trash fights: mean {mean_x100}/100, range {lo}..={hi} over {runs} runs");
    assert!(lo >= 8 && hi <= 17, "range {lo}..={hi}");
}

// [RUN-003] ADR-0009: every walk tick adds exactly 1 progress; in an
// `encounters: false` segment `steps_since_fight` is 0 on every tick, so
// the first encounter segment cannot fight in its first
// `min_steps_between_fights` ticks.
#[test]
fn steps_reset_in_encounter_free_segments() {
    let db = db();
    let t = &db.tuning().run;
    for seed in 0..50 {
        let mut game = started(seed, 15);
        let mut last = 0;
        for tick in 1..=150 {
            game.tick();
            let run = game.state.run.as_ref().unwrap();
            assert_eq!(run.steps_since_fight, 0);
            if tick < 150 {
                assert_eq!(run.progress_ticks, last + 1);
                last = run.progress_ticks;
            }
        }
        let run = game.state.run.as_ref().unwrap();
        assert_eq!((run.segment_index, run.progress_ticks), (1, 0));
        for _ in 0..t.min_steps_between_fights - 1 {
            game.tick();
            assert_eq!(phase(&game), RunPhase::Walking);
        }
    }
}

// [SIM-020] Review of 1.2.2: the run seed is `run_seed(master_seed, id)`
// and the per-run streams restart from it, so the same run draws the same
// encounters whatever was drawn before it.
#[test]
fn same_run_seed_same_encounters_whatever_came_before() {
    let mut a = Game::new(db(), 99);
    let mut b = Game::new(db(), 99);
    for _ in 0..37 {
        b.state.rng.roll_bp(Stream::Encounter, "noise");
        b.state.rng.roll_bp(Stream::Combat, "noise");
    }
    start_in(&mut a, 15);
    start_in(&mut b, 15);
    let ra = a.state.run.as_ref().unwrap();
    assert_eq!(
        ra.seed,
        crate::rng::run_seed(99, ra.id),
        "Run.seed = run_seed(master_seed, run_id)"
    );
    let (fa, _, ea) = walk_only(&mut a);
    let (fb, _, eb) = walk_only(&mut b);
    assert_eq!(fa, fb);
    let packs = |events: &[Event]| -> Vec<(Tick, String)> {
        events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::CombatStarted { pack, .. } => Some((e.tick, pack.clone())),
                _ => None,
            })
            .collect()
    };
    assert_eq!(packs(&ea), packs(&eb));
    assert!(packs(&ea).len() > 4);
}

// [RUN-006] [RUN-018] Random packs come from the segment zone's slice of
// the pack table; the walk announces the run, each segment, and each node.
#[test]
fn packs_follow_the_zone_and_segments_are_announced() {
    let db = db();
    let def = db.by_id(&DungeonId::new(RFC).unwrap()).unwrap();
    for seed in 0..40 {
        let mut game = started(seed, 15);
        let mut events = game.drain_events();
        assert!(matches!(events[0].kind, EventKind::RunStarted { .. }));
        let (_, _, rest) = walk_only(&mut game);
        events.extend(rest);
        let mut zone = String::new();
        let mut entered = Vec::new();
        let mut nodes = Vec::new();
        for e in &events {
            match &e.kind {
                EventKind::SegmentEntered { index, zone: z } => {
                    assert_eq!(&def.segments[usize::from(*index)].zone, z);
                    zone = z.clone();
                    entered.push(*index);
                }
                EventKind::NodeReached { index, .. } => nodes.push(*index),
                EventKind::CombatStarted { pack, .. } if pack.starts_with("pack:rfc.") => {
                    let id = PackId::new(pack).unwrap();
                    let boss = def
                        .segments
                        .iter()
                        .any(|s| s.node == Some(Node::Boss(BossNode::Single(id.clone()))));
                    if !boss {
                        let entry = def.pack_table.iter().find(|p| p.pack == id).unwrap();
                        assert!(entry.zones.contains(&zone), "{pack} in {zone}");
                    }
                }
                _ => {}
            }
        }
        let all: Vec<u16> = (0..u16::try_from(def.segments.len()).unwrap()).collect();
        assert_eq!(entered, all);
        let with_node: Vec<u16> = all
            .iter()
            .copied()
            .filter(|&i| def.segments[usize::from(i)].node.is_some())
            .collect();
        assert_eq!(nodes, with_node);
        assert_eq!(
            phase(&game),
            RunPhase::Finished(RunOutcome::Cleared),
            "Exit clears the run"
        );
    }
}

// [RUN-007] A boss node fights its pack on arrival whatever
// `steps_since_fight` says, as a boss site; the segment is left only after
// the fight is won.
#[test]
fn boss_node_always_fights_its_pack() {
    let mut game = started(5, 15);
    game.drain_events();
    {
        let run = game.state.run.as_mut().unwrap();
        run.segment_index = 3; // oggleflint_approach, 60 ticks
        run.progress_ticks = 59;
        run.steps_since_fight = 0;
    }
    game.tick();
    let events = game.drain_events();
    let kinds: Vec<_> = events.iter().map(|e| &e.kind).collect();
    assert_eq!(
        kinds[0],
        &EventKind::WalkProgress {
            index: 3,
            progress_bp: 10_000
        }
    );
    assert!(matches!(kinds[1], EventKind::NodeReached { index: 3, .. }));
    assert!(
        matches!(kinds[2], EventKind::CombatStarted { pack, .. } if pack == "pack:rfc.oggleflint")
    );
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.phase, RunPhase::InCombat);
    assert_eq!(run.combat.as_ref().unwrap().site, WipeSite::Boss);
    assert_eq!(run.segment_index, 3);
    win_instantly(&mut game);
    game.tick();
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(
        (run.segment_index, run.progress_ticks, &run.phase),
        (4, 0, &RunPhase::Walking)
    );
    assert!(run.combat.is_none(), "the finished fight is dropped");
    assert!(game.drain_events().iter().any(|e| e.kind
        == EventKind::SegmentEntered {
            index: 4,
            zone: "troggs".into()
        }));
}

// Spec 06 §3.3: an encounter on a segment's last tick fights first; the
// node is reached on the walk tick after the fight, with no extra progress
// or roll.
#[test]
fn encounter_on_the_last_tick_reaches_the_node_after_the_fight() {
    let db = db();
    let t = &db.tuning().run;
    let mut game = started(5, 15);
    {
        let run = game.state.run.as_mut().unwrap();
        run.segment_index = 7; // searing_blade_camp, 220 ticks, event node
        run.progress_ticks = 219;
        run.steps_since_fight = t.max_steps_between_fights - 1;
    }
    game.drain_events();
    game.tick();
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.phase, RunPhase::InCombat);
    assert_eq!((run.segment_index, run.progress_ticks), (7, 220));
    assert!(
        !game
            .drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::NodeReached { .. }))
    );
    win_instantly(&mut game);
    game.tick(); // rewards: back to walking
    assert_eq!(phase(&game), RunPhase::Walking);
    game.tick(); // the node
    let run = game.state.run.as_ref().unwrap();
    assert_eq!((run.segment_index, run.progress_ticks), (8, 0));
    let events = game.drain_events();
    assert!(matches!(
        events[0].kind,
        EventKind::NodeReached {
            index: 7,
            node: Node::Event(None)
        }
    ));
}

// Spec 04 §3.9 / review of 1.4.4: a won fight leaves each hero's HP and
// resource on the party; the next fight starts from them (Rage from
// `rage_start`), a dead hero stays dead, and a fled one is a survivor.
#[test]
fn vitals_carry_into_the_next_fight() {
    let db = db();
    let mut game = started(8, 15);
    game.state.run.as_mut().unwrap().party[1].vitals = Some(Vitals {
        hp: 37,
        hp_max: 999,
        resource: 12,
        dead: false,
    });
    game.state.run.as_mut().unwrap().party[2].vitals = Some(Vitals {
        hp: 0,
        hp_max: 999,
        resource: 0,
        dead: true,
    });
    game.state.run.as_mut().unwrap().party[0].vitals = Some(Vitals {
        hp: 1_000_000,
        hp_max: 999,
        resource: 99,
        dead: false,
    });
    let pack = db.key(&PackId::new("pack:test.dummy").unwrap()).unwrap();
    super::encounter::fight(&mut game.ctx(), pack, super::encounter::Kind::Random);
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    let u = &combat.units;
    assert_eq!((u[1].hp, u[1].resource), (37, 12), "priest carries mana");
    assert_eq!((u[2].hp, u[2].state), (0, UnitState::Dead));
    assert_eq!(u[0].hp, u[0].hp_max(), "HP at most max");
    assert_eq!(u[0].resource, db.tuning().combat.rage_start);
    let spawns = game
        .drain_events()
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::CombatStarted { units, .. } => Some(units),
            _ => None,
        })
        .unwrap();
    assert_eq!(spawns[1].hp, 37, "CombatStarted carries the carried HP");

    // After the fight ends, its units' state goes back to the party.
    {
        let run = game.state.run.as_mut().unwrap();
        let c = run.combat.as_mut().unwrap();
        c.units[3].hp = 50;
        c.units[4].state = UnitState::Fled;
        c.units[4].hp = 20;
    }
    win_instantly(&mut game);
    game.tick();
    let run = game.state.run.as_ref().unwrap();
    let v = |i: usize| run.party[i].vitals.unwrap();
    assert_eq!((v(3).hp, v(3).dead), (50, false));
    assert_eq!((v(4).hp, v(4).dead), (20, false), "fled = survivor");
    assert!(v(2).dead);
}

// Spec 06 §3.4: a `Boss(Sequence)` fights its packs back to back, with no
// restore or resurrection between them (`Combat.no_restore`), and the node
// is left after the last one.
#[test]
fn boss_sequence_fights_back_to_back_without_restore() {
    let db = db();
    let mut game = started(4, 15);
    let dummy = PackId::new("pack:test.dummy").unwrap();
    {
        let run = game.state.run.as_mut().unwrap();
        run.segment_index = 3;
        run.at_node = true;
        run.sequence_left = vec![dummy.clone(), dummy.clone()];
    }
    let pack = db.key(&dummy).unwrap();
    super::encounter::fight(&mut game.ctx(), pack, super::encounter::Kind::Boss);
    let fights = |g: &Game| g.state.run.as_ref().unwrap().fights;
    assert_eq!(fights(&game), 1);
    for (left, restore) in [(1, false), (0, true)] {
        // `fight` took no pack off the list; `rewards` does.
        let run = game.state.run.as_mut().unwrap();
        assert!(run.combat.as_ref().unwrap().no_restore);
        run.combat.as_mut().unwrap().units[0].hp = 10;
        win_instantly(&mut game);
        game.tick();
        let run = game.state.run.as_ref().unwrap();
        assert_eq!(run.phase, RunPhase::InCombat);
        assert_eq!(run.sequence_left.len(), left);
        let c = run.combat.as_ref().unwrap();
        assert_eq!(c.units[0].hp, 10, "no restore between packs");
        assert_eq!(c.site, WipeSite::Boss);
        assert_eq!(c.no_restore, !restore);
    }
    win_instantly(&mut game);
    game.tick();
    let run = game.state.run.as_ref().unwrap();
    assert_eq!((run.segment_index, &run.phase), (4, &RunPhase::Walking));
    assert_eq!(fights(&game), 3);
}

// Review of 1.2.3: the policy sees the run's party roles and its mean HP.
#[test]
fn policy_facts_see_the_party() {
    let mut game = started(1, 15);
    let facts = crate::policy::facts(&game.content, &game.state);
    let roles = facts.party_roles.unwrap();
    assert_eq!(
        roles,
        [Role::Tank, Role::Healer, Role::Dps, Role::Dps, Role::Tank]
    );
    assert_eq!(facts.party_avg_hp_bp, Some(10_000));
    let party = &mut game.state.run.as_mut().unwrap().party;
    party[0].vitals = Some(Vitals {
        hp: 50,
        hp_max: 100,
        resource: 0,
        dead: false,
    });
    party[1].vitals = Some(Vitals {
        hp: 0,
        hp_max: 100,
        resource: 0,
        dead: true,
    });
    let facts = crate::policy::facts(&game.content, &game.state);
    // (5000 + 3 × 10000) / 4 living members.
    assert_eq!(facts.party_avg_hp_bp, Some(8750));
    let none = crate::policy::facts(&game.content, &Game::new(db(), 1).state);
    assert_eq!((none.party_roles, none.party_avg_hp_bp), (None, None));
}

// Done (1.5.1): property "run terminates within max ticks". Real fights,
// a level-15 party: every seeded RFC run ends (cleared or wiped) within
// 3 × the top of `target_run_ticks`.
#[test]
fn run_terminates_within_max_ticks() {
    let db = db();
    let max = u64::from(db.tuning().run.target_run_ticks[1]) * 3;
    let mut cleared = 0;
    let mut longest = 0;
    for seed in 0..12 {
        let mut game = started(seed, 15);
        let start = game.now();
        while !matches!(phase(&game), RunPhase::Finished(_)) {
            game.tick();
            assert!(
                game.now().since(start) <= max,
                "seed {seed}: run still {:?} after {max} ticks",
                phase(&game)
            );
        }
        longest = longest.max(game.now().since(start));
        if phase(&game) == RunPhase::Finished(RunOutcome::Cleared) {
            cleared += 1;
        }
        game.drain_events();
    }
    println!("RFC level 15: {cleared}/12 cleared, longest {longest} ticks");
    assert!(cleared > 0, "no seeded run cleared RFC");
}

// [SIM-053] Review of 1.5.1: spec 03 §7 lists `WalkProgress { index,
// progress_bp }` and spec 10 `[PRES-024]` paces the walk by it. Every walk
// tick that adds progress emits exactly one, in the tick's segment, and the
// segment's last walk tick reads 10 000 bp.
#[test]
fn every_walk_tick_emits_one_walk_progress() {
    let db = db();
    let def = db.by_id(&DungeonId::new(RFC).unwrap()).unwrap();
    let mut game = started(5, 15);
    game.drain_events();
    let (_, _, events) = walk_only(&mut game);
    let mut per_tick = std::collections::BTreeMap::new();
    let mut last: Option<(u16, u16)> = None;
    let mut done = Vec::new();
    for e in &events {
        if let EventKind::WalkProgress { index, progress_bp } = e.kind {
            *per_tick.entry(e.tick).or_insert(0u32) += 1;
            if let Some((i, bp)) = last
                && i == index
            {
                assert!(progress_bp > bp, "progress moves forward");
            }
            if progress_bp == 10_000 {
                done.push(index);
            }
            last = Some((index, progress_bp));
        }
    }
    assert!(per_tick.values().all(|&n| n == 1), "at most one per tick");
    let walk_ticks: u32 = def.segments.iter().map(|s| s.length_ticks).sum();
    assert_eq!(per_tick.len(), usize::try_from(walk_ticks).unwrap());
    let all: Vec<u16> = (0..u16::try_from(def.segments.len()).unwrap()).collect();
    assert_eq!(done, all, "every segment ends at 10 000 bp");
}

// Review of 1.5.1: the run, not the pack's creatures, decides the wipe
// site (spec 06 §4.1). A random encounter is a `Random` site even when its
// pack holds a boss-classified creature; a boss node is a `Boss` site.
#[test]
fn the_fight_kind_sets_the_wipe_site() {
    let boss_pack = db()
        .key(&PackId::new("pack:rfc.oggleflint").unwrap())
        .unwrap();
    for (kind, site) in [
        (super::encounter::Kind::Random, WipeSite::Random),
        (super::encounter::Kind::Boss, WipeSite::Boss),
    ] {
        let mut game = started(5, 15);
        super::encounter::fight(&mut game.ctx(), boss_pack, kind);
        let run = game.state.run.as_ref().unwrap();
        assert_eq!(run.combat.as_ref().unwrap().site, site, "{kind:?}");
    }
}
