//! Spec 04 §3.4, §3.6, §3.11 tests (task 1.4.1): combat setup, the ATB
//! loop, casts, and resources, on `content/base` plus the
//! `tests/packs/combat` layer (fixed-level creatures and `aura:test.steady`,
//! which removes variance and crits so timelines can be computed by hand).

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::combat::Gambit;
use idle_content::id::{Id, Kind};
use idle_content::key::{AuraKey, Key, PackKey};
use idle_content::run::{ModifierEnemies, Row};
use idle_content::{ContentDb, DefOf};

use super::setup::{self, Member};
use super::unit::{Combat, GambitSource, Team, UnitState};
use super::{atb, resources, tick};
use crate::abilities::{EffectCtx, EffectError, auras};
use crate::events::{Event, EventBuffer, EventKind, UnitTotals};
use crate::rng::{Rng, Stream};
use crate::state::{Tick, UnitId, Vitals};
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
        name: String::new(),
        look: Default::default(),
        spec: key(db, spec),
        level,
        rarity: idle_content::common::Rarity::Common,
        items: Vec::new(),
        talents: Vec::new(),
        abilities: crate::combat::setup::full_pool(db, key(db, spec)),
        traits: Vec::new(),
        run_auras: run_auras.iter().map(|a| (aura(db, a), 1)).collect(),
        carried: Vec::new(),
        gambit_overrides: None,
        vitals: None,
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
    m.gambit_overrides = Some(vec![rule(
        90,
        "always",
        "basic_attack",
        "highest_threat_enemy",
    )]);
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
                    | EventKind::UnitDied { .. }
                    | EventKind::CombatEnded { .. }
            ) || matches!(e.kind, EventKind::ResourceChanged { delta, .. } if delta != 1)
        })
        .map(|e| (e.tick.0, e.kind.clone()))
        .collect()
}

fn died(unit: u32, killer: Option<u32>) -> EventKind {
    EventKind::UnitDied {
        unit: UnitId(unit),
        killer: killer.map(UnitId),
    }
}

/// `CombatEnded` with `(unit, [damage, healing, taken], deaths)` rows.
fn ended(victory: bool, rows: &[(u32, [u64; 3], u32)]) -> EventKind {
    EventKind::CombatEnded {
        victory,
        totals: rows
            .iter()
            .map(|&(unit, [damage, healing, taken], deaths)| UnitTotals {
                unit: UnitId(unit),
                damage,
                healing,
                taken,
                deaths,
            })
            .collect(),
    }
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
// Strike: 24 AP × 145% = 34 (145% since task 5.2.4), armor 0 → 34. Claw: 20 AP; K = 400 + 85×2 =
// 570; 20×570/(570+80) = 17. Rage (ADR-0014, multiply first): dealt
// 34×750×20/(10000×1) = 51; taken 17×1250×20/(10000×2) = 21 (dummy level).
// Tick 218 kills the warrior (11 HP, overkill 6): no rage at 0 HP; it dies
// at the end of the tick and the fight ends in a wipe (task 1.4.4), so
// nothing acts after it.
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
        (113, hit(0, 1, 34, p, 0, 266)),
        (113, rage(0, 51, 51)),
        (128, filled(1)),
        (128, used(1, c, 0)),
        (128, hit(1, 0, 17, p, 0, 45)),
        (128, rage(0, 21, 72)),
        (143, filled(0)),
        (143, used(0, s, 1)),
        (143, hit(0, 1, 34, p, 0, 232)),
        (143, rage(0, 51, 123)),
        (158, filled(1)),
        (158, used(1, c, 0)),
        (158, hit(1, 0, 17, p, 0, 28)),
        (158, rage(0, 21, 144)),
        (173, filled(0)),
        (173, used(0, s, 1)),
        (173, hit(0, 1, 34, p, 0, 198)),
        (173, rage(0, 51, 195)),
        (188, filled(1)),
        (188, used(1, c, 0)),
        (188, hit(1, 0, 17, p, 0, 11)),
        (188, rage(0, 21, 216)),
        (203, filled(0)),
        (203, used(0, s, 1)),
        (203, hit(0, 1, 34, p, 0, 164)),
        (203, rage(0, 51, 267)),
        (218, filled(1)),
        (218, used(1, c, 0)),
        (218, hit(1, 0, 17, p, 6, 0)),
        (218, died(0, Some(1))),
        (
            218,
            ended(false, &[(0, [136, 0, 62], 1), (1, [62, 0, 136], 0)]),
        ),
    ];
    assert_eq!(actions(&w.drain()), expected);
    assert_eq!(w.unit(1).atb, 0);
    assert_eq!(w.unit(0).resource, 267);
}

// [ABIL-060] ADR-0039 (6): a fully absorbed hit fires `OnDamaged`, so a
// Night Elf's Shadowmeld soaks the first hit of a real fight and ends there;
// it is not fight-long immunity. The trait comes from the race's content, and
// the fight is the 1v1 above: the dummy's claw lands at ticks 128 and 158.
#[test]
fn night_elf_shadowmeld_absorbs_one_hit_and_is_gone() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let race = db.get(key::<idle_content::id::kind::Race>(&db, "race:night_elf"));
    let racial = race.racial_trait.as_ref().expect("night elf racial");
    let mut hero = warrior(&db, &[]);
    hero.traits = vec![db.key(racial).expect("validated: racial trait")];
    w.start(&[hero], "pack:test.dummy");
    let evade = aura(&db, "aura:racial.shadowmeld_evade");
    let shielded = |w: &World| w.unit(0).auras.iter().any(|a| a.def == evade);
    assert!(shielded(&w), "OnCombatStart applied the shield");
    w.drain();

    w.run_to(170);

    let events = w.drain();
    let taken: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damage {
                target: UnitId(0),
                amount,
                absorbed,
                hp,
                ..
            } => Some((e.tick.0, amount, absorbed, hp)),
            _ => None,
        })
        .collect();
    assert_eq!(taken, [(128, 0, 17, 62), (158, 17, 0, 45)]);
    let removed: Vec<_> = events
        .iter()
        .filter(|e| {
            matches!(&e.kind, EventKind::AuraRemoved { target: UnitId(0), aura }
                if aura == "aura:racial.shadowmeld_evade")
        })
        .map(|e| e.tick.0)
        .collect();
    assert_eq!(removed, [128], "the absorbed hit itself ends it");
    assert!(!shielded(&w));
    // The racial stays; it shields the hero again next fight.
    let racial_aura = aura(&db, "aura:racial.shadowmeld");
    assert!(w.unit(0).auras.iter().any(|a| a.def == racial_aura));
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
            EventKind::CombatStarted { pack, units, .. } => Some((pack.clone(), units.clone())),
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
    // Task 1.4.8: `CombatStarted` is the fight's first event; the run and
    // opening auras' `AuraApplied` follow it, and `seq` still counts up.
    assert!(matches!(events[0].kind, EventKind::CombatStarted { .. }));
    let applied = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::AuraApplied { .. }))
        .count();
    assert!(applied >= 2, "warrior run aura + opening aura");
    for pair in events.windows(2) {
        assert_eq!(pair[1].tick, pair[0].tick);
        assert_eq!(pair[1].seq, pair[0].seq + 1);
    }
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
    // Task 5.2.4: Defensive Stance (12) and Thunder Clap (15) joined, Last Stand (20) left;
    // issue #68 I68.5 brought Last Stand back at 25.
    expected.extend([10, 12, 15, 25, 30, 40, 50, 60, 90].map(|p| (p, GambitSource::Default(list))));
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
// must hit it, not just the two lowest ids. Two healers beside it, so the
// warrior keeps the threat (since task 5.2.3 a level-1 Fire Mage takes it).
#[test]
fn capped_side_ability_keeps_its_picked_target() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let party = [
        member(&db, "spec:priest.holy", 1, &[]),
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

/// The HP an event-only consumer (`[SIM-050]`, spec 10) last saw for
/// `unit`: its `CombatStarted` spawn, then each `Damage`/`Heal`/`HpRegen`.
fn seen_hp(events: &[Event], unit: UnitId) -> Option<u32> {
    let mut hp = None;
    for e in events {
        match &e.kind {
            EventKind::CombatStarted { units, .. } => {
                hp = units.iter().find(|s| s.unit == unit).map(|s| s.hp);
            }
            EventKind::Damage { target, hp: h, .. } | EventKind::Heal { target, hp: h, .. }
                if *target == unit =>
            {
                hp = Some(*h);
            }
            EventKind::HpRegen { unit: u, hp: h, .. } if *u == unit => hp = Some(*h),
            _ => {}
        }
    }
    hp
}

/// A warrior whose run aura `aura:test.surge` (an `on_stack_max` heal of
/// 20) reaches its 3 stacks at setup, carrying `vitals`.
fn surging(db: &ContentDb, vitals: Vitals) -> Member {
    let mut m = warrior(db, &[]);
    m.run_auras.push((aura(db, "aura:test.surge"), 3));
    m.vitals = Some(vitals);
    m
}

// Spec 04 §3.11 (task 1.4.9): a setup aura's `OnStackMax` fires after
// `CombatStarted` and the carried vitals, so its heal starts from the
// carried HP and the consumer's last `hp` is the unit's HP after setup.
#[test]
fn setup_stack_max_heals_from_carried_hp() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let v = Vitals {
        hp: 30,
        hp_max: 62,
        resource: 0,
        dead: false,
    };
    w.start(&[surging(&db, v)], "pack:test.dummy");
    assert_eq!(w.unit(0).hp_max(), 62);
    assert_eq!(w.unit(0).hp, 50, "carried 30 + the stack-max heal of 20");
    let events = w.drain();
    let started = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::CombatStarted { .. }))
        .unwrap();
    let heal = events
        .iter()
        .position(|e| {
            matches!(
                e.kind,
                EventKind::Heal {
                    target: UnitId(0),
                    ..
                }
            )
        })
        .expect("the stack-max heal");
    assert!(started < heal);
    assert!(matches!(
        events[heal].kind,
        EventKind::Heal {
            amount: 20,
            overheal: 0,
            hp: 50,
            ..
        }
    ));
    assert_eq!(seen_hp(&events, UnitId(0)), Some(w.unit(0).hp));
}

// Spec 04 §3.11 (task 1.4.9): a hero carried dead fires no setup
// `OnStackMax`; the consumer keeps seeing it at 0.
#[test]
fn setup_stack_max_skips_a_hero_carried_dead() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let v = Vitals {
        hp: 0,
        hp_max: 62,
        resource: 0,
        dead: true,
    };
    w.start(&[surging(&db, v)], "pack:test.dummy");
    assert_eq!(w.unit(0).state, UnitState::Dead);
    let events = w.drain();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::Heal { .. })),
        "{events:?}"
    );
    assert_eq!(seen_hp(&events, UnitId(0)), Some(0));
}

// Spec 04 §3.11 step 2, spec 06 `on_enemies` (review of 1.4.1): run-scoped
// auras for the enemy side go on every creature of the pack.
#[test]
fn enemy_run_auras_go_on_every_creature() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let pack = pack(&db, "pack:test.rabble");
    let haste = aura(&db, "aura:test.haste");
    setup::start(
        &mut w.ctx(),
        &[warrior(&db, &[])],
        pack,
        &[(haste, 1, ModifierEnemies::All)],
    )
    .unwrap();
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
        (113, hit(0, 1, 34, School::Physical, 0, 266)),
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
        (143, hit(0, 1, 34, School::Physical, 0, 232)),
        (143, used(1, bolt, 0)),
        (143, hit(1, 0, 30, f, 0, 32)),
        (173, filled(0)),
        (173, used(0, "ability:warrior.strike", 1)),
        (173, hit(0, 1, 34, School::Physical, 0, 198)),
        // Cooldown until 188: the basic attack instead.
        (173, filled(1)),
        (173, used(1, "ability:test.claw", 0)),
        (173, hit(1, 0, 17, School::Physical, 0, 15)),
        (203, filled(0)),
        (203, used(0, "ability:warrior.strike", 1)),
        (203, hit(0, 1, 34, School::Physical, 0, 164)),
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

/// A party member with the named traits.
fn with_traits(db: &ContentDb, mut m: Member, traits: &[&str]) -> Member {
    m.traits = traits
        .iter()
        .map(|t| db.key(&idle_content::id::TraitId::new(t).unwrap()).unwrap())
        .collect();
    m
}

// [COMBAT-042] Meditative is +20% on the whole passive refill: the bp part, a
// `ResourceRegen`, and gear `mana_per_5s`. Bloodthirsty leaves mana alone.
#[test]
fn meditative_gains_a_fifth_more_mana_regen() {
    let run = |traits: &[&str], until: u64| {
        let mut w = World::new(7);
        let db = w.db.clone();
        let priest = attacks_only(member(&db, "spec:priest.holy", 13, &["aura:test.spring"]));
        w.start(&[with_traits(&db, priest, traits)], "pack:test.dummy");
        let u = w.combat.unit_mut(UnitId(0)).unwrap();
        u.resource = 0;
        u.gear.mana_per_5s = 7;
        let max = i64::from(u.stats.resource_max);
        w.run_to(until);
        (i64::from(w.unit(0).resource), max)
    };
    // 49 ticks of `max × 10 / 10000` plus Spring's 3, in 1/10000 of a mana.
    let (plain, max) = run(&[], 149);
    let units = 49 * (max * 10 + 3 * 10_000);
    assert_eq!(plain, units / 10_000);
    assert_eq!(run(&["trait:bloodthirsty"], 149).0, plain);
    let med = units * 12 / 10 / 10_000;
    assert_eq!(run(&["trait:meditative"], 149).0, med);
    assert!(med > plain && med + 20 < max, "not hidden by the cap");
    // Tick 150 pays the 7, and that scales too.
    let units = units + max * 10 + 3 * 10_000 + 7 * 10_000;
    assert_eq!(run(&[], 150).0, units / 10_000);
    assert_eq!(run(&["trait:meditative"], 150).0, units * 12 / 10 / 10_000);
}

