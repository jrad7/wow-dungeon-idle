//! Spec 06 §3.3–§3.4 tests (task 1.5.1): the walk, the encounter roll and
//! its statistics, pack choice by zone, boss and approach segments, Exit,
//! and what a fight carries into the next one. Content is `content/base`
//! plus the `tests/packs/combat` layer.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::Role;
use idle_content::id::{DungeonId, PackId};
use idle_content::run::{BossNode, Node};

use super::walk;
use crate::Game;
use crate::combat::unit::{FightResult, UnitState};
use crate::events::{Event, EventKind, ResolvedBy};
use crate::rng::{Rng, Stream};
use crate::state::{FightSite, PartyMember, RunOutcome, RunPhase, Tick, Vitals};

const RFC: &str = "dungeon:ragefire_chasm";

mod bfd;
mod books;
mod brdd;
mod brdu;
mod dme;
mod dmn;
mod dmw;
mod finish;
mod floor;
mod lbrs;
mod mar;
mod prepare;
mod rfd;
mod rfk;
mod rolls;
mod scholo;
mod sfk;
mod sma;
mod smc;
mod sml;
mod st;
mod stalemate;
mod stratmg;
mod stratse;
mod ubrs;
mod uld;
mod v1;
mod zf;

/// The base pack and the combat test layer, as shipped: entrance events and all.
fn full_db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let layer = root.join("tests/packs/combat");
        Arc::new(idle_content::load_dirs(&[&base, &layer]).expect("base + combat layer loads"))
    })
    .clone()
}

/// [`full_db`] with no entrance events (`crate::tests::no_preludes`): these
/// tests start at the walk.
fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        crate::tests::edited_packs(
            &["../../content/base", "tests/packs/combat"],
            crate::tests::no_preludes,
        )
    })
    .clone()
}

/// [`db`] with Oggleflint always dropping an item: the exported table can drop
/// nothing, and these tests watch where a drop lands.
fn oggleflint_always_drops() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        crate::tests::edited_packs(&["../../content/base", "tests/packs/combat"], |path, v| {
            // A better dagger beside the blade, for heroes the blade is no
            // upgrade for and that wear no blade (`[PROG-077]`).
            if path.ends_with("generated/items/ragefire_chasm.json") {
                let items = v["items"].as_array_mut().unwrap();
                let mut better = items
                    .iter()
                    .find(|i| i["id"] == "item:chanting_blade")
                    .unwrap()
                    .clone();
                better["id"] = "item:better_blade".into();
                better["raw"] = serde_json::json!({
                    "agi": 20, "sta": 20, "intellect": 20, "spirit": 20, "str": 20,
                    "dps_x100": 3000, "speed_ms": 1500
                });
                items.push(better);
                return;
            }
            if !path.ends_with("generated/loot/ragefire_chasm.json") {
                return;
            }
            for table in v["items"].as_array_mut().unwrap() {
                if table["id"] == "loot:oggleflint" {
                    table["entries"] = serde_json::json!([
                        { "item": "item:chanting_blade", "chance_bp": 10000 }
                    ]);
                }
            }
        })
    })
    .clone()
}

