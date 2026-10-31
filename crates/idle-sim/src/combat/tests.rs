//! Spec 04 §3.4, §3.6, §3.11 tests (task 1.4.1): combat setup, the ATB
//! loop, casts, and resources, on `content/base` plus the
//! `tests/packs/combat` layer (fixed-level creatures and `aura:test.steady`,
//! which removes variance and crits so timelines can be computed by hand).

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::combat::Gambit;
use idle_content::id::{Id, Kind};
use idle_content::key::{AuraKey, Key, PackKey};
use idle_content::run::Row;
use idle_content::{ContentDb, DefOf};

use super::setup::{self, Member};
use super::unit::{Combat, GambitSource, Team, UnitState};
use super::{atb, resources, tick};
use crate::abilities::{EffectCtx, EffectError, auras};
use crate::events::{Event, EventBuffer, EventKind};
use crate::rng::{Rng, Stream};
use crate::state::{Tick, UnitId};
use idle_content::common::{Resource, School};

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

fn key<K: Kind + DefOf>(db: &ContentDb, id: &str) -> Key<K> {
    db.key(&Id::<K>::new(id).unwrap())
        .unwrap_or_else(|| panic!("{id}"))
}

fn aura(db: &ContentDb, id: &str) -> AuraKey {
    key(db, id)
}

fn pack(db: &ContentDb, id: &str) -> PackKey {
    key(db, id)
}

/// A hero with nothing but its class, spec, and level, carrying `run_auras`.
fn member(db: &ContentDb, spec: &str, level: u8, run_auras: &[&str]) -> Member {
    Member {
        spec: key(db, spec),
        level,
        items: Vec::new(),
        talents: Vec::new(),
        traits: Vec::new(),
        run_auras: run_auras.iter().map(|a| (aura(db, a), 1)).collect(),
        gambit_overrides: None,
    }
}

/// A level-1 Protection Warrior without variance or crits: 62 HP, 24 AP,
/// 80 armor, Rage. Its AI only basic-attacks (a player list,
/// `[COMBAT-075]`) so the timelines stay hand-computable.
fn warrior(db: &ContentDb, extra: &[&str]) -> Member {
    let mut auras = vec!["aura:test.steady"];
    auras.extend_from_slice(extra);
    attacks_only(member(db, "spec:warrior.protection", 1, &auras))
}

/// `m` with a player list that only basic-attacks (`[COMBAT-075]`).
fn attacks_only(mut m: Member) -> Member {
    m.gambit_overrides = Some(vec![rule(90, "always", "basic_attack", "highest_threat_enemy")]);
    m
}

/// A gambit from its JSON parts.
fn rule(priority: u16, condition: &str, ability: &str, target: &str) -> Gambit {
    let json = format!(
        r#"{{ "priority": {priority}, "condition": {}, "ability": "{ability}", "target": {} }}"#,
        quoted(condition),
        quoted(target)
    );
    serde_json::from_str(&json).unwrap_or_else(|e| panic!("{json}: {e}"))
}

/// A bare word as a JSON string; an object as it is.
fn quoted(s: &str) -> String {
    if s.starts_with('{') {
        s.to_owned()
    } else {
        format!("\"{s}\"")
    }
}

const START: Tick = Tick(100);

struct World {
    db: Arc<ContentDb>,
    combat: Combat,
    rng: Rng,
    events: EventBuffer,
    now: Tick,
}

impl World {
    fn new(seed: u64) -> World {
        World {
            db: db(),
            combat: Combat::default(),
            rng: Rng::new(seed),
            events: EventBuffer::default(),
            now: START,
        }
    }

    fn ctx(&mut self) -> EffectCtx<'_> {
        EffectCtx {
            content: &self.db,
            combat: &mut self.combat,
            rng: &mut self.rng,
            events: &mut self.events,
            now: self.now,
        }
    }

    fn start(&mut self, party: &[Member], pack_id: &str) {
        let pack = pack(&self.db, pack_id);
        setup::start(&mut self.ctx(), party, pack, &[]).unwrap();
    }

    /// Runs combat ticks up to and including `until`.
    fn run_to(&mut self, until: u64) {
        while self.now.0 < until {
            self.now = self.now.next();
            tick(&mut self.ctx()).unwrap();
        }
    }

    fn drain(&mut self) -> Vec<Event> {
        self.events.drain()
    }

    fn unit(&self, id: u32) -> &super::unit::Unit {
        self.combat.unit(UnitId(id)).unwrap()
    }
}