// [COMBAT-042] Bloodthirsty: 34 energy +20% is 40.8 per tick, not 40; the
// remainder is carried, so 5 ticks give exactly 204. Meditative does nothing.
#[test]
fn bloodthirsty_gains_a_fifth_more_energy() {
    let run = |traits: &[&str]| {
        let mut w = World::new(7);
        let db = w.db.clone();
        let rogue = attacks_only(member(&db, "spec:rogue.combat", 1, &[]));
        w.start(&[with_traits(&db, rogue, traits)], "pack:test.dummy");
        let u = w.combat.unit_mut(UnitId(0)).unwrap();
        assert_eq!(u.resource_kind, Some(Resource::Energy));
        u.resource = 0;
        w.run_to(105);
        (w.unit(0).resource, w.unit(0).regen_carry)
    };
    assert_eq!(run(&[]), (170, 0));
    assert_eq!(run(&["trait:meditative"]), (170, 0));
    assert_eq!(run(&["trait:bloodthirsty"]), (204, 0));
}

// [COMBAT-042] Bloodthirsty scales rage from a hit dealt or taken before the
// division (ADR-0014), a target's own and a source's own; `ModifyResource` is a
// stated amount and stays as written.
#[test]
fn bloodthirsty_gains_a_fifth_more_rage_from_hits() {
    let run = |traits: &[&str]| {
        let mut w = World::new(7);
        let db = w.db.clone();
        let tank = attacks_only(member(&db, "spec:warrior.protection", 1, &[]));
        w.start(&[with_traits(&db, tank, traits)], "pack:test.dummy");
        w.combat.unit_mut(UnitId(1)).unwrap().level = 1;
        let mut got = Vec::new();
        for (source, target) in [(0, 1), (1, 0)] {
            w.combat.unit_mut(UnitId(0)).unwrap().resource = 0;
            resources::rage_from_damage(&mut w.ctx(), UnitId(source), UnitId(target), 13);
            got.push(w.unit(0).resource);
        }
        w.combat.unit_mut(UnitId(0)).unwrap().resource = 0;
        let bloodrage: idle_content::Effect = serde_json::from_str(
            r#"{ "modify_resource": { "resource": "rage", "flat": 100, "on": "caster" } }"#,
        )
        .unwrap();
        let scope = crate::abilities::effects::Scope {
            caster: UnitId(0),
            targets: vec![UnitId(0)],
            attacker: None,
            school: School::Physical,
            depth: 0,
            nesting: 0,
            power: None,
            stacks: 1,
            quality_bp: crate::combat::unit::COMMON_BP,
        };
        crate::abilities::effects::execute_all(&mut w.ctx(), &[bloodrage], &scope).unwrap();
        got.push(w.unit(0).resource);
        got
    };
    // Dealt: 13 × 750 × 20 / 10000 = 19.5 → 19; at 900 bp 23.4 → 23.
    // Taken: 13 × 1250 × 20 / 10000 = 32.5 → 32; at 1500 bp 39.
    assert_eq!(run(&[]), [19, 32, 100]);
    assert_eq!(run(&["trait:bloodthirsty"]), [23, 39, 100]);
}

// [COMBAT-042] The scale floors at nothing however far below -100% the sum goes,
// and a net drain is not scaled: Meditative's +20% is on the refill only.
#[test]
fn resource_gain_floors_at_nothing_and_leaves_a_drain_alone() {
    let run = |traits: &[&str], auras: &[&str], start: u32| {
        let mut w = World::new(7);
        let db = w.db.clone();
        let priest = attacks_only(member(&db, "spec:priest.holy", 13, auras));
        w.start(&[with_traits(&db, priest, traits)], "pack:test.dummy");
        w.combat.unit_mut(UnitId(0)).unwrap().resource = start;
        w.run_to(149);
        (
            i64::from(w.unit(0).resource),
            w.unit(0).regen_carry,
            i64::from(w.unit(0).stats.resource_max),
        )
    };
    let (none, carry, max) = run(&[], &["aura:test.no_gain"], 0);
    assert_eq!(
        (none, carry),
        (0, 0),
        "-200% gives nothing and carries nothing"
    );
    let start = u32::try_from(max / 2).unwrap();
    let held = run(&[], &["aura:test.no_gain", "aura:test.spring"], start).0;
    assert_eq!(held, max / 2, "nothing, not a drain");
    let refill = 49 * max * 10;
    let plain = run(&[], &["aura:test.leak"], start).0;
    assert_eq!(plain, max / 2 + refill / 10_000 - 49 * 5);
    let scaled = run(&["trait:meditative"], &["aura:test.leak"], start).0;
    assert_eq!(scaled, max / 2 + refill * 12 / 10 / 10_000 - 49 * 5);
}

// [COMBAT-042] With ADR-0014: Bloodthirsty keeps the floor of 1 on a small hit,
// and a gain of -100% is a rate of 0, which gives 0.
#[test]
fn resource_gain_keeps_the_rules_of_rage() {
    let run = |traits: &[&str], auras: &[&str]| {
        let mut w = World::new(7);
        let db = w.db.clone();
        let tank = attacks_only(member(&db, "spec:warrior.protection", 1, auras));
        w.start(&[with_traits(&db, tank, traits)], "pack:test.dummy");
        w.combat.unit_mut(UnitId(1)).unwrap().level = 60;
        let mut got = Vec::new();
        for (source, target) in [(1, 0), (0, 1)] {
            w.combat.unit_mut(UnitId(0)).unwrap().level = 60;
            w.combat.unit_mut(UnitId(0)).unwrap().resource = 0;
            resources::rage_from_damage(&mut w.ctx(), UnitId(source), UnitId(target), 1);
            got.push(w.unit(0).resource);
        }
        got
    };
    assert_eq!(run(&["trait:bloodthirsty"], &[]), [1, 1]);
    assert_eq!(run(&[], &["aura:test.no_gain"]), [0, 0]);
}

// [ABIL-028] `trait:patient`: haste +10% while any ally is below 50%, itself
// too, and not at exactly 50%. The aura comes and goes once per crossing.
#[test]
fn patient_holds_its_haste_while_any_ally_is_below_half() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let tank = with_traits(&db, warrior(&db, &[]), &["trait:patient"]);
    w.start(
        &[tank, warrior(&db, &[]), warrior(&db, &[])],
        "pack:test.dummy",
    );
    let base = w.unit(0).stats.haste_bp;
    let haste = aura(&db, "aura:trait.patient_haste");
    let held = |w: &World| w.unit(0).auras.iter().any(|a| a.def == haste);
    let moved = |w: &mut World| {
        w.drain()
            .into_iter()
            .filter(|e| match &e.kind {
                EventKind::AuraApplied { aura, .. } | EventKind::AuraRemoved { aura, .. } => {
                    aura == "aura:trait.patient_haste"
                }
                _ => false,
            })
            .map(|e| (e.tick.0, matches!(e.kind, EventKind::AuraApplied { .. })))
            .collect::<Vec<_>>()
    };
    w.run_to(101);
    assert!(!held(&w));
    moved(&mut w);
    // An ally drops below: on from the next tick, and it stays on with one event.
    set_hp_bp(&mut w, 1, 4000);
    w.run_to(105);
    assert!(held(&w));
    assert_eq!(w.unit(0).stats.haste_bp, base + 1000);
    assert_eq!(moved(&mut w), [(102, true)]);
    // A second ally below, then back to exactly 50% and above: off only when
    // the last is out.
    set_hp_bp(&mut w, 2, 1000);
    set_hp_bp(&mut w, 1, 5000);
    w.run_to(107);
    assert!(held(&w), "the other ally is still below");
    set_hp_bp(&mut w, 2, 5000);
    w.run_to(109);
    assert!(!held(&w), "exactly half is not below");
    assert_eq!(w.unit(0).stats.haste_bp, base);
    assert_eq!(moved(&mut w), [(108, false)]);
    // The holder itself counts.
    set_hp_bp(&mut w, 0, 4999);
    w.run_to(110);
    assert!(held(&w));
    set_hp_bp(&mut w, 0, 10_000);
    w.run_to(111);
    assert!(!held(&w));
}

// [ABIL-028] A dead ally is not an ally below, and a dead holder holds nothing.
#[test]
fn patient_ignores_the_dead() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let tank = with_traits(&db, warrior(&db, &[]), &["trait:patient"]);
    w.start(
        &[tank, warrior(&db, &[]), warrior(&db, &[])],
        "pack:test.dummy",
    );
    let haste = aura(&db, "aura:trait.patient_haste");
    let held = |w: &World| w.unit(0).auras.iter().any(|a| a.def == haste);
    set_hp_bp(&mut w, 1, 1000);
    w.run_to(102);
    assert!(held(&w));
    kill(&mut w, 1, None);
    w.run_to(104);
    assert!(!held(&w), "ally 1 is dead, nobody living is below");
    set_hp_bp(&mut w, 2, 1000);
    w.run_to(105);
    assert!(held(&w));
    kill(&mut w, 0, None);
    w.run_to(107);
    assert!(!held(&w), "death clears combat auras");
}

/// Runs one effect, written as JSON, with `target` as its caster and target.
fn run_effect(w: &mut World, json: &str, target: u32) {
    let effect: idle_content::Effect = serde_json::from_str(json).unwrap();
    let scope = crate::abilities::effects::Scope {
        caster: UnitId(target),
        targets: vec![UnitId(target)],
        attacker: None,
        school: School::Physical,
        depth: 0,
        nesting: 0,
        power: None,
        stacks: 1,
        quality_bp: crate::combat::unit::COMMON_BP,
    };
    crate::abilities::effects::execute_all(&mut w.ctx(), &[effect], &scope).unwrap();
}

// [ABIL-028] A fled ally is not an ally below. A holder that flees is out of
// the state's reach: it keeps the aura, inert, and the fight's end takes it
// off like any other, so nothing reaches the next fight.
#[test]
fn patient_ignores_a_fled_ally_and_a_fled_holder_loses_it_at_the_end() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let tank = with_traits(&db, warrior(&db, &[]), &["trait:patient"]);
    w.start(
        &[tank, warrior(&db, &[]), warrior(&db, &[])],
        "pack:test.dummy",
    );
    let base = w.unit(0).stats.haste_bp;
    let haste = aura(&db, "aura:trait.patient_haste");
    let held = |w: &World| w.unit(0).auras.iter().any(|a| a.def == haste);
    set_hp_bp(&mut w, 1, 1000);
    w.run_to(102);
    assert!(held(&w));
    run_effect(&mut w, r#"{ "flee": {} }"#, 1);
    w.run_to(104);
    assert!(!held(&w), "ally 1 fled, nobody in the fight is below");
    set_hp_bp(&mut w, 2, 1000);
    w.run_to(105);
    assert!(held(&w));
    run_effect(&mut w, r#"{ "flee": {} }"#, 0);
    set_hp_bp(&mut w, 2, 10_000);
    w.run_to(107);
    assert!(held(&w), "a fled holder is not worked out");
    assert_eq!(w.unit(0).stats.haste_bp, base + 1000);
    for i in 3..w.combat.units.len() {
        kill(&mut w, u32::try_from(i).unwrap(), None);
    }
    assert_eq!(run_to_end(&mut w, 10), super::unit::FightResult::Victory);
    assert!(!held(&w), "the fight's end strips it");
    assert_eq!(w.unit(0).stats.haste_bp, base);
}

// [ABIL-028] [ABIL-023] Death takes the held aura but not the permanent one that
// holds it, so a raised holder takes the state up again, and a raised ally below
// `bp` counts. No shipped ability raises mid-fight; `Effect::Resurrect` can.
#[test]
fn patient_counts_a_raised_ally_and_a_raised_holder_takes_it_up() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let tank = with_traits(&db, warrior(&db, &[]), &["trait:patient"]);
    w.start(
        &[tank, warrior(&db, &[]), warrior(&db, &[])],
        "pack:test.dummy",
    );
    let haste = aura(&db, "aura:trait.patient_haste");
    let held = |w: &World| w.unit(0).auras.iter().any(|a| a.def == haste);
    let raise = r#"{ "resurrect": { "hp_bp": 3000, "resource_bp": 0 } }"#;
    kill(&mut w, 1, None);
    w.run_to(102);
    assert!(!held(&w), "the dead are not below");
    run_effect(&mut w, raise, 1);
    w.run_to(103);
    assert!(held(&w), "raised at 30%");
    kill(&mut w, 0, None);
    w.run_to(104);
    assert!(!held(&w), "death clears it");
    run_effect(&mut w, raise, 0);
    w.run_to(105);
    assert!(held(&w), "raised, and its permanent aura holds it again");
}