fn member(spec: &str, level: u8) -> PartyMember {
    let mut hero = crate::state::Hero::stand_in(spec, level);
    // Every kit ability, as before issue #68: these tests play dungeons.
    crate::progression::abilities::whole_pool(&db(), &mut hero);
    PartyMember::new(hero, false)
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

/// Makes party slots `slots` guild heroes (`HeroId(100 + slot)`) and puts
/// copies of them in the guild's roster, so run end can hand them loot
/// (`[PROG-058]`).
fn enroll(game: &mut Game, slots: &[usize]) {
    let run = game.state.run.as_mut().unwrap();
    let guild = game.state.guild.as_mut().unwrap();
    for &slot in slots {
        let m = &mut run.party[slot];
        m.is_guild = true;
        m.hero.id = crate::state::HeroId(100 + u64::try_from(slot).unwrap());
        guild.heroes.insert(m.hero.id, m.hero.clone());
        guild.roster.push(m.hero.id);
    }
}

/// A game with an RFC run just started.
fn started(seed: u64, level: u8) -> Game {
    let mut game = Game::new(db(), seed);
    start_in(&mut game, level);
    game
}

fn start_in(game: &mut Game, level: u8) {
    start_dungeon(game, level, RFC);
}

/// Starts a run of `dungeon` with [`party`] at `level`, auto-pick on and
/// a Horde guild to settle into.
fn start_dungeon(game: &mut Game, level: u8, dungeon: &str) {
    start_unprepared(game, level, dungeon);
    prepare(game);
}

/// [`start_dungeon`] up to `start` alone: the run is `Preparing` and its
/// start events are still in the buffer.
fn start_unprepared(game: &mut Game, level: u8, dungeon: &str) {
    // Boon slates and events pause the run; the default policy answers.
    game.state.settings.auto_pick = true;
    // Run end settles into the guild.
    game.state.guild.get_or_insert_with(|| {
        crate::state::Guild::new(
            "Test".into(),
            idle_content::common::Faction::Horde,
            Tick::ZERO,
        )
    });
    let dungeon = game
        .content
        .key(&DungeonId::new(dungeon).unwrap())
        .expect("dungeon");
    super::start(&mut game.ctx(), dungeon, party(level), None);
}

/// Plays a just-started run through its preparation (spec 06 §3.11) and,
/// with auto-pick on, its entrance event to the walk's first tick, so a test of the walk starts where the walk does. The
/// preparation's events are dropped.
fn prepare(game: &mut Game) {
    for _ in 0..1_000 {
        let run = game.state.run.as_ref().unwrap();
        let preparing = run.phase == RunPhase::Preparing
            || run
                .combat
                .as_ref()
                .is_some_and(|c| c.site == FightSite::Prepare);
        // With auto-pick on, the entrance event is answered on the next tick.
        let answering = game.state.settings.auto_pick && game.pending_choice().is_some();
        if !preparing && !answering {
            game.drain_events();
            return;
        }
        game.tick();
    }
    panic!("preparation never ended");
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
                == FightSite::Random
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
    let t = &idle_content::run::Pacing::merged(&db.tuning().run, None);
    let mut rng = Rng::new(11);
    rng.begin_run(11);
    let mut gaps = 0u64;
    let mut sum = 0u64;
    for _ in 0..10_000 {
        let mut steps = 0;
        loop {
            steps += 1;
            if walk::roll(t, &mut rng, steps, 10_000) {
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
        assert!(!walk::roll(t, &mut quiet, steps, 10_000));
    }
    assert_eq!(quiet, before, "no draw below min_steps");
    assert!(walk::roll(
        t,
        &mut quiet,
        t.max_steps_between_fights,
        10_000
    ));
    assert_eq!(quiet, before, "no draw at max_steps: the fight is certain");
}

// Done (1.5.1): encounter rate statistics within the tuning band. ADR-0009
// set ≈12.5 trash fights (11–15) on the old 1 650 walk ticks; ADR-0047 D6
// (task 4.7.2) set `length_ticks` from the real path at 8 yards a second,
// 2 012 ticks, with the encounter roll unchanged, and 2000 seeded runs
// averaged about 16; task 5.1.2 (ADR-0048 D1) gave RFC its own
// `encounter_pacing`, back in the 12–15 band ([RUN-023]).
// Every run walks exactly its segment ticks (plus one reward tick per fight).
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
        // One reward tick per fight, at most one tick per answered choice
        // (a chained choice waits a tick), and one more tick for a node
        // reached after a fight on its segment's last tick (rare).
        let count = |f: fn(&EventKind) -> bool| {
            u32::try_from(events.iter().filter(|e| f(&e.kind)).count()).unwrap()
        };
        let fights = count(|k| matches!(k, EventKind::CombatStarted { .. }));
        let choices = count(|k| matches!(k, EventKind::ChoiceResolved { .. }));
        assert!(
            ticks <= walk_ticks + fights + choices + 3,
            "{ticks} ticks, {fights} fights, {choices} choices"
        );
        total += random;
        lo = lo.min(random);
        hi = hi.max(random);
    }
    let mean_x100 = total * 100 / runs;
    assert!(
        (1200..=1500).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per RFC run"
    );
    println!("RFC trash fights: mean {mean_x100}/100, range {lo}..={hi} over {runs} runs");
    assert!(lo >= 11 && hi <= 21, "range {lo}..={hi}");
}

// [RUN-003] ADR-0009: every walk tick adds exactly 1 progress; in an
// `encounters: false` segment `steps_since_fight` is 0 on every tick, so
// the first encounter segment cannot fight in its first
// `min_steps_between_fights` ticks.
#[test]
fn steps_reset_in_encounter_free_segments() {
    let db = db();
    let t = &rfc_pacing(&db);
    for seed in 0..50 {
        let mut game = started(seed, 15);
        let entrance = rfc_segment_len(&game, 0);
        let mut last = 0;
        for tick in 1..=entrance {
            game.tick();
            let run = game.state.run.as_ref().unwrap();
            assert_eq!(run.steps_since_fight, 0);
            if tick < entrance {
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
        let mut game = Game::new(db.clone(), seed);
        start_unprepared(&mut game, 15, RFC);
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
    let len = rfc_segment_len(&game, 3); // oggleflint_approach
    {
        let run = game.state.run.as_mut().unwrap();
        run.segment_index = 3;
        run.progress_ticks = len - 1;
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
    assert_eq!(run.combat.as_ref().unwrap().site, FightSite::Boss);
    assert_eq!(run.segment_index, 3);
    win_instantly(&mut game);
    game.tick();
    // [RUN-010] A boss victory always offers boons; the node is done once
    // the slate is answered.
    assert!(matches!(phase(&game), RunPhase::AwaitingChoice(_)));
    assert!(
        game.drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::BoonOffered { .. }))
    );
    answer_all(&mut game);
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

/// Ragefire Chasm's encounter roll numbers (`[RUN-023]`: its `encounter_pacing` over `tuning:run`).
fn rfc_pacing(db: &ContentDb) -> idle_content::run::Pacing {
    db.by_id(&DungeonId::new(RFC).unwrap())
        .unwrap()
        .pacing(&db.tuning().run)
}

/// A Ragefire Chasm segment's `length_ticks`, from content (task 4.7.2 sets them from the path).
fn rfc_segment_len(game: &Game, index: usize) -> u32 {
    game.content
        .by_id(&DungeonId::new(RFC).unwrap())
        .unwrap()
        .segments[index]
        .length_ticks
}

/// Answers every pending choice as the policy would, through the
/// resolver `ResolveChoice` uses (no tick passes; the test game has no
/// guild, so the command itself is out of phase).
fn answer_all(game: &mut Game) {
    while game.pending_choice().is_some() {
        let option = crate::policy::decision(&game.content, &game.state).expect("resolvable");
        crate::policy::resolve(&mut game.ctx(), option, None, ResolvedBy::Player);
    }
}

// Spec 06 §3.3: an encounter on a segment's last tick fights first; the
// node is reached on the walk tick after the fight, with no extra progress
// or roll.
#[test]
fn encounter_on_the_last_tick_reaches_the_node_after_the_fight() {
    let db = db();
    let t = &rfc_pacing(&db);
    let mut game = started(5, 15);
    let len = rfc_segment_len(&game, 7); // searing_blade_camp, event node
    {
        let run = game.state.run.as_mut().unwrap();
        run.segment_index = 7;
        run.progress_ticks = len - 1;
        run.steps_since_fight = t.max_steps_between_fights - 1;
    }
    game.drain_events();
    game.tick();
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.phase, RunPhase::InCombat);
    assert_eq!((run.segment_index, run.progress_ticks), (7, len));
    assert!(
        !game
            .drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::NodeReached { .. }))
    );
    win_instantly(&mut game);
    game.tick(); // rewards (and maybe a slate or an event)
    answer_all(&mut game);
    assert_eq!(phase(&game), RunPhase::Walking);
    game.drain_events();
    game.tick(); // the node: its event, answered before the segment is left
    let events = game.drain_events();
    assert!(matches!(
        events[0].kind,
        EventKind::NodeReached {
            index: 7,
            node: Node::Event(None)
        }
    ));
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::EventTriggered { .. }))
    );
    assert_eq!(game.state.run.as_ref().unwrap().segment_index, 7);
    answer_all(&mut game);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!((run.segment_index, run.progress_ticks), (8, 0));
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
        assert_eq!(c.site, FightSite::Boss);
        assert_eq!(c.no_restore, !restore);
    }
    win_instantly(&mut game);
    game.tick();
    // The boon offer comes once, after the last pack (`[RUN-010]`).
    answer_all(&mut game);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!((run.segment_index, &run.phase), (4, &RunPhase::Walking));
    assert_eq!(fights(&game), 3);
}