/// The action-level events (no per-tick regen, auras, or spawn), as
/// `(tick, kind)`.
fn actions(events: &[Event]) -> Vec<(u64, EventKind)> {
    events
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::AtbFilled { .. }
                    | EventKind::AbilityUsed { .. }
                    | EventKind::CastStarted { .. }
                    | EventKind::CastInterrupted { .. }
                    | EventKind::Damage { .. }
            ) || matches!(e.kind, EventKind::ResourceChanged { delta, .. } if delta != 1)
        })
        .map(|e| (e.tick.0, e.kind.clone()))
        .collect()
}

fn filled(unit: u32) -> EventKind {
    EventKind::AtbFilled { unit: UnitId(unit) }
}

fn used(unit: u32, ability: &str, target: u32) -> EventKind {
    EventKind::AbilityUsed {
        unit: UnitId(unit),
        ability: ability.to_owned(),
        targets: vec![UnitId(target)],
    }
}

fn hit(source: u32, target: u32, amount: u32, school: School, overkill: u32, hp: u32) -> EventKind {
    EventKind::Damage {
        source: UnitId(source),
        target: UnitId(target),
        amount,
        school,
        crit: false,
        absorbed: 0,
        overkill,
        hp,
    }
}

fn rage(unit: u32, delta: i32, now: u32) -> EventKind {
    EventKind::ResourceChanged {
        unit: UnitId(unit),
        delta,
        now,
    }
}

// The jitter draws for seed 7 are the first two `combat` rolls: setup's
// creature level uses the `encounter` stream and auras draw nothing.
#[test]
fn seed_7_jitter_rolls() {
    let mut r = Rng::new(7);
    assert_eq!(r.roll_bp(Stream::Combat, "atb_jitter"), 8343);
    assert_eq!(r.roll_bp(Stream::Combat, "atb_jitter"), 7144);
}

// [COMBAT-020] [COMBAT-021] Task 1.4.1 Done: a 1v1 scripted fight matches
// a hand-computed timeline. Warrior (unit 0) vs Training Dummy (unit 1,
// level 2, 300 HP, 20 AP, no armor), both steady; fight starts at tick 100.
//
// ATB: fill 334/tick at speed 10000. Warrior 5000 + 8343*1000/10000 = 5834,
// full after ceil(4166/334) = 13 ticks → 113, then every 30 (10020 >= 10000
// after 30 fills, 9686 after 29) → 143, 173, 203, 233. Dummy 0 + 714, full
// after ceil(9286/334) = 28 → 128, 158, 188, 218.
// Strike: 24 AP × 100% = 24, armor 0 → 24. Claw: 20 AP; K = 400 + 85×2 =
// 570; 20×570/(570+80) = 17. Rage (ADR-0014, multiply first): dealt
// 24×750×20/(10000×1) = 36; taken 17×1250×20/(10000×2) = 21 (dummy level).
// Tick 218 kills the warrior (11 HP, overkill 6): no rage at 0 HP, and it
// no longer acts at 233. The dummy's bar fills at 248 with no target left
// and stays full without a second `AtbFilled`. Death handling is 1.4.4.
#[test]
fn one_v_one_timeline_matches_hand_computed() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &[])], "pack:test.dummy");
    assert_eq!((w.unit(0).atb, w.unit(1).atb), (5834, 714));
    w.drain();
    w.run_to(260);
    let s = "ability:warrior.strike";
    let c = "ability:test.claw";
    let p = School::Physical;
    let expected = vec![
        (113, filled(0)),
        (113, used(0, s, 1)),
        (113, hit(0, 1, 24, p, 0, 276)),
        (113, rage(0, 36, 36)),
        (128, filled(1)),
        (128, used(1, c, 0)),
        (128, hit(1, 0, 17, p, 0, 45)),
        (128, rage(0, 21, 57)),
        (143, filled(0)),
        (143, used(0, s, 1)),
        (143, hit(0, 1, 24, p, 0, 252)),
        (143, rage(0, 36, 93)),
        (158, filled(1)),
        (158, used(1, c, 0)),
        (158, hit(1, 0, 17, p, 0, 28)),
        (158, rage(0, 21, 114)),
        (173, filled(0)),
        (173, used(0, s, 1)),
        (173, hit(0, 1, 24, p, 0, 228)),
        (173, rage(0, 36, 150)),
        (188, filled(1)),
        (188, used(1, c, 0)),
        (188, hit(1, 0, 17, p, 0, 11)),
        (188, rage(0, 21, 171)),
        (203, filled(0)),
        (203, used(0, s, 1)),
        (203, hit(0, 1, 24, p, 0, 204)),
        (203, rage(0, 36, 207)),
        (218, filled(1)),
        (218, used(1, c, 0)),
        (218, hit(1, 0, 17, p, 6, 0)),
        (248, filled(1)),
    ];
    assert_eq!(actions(&w.drain()), expected);
    assert_eq!(w.unit(1).atb, 10000);
    assert_eq!(w.unit(0).resource, 207);
}