// [ABIL-028] The state reaches the turn order: at +10% haste the holder fills
// faster than a twin with the same jitter, and the cached stats stay fresh
// (`debug_check_stats` runs every tick).
#[test]
fn patient_haste_speeds_the_holders_fill() {
    let fill = |patient: bool| {
        let mut w = World::new(7);
        let db = w.db.clone();
        let traits: &[&str] = if patient { &["trait:patient"] } else { &[] };
        let tank = with_traits(&db, warrior(&db, &[]), traits);
        w.start(&[tank, warrior(&db, &[])], "pack:test.dummy");
        set_hp_bp(&mut w, 1, 1000);
        w.run_to(110);
        w.unit(0).atb
    };
    assert!(fill(true) > fill(false));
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
            // Taken: 30×1250/10000 = 3, ×20/2 (the caster's level) = 30; on top of
            // the 51 its 113 Strike dealt (145% AP since task 5.2.4).
            &rage(0, 37, 88),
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
    // A second hero (id 2, empty bar) keeps the fight going once the
    // caster's target dies.
    let mut spare = w.unit(0).clone();
    spare.id = UnitId(2);
    spare.atb = 0;
    w.combat.units.push(spare);
    w.combat.unit_mut(UnitId(0)).unwrap().hp = 0;
    w.drain();
    w.run_to(143);
    let got = actions(&w.drain());
    assert_eq!(
        got,
        [
            (129, died(0, None)),
            (143, EventKind::CastInterrupted { unit: UnitId(1) })
        ]
    );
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
        let events = w.drain();
        let acted = events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::AbilityUsed { .. }))
            .count();
        // A boss can end the fight before 10 actions (task 5.2.6: Mutanus at 2x
        // power wipes this level-13 party of three); a fight that ended ran.
        let ended = events
            .iter()
            .any(|e| matches!(e.kind, EventKind::CombatEnded { .. }));
        assert!(acted > 10 || (ended && acted > 0), "{p}: {acted} actions");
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
    game.state.run = Some({
        let mut run = Run::new(
            RunId(1),
            idle_content::id::DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            0,
            Vec::new(),
            Tick::ZERO,
        );
        run.phase = RunPhase::InCombat;
        run.combat = None;
        run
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

// ---------------------------------------------------------------------------
// Task 1.4.3: gambits (spec 04 §3.8, spec 05 `[ABIL-026]`).
//
// The table world: level-13 Protection Warrior (0, the tank, most armor),
// Holy Priest (1), and Fire Mage (2) against `pack:test.war_party`: Rabble
// (3), the boss Chief (4), and a back-row Rabble (5).

mod gambit_tests {
    use idle_content::abilities::Effect;
    use idle_content::combat::{Condition, TargetSelector};
    use idle_content::id::kind;
    use idle_content::key::AbilityKey;

    use super::*;
    use crate::abilities::{self, Scope, effects};
    use crate::combat::gambits::{self, View};
    use crate::combat::select::{self, Skip};
    use crate::combat::unit::{Unit, UnitSource};

    fn table_world() -> World {
        let mut w = World::new(7);
        let db = w.db.clone();
        w.start(
            &[
                attacks_only(member(&db, "spec:warrior.protection", 13, &[])),
                attacks_only(member(&db, "spec:priest.holy", 13, &[])),
                attacks_only(member(&db, "spec:mage.fire", 13, &[])),
            ],
            "pack:test.war_party",
        );
        w.drain();
        w
    }

    fn um(w: &mut World, id: u32) -> &mut Unit {
        w.combat.unit_mut(UnitId(id)).unwrap()
    }

    fn set_hp_bp(w: &mut World, id: u32, bp: u32) {
        let u = um(w, id);
        u.hp = u.hp_max() * bp / 10_000;
    }

    fn kill(w: &mut World, id: u32) {
        let u = um(w, id);
        u.hp = 0;
        u.state = UnitState::Dead;
    }

    fn mark(w: &mut World, id: u32, stacks: u8) {
        let a = aura(&w.db, "aura:test.mark");
        auras::apply(&mut w.ctx(), UnitId(id), a, 1, None, None, 1).unwrap();
        let u = um(w, id);
        u.auras.iter_mut().find(|i| i.def == a).unwrap().stacks = stacks;
    }

    fn give(w: &mut World, id: u32, aura_id: &str) {
        let a = aura(&w.db, aura_id);
        auras::apply(&mut w.ctx(), UnitId(id), a, 1, None, None, 1).unwrap();
    }

    fn cast(w: &mut World, id: u32) {
        let ability = key(&w.db, "ability:test.slow_bolt");
        um(w, id).state = UnitState::Casting {
            ability,
            ends_at: Tick(u64::MAX),
        };
    }

    fn force(w: &mut World, enemy: u32, on: u32) {
        um(w, enemy).forced_target = Some((UnitId(on), Tick(u64::MAX)));
    }

    fn condition(json: &str) -> Condition {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"))
    }

    fn selector(json: &str) -> TargetSelector {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"))
    }

    /// `holds` for unit `me`, whose target is its §3.7 default enemy.
    fn holds(w: &World, me: u32, c: &Condition) -> bool {
        let view = View {
            content: &w.db,
            combat: &w.combat,
            now: w.now,
        };
        let target = view.default_enemy(UnitId(me));
        gambits::holds(view, w.unit(me), target, c)
    }

    fn resolve(w: &mut World, me: u32, s: &TargetSelector) -> Vec<u32> {
        let view = View {
            content: &w.db,
            combat: &w.combat,
            now: w.now,
        };
        let me = w.combat.unit(UnitId(me)).unwrap();
        gambits::resolve(view, &mut w.rng, me, s)
            .into_iter()
            .map(|u| u.0)
            .collect()
    }

    type Setup = fn(&mut World);

    fn none(_: &mut World) {}

    // [COMBAT-070] Every condition variant, table-driven: (setup, unit,
    // condition, holds).
    #[test]
    fn every_condition_holds_per_table() {
        let rows: &[(&str, Setup, u32, &str, bool)] = &[
            ("always", none, 0, r#""always""#, true),
            (
                "ally below: all full",
                none,
                0,
                r#"{"ally_hp_below_bp":{"bp":5000}}"#,
                false,
            ),
            (
                "ally below: one low",
                |w| set_hp_bp(w, 1, 4000),
                0,
                r#"{"ally_hp_below_bp":{"bp":5000}}"#,
                true,
            ),
            (
                "ally below: self counts",
                |w| set_hp_bp(w, 0, 4000),
                0,
                r#"{"ally_hp_below_bp":{"bp":5000}}"#,
                true,
            ),
            (
                "ally below: count 2, one low",
                |w| set_hp_bp(w, 1, 4000),
                0,
                r#"{"ally_hp_below_bp":{"bp":5000,"count":2}}"#,
                false,
            ),
            (
                "ally below: count 2, two low",
                |w| {
                    set_hp_bp(w, 1, 4000);
                    set_hp_bp(w, 2, 1000)
                },
                0,
                r#"{"ally_hp_below_bp":{"bp":5000,"count":2}}"#,
                true,
            ),
            // ADR-0026: `who` narrows the allies tested.
            (
                "ally below: who tank, only the mage low",
                |w| set_hp_bp(w, 2, 1000),
                1,
                r#"{"ally_hp_below_bp":{"bp":5000,"who":"tank"}}"#,
                false,
            ),
            (
                "ally below: who tank, the tank low",
                |w| set_hp_bp(w, 0, 4000),
                1,
                r#"{"ally_hp_below_bp":{"bp":5000,"who":"tank"}}"#,
                true,
            ),
            (
                "ally below: who self, another ally low",
                |w| set_hp_bp(w, 2, 1000),
                1,
                r#"{"ally_hp_below_bp":{"bp":5000,"who":"self"}}"#,
                false,
            ),
            (
                "ally below: who self, self low",
                |w| set_hp_bp(w, 2, 1000),
                2,
                r#"{"ally_hp_below_bp":{"bp":5000,"who":"self"}}"#,
                true,
            ),
            (
                "ally below: who any_ally is the default",
                |w| set_hp_bp(w, 2, 1000),
                1,
                r#"{"ally_hp_below_bp":{"bp":5000,"who":"any_ally"}}"#,
                true,
            ),
            (
                "ally below: the dead do not count",
                |w| kill(w, 1),
                0,
                r#"{"ally_hp_below_bp":{"bp":5000}}"#,
                false,
            ),
            (
                "self below: 40%",
                |w| set_hp_bp(w, 1, 4000),
                1,
                r#"{"self_hp_below_bp":{"bp":5000}}"#,
                true,
            ),
            (
                "self below: exactly at bp",
                |w| set_hp_bp(w, 1, 5000),
                1,
                r#"{"self_hp_below_bp":{"bp":5000}}"#,
                false,
            ),
            (
                "self above: full",
                none,
                1,
                r#"{"self_hp_above_bp":{"bp":5000}}"#,
                true,
            ),
            (
                "self above: 40%",
                |w| set_hp_bp(w, 1, 4000),
                1,
                r#"{"self_hp_above_bp":{"bp":5000}}"#,
                false,
            ),
            (
                "resource below: full mana",
                none,
                2,
                r#"{"self_resource_below_bp":{"bp":2000}}"#,
                false,
            ),
            (
                "resource below: 10% mana",
                |w| {
                    let u = um(w, 2);
                    u.resource = u.stats.resource_max / 10
                },
                2,
                r#"{"self_resource_below_bp":{"bp":2000}}"#,
                true,
            ),
            (
                "resource below: no rage",
                none,
                0,
                r#"{"self_resource_below_bp":{"bp":2000}}"#,
                true,
            ),
            (
                "resource above: full mana",
                none,
                2,
                r#"{"self_resource_above_bp":{"bp":8000}}"#,
                true,
            ),
            (
                "resource above: no rage",
                none,
                0,
                r#"{"self_resource_above_bp":{"bp":0}}"#,
                false,
            ),
            (
                "enemy count >= 3",
                none,
                0,
                r#"{"enemy_count_gte":{"n":3}}"#,
                true,
            ),
            (
                "enemy count >= 4",
                none,
                0,
                r#"{"enemy_count_gte":{"n":4}}"#,
                false,
            ),
            (
                "enemy count: the dead do not count",
                |w| kill(w, 5),
                0,
                r#"{"enemy_count_gte":{"n":3}}"#,
                false,
            ),
            (
                "enemy count: inactive do not count",
                |w| um(w, 5).inactive = true,
                0,
                r#"{"enemy_count_gte":{"n":3}}"#,
                false,
            ),
            (
                "ally count >= 3",
                none,
                0,
                r#"{"ally_count_gte":{"n":3}}"#,
                true,
            ),
            (
                "ally count >= 4",
                none,
                0,
                r#"{"ally_count_gte":{"n":4}}"#,
                false,
            ),
            (
                "missing on self",
                none,
                0,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"self"}}"#,
                true,
            ),
            (
                "missing on self: has it",
                |w| mark(w, 0, 1),
                0,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"self"}}"#,
                false,
            ),
            (
                "missing on tank: tank has it",
                |w| mark(w, 0, 1),
                1,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"tank"}}"#,
                false,
            ),
            (
                "missing on any ally: one has it",
                |w| mark(w, 0, 1),
                1,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"any_ally"}}"#,
                true,
            ),
            (
                "missing on all allies: none has it",
                none,
                1,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"all_allies"}}"#,
                true,
            ),
            (
                "missing on all allies: one has it",
                |w| mark(w, 0, 1),
                1,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"all_allies"}}"#,
                false,
            ),
            (
                "missing on target: target has it",
                |w| mark(w, 3, 1),
                0,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"target"}}"#,
                false,
            ),
            (
                "missing on any enemy: one has it",
                |w| mark(w, 3, 1),
                0,
                r#"{"aura_missing_on":{"aura":"aura:test.mark","who":"any_enemy"}}"#,
                true,
            ),
            (
                "present on any ally",
                |w| mark(w, 1, 1),
                0,
                r#"{"aura_present_on":{"aura":"aura:test.mark","who":"any_ally"}}"#,
                true,
            ),
            (
                "present on all allies: one has it",
                |w| mark(w, 1, 1),
                0,
                r#"{"aura_present_on":{"aura":"aura:test.mark","who":"all_allies"}}"#,
                false,
            ),
            (
                "present on all allies: all have it",
                |w| {
                    mark(w, 0, 1);
                    mark(w, 1, 1);
                    mark(w, 2, 1)
                },
                0,
                r#"{"aura_present_on":{"aura":"aura:test.mark","who":"all_allies"}}"#,
                true,
            ),
            (
                "present on any enemy: none",
                none,
                0,
                r#"{"aura_present_on":{"aura":"aura:test.mark","who":"any_enemy"}}"#,
                false,
            ),
            (
                "present on target",
                |w| mark(w, 3, 1),
                0,
                r#"{"aura_present_on":{"aura":"aura:test.mark","who":"target"}}"#,
                true,
            ),
            (
                "stacks below: missing is 0",
                none,
                0,
                r#"{"aura_stacks_below":{"aura":"aura:test.mark","who":"target","stacks":3}}"#,
                true,
            ),
            (
                "stacks below: 2 < 3",
                |w| mark(w, 3, 2),
                0,
                r#"{"aura_stacks_below":{"aura":"aura:test.mark","who":"target","stacks":3}}"#,
                true,
            ),
            (
                "stacks below: 3 is not",
                |w| mark(w, 3, 3),
                0,
                r#"{"aura_stacks_below":{"aura":"aura:test.mark","who":"target","stacks":3}}"#,
                false,
            ),
            (
                "harmful dispellable: nothing on self",
                none,
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":true}}"#,
                false,
            ),
            (
                "harmful dispellable: a dispellable debuff",
                |w| give(w, 0, "aura:creature.immolate"),
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":true}}"#,
                true,
            ),
            (
                "harmful dispellable: a debuff that is not",
                |w| give(w, 0, "aura:warrior.sunder_armor"),
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":true}}"#,
                false,
            ),
            (
                "harmful dispellable: a dispellable buff is not harmful",
                |w| give(w, 0, "aura:priest.renew"),
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":true}}"#,
                false,
            ),
            (
                "harmful dispellable: no dispel takes off a permanent one",
                |w| give(w, 0, "aura:test.permanent_hex"),
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":true}}"#,
                false,
            ),
            (
                "harmful not dispellable: a debuff that is not",
                |w| give(w, 0, "aura:warrior.sunder_armor"),
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":false}}"#,
                true,
            ),
            (
                "harmful not dispellable: a dispellable debuff",
                |w| give(w, 0, "aura:creature.immolate"),
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":false}}"#,
                false,
            ),
            (
                "harmful not dispellable: a permanent one counts",
                |w| give(w, 0, "aura:test.permanent_hex"),
                0,
                r#"{"aura_harmful_on":{"who":"self","dispellable":false}}"#,
                true,
            ),
            (
                "harmful on tank: the priest sees it",
                |w| give(w, 0, "aura:creature.immolate"),
                1,
                r#"{"aura_harmful_on":{"who":"tank","dispellable":true}}"#,
                true,
            ),
            (
                "harmful on any ally: one has it",
                |w| give(w, 2, "aura:creature.immolate"),
                0,
                r#"{"aura_harmful_on":{"who":"any_ally","dispellable":true}}"#,
                true,
            ),
            (
                "harmful on all allies: one has it",
                |w| give(w, 2, "aura:creature.immolate"),
                0,
                r#"{"aura_harmful_on":{"who":"all_allies","dispellable":true}}"#,
                false,
            ),
            (
                "target casting: no",
                none,
                0,
                r#""target_is_casting""#,
                false,
            ),
            (
                "target casting: yes",
                |w| cast(w, 3),
                0,
                r#""target_is_casting""#,
                true,
            ),
            (
                "target casting: another enemy",
                |w| cast(w, 4),
                0,
                r#""target_is_casting""#,
                false,
            ),
            ("boss fight", none, 0, r#""is_boss_fight""#, true),
            (
                "boss fight: the boss side too",
                none,
                3,
                r#""is_boss_fight""#,
                true,
            ),
            (
                "loose enemy: all on the tank",
                none,
                0,
                r#""enemy_not_targeting_self""#,
                false,
            ),
            (
                "loose enemy: one on the priest",
                |w| force(w, 4, 1),
                0,
                r#""enemy_not_targeting_self""#,
                true,
            ),
            (
                "loose enemy: the priest sees the tank's",
                none,
                1,
                r#""enemy_not_targeting_self""#,
                true,
            ),
            (
                "combat tick: at start",
                none,
                0,
                r#"{"combat_tick_gte":{"ticks":10}}"#,
                false,
            ),
            (
                "combat tick: 10 later",
                |w| w.now = Tick(START.0 + 10),
                0,
                r#"{"combat_tick_gte":{"ticks":10}}"#,
                true,
            ),
            (
                "enemy below: none",
                none,
                0,
                r#"{"enemy_hp_below_bp":{"bp":2000}}"#,
                false,
            ),
            (
                "enemy below: any",
                |w| set_hp_bp(w, 5, 1000),
                0,
                r#"{"enemy_hp_below_bp":{"bp":2000}}"#,
                true,
            ),
            (
                "enemy below: highest threat is not",
                |w| set_hp_bp(w, 5, 1000),
                0,
                r#"{"enemy_hp_below_bp":{"bp":2000,"who":"highest_threat"}}"#,
                false,
            ),
            (
                "enemy below: highest threat is",
                |w| set_hp_bp(w, 3, 1000),
                0,
                r#"{"enemy_hp_below_bp":{"bp":2000,"who":"highest_threat"}}"#,
                true,
            ),
            (
                "cooldown ready: never used",
                none,
                0,
                r#"{"cooldown_ready":{"ability":"ability:warrior.taunt"}}"#,
                true,
            ),
            (
                "cooldown ready: cooling",
                |w| {
                    let k: AbilityKey = key(&w.db, "ability:warrior.taunt");
                    let t = Tick(w.now.0 + 1);
                    um(w, 0).cooldowns.insert(k, t);
                },
                0,
                r#"{"cooldown_ready":{"ability":"ability:warrior.taunt"}}"#,
                false,
            ),
            (
                "cooldown ready: at the ready tick",
                |w| {
                    let k: AbilityKey = key(&w.db, "ability:warrior.taunt");
                    let t = w.now;
                    um(w, 0).cooldowns.insert(k, t);
                },
                0,
                r#"{"cooldown_ready":{"ability":"ability:warrior.taunt"}}"#,
                true,
            ),
            ("not", none, 0, r#"{"not":"always"}"#, false),
            (
                "all_of",
                |w| set_hp_bp(w, 0, 4000),
                0,
                r#"{"all_of":["always",{"self_hp_below_bp":{"bp":5000}}]}"#,
                true,
            ),
            (
                "all_of: one fails",
                none,
                0,
                r#"{"all_of":["always",{"self_hp_below_bp":{"bp":5000}}]}"#,
                false,
            ),
            (
                "any_of",
                none,
                0,
                r#"{"any_of":[{"not":"always"},"always"]}"#,
                true,
            ),
            (
                "any_of: none holds",
                none,
                0,
                r#"{"any_of":[{"not":"always"}]}"#,
                false,
            ),
            (
                // Depth 3 is the validator's limit (`[ABIL-013]`, a leaf is 1).
                "nested depth 3",
                none,
                0,
                r#"{"not":{"all_of":["always",{"self_hp_below_bp":{"bp":0}}]}}"#,
                true,
            ),
        ];
        for &(name, setup, me, json, want) in rows {
            let mut w = table_world();
            setup(&mut w);
            let rng = w.rng.clone();
            assert_eq!(holds(&w, me, &condition(json)), want, "{name}");
            // [COMBAT-072] Conditions never draw.
            assert_eq!(w.rng, rng, "{name}: drew");
        }
        let mut w = World::new(7);
        let db = w.db.clone();
        w.start(&[warrior(&db, &[])], "pack:test.rabble");
        assert!(!holds(&w, 0, &condition(r#""is_boss_fight""#)), "no boss");
    }

    // [COMBAT-071] Every selector variant, table-driven: (setup, unit,
    // selector, units in order).
    #[test]
    fn every_selector_resolves_per_table() {
        fn hps(w: &mut World, hps: [(u32, u32); 3]) {
            for (id, hp) in hps {
                um(w, id).hp = hp;
            }
        }
        let rows: &[(&str, Setup, u32, &str, &[u32])] = &[
            ("self", none, 1, r#""self""#, &[1]),
            ("tank: the Tank role", none, 2, r#""tank""#, &[0]),
            (
                "tank: no living tank, highest armor",
                |w| {
                    kill(w, 0);
                    um(w, 2).stats.armor = 500
                },
                1,
                r#""tank""#,
                &[2],
            ),
            (
                "tank: creatures, highest armor then lowest id",
                none,
                4,
                r#""tank""#,
                &[3],
            ),
            (
                "lowest hp ally",
                |w| hps(w, [(0, 30), (1, 20), (2, 40)]),
                0,
                r#""lowest_hp_ally""#,
                &[1],
            ),
            (
                "lowest hp ally: tie to lowest id",
                |w| hps(w, [(0, 20), (1, 20), (2, 40)]),
                2,
                r#""lowest_hp_ally""#,
                &[0],
            ),
            (
                "lowest hp ally bp",
                |w| {
                    set_hp_bp(w, 0, 9000);
                    set_hp_bp(w, 1, 3000);
                    set_hp_bp(w, 2, 5000)
                },
                0,
                r#""lowest_hp_ally_bp""#,
                &[1],
            ),
            (
                "aura missing ally",
                |w| mark(w, 1, 1),
                0,
                r#"{"aura_missing_ally":{"aura":"aura:test.mark"}}"#,
                &[0, 2],
            ),
            (
                "aura missing ally: all have it",
                |w| {
                    mark(w, 0, 1);
                    mark(w, 1, 1);
                    mark(w, 2, 1)
                },
                0,
                r#"{"aura_missing_ally":{"aura":"aura:test.mark"}}"#,
                &[],
            ),
            ("all allies", none, 1, r#""all_allies""#, &[0, 1, 2]),
            (
                "all allies: not the dead",
                |w| kill(w, 1),
                0,
                r#""all_allies""#,
                &[0, 2],
            ),
            ("dead ally", |w| kill(w, 2), 0, r#""dead_ally""#, &[2]),
            ("dead ally: none", none, 0, r#""dead_ally""#, &[]),
            (
                "highest threat enemy: party, lowest id",
                none,
                1,
                r#""highest_threat_enemy""#,
                &[3],
            ),
            (
                "highest threat enemy: creature, highest armor",
                none,
                4,
                r#""highest_threat_enemy""#,
                &[0],
            ),
            (
                "highest threat enemy: taunted",
                |w| force(w, 4, 2),
                4,
                r#""highest_threat_enemy""#,
                &[2],
            ),
            (
                "lowest hp enemy",
                |w| hps(w, [(3, 80), (4, 50), (5, 60)]),
                0,
                r#""lowest_hp_enemy""#,
                &[4],
            ),
            (
                "highest hp enemy",
                |w| hps(w, [(3, 80), (4, 50), (5, 80)]),
                0,
                r#""highest_hp_enemy""#,
                &[3],
            ),
            (
                "casting enemy",
                |w| cast(w, 5),
                0,
                r#""casting_enemy""#,
                &[5],
            ),
            ("casting enemy: none", none, 0, r#""casting_enemy""#, &[]),
            ("boss enemy", none, 0, r#""boss_enemy""#, &[4]),
            (
                "boss enemy: from the boss side",
                none,
                4,
                r#""boss_enemy""#,
                &[],
            ),
            (
                "enemy targeting other: tank sees a loose one",
                |w| force(w, 5, 1),
                0,
                r#""enemy_targeting_other""#,
                &[5],
            ),
            (
                "enemy targeting other: none loose",
                none,
                0,
                r#""enemy_targeting_other""#,
                &[],
            ),
            (
                "enemy targeting other: the priest sees all",
                none,
                1,
                r#""enemy_targeting_other""#,
                &[3, 4, 5],
            ),
            (
                "aura missing enemy",
                |w| mark(w, 4, 1),
                0,
                r#"{"aura_missing_enemy":{"aura":"aura:test.mark"}}"#,
                &[3, 5],
            ),
            ("all enemies", none, 0, r#""all_enemies""#, &[3, 4, 5]),
            (
                "all enemies: not inactive",
                |w| um(w, 5).inactive = true,
                0,
                r#""all_enemies""#,
                &[3, 4],
            ),
            (
                "all enemies: not untargetable",
                |w| {
                    let a = aura(&w.db, "aura:test.dormant");
                    auras::apply(&mut w.ctx(), UnitId(4), a, 1, None, None, 1).unwrap();
                },
                0,
                r#""all_enemies""#,
                &[3, 5],
            ),
            (
                "enemies up to 2",
                none,
                0,
                r#"{"enemies_up_to":{"n":2}}"#,
                &[3, 4],
            ),
            (
                "enemies up to 2: skips the dead",
                |w| kill(w, 3),
                0,
                r#"{"enemies_up_to":{"n":2}}"#,
                &[4, 5],
            ),
        ];
        for &(name, setup, me, json, want) in rows {
            let mut w = table_world();
            setup(&mut w);
            let rng = w.rng.clone();
            assert_eq!(resolve(&mut w, me, &selector(json)), want, "{name}");
            assert_eq!(w.rng, rng, "{name}: drew");
        }
    }

    // [COMBAT-072] `random_ally`/`random_enemy` pick a living target with
    // exactly one `combat` draw, and draw nothing when there is no one.
    #[test]
    fn random_selectors_draw_once_only_when_reached() {
        for (json, me, side) in [
            (r#""random_ally""#, 0, [0, 1, 2]),
            (r#""random_enemy""#, 0, [3, 4, 5]),
        ] {
            let mut seen = std::collections::BTreeSet::new();
            for seed in 0..40 {
                let mut w = table_world();
                w.rng = Rng::new(seed);
                let mut expect = w.rng.clone();
                let got = resolve(&mut w, me, &selector(json));
                let i = expect.range(Stream::Combat, "x", 0..=side.len() - 1);
                assert_eq!(got, [side[i]], "{json} seed {seed}");
                assert_eq!(w.rng, expect, "{json}: one draw");
                seen.insert(got[0]);
            }
            assert_eq!(seen.len(), side.len(), "{json} reaches every unit");
        }
        let mut w = table_world();
        for id in [3, 4, 5] {
            kill(&mut w, id);
        }
        let rng = w.rng.clone();
        assert!(resolve(&mut w, 0, &selector(r#""random_enemy""#)).is_empty());
        assert_eq!(w.rng, rng, "no one to pick, no draw");
    }

    // Spec 04 §3.8, ADR-0016 (5a): a `Side` ability always fills the rest
    // of its side after the picked units, whatever their count, so a party
    // buff given `aura_missing_ally` hits the whole party, missing first.
    #[test]
    fn side_ability_fills_the_side_after_a_list_selector() {
        let shout = r#"{"aura_missing_ally":{"aura":"aura:warrior.battle_shout"}}"#;
        for (have, expect) in [(vec![0, 1], vec![2, 0, 1]), (vec![1], vec![0, 2, 1])] {
            let mut w = table_world();
            let db = w.db.clone();
            let buff = aura(&db, "aura:warrior.battle_shout");
            for &id in &have {
                auras::apply(&mut w.ctx(), UnitId(id), buff, 1, None, None, 1).unwrap();
            }
            let max = w.unit(0).stats.resource_max;
            um(&mut w, 0).resource = max;
            set_list(
                &mut w,
                0,
                vec![rule(10, "always", "ability:warrior.battle_shout", shout)],
            );
            let a = select::select(&mut w.ctx(), UnitId(0)).unwrap();
            assert_eq!(ability(&w, a.ability), "ability:warrior.battle_shout");
            let got: Vec<u32> = a.targets.iter().map(|t| t.0).collect();
            assert_eq!(got, expect, "allies with the buff: {have:?}");
        }
    }

    // [COMBAT-072] A `random_*` rule passed over before its selector runs
    // (condition, unlock level, not ready) draws nothing through `select`.
    #[test]
    fn skipped_random_rules_draw_nothing() {
        let mut w = table_world();
        let db = w.db.clone();
        let taunt = key::<kind::Ability>(&db, "ability:warrior.taunt");
        let now = w.now;
        um(&mut w, 0).cooldowns.insert(taunt, Tick(now.0 + 50));
        set_list(
            &mut w,
            0,
            vec![
                rule(
                    10,
                    r#"{"self_hp_below_bp":{"bp":0}}"#,
                    "ability:warrior.strike",
                    "random_enemy",
                ),
                // Unlocks at 14; the unit is 13.
                rule(20, "always", "ability:warrior.revenge", "random_enemy"),
                rule(30, "always", "ability:warrior.taunt", "random_enemy"),
                rule(90, "always", "basic_attack", "highest_threat_enemy"),
            ],
        );
        let rng = w.rng.clone();
        let a = select::select(&mut w.ctx(), UnitId(0)).unwrap();
        assert_eq!(a.ability, w.unit(0).basic_attack);
        assert_eq!(w.rng, rng, "no rule reached its random selector");
    }

    // [COMBAT-075] A player list is save data, not validated content: a
    // rule naming an ability content no longer has is dropped at combat
    // start instead of panicking (or turning into the basic attack).
    #[test]
    fn player_rule_with_unknown_ability_is_dropped() {
        let mut w = World::new(7);
        let db = w.db.clone();
        let mut m = member(&db, "spec:warrior.protection", 13, &[]);
        m.gambit_overrides = Some(vec![
            rule(10, "always", "ability:removed.spell", "self"),
            rule(90, "always", "basic_attack", "highest_threat_enemy"),
        ]);
        w.start(&[m], "pack:test.dummy");
        assert_eq!(active(&w, 0), [(90, GambitSource::Player)]);
    }

    fn set_list(w: &mut World, id: u32, rules: Vec<Gambit>) {
        let content = w.db.clone();
        um(w, id).gambits = rules
            .into_iter()
            .map(|rule| {
                let ability = match &rule.ability {
                    idle_content::combat::AbilityRef::Ability(a) => content.key(a),
                    idle_content::combat::AbilityRef::BasicAttack => None,
                };
                crate::combat::unit::UnitGambit {
                    rule,
                    ability,
                    source: GambitSource::Player,
                }
            })
            .collect();
    }

    fn select_traced(w: &mut World, id: u32) -> (Option<select::Action>, select::Trace) {
        w.combat.explain = Some(Vec::new());
        let action = select::select(&mut w.ctx(), UnitId(id));
        let mut log = w.combat.explain.take().unwrap();
        assert_eq!(log.len(), 1);
        (action, log.pop().unwrap())
    }

    fn ability(w: &World, a: AbilityKey) -> &str {
        w.db.table().id_of(a)
    }

    // Spec 04 §3.8: rules run in priority order and are skipped for a false
    // condition, a level lock, not being ready, or no targets; the first
    // that passes wins, and `--explain` records why ([COMBAT-092]).
    #[test]
    fn select_skips_with_reasons_and_traces_them() {
        let mut w = table_world();
        let db = w.db.clone();
        // Rage 50: Battle Shout costs 100, Shield Block is cooling down,
        // nobody casts; Taunt (free).
        um(&mut w, 0).resource = 50;
        let block: AbilityKey = key(&db, "ability:warrior.shield_block");
        let now = w.now;
        um(&mut w, 0).cooldowns.insert(block, Tick(now.0 + 5));
        set_list(
            &mut w,
            0,
            vec![
                rule(
                    10,
                    r#"{"not":"always"}"#,
                    "ability:warrior.taunt",
                    "highest_threat_enemy",
                ),
                rule(20, "always", "ability:warrior.battle_shout", "self"),
                rule(25, "always", "ability:warrior.shield_block", "self"),
                rule(30, "always", "ability:warrior.taunt", "casting_enemy"),
                rule(
                    40,
                    "always",
                    "ability:warrior.taunt",
                    "highest_threat_enemy",
                ),
                rule(90, "always", "basic_attack", "highest_threat_enemy"),
            ],
        );
        let (action, trace) = select_traced(&mut w, 0);
        let action = action.unwrap();
        let skips: Vec<Option<Skip>> = trace.steps.iter().map(|s| s.skip.clone()).collect();
        assert_eq!(
            skips,
            [
                Some(Skip::Condition),
                Some(Skip::NotReady(abilities::ExecuteError::NotAffordable)),
                Some(Skip::NotReady(abilities::ExecuteError::OnCooldown)),
                Some(Skip::NoTargets),
                None,
            ]
        );
        assert_eq!(ability(&w, action.ability), "ability:warrior.taunt");
        assert_eq!(action.targets, [UnitId(3)]);
        assert!(!trace.fallback);
        assert_eq!(
            trace.render(&db),
            "t=100 unit 0 selects\n\
             \x20 p10 ability:warrior.taunt skip: condition\n\
             \x20 p20 ability:warrior.battle_shout skip: cost exceeds the current resource\n\
             \x20 p25 ability:warrior.shield_block skip: ability on cooldown\n\
             \x20 p30 ability:warrior.taunt skip: no targets\n\
             \x20 p40 ability:warrior.taunt -> [3]\n"
        );
    }

    // Spec 04 §3.8 since issue #68: `unlock_level` locks a creature's rule,
    // never a hero's: a hero's pool abilities are gated by learning
    // ([ABIL-062], [ABIL-065]), so a level-13 hero casts the test pack's Late Stand (20).
    #[test]
    fn unlock_level_locks_creatures_only() {
        let mut w = table_world();
        let list = vec![
            rule(15, "always", "ability:test.late_stand", "self"),
            rule(90, "always", "basic_attack", "highest_threat_enemy"),
        ];
        um(&mut w, 3).level = 13;
        set_list(&mut w, 3, list.clone());
        set_list(&mut w, 0, list);
        let (_, trace) = select_traced(&mut w, 3);
        assert_eq!(trace.steps[0].skip, Some(Skip::Locked));
        let (action, trace) = select_traced(&mut w, 0);
        assert_eq!(trace.steps[0].skip, None);
        assert_eq!(
            ability(&w, action.unwrap().ability),
            "ability:test.late_stand"
        );
    }

    // [COMBAT-073] No rule passes: the basic attack on the default enemy,
    // marked as the fallback in the trace.
    #[test]
    fn select_falls_back_to_the_basic_attack() {
        let mut w = table_world();
        set_list(
            &mut w,
            1,
            vec![rule(10, r#"{"not":"always"}"#, "basic_attack", "self")],
        );
        let (action, trace) = select_traced(&mut w, 1);
        let action = action.unwrap();
        assert_eq!(action.ability, w.unit(1).basic_attack);
        assert_eq!(action.targets, [UnitId(3)]);
        assert!(trace.fallback);
        assert!(
            trace.render(&w.db).contains("  fallback "),
            "{}",
            trace.render(&w.db)
        );
        // Nobody left to hit: no legal action (the fight is over).
        for id in [3, 4, 5] {
            kill(&mut w, id);
        }
        assert_eq!(select::select(&mut w.ctx(), UnitId(1)), None);
    }

    // Spec 04 §3.8: a single-target ability given a list takes its first
    // unit; a side ability given one unit expands to the whole side.
    #[test]
    fn selectors_are_shaped_by_the_ability_targeting() {
        let mut w = table_world();
        set_list(
            &mut w,
            0,
            vec![rule(10, "always", "basic_attack", "all_enemies")],
        );
        let a = select::select(&mut w.ctx(), UnitId(0)).unwrap();
        assert_eq!(a.targets, [UnitId(3)]);
        // Cleave (side, max 2) on the Chief alone: Chief first, then id order.
        let mut w = table_world();
        set_list(
            &mut w,
            0,
            vec![rule(10, "always", "ability:test.cleave", "boss_enemy")],
        );
        let a = select::select(&mut w.ctx(), UnitId(0)).unwrap();
        assert_eq!(ability(&w, a.ability), "ability:test.cleave");
        assert_eq!(a.targets, [UnitId(4), UnitId(3)]);
    }

    /// What enemy 3 picks for `ability:test.adjacent_cleave` on `target`.
    fn adjacent_cleave(w: &mut World, target: &str) -> select::Action {
        set_list(
            w,
            3,
            vec![rule(10, "always", "ability:test.adjacent_cleave", target)],
        );
        select::select(&mut w.ctx(), UnitId(3)).unwrap()
    }

    // [ABIL-034] The primary target plus the next unit in id order, wrapping;
    // `side { max: 2 }` would take the lowest id instead (the wrap's [2, 0]
    // agrees, [1, 2] does not).
    #[test]
    fn primary_plus_adjacent_takes_the_next_ids_and_wraps() {
        for (hurt, expected) in [(0, [0, 1]), (1, [1, 2]), (2, [2, 0])] {
            let mut w = table_world();
            set_hp_bp(&mut w, hurt, 1000);
            let a = adjacent_cleave(&mut w, "lowest_hp_enemy");
            assert_eq!(a.targets, expected.map(UnitId), "primary {hurt}");
        }
        // A list selector's first unit is the primary.
        let mut w = table_world();
        let a = adjacent_cleave(&mut w, "all_enemies");
        assert_eq!(a.targets, [UnitId(0), UnitId(1)]);
    }

    // [ABIL-034] A neighbour that cannot be targeted is passed over: dead or
    // benched. With no other unit left the primary is hit alone, once.
    #[test]
    fn primary_plus_adjacent_skips_who_it_cannot_target() {
        let mut w = table_world();
        kill(&mut w, 1);
        set_hp_bp(&mut w, 0, 1000);
        let a = adjacent_cleave(&mut w, "lowest_hp_enemy");
        assert_eq!(a.targets, [UnitId(0), UnitId(2)]);

        let mut w = table_world();
        um(&mut w, 1).inactive = true;
        set_hp_bp(&mut w, 0, 1000);
        let a = adjacent_cleave(&mut w, "lowest_hp_enemy");
        assert_eq!(a.targets, [UnitId(0), UnitId(2)]);

        let mut w = table_world();
        kill(&mut w, 0);
        kill(&mut w, 1);
        let a = adjacent_cleave(&mut w, "lowest_hp_enemy");
        assert_eq!(a.targets, [UnitId(2)]);
    }

    // [ABIL-034] A primary off the ability's side fits nothing: the rule is
    // skipped and the basic attack falls back.
    #[test]
    fn primary_plus_adjacent_needs_a_primary_on_its_side() {
        let mut w = table_world();
        let a = adjacent_cleave(&mut w, "self");
        assert_eq!(ability(&w, a.ability), "ability:test.claw");
    }

    // [ABIL-030] [ABIL-034] `check` caps the target set at `n + 1` distinct
    // targetable units; a cast's survivors each still fit when it ends.
    #[test]
    fn primary_plus_adjacent_target_check() {
        let mut w = table_world();
        let cleave =
            w.db.key(&idle_content::id::AbilityId::new("ability:test.adjacent_cleave").unwrap())
                .unwrap();
        let fits = |w: &mut World, targets: &[u32]| {
            let targets: Vec<UnitId> = targets.iter().copied().map(UnitId).collect();
            crate::abilities::check(&w.ctx(), UnitId(3), cleave, &targets).is_ok()
        };
        assert!(fits(&mut w, &[0, 1]));
        assert!(fits(&mut w, &[1]));
        assert!(!fits(&mut w, &[]));
        assert!(!fits(&mut w, &[0, 1, 2]));
        assert!(!fits(&mut w, &[0, 0]));
        assert!(!fits(&mut w, &[0, 4]));
        kill(&mut w, 0);
        assert!(!fits(&mut w, &[0, 1]));
        let live =
            crate::abilities::live_targets(&w.ctx(), UnitId(3), cleave, &[UnitId(0), UnitId(1)]);
        assert_eq!(live, [UnitId(1)]);
    }

    // [ABIL-034] [ABIL-060] A neighbour an aura puts out of reach is passed
    // over as well, also across the wrap: the `Untargetable` flag, or the
    // `Inactive` one. An `Untargetable` unit is no primary and fails `check`.
    #[test]
    fn primary_plus_adjacent_skips_flagged_units() {
        for flagged in ["aura:test.unseen", "aura:test.dormant"] {
            let mut w = table_world();
            give(&mut w, 1, flagged);
            set_hp_bp(&mut w, 0, 1000);
            let a = adjacent_cleave(&mut w, "lowest_hp_enemy");
            assert_eq!(a.targets, [UnitId(0), UnitId(2)], "{flagged}");

            let mut w = table_world();
            give(&mut w, 0, flagged);
            set_hp_bp(&mut w, 2, 1000);
            let a = adjacent_cleave(&mut w, "lowest_hp_enemy");
            assert_eq!(a.targets, [UnitId(2), UnitId(1)], "{flagged}");
        }
        let mut w = table_world();
        give(&mut w, 0, "aura:test.unseen");
        let a = adjacent_cleave(&mut w, "all_enemies");
        assert_eq!(a.targets, [UnitId(1), UnitId(2)]);
        let cleave =
            w.db.key(&idle_content::id::AbilityId::new("ability:test.adjacent_cleave").unwrap())
                .unwrap();
        let targets = [UnitId(0), UnitId(1)];
        assert!(crate::abilities::check(&w.ctx(), UnitId(3), cleave, &targets).is_err());
    }

    /// Enemy 3 starts `ability:test.adjacent_bolt` on hero 0 and hero 1; the
    /// heroes in `gone` drop to 0 HP mid-cast. What the cast's end emits.
    fn adjacent_bolt_end(gone: &[u32]) -> EventKind {
        let mut w = table_world();
        set_list(
            &mut w,
            3,
            vec![rule(
                10,
                "always",
                "ability:test.adjacent_bolt",
                "lowest_hp_enemy",
            )],
        );
        set_hp_bp(&mut w, 0, 1000);
        um(&mut w, 3).atb = w.db.tuning().combat.atb_full;
        // Empty bars: no hero acts within the 15-tick cast, so the caster
        // (100 HP) lives to finish it (task 5.2.3's mage wand would kill it).
        for id in 0..3 {
            um(&mut w, id).atb = 0;
        }
        let mut started = false;
        for _ in 0..30 {
            w.run_to(w.now.0 + 1);
            for e in w.drain() {
                match e.kind {
                    EventKind::CastStarted {
                        unit: UnitId(3),
                        targets,
                        ..
                    } => {
                        assert_eq!(targets, [UnitId(0), UnitId(1)]);
                        started = true;
                    }
                    EventKind::AbilityUsed { unit, .. } | EventKind::CastInterrupted { unit }
                        if unit == UnitId(3) && started =>
                    {
                        return e.kind;
                    }
                    _ => {}
                }
            }
            if started {
                for &id in gone {
                    um(&mut w, id).hp = 0;
                }
            }
        }
        panic!("the cast never ended");
    }

    // [ABIL-034] Spec 05's 1.1.16 entry, reading (1): a cast whose primary dies lands on the survivor, not on a new neighbour, and
    // fizzles once all its targets are gone.
    #[test]
    fn primary_plus_adjacent_cast_lands_on_its_survivors() {
        let EventKind::AbilityUsed { targets, .. } = adjacent_bolt_end(&[0]) else {
            panic!("the neighbour still stands");
        };
        assert_eq!(targets, [UnitId(1)]);
        let EventKind::AbilityUsed { targets, .. } = adjacent_bolt_end(&[1]) else {
            panic!("the primary still stands");
        };
        assert_eq!(targets, [UnitId(0)]);
        assert_eq!(
            adjacent_bolt_end(&[0, 1]),
            EventKind::CastInterrupted { unit: UnitId(3) }
        );
    }

    // [COMBAT-075] A player list replaces the spec default, then trait
    // rules merge in by priority.
    #[test]
    fn player_list_replaces_the_default_before_traits() {
        let mut w = World::new(7);
        let db = w.db.clone();
        let mut m = member(&db, "spec:priest.holy", 13, &[]);
        let coward = key(&db, "trait:coward");
        m.traits = vec![coward];
        m.gambit_overrides = Some(vec![
            rule(50, "always", "basic_attack", "highest_threat_enemy"),
            rule(
                5,
                r#"{"self_hp_below_bp":{"bp":9000}}"#,
                "basic_attack",
                "highest_threat_enemy",
            ),
        ]);
        w.start(&[m], "pack:test.dummy");
        let got: Vec<(u16, GambitSource)> = w
            .unit(0)
            .gambits
            .iter()
            .map(|g| (g.rule.priority, g.source))
            .collect();
        assert_eq!(
            got,
            [
                (0, GambitSource::Trait(coward)),
                (5, GambitSource::Player),
                (50, GambitSource::Player),
            ]
        );
    }

    fn active(w: &World, id: u32) -> Vec<(u16, GambitSource)> {
        gambits::active(&w.db, w.unit(id))
            .iter()
            .map(|r| (r.rule.priority, r.source))
            .collect()
    }

    // [ABIL-026] A `Gambit` modifier joins the holder's active list while
    // the aura is on it (merged by priority) and leaves on expiry or
    // removal; with `remove_on_expire: false` it stays after expiry.
    #[test]
    fn aura_gambits_come_and_go_with_the_aura() {
        let mut w = table_world();
        let db = w.db.clone();
        let goad = aura(&db, "aura:test.goad");
        let kept = aura(&db, "aura:test.goad_kept");
        assert_eq!(active(&w, 0), [(90, GambitSource::Player)]);
        auras::apply(&mut w.ctx(), UnitId(0), goad, 1, None, None, 1).unwrap();
        assert_eq!(
            active(&w, 0),
            [(0, GambitSource::Aura(goad)), (90, GambitSource::Player)]
        );
        // The injected Taunt wins selection.
        let a = select::select(&mut w.ctx(), UnitId(0)).unwrap();
        assert_eq!(ability(&w, a.ability), "ability:role.taunt");
        // Removal (a dispel) takes it out.
        auras::remove(&mut w.ctx(), UnitId(0), Some(goad), None, 1);
        assert_eq!(active(&w, 0), [(90, GambitSource::Player)]);
        // Expiry takes it out too, unless `remove_on_expire` is false.
        auras::apply(&mut w.ctx(), UnitId(0), goad, 1, None, None, 1).unwrap();
        auras::apply(&mut w.ctx(), UnitId(0), kept, 1, None, None, 1).unwrap();
        w.run_to(START.0 + 10);
        assert!(
            w.unit(0)
                .auras
                .iter()
                .all(|a| a.def != goad && a.def != kept)
        );
        assert_eq!(
            active(&w, 0),
            [(0, GambitSource::Aura(kept)), (90, GambitSource::Player)]
        );
    }

    // [ABIL-026] A kept rule is in the list once: re-applying the aura
    // while its kept rule is stored, and letting it expire again, adds no
    // copy (the list must not grow with every expiry in a long fight).
    #[test]
    fn kept_aura_gambit_is_not_duplicated_on_reapply() {
        let mut w = table_world();
        let db = w.db.clone();
        let kept = aura(&db, "aura:test.goad_kept");
        let once = [(0, GambitSource::Aura(kept)), (90, GambitSource::Player)];
        for round in 0..3u64 {
            auras::apply(&mut w.ctx(), UnitId(0), kept, 1, None, None, 1).unwrap();
            assert_eq!(active(&w, 0), once, "on, round {round}");
            w.run_to(START.0 + 10 * (round + 1) + round);
            assert!(w.unit(0).auras.iter().all(|a| a.def != kept));
            assert_eq!(active(&w, 0), once, "expired, round {round}");
        }
        assert_eq!(w.unit(0).gambits.len(), 2);
    }

    // [ABIL-026] spec 05 §4: `GambitOverride` replaces the whole stored
    // list (default, trait, and player rules) while the aura is on;
    // other auras' `Gambit` rules still merge in.
    #[test]
    fn gambit_override_replaces_the_list_while_active() {
        let mut w = World::new(7);
        let db = w.db.clone();
        let mut m = member(&db, "spec:priest.holy", 13, &[]);
        m.traits = vec![key(&db, "trait:coward")];
        w.start(&[m], "pack:test.dummy");
        let before = active(&w, 0);
        assert!(before.len() > 2);
        let form = aura(&db, "aura:test.form");
        let goad = aura(&db, "aura:test.goad");
        auras::apply(&mut w.ctx(), UnitId(0), form, 1, None, None, 1).unwrap();
        assert_eq!(active(&w, 0), [(90, GambitSource::Aura(form))]);
        auras::apply(&mut w.ctx(), UnitId(0), goad, 1, None, None, 1).unwrap();
        assert_eq!(
            active(&w, 0),
            [
                (0, GambitSource::Aura(goad)),
                (90, GambitSource::Aura(form))
            ]
        );
        auras::remove(&mut w.ctx(), UnitId(0), Some(form), None, 1);
        auras::remove(&mut w.ctx(), UnitId(0), Some(goad), None, 1);
        assert_eq!(active(&w, 0), before);
    }

    fn effect(json: &str) -> Effect {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"))
    }

    // [ABIL-012] spec 05 §3: `Conditional` runs `then` or `otherwise` by
    // spec 04's condition library, from the caster, with the scope's
    // first target as "the target", and draws nothing.
    #[test]
    fn conditional_effect_branches_on_the_condition_library() {
        let e = effect(
            r#"{"conditional":{
                "condition":{"aura_present_on":{"aura":"aura:test.mark","who":"target"}},
                "then":[{"apply_aura":{"aura":"aura:test.haste","on":"caster"}}],
                "otherwise":[{"apply_aura":{"aura":"aura:test.mark","on":"target"}}]}}"#,
        );
        let mut w = table_world();
        let (mark_k, haste) = (
            aura(&w.db, "aura:test.mark"),
            aura(&w.db, "aura:test.haste"),
        );
        let scope = Scope::new(UnitId(0), vec![UnitId(4)], School::Physical);
        let rng = w.rng.clone();
        effects::execute(&mut w.ctx(), &e, &scope).unwrap();
        assert!(
            w.unit(4).auras.iter().any(|a| a.def == mark_k),
            "otherwise: marked"
        );
        assert!(w.unit(0).auras.iter().all(|a| a.def != haste));
        effects::execute(&mut w.ctx(), &e, &scope).unwrap();
        assert!(
            w.unit(0).auras.iter().any(|a| a.def == haste),
            "then: hasted"
        );
        assert_eq!(w.rng, rng, "no draw");
    }

    /// Puts the fight in a random but legal-looking state for `actor`:
    /// random HP (others may die), resource, cooldowns, a few marks, and
    /// enemies casting. At least one enemy stays alive.
    fn scramble(w: &mut World, rng: &mut Rng, actor: u32) {
        let n = w.combat.units.len();
        // Only abilities with a cooldown can be cooling down (basic attacks
        // have none, spec 04 §4.1).
        let ability_keys: Vec<AbilityKey> =
            w.db.table::<kind::Ability>()
                .iter()
                .filter(|(_, d)| d.cooldown_ticks > 0)
                .map(|(k, _)| k)
                .collect();
        let foe_team = w.unit(actor).team.other();
        for i in 0..n {
            let id = u32::try_from(i).unwrap();
            let roll = rng.range(Stream::Combat, "t", 0u32..=10_000);
            if id != actor && roll < 1500 {
                kill(w, id);
            } else {
                let max = w.unit(id).hp_max();
                um(w, id).hp = (max * roll / 10_000).max(1);
            }
            let rmax = w.unit(id).stats.resource_max;
            let r = rng.range(Stream::Combat, "t", 0..=rmax);
            um(w, id).resource = r;
            if w.unit(id).alive() && rng.range(Stream::Combat, "t", 0u8..=3) == 0 {
                mark(w, id, rng.range(Stream::Combat, "t", 1u8..=5));
            }
            if id != actor && w.unit(id).alive() && rng.range(Stream::Combat, "t", 0u8..=3) == 0 {
                cast(w, id);
            }
            let now = w.now;
            for &k in &ability_keys {
                if rng.range(Stream::Combat, "t", 0u8..=2) == 0 {
                    um(w, id).cooldowns.insert(k, Tick(now.0 + 50));
                }
            }
        }
        if !w
            .combat
            .units
            .iter()
            .any(|u| u.team == foe_team && u.alive())
        {
            let foe = w
                .combat
                .units
                .iter()
                .find(|u| u.team == foe_team)
                .unwrap()
                .id;
            let u = um(w, foe.0);
            u.state = UnitState::Ready;
            u.hp = 1;
        }
        w.now = Tick(w.now.0 + rng.range(Stream::Combat, "t", 0u64..=600));
    }

    /// `select` for `actor` returns an action that `abilities::check`
    /// accepts ([COMBAT-073]).
    fn assert_legal(w: &mut World, actor: u32, what: &str) {
        let a = select::select(&mut w.ctx(), UnitId(actor))
            .unwrap_or_else(|| panic!("{what}: unit {actor} stalled"));
        abilities::check(&w.ctx(), UnitId(actor), a.ability, &a.targets)
            .unwrap_or_else(|e| panic!("{what}: unit {actor} chose an illegal {a:?}: {e}"));
    }

    // [COMBAT-073] [COMBAT-074] Default kits never stall: every spec's
    // default list (with every trait's injection) at levels 1, 13, and
    // the cap, and every creature of every content pack, picks a legal
    // action in hundreds of random fight states (spec 04 §8 fuzz test).
    #[test]
    fn default_kits_never_stall() {
        let db = db();
        let cap = db.tuning().progression.level_cap;
        let traits: Vec<_> = db.table::<kind::Trait>().iter().map(|(k, _)| k).collect();
        let mut fuzz = Rng::new(1234);
        let mut fights = 0;
        for (spec, def) in db.table::<kind::Spec>().iter() {
            for level in [1, 13, cap] {
                let mut m = member(&db, def.id.as_str(), level, &[]);
                m.traits = traits.clone();
                let mut w = World::new(u64::from(level));
                w.start(
                    &[m, member(&db, "spec:warrior.protection", level, &[])],
                    "pack:test.war_party",
                );
                let _ = spec;
                for round in 0..60 {
                    let mut w2 = World {
                        db: w.db.clone(),
                        combat: w.combat.clone(),
                        rng: w.rng.clone(),
                        events: EventBuffer::default(),
                        now: w.now,
                    };
                    scramble(&mut w2, &mut fuzz, 0);
                    assert_legal(&mut w2, 0, &format!("{} L{level} round {round}", def.id));
                    fights += 1;
                }
            }
        }
        for (pack, def) in db.table::<kind::Pack>().iter() {
            let mut w = World::new(9);
            w.start(
                &[
                    member(&db, "spec:warrior.protection", 13, &[]),
                    member(&db, "spec:priest.holy", 13, &[]),
                    member(&db, "spec:mage.fire", 13, &[]),
                ],
                db.table().id_of(pack),
            );
            for (i, _) in def.units.iter().enumerate() {
                let actor = 3 + u32::try_from(i).unwrap();
                for round in 0..30 {
                    let mut w2 = World {
                        db: w.db.clone(),
                        combat: w.combat.clone(),
                        rng: w.rng.clone(),
                        events: EventBuffer::default(),
                        now: w.now,
                    };
                    scramble(&mut w2, &mut fuzz, actor);
                    let src = match w2.unit(actor).source {
                        UnitSource::Creature { creature, .. } => {
                            db.table().id_of(creature).to_owned()
                        }
                        UnitSource::Hero { .. } => unreachable!(),
                    };
                    assert_legal(&mut w2, actor, &format!("{src} round {round}"));
                    fights += 1;
                }
            }
        }
        assert!(fights > 500, "{fights}");
    }
}

// ---- Task 1.4.4: death, the victory/wipe check, the end of the fight ----

/// `id`'s HP set to 0 as if `killer` (if any) hit it last.
fn kill(w: &mut World, id: u32, killer: Option<u32>) {
    let u = w.combat.unit_mut(UnitId(id)).unwrap();
    u.hp = 0;
    u.killer = killer.map(UnitId);
}

fn set_hp_bp(w: &mut World, id: u32, bp: u32) {
    let u = w.combat.unit_mut(UnitId(id)).unwrap();
    u.hp = u.hp_max() * bp / 10_000;
}

/// Ticks until the fight has a result (at most `limit` ticks).
fn run_to_end(w: &mut World, limit: u64) -> super::unit::FightResult {
    let stop = w.now.0 + limit;
    while w.combat.result.is_none() && w.now.0 < stop {
        w.now = w.now.next();
        let _: Result<(), EffectError> = tick(&mut w.ctx());
    }
    w.combat.result.expect("the fight ended")
}

/// A game whose run is `InCombat` in `combat`.
fn in_game(db: &Arc<ContentDb>, mut combat: Combat) -> crate::Game {
    use crate::state::{Run, RunId, RunPhase};
    let mut game = crate::Game::new(db.clone(), 7);
    combat.started = Tick(1);
    game.state.run = Some({
        let mut run = Run::new(
            RunId(1),
            idle_content::id::DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            0,
            Vec::new(),
            Tick::ZERO,
        );
        run.phase = RunPhase::InCombat;
        run.combat = Some(combat);
        run
    });
    game
}

fn run_phase(game: &crate::Game) -> crate::state::RunPhase {
    game.state.run.as_ref().unwrap().phase.clone()
}

// Done (1.4.4): [COMBAT-081] [RUN-015] the whole party dead ends the fight
// once, as a wipe, and the run as `Finished(Wiped)` at a random pack; the
// fight does not tick again.
#[test]
fn full_party_death_wipes_the_run() {
    use crate::state::{FightSite, RunOutcome, RunPhase};
    let db = db();
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[])], "pack:test.dummy");
    assert_eq!(w.combat.site, FightSite::Random);
    let mut game = in_game(&db, w.combat.clone());
    let mut ticks = 0;
    while run_phase(&game) == RunPhase::InCombat {
        game.tick();
        ticks += 1;
        assert!(ticks < 1000, "no wipe");
    }
    assert_eq!(
        run_phase(&game),
        RunPhase::Finished(RunOutcome::Wiped {
            at: crate::state::WipeSite::Random {
                pack: idle_content::id::PackId::new("pack:test.dummy").unwrap()
            }
        })
    );
    let events = game.drain_events();
    let deaths: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::UnitDied { .. }))
        .collect();
    assert_eq!(deaths.len(), 1);
    assert_eq!(deaths[0].kind, died(0, Some(1)));
    let ended: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::CombatEnded { victory: false, .. }))
        .collect();
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].tick, deaths[0].tick);
    // No restore or resurrection after a wipe.
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitResurrected { .. }))
    );
    for _ in 0..50 {
        game.tick();
    }
    assert!(game.drain_events().is_empty());
}

// Done (1.4.4): [COMBAT-060] after a victory a dead hero comes back at
// `resurrect_hp_bp` / `resurrect_resource_bp` (5000 / 5000) with
// `UnitResurrected`; survivors are restored to full, Rage to 0; the run
// moves to `Rewarding`.
#[test]
fn partial_death_resurrects_at_tuning_percent() {
    use crate::state::RunPhase;
    let db = db();
    let mut w = World::new(7);
    let priest = attacks_only(member(&db, "spec:priest.holy", 13, &["aura:test.steady"]));
    w.start(&[warrior(&db, &[]), priest], "pack:test.dummy");
    kill(&mut w, 1, Some(2));
    w.combat.unit_mut(UnitId(1)).unwrap().resource = 7;
    set_hp_bp(&mut w, 0, 2000);
    w.combat.unit_mut(UnitId(0)).unwrap().resource = 300;
    w.combat.unit_mut(UnitId(2)).unwrap().hp = 1;
    w.drain();
    let mut game = in_game(&db, w.combat.clone());
    let mut ticks = 0;
    while run_phase(&game) == RunPhase::InCombat {
        game.tick();
        ticks += 1;
        assert!(ticks < 100, "no victory");
    }
    assert_eq!(run_phase(&game), RunPhase::Rewarding);
    let combat = game.state.run.as_ref().unwrap().combat.clone().unwrap();
    let tuning = &db.tuning().combat;
    let (warrior, priest) = (
        combat.unit(UnitId(0)).unwrap(),
        combat.unit(UnitId(1)).unwrap(),
    );
    assert_eq!(
        (tuning.resurrect_hp_bp, tuning.resurrect_resource_bp),
        (5000, 5000)
    );
    assert_eq!(priest.state, UnitState::Ready);
    assert_eq!(priest.hp, priest.hp_max() * 5000 / 10_000);
    assert_eq!(priest.resource, priest.stats.resource_max * 5000 / 10_000);
    assert_eq!((warrior.hp, warrior.resource), (warrior.hp_max(), 0));
    let events = game.drain_events();
    let rez: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::UnitResurrected { .. }))
        .map(|e| e.kind.clone())
        .collect();
    assert_eq!(
        rez,
        [EventKind::UnitResurrected {
            unit: UnitId(1),
            hp: priest.hp
        }]
    );
    let order: Vec<&str> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::CombatEnded { victory: true, .. } => Some("ended"),
            EventKind::UnitResurrected { .. } => Some("rez"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["ended", "rez"]);
}

// [COMBAT-060] ADR-0017 reading 3: the restore is a floor and `RestoreMod`
// (here -5000 / -5000 / -2500 bp) moves the tuning keys: 80% HP stays, 20%
// HP and mana rise to 50%, the dead return at 25% HP and 50% mana.
#[test]
fn restore_is_a_floor_moved_by_restore_mod() {
    let db = db();
    let mut w = World::new(7);
    let priest = || {
        attacks_only(member(
            &db,
            "spec:priest.holy",
            13,
            &["aura:test.steady", "aura:test.frail"],
        ))
    };
    w.start(&[priest(), priest(), priest()], "pack:test.dummy");
    set_hp_bp(&mut w, 0, 8000);
    set_hp_bp(&mut w, 1, 2000);
    let p1 = w.combat.unit_mut(UnitId(1)).unwrap();
    p1.resource = p1.stats.resource_max / 5;
    kill(&mut w, 2, None);
    w.combat.unit_mut(UnitId(3)).unwrap().hp = 1;
    let p0_hp = w.unit(0).hp;
    assert_eq!(run_to_end(&mut w, 100), super::unit::FightResult::Victory);
    let (p0, p1, p2) = (w.unit(0), w.unit(1), w.unit(2));
    assert_eq!(p0.hp, p0_hp);
    assert_eq!(p0.resource, p0.stats.resource_max);
    assert_eq!(p1.hp, p1.hp_max() * 5000 / 10_000);
    assert_eq!(p1.resource, p1.stats.resource_max * 5000 / 10_000);
    assert_eq!(p2.hp, p2.hp_max() * 2500 / 10_000);
    assert_eq!(p2.resource, p2.stats.resource_max * 5000 / 10_000);
    // Run auras survive the end of the fight; combat ones do not.
    let ids: Vec<String> = p0
        .auras
        .iter()
        .map(|a| db.table().id_of(a.def).to_owned())
        .collect();
    assert_eq!(ids, ["aura:test.frail"]);
}

// [COMBAT-080] The last enemy and the last hero die in the same tick:
// victory, and the hero is resurrected.
#[test]
fn simultaneous_last_deaths_are_a_victory() {
    let db = db();
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[])], "pack:test.dummy");
    kill(&mut w, 0, Some(1));
    kill(&mut w, 1, Some(0));
    w.drain();
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Victory);
    let got: Vec<EventKind> = w
        .drain()
        .into_iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::UnitDied { .. }
                    | EventKind::CombatEnded { .. }
                    | EventKind::UnitResurrected { .. }
            )
        })
        .map(|e| e.kind)
        .collect();
    assert_eq!(got.len(), 4, "{got:#?}");
    assert_eq!(got[0], died(0, Some(1)));
    assert_eq!(got[1], died(1, Some(0)));
    assert!(matches!(
        got[2],
        EventKind::CombatEnded { victory: true, .. }
    ));
    assert!(matches!(
        got[3],
        EventKind::UnitResurrected {
            unit: UnitId(0),
            ..
        }
    ));
}