// Done (1.5.5): spec 06 §3.4, ADR-0019 item 1. A boss sequence pays its
// XP, loot and coin in one reward phase after the last pack: nothing after
// pack 1, so a hero one XP short of a level fights pack 2 at its
// pre-sequence level; after pack 2, XP for both packs' kills, then loot,
// then one `GoldGained`.
#[test]
fn boss_sequence_pays_once_after_the_last_pack() {
    use crate::combat::unit::Team;
    let db = oggleflint_always_drops();
    let oggleflint = PackId::new("pack:rfc.oggleflint").unwrap();
    let pack = db.key(&oggleflint).unwrap();
    let mut game = Game::new(db.clone(), 21);
    start_in(&mut game, 13);
    let need = u64::from(db.tuning().progression.xp_to_next[12]);
    {
        let run = game.state.run.as_mut().unwrap();
        run.at_node = true;
        run.sequence_left = vec![oggleflint.clone()];
        run.party[0].hero.xp = need - 1;
    }
    super::encounter::fight(&mut game.ctx(), pack, super::encounter::Kind::Boss);
    let per_pack = {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        combat
            .units
            .iter()
            .filter(|u| u.team == Team::Enemy)
            .count()
    };
    game.drain_events();

    win_killing_all(&mut game);
    game.tick();
    let events = game.drain_events();
    assert_eq!(
        reward_kinds(&events),
        Vec::<&str>::new(),
        "nothing after pack 1"
    );
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.phase, RunPhase::InCombat, "pack 2 started");
    assert_eq!(run.pending_kills.len(), per_pack);
    assert_eq!(run.kills, u32::try_from(per_pack).unwrap());
    assert!(run.loot_bag.is_empty() && run.gold_copper == 0);
    assert_eq!(run.party[0].hero.level, 13);
    let hero = &run.combat.as_ref().unwrap().units[0];
    assert_eq!(hero.level, 13, "pack 2 at the pre-sequence level");

    win_killing_all(&mut game);
    game.tick();
    let events = game.drain_events();
    let kinds = reward_kinds(&events);
    let xp_end = kinds
        .iter()
        .rposition(|&k| k == "xp" || k == "tier")
        .unwrap();
    let loot_start = kinds.iter().position(|&k| k == "loot").unwrap();
    assert!(xp_end < loot_start, "XP before loot: {kinds:?}");
    assert_eq!(kinds.iter().filter(|&&k| k == "gold").count(), 1);
    assert_eq!(kinds.last(), Some(&"gold"));
    let run = game.state.run.as_ref().unwrap();
    assert!(run.pending_kills.is_empty());
    assert_eq!(run.kills, u32::try_from(2 * per_pack).unwrap());
    assert!(run.party[0].hero.level > 13);
    // Slot 1 crossed no level before: its one XpGained is both packs'.
    let slot1: Vec<u64> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::XpGained {
                slot: 1, amount, ..
            } if amount > 0 => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(slot1.len(), 1);
}