// [COMBAT-020] [COMBAT-091] §3.11: party slots first, then the pack in
// order; creature levels from the `encounter` stream; opening auras on the
// first pack unit; ATB start + jitter; resources at their starting values;
// `CombatStarted` lists every unit.
#[test]
fn setup_builds_party_then_pack() {
    let mut w = World::new(11);
    let db = w.db.clone();
    let party = [
        warrior(&db, &[]),
        member(&db, "spec:priest.holy", 13, &[]),
        member(&db, "spec:mage.fire", 13, &[]),
    ];
    let mut probe = w.rng.clone();
    w.start(&party, "pack:test.rabble");
    let lv: Vec<u8> = (0..2)
        .map(|_| probe.range(Stream::Encounter, "creature_level", 3u8..=5))
        .collect();
    let jitter: Vec<u32> = (0..5)
        .map(|_| probe.roll_bp(Stream::Combat, "atb_jitter") * 1000 / 10000)
        .collect();
    assert_eq!(w.combat.units.len(), 5);
    assert_eq!(w.combat.started, START);
    for (i, u) in w.combat.units.iter().enumerate() {
        assert_eq!(u.id, UnitId(u32::try_from(i).unwrap()));
        assert_eq!(u.team, if i < 3 { Team::Party } else { Team::Enemy });
        let start = if i < 3 { 5000 } else { 0 };
        assert_eq!(u.atb, start + jitter[i], "unit {i}");
        assert_eq!(u.hp, u.hp_max());
        assert_eq!(u.state, UnitState::Ready);
    }
    assert_eq!((w.unit(3).level, w.unit(4).level), (lv[0], lv[1]));
    assert_eq!((w.unit(3).row, w.unit(4).row), (Row::Front, Row::Back));
    // Rage starts at rage_start, its pool is rage_max; Mana starts full.
    assert_eq!(w.unit(0).resource_kind, Some(Resource::Rage));
    assert_eq!(
        (w.unit(0).resource, w.unit(0).stats.resource_max),
        (0, 1000)
    );
    assert_eq!(w.unit(1).resource_kind, Some(Resource::Mana));
    assert!(w.unit(1).resource > 0);
    assert_eq!(w.unit(1).resource, w.unit(1).stats.resource_max);
    let steady = aura(&db, "aura:test.steady");
    assert!(w.unit(3).auras.iter().any(|a| a.def == steady));
    assert!(!w.unit(4).auras.iter().any(|a| a.def == steady));
    // The warrior's run aura is on it, the priest has none.
    assert!(w.unit(0).auras.iter().any(|a| a.def == steady));
    assert!(w.unit(1).auras.is_empty());

    let events = w.drain();
    let spawns = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::CombatStarted { pack, units } => Some((pack.clone(), units.clone())),
            _ => None,
        })
        .expect("CombatStarted");
    assert_eq!(spawns.0, "pack:test.rabble");
    let sources: Vec<&str> = spawns.1.iter().map(|s| s.source.as_str()).collect();
    assert_eq!(
        sources,
        [
            "spec:warrior.protection",
            "spec:priest.holy",
            "spec:mage.fire",
            "creature:test.rabble",
            "creature:test.rabble"
        ]
    );
    assert_eq!(spawns.1[4].index, 1);
    assert_eq!(spawns.1[1].hp_max, w.unit(1).hp_max());
    // Aura applications come before the announcement.
    let applied = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::AuraApplied { .. }))
        .unwrap();
    let started = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::CombatStarted { .. }))
        .unwrap();
    assert!(applied < started);
}