// [COMBAT-023] [COMBAT-050] [COMBAT-061] Spec 04 §3.9, ADR-0017 reading 5:
// a death sets `Dead`, cancels the cast, empties the bar, emits `UnitDied
// { killer }`, drops the threat rows and the combat auras (Run auras stay),
// then fires `OnKill` on the killer and `OnAllyDied` / `OnEnemyDied` on
// the living. The dead unit's triggers do not fire.
#[test]
fn death_resolves_in_order_and_fires_triggers() {
    let db = db();
    let mut w = World::new(7);
    w.start(
        &[
            warrior(&db, &["aura:test.on_kill", "aura:test.frail"]),
            warrior(&db, &["aura:test.on_ally_died", "aura:test.on_enemy_died"]),
        ],
        "pack:test.war_party",
    );
    let (rabble, chief) = (UnitId(2), UnitId(3));
    w.combat.threat.set(chief, UnitId(0), 50);
    w.combat.threat.set(chief, UnitId(1), 40);
    w.combat.threat.set(rabble, UnitId(0), 30);
    w.drain();

    // Tick 1: the rabble dies to hero 0.
    kill(&mut w, 2, Some(0));
    w.run_to(START.0 + 1);
    let mark = "aura:test.mark".to_owned();
    let got: Vec<EventKind> = w
        .drain()
        .into_iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::UnitDied { .. }
                    | EventKind::AuraApplied { .. }
                    | EventKind::AuraRemoved { .. }
            )
        })
        .map(|e| e.kind)
        .collect();
    let applied = |t: u32| EventKind::AuraApplied {
        target: UnitId(t),
        aura: mark.clone(),
        source: Some(UnitId(t)),
        stacks: 1,
        until: Some(Tick(START.0 + 1 + 100_000)),
    };
    assert_eq!(got, [died(2, Some(0)), applied(0), applied(1)]);
    assert_eq!(w.combat.threat.row(rabble).count(), 0);

    // Tick 2: hero 0 dies to the chief, mid-cast.
    w.combat.unit_mut(UnitId(0)).unwrap().state = UnitState::Casting {
        ability: key(&db, "ability:warrior.strike"),
        ends_at: Tick(START.0 + 50),
    };
    kill(&mut w, 0, Some(3));
    w.run_to(START.0 + 2);
    let got: Vec<EventKind> = w
        .drain()
        .into_iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::UnitDied { .. }
                    | EventKind::AuraApplied { .. }
                    | EventKind::AuraRemoved { .. }
            )
        })
        .map(|e| e.kind)
        .collect();
    let removed = |a: &str| EventKind::AuraRemoved {
        target: UnitId(0),
        aura: a.to_owned(),
    };
    // Spec 04 §3.9: auras cleared, then `UnitDied`.
    assert_eq!(got[3], died(0, Some(3)));
    let mut gone: Vec<EventKind> = got[..3].to_vec();
    gone.sort_by_key(|e| format!("{e:?}"));
    let mut want = vec![
        removed("aura:test.steady"),
        removed("aura:test.on_kill"),
        removed("aura:test.mark"),
    ];
    want.sort_by_key(|e| format!("{e:?}"));
    assert_eq!(gone, want);
    // Hero 1 already has the mark: a refresh, not a second `AuraApplied`.
    assert_eq!(got.len(), 4, "{got:#?}");
    let dead = w.unit(0);
    assert_eq!(dead.state, UnitState::Dead);
    assert_eq!((dead.atb, dead.cast_targets.len()), (0, 0));
    let kept: Vec<String> = dead
        .auras
        .iter()
        .map(|a| db.table().id_of(a.def).to_owned())
        .collect();
    assert_eq!(kept, ["aura:test.frail"]);
    assert_eq!(
        w.combat.threat.row(chief).collect::<Vec<_>>(),
        [(UnitId(1), 40)]
    );
    assert_eq!(w.unit(0).totals.deaths, 1);
    assert!(w.combat.result.is_none());
}