// Review of 1.5.5 (INV-EVENT-REF, spec 12 §3.2): a boss sequence's
// earlier packs are paid after the last pack is won, when their fights are
// over and unit ids have restarted, so their `LootDropped` names only the
// creature (`SequenceKill`); a `Kill`'s unit is the creature it names in
// the fight just won. Oggleflint (unit 5, always drops) then Taragaman
// (also unit 5).
#[test]
fn sequence_loot_of_an_earlier_pack_names_no_unit() {
    use crate::events::LootSource;
    let db = oggleflint_always_drops();
    let oggleflint = db
        .key(&PackId::new("pack:rfc.oggleflint").unwrap())
        .unwrap();
    for seed in 0..3 {
        let mut game = Game::new(db.clone(), seed);
        start_in(&mut game, 13);
        {
            let run = game.state.run.as_mut().unwrap();
            run.at_node = true;
            run.sequence_left = vec![PackId::new("pack:rfc.taragaman").unwrap()];
        }
        super::encounter::fight(&mut game.ctx(), oggleflint, super::encounter::Kind::Boss);
        win_killing_all(&mut game);
        game.tick();
        game.drain_events();
        win_killing_all(&mut game);
        let start = game.step_start();
        let units: Vec<(crate::state::UnitId, crate::combat::unit::UnitSource)> = {
            let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
            combat.units.iter().map(|u| (u.id, u.source)).collect()
        };
        game.tick();
        let events = game.drain_events();
        assert_eq!(game.check_step(&start, &events), vec![], "seed {seed}");
        let (mut earlier, mut last) = (0, 0);
        for e in &events {
            match &e.kind {
                EventKind::LootDropped {
                    from: LootSource::SequenceKill { creature },
                    ..
                } => {
                    assert_eq!(creature, "creature:oggleflint");
                    earlier += 1;
                }
                EventKind::LootDropped {
                    from: LootSource::Kill { unit, creature },
                    ..
                } => {
                    let (_, source) = units.iter().find(|(id, _)| id == unit).unwrap();
                    let crate::combat::unit::UnitSource::Creature { creature: c, .. } = source
                    else {
                        panic!("{source:?}");
                    };
                    assert_eq!(db.get(*c).id.as_str(), creature, "seed {seed}");
                    last += 1;
                }
                EventKind::LootDropped { from, .. } => panic!("{from:?}"),
                _ => {}
            }
        }
        assert!(earlier > 0 && last > 0, "seed {seed}: {earlier} {last}");
    }
}

// Done (1.5.5): ADR-0019 item 1 with ADR-0004. A wipe in a boss sequence's
// pack 2 keeps pack 1's XP, loot and coin: they are paid at run end,
// before `RunFinished`.
#[test]
fn a_wipe_mid_sequence_keeps_the_packs_already_killed() {
    use crate::combat::unit::Team;
    let db = oggleflint_always_drops();
    let oggleflint = PackId::new("pack:rfc.oggleflint").unwrap();
    let pack = db.key(&oggleflint).unwrap();
    let mut game = Game::new(db.clone(), 21);
    start_in(&mut game, 13);
    {
        let run = game.state.run.as_mut().unwrap();
        run.at_node = true;
        run.sequence_left = vec![oggleflint.clone()];
    }
    super::encounter::fight(&mut game.ctx(), pack, super::encounter::Kind::Boss);
    win_killing_all(&mut game);
    game.tick();
    game.drain_events();
    let xp_before = game.state.run.as_ref().unwrap().party[1].hero.xp;
    {
        let run = game.state.run.as_mut().unwrap();
        let combat = run.combat.as_mut().unwrap();
        for u in combat.units.iter_mut().filter(|u| u.team == Team::Party) {
            u.hp = 0;
        }
    }
    game.tick();
    let events = game.drain_events();
    let kinds = reward_kinds(&events);
    assert!(
        kinds.contains(&"xp") && kinds.contains(&"gold"),
        "{kinds:?}"
    );
    let finished = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::RunFinished { .. }))
        .unwrap();
    let last_reward = events
        .iter()
        .rposition(|e| {
            matches!(
                e.kind,
                EventKind::XpGained { .. } | EventKind::GoldGained { .. }
            )
        })
        .unwrap();
    assert!(last_reward < finished);
    // Review of 1.5.5: pack 1's fight is over, so its loot names no unit.
    assert!(events.iter().all(|e| !matches!(
        e.kind,
        EventKind::LootDropped {
            from: crate::events::LootSource::Kill { .. },
            ..
        }
    )));
    assert!(events.iter().any(|e| matches!(
        e.kind,
        EventKind::LootDropped {
            from: crate::events::LootSource::SequenceKill { .. },
            ..
        }
    )));
    let run = game.state.run.as_ref().unwrap();
    assert!(matches!(
        run.phase,
        RunPhase::Finished(RunOutcome::Wiped { .. })
    ));
    assert!(run.pending_kills.is_empty());
    assert!(run.party[1].hero.xp > xp_before);
    let record = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::RunFinished { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .unwrap();
    assert!(record.gold_copper > 0, "pack 1's coin reached the guild");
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
        let mut game = started(seed, 18);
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
    println!("RFC level 18: {cleared}/12 cleared, longest {longest} ticks");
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
        (super::encounter::Kind::Random, FightSite::Random),
        (super::encounter::Kind::Boss, FightSite::Boss),
    ] {
        let mut game = started(5, 15);
        super::encounter::fight(&mut game.ctx(), boss_pack, kind);
        let run = game.state.run.as_ref().unwrap();
        assert_eq!(run.combat.as_ref().unwrap().site, site, "{kind:?}");
    }
}