// [COMBAT-074] Trait gambits merge into the spec's default list at unit
// creation, tagged `GambitSource::Trait`, sorted by priority with ties in
// insertion order (spec 04 §3.8): Coward and Stalwart both inject at
// priority 0, ahead of the Protection list (10..90).
#[test]
fn trait_gambits_merge_by_priority_then_insertion() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let mut m = member(&db, "spec:warrior.protection", 1, &["aura:test.steady"]);
    let (coward, stalwart) = (key(&db, "trait:coward"), key(&db, "trait:stalwart"));
    m.traits = vec![coward, stalwart];
    w.start(&[m], "pack:test.dummy");
    let list = key(&db, "gambit:warrior.protection.default");
    let got: Vec<(u16, GambitSource)> = w
        .unit(0)
        .gambits
        .iter()
        .map(|g| (g.rule.priority, g.source))
        .collect();
    let mut expected = vec![
        (0, GambitSource::Trait(coward)),
        (0, GambitSource::Trait(stalwart)),
    ];
    expected.extend([10, 20, 30, 40, 50, 60, 90].map(|p| (p, GambitSource::Default(list))));
    assert_eq!(got, expected);
    let ids: Vec<Option<&str>> = w.unit(0).gambits[..2]
        .iter()
        .map(|g| g.ability.map(|a| db.table().id_of(a)))
        .collect();
    assert_eq!(
        ids,
        [Some("ability:common.flee"), Some("ability:role.taunt")]
    );
}

// Spec 04 §3.8 (review of 1.4.1): a capped side ability given one target
// keeps it, then fills up to `max` from the rest of the side in id order.
// The cleaver picks the warrior (highest armor, slot 2) and Cleave (max 2)
// must hit it, not just the two lowest ids.
#[test]
fn capped_side_ability_keeps_its_picked_target() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let party = [
        member(&db, "spec:mage.fire", 1, &[]),
        member(&db, "spec:priest.holy", 1, &[]),
        warrior(&db, &[]),
    ];
    w.start(&party, "pack:test.cleaver");
    assert!(w.unit(2).stats.armor > w.unit(0).stats.armor.max(w.unit(1).stats.armor));
    w.drain();
    w.run_to(160);
    let cleave = w
        .drain()
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::AbilityUsed {
                unit,
                ability,
                targets,
            } if unit == UnitId(3) && ability == "ability:test.cleave" => Some(targets),
            _ => None,
        })
        .expect("the cleaver cleaves");
    assert_eq!(cleave, [UnitId(2), UnitId(0)]);
}

// Spec 04 §3.11 step 2, spec 06 `on_enemies` (review of 1.4.1): run-scoped
// auras for the enemy side go on every creature of the pack.
#[test]
fn enemy_run_auras_go_on_every_creature() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let pack = pack(&db, "pack:test.rabble");
    let haste = aura(&db, "aura:test.haste");
    setup::start(&mut w.ctx(), &[warrior(&db, &[])], pack, &[(haste, 1)]).unwrap();
    let speeds: Vec<i32> = w.combat.units.iter().map(|u| u.stats.speed_bp).collect();
    assert_eq!(speeds, [10000, 15000, 15000]);
}

// [ABIL-060] An aura with the `Inactive` flag: the holder's bar does not
// fill and no selector can pick it (review of 1.4.1).
#[test]
fn inactive_flag_from_an_aura_benches_the_unit() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &["aura:test.dormant"])], "pack:test.dummy");
    let atb = w.unit(0).atb;
    w.drain();
    w.run_to(200);
    let got = actions(&w.drain());
    assert_eq!(got, [(128, filled(1))]);
    assert_eq!(w.unit(0).atb, atb);
}

// Spec 04 §3.11 (review of 1.4.1): an effect error in one unit's
// `OnCombatStart` trigger does not skip the other units' triggers; `start`
// still returns the first error.
#[test]
fn combat_start_triggers_all_run_despite_an_error() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let party = [
        warrior(&db, &["aura:test.rally"]),
        member(&db, "spec:priest.holy", 1, &["aura:test.rally"]),
    ];
    let pack = pack(&db, "pack:test.dummy");
    let r = setup::start(&mut w.ctx(), &party, pack, &[]);
    assert!(matches!(
        r,
        Err(EffectError::Unsupported {
            effect: "summon",
            ..
        })
    ));
    let haste = aura(&db, "aura:test.haste");
    for id in [0, 1] {
        assert!(w.unit(id).auras.iter().any(|a| a.def == haste), "unit {id}");
    }
}