// [COMBAT-062] ADR-0017 reading 2: fled heroes are no target and do not
// fight; with the rest dead the fight is a wipe. After a victory a fled
// hero keeps its HP.
#[test]
fn fled_heroes_keep_their_hp() {
    let db = db();
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[]), warrior(&db, &[])], "pack:test.dummy");
    w.combat.unit_mut(UnitId(1)).unwrap().state = UnitState::Fled;
    w.combat.unit_mut(UnitId(1)).unwrap().hp = 30;
    kill(&mut w, 0, None);
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Wipe);

    let mut w = World::new(7);
    w.start(&[warrior(&db, &[]), warrior(&db, &[])], "pack:test.dummy");
    w.combat.unit_mut(UnitId(1)).unwrap().state = UnitState::Fled;
    w.combat.unit_mut(UnitId(1)).unwrap().hp = 30;
    set_hp_bp(&mut w, 0, 5000);
    kill(&mut w, 2, Some(0));
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Victory);
    assert_eq!((w.unit(1).state, w.unit(1).hp), (UnitState::Fled, 30));
    assert_eq!(w.unit(0).hp, w.unit(0).hp_max());
}

// [ABIL-060] ADR-0017 reading 1: an enemy side with nobody holding the
// field (dead, fled, or an `optional` add never woken) is beaten.
#[test]
fn fled_and_unwoken_enemies_do_not_hold_the_field() {
    let db = db();
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[])], "pack:test.war_party");
    w.combat.unit_mut(UnitId(2)).unwrap().state = UnitState::Fled;
    let add = w.combat.unit_mut(UnitId(3)).unwrap();
    (add.inactive, add.optional) = (true, true);
    kill(&mut w, 1, Some(0));
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Victory);
}