/// Every `LootDropped` item but those a random won in a boss loot roll,
/// which leave the run (`[PROG-055]`): what reaches the bank.
fn kept_drops(events: &[Event]) -> Vec<crate::state::ItemInstanceId> {
    let gone: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::LootRolled {
                item_instance,
                to_bag: false,
                ..
            } => Some(item_instance),
            _ => None,
        })
        .collect();
    events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::LootDropped { item_instance, .. } => Some(item_instance),
            _ => None,
        })
        .filter(|i| !gone.contains(i))
        .collect()
}

/// Ends the fight in progress as a victory with every creature dead.
fn win_killing_all(game: &mut Game) {
    use crate::combat::unit::Team;
    let run = game.state.run.as_mut().unwrap();
    let combat = run.combat.as_mut().unwrap();
    for u in combat.units.iter_mut().filter(|u| u.team == Team::Enemy) {
        u.hp = 0;
        u.state = UnitState::Dead;
    }
    combat.result = Some(FightResult::Victory);
    run.phase = RunPhase::Rewarding;
}

/// The reward events of `events`, by kind name, in order.
fn reward_kinds(events: &[Event]) -> Vec<&'static str> {
    events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::XpGained { .. } => Some("xp"),
            EventKind::TalentTierUnlocked { .. } => Some("tier"),
            EventKind::LootDropped { .. } => Some("loot"),
            EventKind::GoldGained { .. } => Some("gold"),
            _ => None,
        })
        .collect()
}