// DEVELOPMENT.md §3.1 (review of 1.4.1): mana regen never overflows on
// content input (`resource_max × bp` widened and saturated).
#[test]
fn mana_regen_saturates_on_huge_pools() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(
        &[member(&db, "spec:priest.holy", 1, &[])],
        "pack:test.dummy",
    );
    let u = w.combat.unit_mut(UnitId(0)).unwrap();
    u.stats.resource_max = u32::MAX;
    u.gear.regen_bp = i32::MAX;
    u.resource = 0;
    w.now = w.now.next();
    resources::regen(&mut w.ctx()).unwrap();
    assert_eq!(w.unit(0).resource, u32::MAX);
}

// Spec 04 §3.6, ADR-0014: rage multiplies before dividing,
// `amount × bp × rage_level_norm / (10000 × level)`, and a hit that reaches
// HP always gives at least 1 (unless its rate is 0).
#[test]
fn rage_gain_multiplies_first_and_floors_at_one() {
    for (amount, bp, norm, level, rage) in [
        (24, 750, 20, 1, 36),
        (17, 1250, 20, 2, 21),
        (13, 750, 20, 1, 19),
        (1, 750, 20, 60, 1),
        (0, 750, 20, 1, 0),
        (5, 0, 20, 1, 0),
        (i64::MAX, i32::MAX, u32::MAX, 1, i64::MAX / 10000),
    ] {
        assert_eq!(
            resources::rage_gain(amount, bp, norm, level),
            rage,
            "{amount} dmg at {bp} bp, level {level}"
        );
    }
}

// Spec 04 §8: at 0 haste a unit acts every 30 ticks, at +50% every 20;
// speed clamps to the tuning bounds (compose) and the fill truncates.
#[test]
fn fill_per_tick_follows_speed() {
    for (speed, fill, ticks) in [
        (10000, 334, 30),
        (15000, 501, 20),
        (20000, 668, 15),
        (2500, 83, 121),
        (30000, 1002, 10),
    ] {
        assert_eq!(atb::fill_per_tick(334, speed), fill, "speed {speed}");
        assert_eq!(10000u32.div_ceil(fill), ticks, "speed {speed}");
    }
    assert_eq!(atb::fill_per_tick(334, -5), 0);
}

// [COMBAT-021] With +50% haste the warrior acts every 20 ticks.
#[test]
fn haste_shortens_the_turn() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &["aura:test.haste"])], "pack:test.dummy");
    assert_eq!(w.unit(0).stats.speed_bp, 15000);
    w.drain();
    w.run_to(200);
    let ticks: Vec<u64> = actions(&w.drain())
        .into_iter()
        .filter(|(_, k)| *k == filled(0))
        .map(|(t, _)| t)
        .collect();
    // 5834 + 501×9 = 10343 → tick 109, then every 20.
    assert_eq!(ticks, [109, 129, 149, 169, 189]);
}

// [COMBAT-021] [COMBAT-022] [ABIL-030] Spec 04 §3.4: a cast pays when it
// starts (`CastStarted`, bar to 0), resolves at `ends_at` (`AbilityUsed`)
// instead of filling that tick, and the cooldown runs from the start.
// Slow Bolt: 40 mana, cast 15, cooldown 60, 30 fire (no armor).
#[test]
fn casts_pay_at_start_and_resolve_at_end() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &[])], "pack:test.caster");
    w.drain();
    w.run_to(210);
    let bolt = "ability:test.slow_bolt";
    let got: Vec<(u64, EventKind)> = actions(&w.drain())
        .into_iter()
        .filter(
            |(_, k)| !matches!(k, EventKind::ResourceChanged { unit, .. } if *unit == UnitId(0)),
        )
        .collect();
    let f = School::Fire;
    let expected = vec![
        (113, filled(0)),
        (113, used(0, "ability:warrior.strike", 1)),
        (113, hit(0, 1, 24, School::Physical, 0, 276)),
        (128, filled(1)),
        (128, rage(1, -40, 960)),
        (
            128,
            EventKind::CastStarted {
                unit: UnitId(1),
                ability: bolt.to_owned(),
                targets: vec![UnitId(0)],
                ends_at: Tick(143),
            },
        ),
        (143, filled(0)),
        (143, used(0, "ability:warrior.strike", 1)),
        (143, hit(0, 1, 24, School::Physical, 0, 252)),
        (143, used(1, bolt, 0)),
        (143, hit(1, 0, 30, f, 0, 32)),
        (173, filled(0)),
        (173, used(0, "ability:warrior.strike", 1)),
        (173, hit(0, 1, 24, School::Physical, 0, 228)),
        // Cooldown until 188: the basic attack instead.
        (173, filled(1)),
        (173, used(1, "ability:test.claw", 0)),
        (173, hit(1, 0, 17, School::Physical, 0, 15)),
        (203, filled(0)),
        (203, used(0, "ability:warrior.strike", 1)),
        (203, hit(0, 1, 24, School::Physical, 0, 204)),
        (203, filled(1)),
        (203, rage(1, -40, 960)),
        (
            203,
            EventKind::CastStarted {
                unit: UnitId(1),
                ability: bolt.to_owned(),
                targets: vec![UnitId(0)],
                ends_at: Tick(218),
            },
        ),
    ];
    assert_eq!(got, expected);
}