// Spec 04 §3.11 / spec 06 §3.8: a fight with a boss records a wipe there.
#[test]
fn a_boss_fight_wipes_at_the_boss() {
    let db = db();
    let boss = db
        .table::<idle_content::id::kind::Pack>()
        .ids()
        .find(|p| {
            let pack = db.get(pack(&db, p));
            pack.units.iter().any(|u| {
                let c = db.get(db.key(&u.creature).unwrap());
                c.classification == idle_content::run::Classification::Boss
            })
        })
        .expect("base content has a boss pack")
        .to_owned();
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[])], &boss);
    assert_eq!(w.combat.site, crate::state::FightSite::Boss);
}

// [COMBAT-061] ADR-0017 reading 4: a dead ally with `NoResurrect` is not a
// `dead_ally` target; the healer raises another, or moves on.
#[test]
fn no_resurrect_allies_are_skipped_by_dead_ally() {
    let db = db();
    let mut w = World::new(7);
    let mut healer = member(&db, "spec:priest.holy", 13, &["aura:test.steady"]);
    healer.gambit_overrides = Some(vec![
        rule(10, "always", "ability:test.raise", "dead_ally"),
        rule(90, "always", "basic_attack", "highest_threat_enemy"),
    ]);
    w.start(
        &[
            healer,
            warrior(&db, &["aura:test.no_rez"]),
            warrior(&db, &[]),
        ],
        "pack:test.dummy",
    );
    for id in [1, 2] {
        let u = w.combat.unit_mut(UnitId(id)).unwrap();
        u.hp = 0;
        u.state = UnitState::Dead;
    }
    let raise = key(&db, "ability:test.raise");
    let pick = super::select::select(&mut w.ctx(), UnitId(0)).unwrap();
    assert_eq!((pick.ability, pick.targets), (raise, vec![UnitId(2)]));
    assert!(crate::abilities::check(&w.ctx(), UnitId(0), raise, &[UnitId(1)]).is_err());

    let u = w.combat.unit_mut(UnitId(2)).unwrap();
    u.hp = 10;
    u.state = UnitState::Ready;
    let pick = super::select::select(&mut w.ctx(), UnitId(0)).unwrap();
    assert_ne!(pick.ability, raise);
}