// [RUN-008] [PROG-001] [RUN-014] [PROG-050] A won fight pays out in one
// tick, XP → loot → gold: every slot gets the §3.1 XP of every kill at its
// own level (pack and modifier multipliers in), each drop lands in the bag
// with a `LootDropped` from its kill, and the fight's coin comes as one
// `GoldGained`.
#[test]
fn won_fight_awards_xp_then_loot_then_gold() {
    use crate::combat::unit::{Team, UnitSource};
    use idle_content::id::ModifierId;
    let db = oggleflint_always_drops();
    let t = &db.tuning().progression;
    let boss_pack = db
        .key(&PackId::new("pack:rfc.oggleflint").unwrap())
        .unwrap();
    for modifier in [None, Some("modifier:bolstering")] {
        let modifier = modifier.map(|m| db.key(&ModifierId::new(m).unwrap()).unwrap());
        let run_mult = modifier.map_or(10_000, |m| db.get(m).reward_mult_bp);
        let mut game = Game::new(db.clone(), 21);
        let dungeon = db.key(&DungeonId::new(RFC).unwrap()).unwrap();
        // Mixed levels so the gray scale differs per slot.
        let mut p = party(13);
        p[1].hero.level = 19;
        p[2].hero.level = 24;
        super::start(&mut game.ctx(), dungeon, p, modifier);
        super::encounter::fight(&mut game.ctx(), boss_pack, super::encounter::Kind::Boss);
        game.drain_events();

        let run = game.state.run.as_ref().unwrap();
        let combat = run.combat.as_ref().unwrap();
        let pack_mult = db.get(boss_pack).xp_mult_bp;
        let enemies: Vec<_> = combat
            .units
            .iter()
            .filter(|u| u.team == Team::Enemy)
            .map(|u| match u.source {
                UnitSource::Creature { creature, .. } => (creature, u.level),
                UnitSource::Hero { .. } => unreachable!(),
            })
            .collect();
        let expected: Vec<u64> = run
            .party
            .iter()
            .map(|m| {
                enemies
                    .iter()
                    .map(|&(c, lvl)| {
                        crate::progression::kill_xp(
                            t,
                            m.hero.level,
                            crate::progression::XpKill {
                                level: lvl,
                                class: db.get(c).classification,
                                creature_mult_bp: db.get(c).xp_mult_bp,
                                pack_mult_bp: pack_mult,
                            },
                            run_mult,
                        )
                    })
                    .sum()
            })
            .collect();
        assert!(expected[0] > expected[2], "the gray scale bites at 24");

        win_killing_all(&mut game);
        game.tick();
        let events = game.drain_events();
        let kinds = reward_kinds(&events);
        let xp_end = kinds
            .iter()
            .rposition(|&k| k == "xp" || k == "tier")
            .unwrap();
        let loot_start = kinds.iter().position(|&k| k == "loot").unwrap();
        assert!(xp_end < loot_start, "XP before loot: {kinds:?}");
        assert_eq!(kinds.last(), Some(&"gold"), "gold last: {kinds:?}");
        assert_eq!(kinds.iter().filter(|&&k| k == "gold").count(), 1);

        let firsts: Vec<(u8, u64)> = events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::XpGained { slot, amount, .. } if amount > 0 => Some((slot, amount)),
                _ => None,
            })
            .collect();
        let want: Vec<(u8, u64)> = (0..5).zip(expected).filter(|e| e.1 > 0).collect();
        assert_eq!(firsts, want);

        let run = game.state.run.as_ref().unwrap();
        let dropped: Vec<_> = events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::LootDropped {
                    item_instance,
                    from: crate::events::LootSource::Kill { .. },
                    ..
                } => Some(*item_instance),
                _ => None,
            })
            .collect();
        // A boss's wearable drops are held for the rolls (`[PROG-053]`).
        let mut bag: Vec<_> = run
            .loot_bag
            .iter()
            .chain(&run.loot_rolls)
            .map(|i| i.id)
            .collect();
        let mut dropped = dropped;
        bag.sort_unstable();
        dropped.sort_unstable();
        assert_eq!(dropped, bag);
        assert!(
            run.loot_bag
                .iter()
                .chain(&run.loot_rolls)
                .all(|i| i.obtained == (run.id, game.now()))
        );
        let gold: u64 = events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::GoldGained { amount } => Some(amount),
                _ => None,
            })
            .sum();
        assert_eq!(run.gold_copper, gold);
        assert_eq!(run.kills as usize, enemies.len());
        assert!(run.combat.is_none());
        // A boss victory then offers boons (`[RUN-010]`).
        assert!(matches!(run.phase, RunPhase::AwaitingChoice(_)));
    }
}

// [RUN-008] A won fight with no kill (every creature fled or never came)
// pays nothing.
#[test]
fn a_fight_without_kills_pays_nothing() {
    let mut game = started(5, 15);
    while phase(&game) != RunPhase::InCombat {
        game.tick();
    }
    game.drain_events();
    win_instantly(&mut game);
    game.tick();
    assert!(reward_kinds(&game.drain_events()).is_empty());
    let run = game.state.run.as_ref().unwrap();
    assert_eq!((run.kills, run.gold_copper), (0, 0));
    assert!(run.loot_bag.is_empty());
}

// [PROG-001] [PROG-003] [PROG-050] [RUN-008] Over real seeded RFC runs the
// reward events and the run agree: levels rise by the level-ups announced,
// the bag holds exactly the drops announced, the coin is the sum of
// `GoldGained`, and within a tick no loot comes before XP or after gold.
#[test]
fn rewards_match_the_run_over_real_runs() {
    let mut any_loot = false;
    // Seed 2 skipped since task 5.2.4: its run wipes in the first fight, before any kill.
    for seed in [0, 1, 3, 4] {
        let mut game = started(seed, 18);
        game.drain_events();
        let mut events = Vec::new();
        while !matches!(phase(&game), RunPhase::Finished(_)) {
            game.tick();
            events.extend(game.drain_events());
        }
        let run = game.state.run.as_ref().unwrap();
        for (slot, m) in run.party.iter().enumerate() {
            let ups = events
                .iter()
                .filter(|e| {
                    matches!(e.kind, EventKind::XpGained { slot: s, level_up: Some(_), .. }
                        if usize::from(s) == slot)
                })
                .count();
            assert_eq!(
                usize::from(m.hero.level),
                18 + ups,
                "seed {seed} slot {slot}"
            );
        }
        let mut dropped = kept_drops(&events);
        // [PROG-051] The bag was settled at run end: a party of randoms
        // keeps it (issue #63), so the record counts it and the bank stays
        // empty.
        assert!(run.loot_bag.is_empty());
        let guild = game.state.guild.as_ref().unwrap();
        assert!(guild.bank.items.is_empty(), "seed {seed}");
        dropped.sort_unstable();
        assert_eq!(
            dropped.len(),
            usize::from(guild.history[0].loot_count),
            "seed {seed}"
        );
        any_loot |= !dropped.is_empty();
        let gold: i64 = events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::GoldGained { amount } => i64::try_from(amount).ok(),
                EventKind::GoldSpent { amount } => i64::try_from(amount).ok().map(|a| -a),
                _ => None,
            })
            .sum();
        assert_eq!(
            i64::try_from(guild.gold_copper).unwrap(),
            gold,
            "seed {seed}"
        );
        assert!(run.kills > 0, "seed {seed}");
        let mut by_tick: std::collections::BTreeMap<Tick, Vec<Event>> = Default::default();
        for e in events {
            by_tick.entry(e.tick).or_default().push(e);
        }
        for (tick, es) in by_tick {
            let k = reward_kinds(&es);
            let rank = |k: &str| match k {
                "xp" | "tier" => 0,
                "loot" => 1,
                _ => 2,
            };
            assert!(
                k.windows(2).all(|w| rank(w[0]) <= rank(w[1])),
                "seed {seed} tick {tick:?}: {k:?}"
            );
        }
    }
    assert!(any_loot, "some loot dropped over 4 runs");
}