// Mana regen 1000 × 10 / 10000 = 1 per tick, capped at the max: after the
// 40 paid at 128 the caster is back to full at 168.
#[test]
fn mana_regenerates_each_tick() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &[])], "pack:test.caster");
    w.run_to(128);
    assert_eq!(w.unit(1).resource, 960);
    w.run_to(140);
    assert_eq!(w.unit(1).resource, 972);
    w.run_to(170);
    assert_eq!(w.unit(1).resource, 1000);
}

// Spec 04 §3.6: mana regen keeps the division remainder, so a 130-mana
// level-1 priest gets 130 × 10 / 10000 = 0.13 per tick: 13 over 100 ticks.
#[test]
fn small_mana_pools_still_regenerate() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(
        &[warrior(&db, &[]), member(&db, "spec:priest.holy", 1, &[])],
        "pack:test.dummy",
    );
    assert_eq!(w.unit(1).stats.resource_max, 130);
    w.combat.unit_mut(UnitId(1)).unwrap().resource = 0;
    w.run_to(107);
    assert_eq!(w.unit(1).resource, 0);
    w.run_to(108);
    assert_eq!(w.unit(1).resource, 1);
    w.run_to(200);
    assert_eq!(w.unit(1).resource, 13);
}

// Spec 05 `CastTimeMod`: -100% for spells makes Slow Bolt instant.
#[test]
fn cast_time_mod_can_make_a_cast_instant() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &[])], "pack:test.caster");
    let quick = aura(&db, "aura:test.quick_cast");
    auras::apply(&mut w.ctx(), UnitId(1), quick, 1, None, None, 1).unwrap();
    w.drain();
    w.run_to(128);
    let got = actions(&w.drain());
    let at_128: Vec<&EventKind> = got
        .iter()
        .filter(|(t, _)| *t == 128)
        .map(|(_, k)| k)
        .collect();
    assert_eq!(
        at_128,
        [
            &filled(1),
            &rage(1, -40, 960),
            &used(1, "ability:test.slow_bolt", 0),
            &hit(1, 0, 30, School::Fire, 0, 32),
            // Taken: 30×1250/10000 = 3, ×20/2 (the caster's level) = 30.
            &rage(0, 37, 73),
        ]
    );
}

// A cast whose target is gone when it ends fizzles: `CastInterrupted`, no
// effect, the cost stays paid, and the unit is `Ready` with a reset bar.
#[test]
fn cast_on_a_gone_target_fizzles() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &[])], "pack:test.caster");
    w.run_to(128);
    assert!(matches!(w.unit(1).state, UnitState::Casting { .. }));
    w.combat.unit_mut(UnitId(0)).unwrap().hp = 0;
    w.drain();
    w.run_to(143);
    let got = actions(&w.drain());
    assert_eq!(got, [(143, EventKind::CastInterrupted { unit: UnitId(1) })]);
    assert_eq!(w.unit(1).state, UnitState::Ready);
    assert_eq!((w.unit(1).atb, w.unit(1).resource), (0, 975));
}

// [ABIL-060] A stunned unit's bar does not fill: stunned for 20 ticks from
// 100, the dummy fills on ticks 120..=147 (28 fills) instead of 101..=128.
#[test]
fn stunned_units_do_not_fill() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(&[warrior(&db, &[])], "pack:test.dummy");
    let stun = aura(&db, "aura:test.stun");
    auras::apply(&mut w.ctx(), UnitId(1), stun, 1, None, None, 1).unwrap();
    w.run_to(119);
    assert_eq!(w.unit(1).atb, 714);
    w.drain();
    w.run_to(147);
    let ticks: Vec<u64> = actions(&w.drain())
        .into_iter()
        .filter(|(_, k)| *k == filled(1))
        .map(|(t, _)| t)
        .collect();
    assert_eq!(ticks, [147]);
}