// Every base pack against a level-13 party of three ends within an hour of
// game time (36000 ticks): victory or wipe, never a stall.
#[test]
fn every_base_fight_ends() {
    let db = db();
    let packs: Vec<String> = db
        .table::<idle_content::id::kind::Pack>()
        .ids()
        .filter(|id| !id.starts_with("pack:test."))
        .map(str::to_owned)
        .collect();
    for (i, p) in packs.iter().enumerate() {
        let mut w = World::new(300 + i as u64);
        let party = [
            member(&db, "spec:warrior.protection", 13, &[]),
            member(&db, "spec:priest.holy", 13, &[]),
            member(&db, "spec:mage.fire", 13, &[]),
        ];
        w.start(&party, p);
        let stop = w.now.0 + 36_000;
        while w.combat.result.is_none() && w.now.0 < stop {
            w.now = w.now.next();
            let _: Result<(), EffectError> = tick(&mut w.ctx());
        }
        assert!(w.combat.result.is_some(), "{p}: still fighting");
        let ended = w
            .drain()
            .iter()
            .filter(|e| matches!(e.kind, EventKind::CombatEnded { .. }))
            .count();
        assert_eq!(ended, 1, "{p}");
    }
}

// [ABIL-023] Spec 04 §3.9 (review of 1.4.1): the end of a fight fires
// `OnCombatEnd` on the living after `CombatEnded`, then removes every
// combat-scoped aura, the trigger's own result included.
#[test]
fn combat_end_fires_on_combat_end_then_clears_combat_auras() {
    let db = db();
    let mut w = World::new(7);
    w.start(
        &[warrior(&db, &["aura:test.on_combat_end"])],
        "pack:test.dummy",
    );
    kill(&mut w, 1, Some(0));
    w.drain();
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Victory);
    let got: Vec<String> = w
        .drain()
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::CombatEnded { .. } => Some("ended".to_owned()),
            EventKind::AuraApplied { aura, .. } => Some(format!("+{aura}")),
            EventKind::AuraRemoved {
                target: UnitId(0),
                aura,
            } => Some(format!("-{aura}")),
            _ => None,
        })
        .collect();
    assert_eq!(got[..2], ["ended", "+aura:test.mark"]);
    let mut removed = got[2..].to_vec();
    removed.sort();
    assert_eq!(
        removed,
        [
            "-aura:test.mark",
            "-aura:test.on_combat_end",
            "-aura:test.steady"
        ]
    );
    assert!(w.unit(0).auras.is_empty());
}