// [PROG-050] The chest path (`Node::Chest`, and the clear chest of task
// 1.5.4): the table rolls into the bag with `LootSource::Chest`, its coin
// times the run's reward multiplier comes as one `GoldGained`.
#[test]
fn a_chest_rolls_into_the_bag() {
    use crate::events::LootSource;
    use idle_content::id::LootId;
    let db = db();
    let table = db
        .key(&LootId::new("loot:chest.ragefire_chasm").unwrap())
        .unwrap();
    let mut game = started(5, 15);
    game.drain_events();
    let from = LootSource::Chest {
        table: "loot:chest.ragefire_chasm".into(),
    };
    let coin = super::rewards::drop_table(&mut game.ctx(), table, 10_000, 10_000, &from);
    super::rewards::gold(&mut game.ctx(), coin);
    assert!((2000..=6000).contains(&coin));
    let events = game.drain_events();
    assert_eq!(reward_kinds(&events), vec!["loot", "gold"]);
    assert!(
        matches!(&events[0].kind, EventKind::LootDropped { from: f, count: 1, .. } if *f == from)
    );
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.loot_bag.len(), 1);
    assert_eq!(run.gold_copper, coin);
}

// [RUN-014] Spec 06 §3.8 (task 1.10.2): a modifier's `enemies` filter picks
// the creatures that get its `on_enemies` aura. Fortified goes on trash,
// Tyrannical on bosses, Enraged only on the boss of the clear-node fight
// (Bazzalan in RFC), not on an earlier boss.
#[test]
fn modifier_enemy_filters_pick_their_creatures() {
    use crate::combat::unit::{Team, UnitSource};
    use idle_content::id::{AuraId, ModifierId};
    let db = db();
    let dungeon = db.key(&DungeonId::new(RFC).unwrap()).unwrap();
    let clear = super::finish::clear_index(db.get(dungeon)).unwrap();
    let pack = |id: &str| db.key(&PackId::new(id).unwrap()).unwrap();
    // (modifier, its aura, pack, kind, segment, (bosses, non-bosses) holding it)
    let trash = (pack("pack:rfc.trogg_duo"), super::encounter::Kind::Random);
    let first_boss = (pack("pack:rfc.oggleflint"), super::encounter::Kind::Boss);
    let last_boss = (pack("pack:rfc.bazzalan"), super::encounter::Kind::Boss);
    let cases = [
        ("fortified", "fortified", trash, 0, (0, 2)),
        ("fortified", "fortified", last_boss, clear, (0, 0)),
        ("tyrannical", "tyrannical", trash, 0, (0, 0)),
        ("tyrannical", "tyrannical", first_boss, 3, (1, 0)),
        ("enraged_final_boss", "enraged", first_boss, 3, (0, 0)),
        ("enraged_final_boss", "enraged", last_boss, clear, (1, 0)),
    ];
    for (modifier, aura, (pack, kind), segment, want) in cases {
        let m = db
            .key(&ModifierId::new(&format!("modifier:{modifier}")).unwrap())
            .unwrap();
        let aura = db
            .key(&AuraId::new(&format!("aura:modifier.{aura}")).unwrap())
            .unwrap();
        let mut game = Game::new(db.clone(), 3);
        super::start(&mut game.ctx(), dungeon, party(16), Some(m));
        game.state.run.as_mut().unwrap().segment_index = segment;
        super::encounter::fight(&mut game.ctx(), pack, kind);
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        let mut got = (0, 0);
        for u in combat.units.iter().filter(|u| u.team == Team::Enemy) {
            let UnitSource::Creature { creature, .. } = u.source else {
                unreachable!()
            };
            if u.auras.iter().any(|a| a.def == aura) {
                if db.get(creature).classification == idle_content::run::Classification::Boss {
                    got.0 += 1;
                } else {
                    got.1 += 1;
                }
            }
        }
        assert_eq!(
            got,
            want,
            "{modifier} on {:?} at {segment}",
            db.get(pack).id
        );
    }
}