// Spec 04 §3.6, ADR-0012: Energy refills `energy_per_tick`, `ResourceRegen`
// adds per tick, and every 50 ticks of the fight gear `mana_per_5s` and
// `hp_per_5s` pay out (`HpRegen`), capped at the max.
#[test]
fn regen_energy_spring_and_five_second_payouts() {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(
        &[
            warrior(&db, &[]),
            attacks_only(member(&db, "spec:priest.holy", 13, &["aura:test.spring"])),
        ],
        "pack:test.dummy",
    );
    // The warrior becomes an Energy user for this test.
    {
        let content = w.db.clone();
        let u = w.combat.unit_mut(UnitId(0)).unwrap();
        u.resource_kind = Some(Resource::Energy);
        auras::recompose(&content, u);
        u.resource = 0;
        u.gear.hp_per_5s = 5;
        u.hp -= 20;
        let p = w.combat.unit_mut(UnitId(1)).unwrap();
        p.gear.mana_per_5s = 7;
        p.resource = 0;
    }
    let mana0 = w.unit(1).resource;
    let max = w.unit(1).stats.resource_max;
    // 50 ticks of 10 bp (remainder carried) plus Spring's 3 per tick.
    let regen_50 = i64::from(max) * 10 * 50 / 10000 + 3 * 50;
    w.drain();
    w.run_to(110);
    assert_eq!(w.unit(0).resource, 34 * 10);
    w.run_to(149);
    assert_eq!(w.unit(0).resource, 1000);
    let before_payout_hp = w.unit(0).hp;
    w.run_to(150);
    let want = (i64::from(mana0) + regen_50 + 7).min(i64::from(max));
    assert_eq!(i64::from(w.unit(1).resource), want);
    assert!(want < i64::from(max), "the payout is not hidden by the cap");
    assert_eq!(w.unit(0).hp, before_payout_hp + 5);
    let regen: Vec<(u64, EventKind)> = w
        .drain()
        .into_iter()
        .filter(|e| matches!(e.kind, EventKind::HpRegen { .. }))
        .map(|e| (e.tick.0, e.kind))
        .collect();
    assert_eq!(
        regen,
        [(
            150,
            EventKind::HpRegen {
                unit: UnitId(0),
                amount: 5,
                hp: before_payout_hp + 5
            }
        )]
    );
}

// [COMBAT-091] Every base pack fights a base party for 600 ticks without a
// panic; the only errors are effects of later tasks (`Unsupported`), and the
// `[COMBAT-003]` debug check holds every tick.
#[test]
fn base_packs_fight_without_panics() {
    let db = db();
    let packs: Vec<String> = db
        .table::<idle_content::id::kind::Pack>()
        .ids()
        .filter(|id| !id.starts_with("pack:test."))
        .map(str::to_owned)
        .collect();
    assert!(!packs.is_empty());
    for (i, p) in packs.iter().enumerate() {
        let mut w = World::new(100 + i as u64);
        let party = [
            member(&db, "spec:warrior.protection", 13, &[]),
            member(&db, "spec:priest.holy", 13, &[]),
            member(&db, "spec:mage.fire", 13, &[]),
        ];
        w.start(&party, p);
        while w.now.0 < START.0 + 600 {
            w.now = w.now.next();
            // `EffectError` has one variant, `Unsupported`: tolerated.
            let _: Result<(), EffectError> = tick(&mut w.ctx());
        }
        let acted = w
            .drain()
            .iter()
            .filter(|e| matches!(e.kind, EventKind::AbilityUsed { .. }))
            .count();
        assert!(acted > 10, "{p}: {acted} actions");
    }
}

// Step 3b runs from the tick table while the run is `InCombat` with a
// fight, and does nothing without one.
#[test]
fn game_tick_runs_the_fight() {
    use crate::state::{Run, RunId, RunPhase};
    let db = db();
    let mut game = crate::Game::new(db.clone(), 7);
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[])], "pack:test.dummy");
    game.state.run = Some(Run {
        id: RunId(1),
        dungeon: idle_content::id::DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        seed: 0,
        phase: RunPhase::InCombat,
        started_tick: Tick::ZERO,
        combat: None,
    });
    game.tick();
    assert!(game.drain_events().is_empty());
    let mut combat = w.combat.clone();
    combat.started = Tick(1);
    game.state.run.as_mut().unwrap().combat = Some(combat);
    for _ in 0..13 {
        game.tick();
    }
    let events = game.drain_events();
    assert!(
        events
            .iter()
            .any(|e| e.kind == filled(0) && e.tick == Tick(14)),
        "{events:#?}"
    );
}