// ---- Review of task 1.4.4 ----

// [ABIL-060] A combat MUST NOT end in victory while inactive enemies remain
// unless the pack marks them `optional`: the never-woken chief holds the
// field; the optional rabble does not.
#[test]
fn inactive_enemies_hold_the_field_unless_optional() {
    let db = db();
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[])], "pack:test.ambush");
    assert!(w.unit(2).inactive && !w.unit(2).optional);
    assert!(w.unit(3).inactive && w.unit(3).optional);
    kill(&mut w, 1, Some(0));
    w.run_to(START.0 + 1);
    assert_eq!(w.unit(1).state, UnitState::Dead);
    assert_eq!(
        w.combat.result, None,
        "an inactive, non-optional chief remains"
    );
    kill(&mut w, 2, Some(0));
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Victory);
    assert_eq!(
        w.unit(3).state,
        UnitState::Ready,
        "the optional add is left"
    );
}

// [COMBAT-060] Spec 06 §3.8 No Resurrection: a hero with `NoResurrect`
// stays dead after a victory; the others are restored as usual.
#[test]
fn no_resurrect_heroes_stay_dead_after_a_victory() {
    let db = db();
    let mut w = World::new(7);
    let priest = attacks_only(member(&db, "spec:priest.holy", 13, &["aura:test.steady"]));
    w.start(
        &[warrior(&db, &["aura:test.no_rez"]), priest],
        "pack:test.dummy",
    );
    kill(&mut w, 0, Some(2));
    w.combat.unit_mut(UnitId(2)).unwrap().hp = 1;
    w.drain();
    assert_eq!(run_to_end(&mut w, 100), super::unit::FightResult::Victory);
    assert_eq!((w.unit(0).state, w.unit(0).hp), (UnitState::Dead, 0));
    assert!(
        !w.drain()
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitResurrected { .. })),
        "nobody was raised"
    );
}

// Spec 04 §3.9 / ADR-0017 reading 5: a hit with no source (an aura applied
// without one ticks as its holder) names no killer, and `UnitDied` follows
// the dying unit's `AuraRemoved` events.
#[test]
fn a_sourceless_burn_names_no_killer() {
    let db = db();
    let mut w = World::new(7);
    w.start(
        &[warrior(&db, &[]), warrior(&db, &[])],
        "pack:test.war_party",
    );
    w.drain();
    let burn = aura(&db, "aura:test.burn");
    auras::apply(&mut w.ctx(), UnitId(4), burn, 1, None, None, 1).unwrap();
    w.run_to(START.0 + 12);
    let got: Vec<EventKind> = w
        .drain()
        .into_iter()
        .filter(|e| match &e.kind {
            EventKind::UnitDied { unit, .. } => *unit == UnitId(4),
            EventKind::AuraRemoved { target, .. } => *target == UnitId(4),
            _ => false,
        })
        .map(|e| e.kind)
        .collect();
    assert_eq!(got.last(), Some(&died(4, None)), "{got:?}");
    assert!(got.len() > 1, "auras removed before UnitDied: {got:?}");
    assert_eq!(w.unit(4).totals.damage, 0, "no damage credited to itself");
}

// Spec 06 §3.4 (task 1.5.1): a fight marked `no_restore` (a boss sequence
// pack with more to come) ends with no restore and no resurrection.
#[test]
fn no_restore_fight_keeps_hp_and_the_dead() {
    let db = db();
    let mut w = World::new(7);
    let priest = attacks_only(member(&db, "spec:priest.holy", 13, &["aura:test.steady"]));
    w.start(&[warrior(&db, &[]), priest], "pack:test.dummy");
    w.combat.no_restore = true;
    kill(&mut w, 1, Some(2));
    set_hp_bp(&mut w, 0, 2000);
    let hp = w.unit(0).hp;
    w.combat.unit_mut(UnitId(2)).unwrap().hp = 1;
    assert_eq!(run_to_end(&mut w, 100), super::unit::FightResult::Victory);
    assert_eq!(w.unit(1).state, UnitState::Dead);
    assert!(w.unit(0).hp <= hp, "not restored");
    assert!(
        !w.drain()
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitResurrected { .. }))
    );
}

// Review of 1.10.1: a self buff for "the next cast" (Nature's Swiftness,
// Divine Favor, Nature's Grace) must still be up when the unit's bar
// fills again after casting it ([ABIL-020]: auras expire before ATB fill).
fn first_heal_after(events: &[Event], unit: u32, buff: &str) -> (bool, Option<bool>) {
    let mut seen_buff = false;
    let mut cast = false;
    for e in events {
        match &e.kind {
            EventKind::AbilityUsed {
                unit: u, ability, ..
            } if *u == UnitId(unit) && ability == buff => {
                seen_buff = true;
            }
            EventKind::CastStarted { unit: u, .. } if seen_buff && *u == UnitId(unit) => {
                cast = true;
            }
            EventKind::Heal { source, crit, .. } if seen_buff && *source == UnitId(unit) => {
                return (cast, Some(*crit));
            }
            _ => {}
        }
    }
    (cast, None)
}

// [ABIL-020] [ABIL-040] Nature's Swiftness makes the Shaman's next heal
// instant at base speed.
#[test]
fn natures_swiftness_reaches_the_next_heal() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let mut shaman = member(&db, "spec:shaman.restoration", 20, &[]);
    shaman.gambit_overrides = Some(vec![
        rule(
            10,
            r#"{ "aura_missing_on": { "aura": "aura:shaman.natures_swiftness", "who": "self" } }"#,
            "ability:shaman.natures_swiftness",
            "self",
        ),
        rule(20, "always", "ability:shaman.lesser_healing_wave", "self"),
    ]);
    w.start(&[shaman], "pack:test.dummy");
    w.run_to(START.0 + 120);
    let (cast, heal) = first_heal_after(&w.drain(), 0, "ability:shaman.natures_swiftness");
    assert!(heal.is_some(), "no heal after Nature's Swiftness");
    assert!(!cast, "the heal after Nature's Swiftness had a cast time");
}

// [ABIL-020] Divine Favor makes the Paladin's next heal a critical one.
#[test]
fn divine_favor_reaches_the_next_heal() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let mut paladin = member(&db, "spec:paladin.holy", 20, &[]);
    paladin.gambit_overrides = Some(vec![
        rule(
            10,
            r#"{ "aura_missing_on": { "aura": "aura:paladin.divine_favor", "who": "self" } }"#,
            "ability:paladin.divine_favor",
            "self",
        ),
        rule(20, "always", "ability:paladin.flash_of_light", "self"),
    ]);
    w.start(&[paladin], "pack:test.dummy");
    w.run_to(START.0 + 120);
    let (_, heal) = first_heal_after(&w.drain(), 0, "ability:paladin.divine_favor");
    assert_eq!(heal, Some(true), "the heal after Divine Favor did not crit");
}

// [COMBAT-070] Kick interrupts whichever enemy is casting, not only the
// party's default target (the lowest-id enemy).
#[test]
fn kick_interrupts_a_caster_behind_the_default_target() {
    let mut w = World::new(7);
    let db = w.db.clone();
    let rogue = member(&db, "spec:rogue.combat", 13, &[]);
    w.start(&[rogue], "pack:test.dummy_and_caster");
    assert!(w.unit(2).team == Team::Enemy);
    // The caster starts a cast at 129 and the rogue's bar fills at 137,
    // long before the dummy (unit 1, the default target) dies.
    w.run_to(START.0 + 50);
    let kicked = w.drain().iter().any(|e| {
        matches!(&e.kind, EventKind::AbilityUsed { unit, ability, targets }
            if *unit == UnitId(0) && ability == "ability:rogue.kick" && targets == &[UnitId(2)])
    });
    assert!(kicked, "the rogue never kicked the casting enemy");
}

// Task 1.10.5: every kit ability in play at level 25 (`tests/kits.rs`).
mod kits;

// Issue #68 I68.4: learned abilities and quality power (`tests/learned.rs`).
mod learned;

// ---- Task 1.10.8: the fight length cap (ADR-0040) ----

/// The cap, and a level-1 warrior against a creature that heals itself to
/// full every turn and never attacks: the warrior can never kill it, and it
/// can never kill the warrior.
fn mender_fight() -> (World, u64) {
    let db = db();
    let cap = u64::from(db.tuning().combat.combat_max_ticks);
    let mut w = World::new(7);
    w.start(&[warrior(&db, &[])], "pack:test.mender");
    w.drain();
    (w, cap)
}

// Done (1.10.8): [COMBAT-082] A creature that out-heals the party (Lady
// Anacondra's shape): the fight goes on through tick `cap - 1` and ends as a
// wipe on tick `cap`, once, with everyone alive and damage really done.
#[test]
fn a_fight_nobody_can_finish_is_a_wipe_on_the_tick_it_reaches_the_cap() {
    let (mut w, cap) = mender_fight();
    let start = w.combat.started.0;
    w.run_to(start + cap - 1);
    assert_eq!(w.combat.result, None, "still going before the cap");
    let before = w.drain();
    assert!(
        before
            .iter()
            .any(|e| matches!(e.kind, EventKind::Damage { .. })),
        "the warrior does hit it"
    );
    assert!(
        before
            .iter()
            .any(|e| matches!(e.kind, EventKind::Heal { .. }))
    );
    w.run_to(start + cap);
    assert_eq!(w.combat.result, Some(super::unit::FightResult::Wipe));
    assert_eq!(w.combat.ended, Some(Tick(start + cap)));
    let ending = w.drain();
    let ended: Vec<_> = ending
        .iter()
        .filter(|e| matches!(e.kind, EventKind::CombatEnded { victory: false, .. }))
        .collect();
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].tick, Tick(start + cap));
    assert!(w.unit(0).alive() && w.unit(1).alive());
    // The fight does not tick after it.
    w.run_to(start + cap + 40);
    assert!(w.drain().is_empty());
}

// Done (1.10.8): [COMBAT-082] [COMBAT-080] The last enemy dying on the cap's
// tick is a victory: the side check comes first.
#[test]
fn a_kill_on_the_caps_tick_is_a_victory() {
    let (mut w, cap) = mender_fight();
    w.now = Tick(w.combat.started.0 + cap - 1);
    w.combat.unit_mut(UnitId(1)).unwrap().hp = 0;
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Victory);
}

// Done (1.10.8): [COMBAT-082] A party that dies on the cap's tick wipes as
// it would have anyway, with its deaths.
#[test]
fn a_party_death_on_the_caps_tick_is_the_same_wipe() {
    let (mut w, cap) = mender_fight();
    w.now = Tick(w.combat.started.0 + cap - 1);
    kill(&mut w, 0, Some(1));
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Wipe);
    assert!(
        w.drain()
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitDied { .. }))
    );
}

// Done (1.10.8): [COMBAT-082] A fight already past the cap (a save of a fight
// older than a newly lowered cap) ends on its next tick, not never.
#[test]
fn a_fight_older_than_the_cap_ends_on_its_next_tick() {
    let (mut w, cap) = mender_fight();
    w.now = Tick(w.combat.started.0 + cap + 500);
    assert_eq!(run_to_end(&mut w, 1), super::unit::FightResult::Wipe);
}