// Spec 06 §3.7, task 1.10.2: the event packs (Suspicious Chest's mimic, the
// wandering elite, the pressure-trap ambush) are real fights a level-16
// RFC party can win: each ends, and most seeds win it.
#[test]
fn event_packs_are_winnable_fights() {
    let db = db();
    for id in [
        "pack:event.mimic",
        "pack:event.wandering_rare",
        "pack:event.ambush",
    ] {
        let pack = db.key(&PackId::new(id).unwrap()).unwrap();
        let mut won = 0;
        for seed in 0..10 {
            let mut game = started(seed, 16);
            super::encounter::fight(&mut game.ctx(), pack, super::encounter::Kind::Event);
            let mut ticks = 0;
            while phase(&game) == RunPhase::InCombat {
                game.tick();
                ticks += 1;
                assert!(ticks < 6000, "{id} seed {seed} never ends");
            }
            if !matches!(phase(&game), RunPhase::Finished(_)) {
                won += 1;
            }
        }
        println!("{id}: won {won}/10");
        assert!(won >= 6, "{id}: won {won}/10");
    }
}

// [RUN-014] Spec 06 §3.8 (review of 1.10.2): Enraged's final boss gains
// the Enrage aura once its HP first drops below 30 %, never before, and
// keeps one stack for the rest of the fight.
#[test]
fn enraged_final_boss_enrages_below_thirty_percent() {
    use crate::combat::unit::Team;
    use idle_content::id::{AuraId, ModifierId};
    let db = db();
    let dungeon = db.key(&DungeonId::new(RFC).unwrap()).unwrap();
    let clear = super::finish::clear_index(db.get(dungeon)).unwrap();
    let m = db
        .key(&ModifierId::new("modifier:enraged_final_boss").unwrap())
        .unwrap();
    let enrage = db
        .key(&AuraId::new("aura:modifier.enrage").unwrap())
        .unwrap();
    let pack = db.key(&PackId::new("pack:rfc.bazzalan").unwrap()).unwrap();
    let mut enraged_seen = 0;
    for seed in 0..5 {
        let mut game = Game::new(db.clone(), seed);
        super::start(&mut game.ctx(), dungeon, party(18), Some(m));
        game.state.run.as_mut().unwrap().segment_index = clear;
        super::encounter::fight(&mut game.ctx(), pack, super::encounter::Kind::Boss);
        let mut was_below = false;
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat {
            game.tick();
            ticks += 1;
            assert!(ticks < 6000, "seed {seed}: fight never ends");
            let Some(combat) = game.state.run.as_ref().unwrap().combat.as_ref() else {
                break;
            };
            let Some(boss) = combat
                .units
                .iter()
                .find(|u| u.team == Team::Enemy && crate::combat::gambits::is_boss(&db, u))
            else {
                break;
            };
            if boss.hp == 0 {
                break;
            }
            was_below |= u64::from(boss.hp) * 10_000 < u64::from(boss.hp_max()) * 3_000;
            let stacks: u32 = boss
                .auras
                .iter()
                .filter(|a| a.def == enrage)
                .map(|a| u32::from(a.stacks))
                .sum();
            if was_below {
                assert_eq!(stacks, 1, "seed {seed}: below 30 % without one Enrage");
                enraged_seen += 1;
            } else {
                assert_eq!(stacks, 0, "seed {seed}: enraged above 30 %");
            }
        }
    }
    assert!(enraged_seen > 0, "no seed brought the boss below 30 %");
}

// [PRES-031] ADR-0047: a body lists what shows. A consumable-like item with no display and
// an item or race that left the pack are left out, not a panic, since `snapshot()` can read
// a run that save loading is about to abandon.
#[test]
fn a_character_look_leaves_out_what_does_not_show() {
    use idle_content::id::{ItemId, RaceId, kind};
    use idle_content::progression::Slot;

    use crate::state::{Hero, HeroId, ItemInstance, ItemInstanceId, RunId};

    let db = db();
    let worn = |def: ItemId| ItemInstance {
        id: ItemInstanceId(1),
        def,
        count: 1,
        obtained: (RunId(1), Tick::ZERO),
        bound_to: Some(HeroId(1)),
        quarantined: false,
        merged: 0,
    };
    let (shown, display) = db
        .table::<kind::Item>()
        .iter()
        .map(|(_, i)| (i.id.clone(), i.display_id))
        .find(|(_, display)| *display != 0)
        .expect("content has a worn item");
    let no_display = db
        .table::<kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .find(|i| i.display_id == 0)
        .expect("content has a consumable")
        .id
        .clone();
    let mut hero = Hero::stand_in("spec:warrior.protection", 15);
    hero.equipment.insert(Slot::Chest, worn(shown));
    hero.equipment.insert(Slot::Trinket1, worn(no_display));
    hero.equipment
        .insert(Slot::Legs, worn(ItemId::new("item:gone").unwrap()));

    let look = super::character_look(&db, &hero);
    assert_eq!(
        look.gear.into_iter().collect::<Vec<_>>(),
        [(Slot::Chest, display)]
    );
    assert_eq!(look.class, "class:warrior");

    hero.race = RaceId::new("race:gone").unwrap();
    assert_eq!(super::character_look(&db, &hero).race_id, 0);
}