// [COMBAT-050] [COMBAT-052] Spec 04 §3.7 `pick_enemy_target`: armor on an
// empty table; then the highest threat (ties to the lowest id); a taunt
// forces the enemy for `taunt_ticks`, after which the taunter still leads
// with top × 110%. The party side never reads threat.
#[test]
fn enemy_targets_follow_threat_and_taunt() {
    use super::targeting::default_enemy;
    use crate::abilities::effects::{self, Scope};
    use idle_content::abilities::Effect;
    let mut w = World::new(7);
    let db = w.db.clone();
    let party = [
        member(&db, "spec:mage.fire", 1, &[]),
        member(&db, "spec:priest.holy", 1, &[]),
        warrior(&db, &[]),
    ];
    w.start(&party, "pack:test.rabble");
    let pick = |w: &mut World, e: u32| default_enemy(&w.db, &w.combat, UnitId(e), w.now);
    assert_eq!(pick(&mut w, 3), Some(UnitId(2)), "armor opener");

    w.combat.threat.set(UnitId(3), UnitId(0), 400);
    w.combat.threat.set(UnitId(3), UnitId(1), 400);
    w.combat.threat.set(UnitId(3), UnitId(2), 100);
    assert_eq!(pick(&mut w, 3), Some(UnitId(0)), "tie to the lowest id");
    assert_eq!(pick(&mut w, 4), Some(UnitId(2)), "enemy 4 has no table yet");
    // The party's default stays the lowest-id enemy whatever the table says.
    w.combat.threat.set(UnitId(4), UnitId(0), 9999);
    assert_eq!(pick(&mut w, 0), Some(UnitId(3)));

    let scope = Scope::new(UnitId(2), vec![UnitId(3)], School::Physical);
    effects::execute(&mut w.ctx(), &Effect::Taunt, &scope).unwrap();
    assert_eq!(w.combat.threat.get(UnitId(3), UnitId(2)), 440);
    // Mage pulls ahead during the taunt: the force holds until tick 130.
    w.combat.threat.set(UnitId(3), UnitId(0), 1000);
    w.now = Tick(START.0 + 29);
    assert_eq!(pick(&mut w, 3), Some(UnitId(2)));
    w.now = Tick(START.0 + 30);
    assert_eq!(pick(&mut w, 3), Some(UnitId(0)));
    // A dead or fled taunter breaks the force at once.
    w.combat.threat.set(UnitId(3), UnitId(0), 0);
    w.now = Tick(START.0 + 1);
    w.combat.unit_mut(UnitId(2)).unwrap().state = UnitState::Fled;
    assert_eq!(pick(&mut w, 3), Some(UnitId(1)));
}

// [COMBAT-051] Over a real fight, `ThreatChanged` comes at most once per
// (enemy, party) pair per tick, at the end of the tick, with the value the
// table holds then; every value is ≥ 0 ([COMBAT-050]).
#[test]
fn threat_changes_coalesce_per_pair_per_tick() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let party = [
        member(&db, "spec:mage.fire", 13, &[]),
        member(&db, "spec:priest.holy", 13, &[]),
        member(&db, "spec:warrior.protection", 13, &[]),
    ];
    w.start(&party, "pack:test.rabble");
    w.drain();
    let mut seen = std::collections::BTreeSet::new();
    let mut count = 0;
    for _ in 0..300 {
        w.run_to(w.now.0 + 1);
        let events = w.drain();
        let mut after_threat = false;
        for e in &events {
            match e.kind {
                EventKind::ThreatChanged { unit, target, now } => {
                    assert!(seen.insert((e.tick, unit, target)), "{e:?} twice");
                    assert!(now >= 0);
                    assert_eq!(w.combat.threat.get(unit, target), now);
                    after_threat = true;
                    count += 1;
                }
                _ => assert!(!after_threat, "{e:?} after the flush"),
            }
        }
    }
    assert!(count > 0, "the party generated threat");
}
