//! Issue #68, task I68.4: a hero fights with its learned abilities only
//! (spec 05 §5.3 `[ABIL-065]`), each scaled by its quality (`[ABIL-064]`).

use idle_content::common::Rarity;
use idle_content::key::AbilityKey;

use super::*;
use crate::abilities::{self, auras};

/// `m` knowing only `learned`, each at its quality.
fn knowing(db: &ContentDb, mut m: Member, learned: &[(&str, Rarity)]) -> Member {
    m.abilities = learned.iter().map(|&(a, q)| (key(db, a), q)).collect();
    m
}

fn uses(unit: &super::super::unit::Unit, db: &ContentDb, ability: &str) -> bool {
    let k: AbilityKey = key(db, ability);
    unit.gambits.iter().any(|g| g.ability == Some(k))
}

// [ABIL-065] A protection warrior who has not learned Taunt has no Taunt rule,
// though its default list ranks Taunt first, and never casts it in a fight;
// one who learned it keeps the rule.
#[test]
fn an_unlearned_taunt_is_never_cast() {
    let db = db();
    let warrior = |learned: &[(&str, Rarity)]| {
        let m = member(&db, "spec:warrior.protection", 13, &[]);
        knowing(&db, m, learned)
    };
    let without = warrior(&[("ability:warrior.sunder_armor", Rarity::Common)]);
    let with = warrior(&[
        ("ability:warrior.sunder_armor", Rarity::Common),
        ("ability:warrior.taunt", Rarity::Common),
    ]);
    let mut w = World::new(7);
    w.start(&[without, with], "pack:test.war_party");
    assert!(!uses(w.unit(0), &db, "ability:warrior.taunt"));
    assert!(uses(w.unit(0), &db, "ability:warrior.sunder_armor"));
    assert!(uses(w.unit(1), &db, "ability:warrior.taunt"));
    w.run_to(START.0 + 2_000);
    let taunted = w.drain().iter().any(|e| {
        matches!(&e.kind, EventKind::AbilityUsed { unit, ability, .. }
            if *unit == UnitId(0) && ability == "ability:warrior.taunt")
    });
    assert!(!taunted, "unit 0 taunted without knowing Taunt");
}

// [ABIL-065] [COMBAT-075] A player list naming an ability the hero has not
// learned loses that rule at setup; the saved list keeps it.
#[test]
fn a_player_rule_for_an_unlearned_ability_is_dropped() {
    let db = db();
    let mut m = member(&db, "spec:warrior.protection", 13, &[]);
    m.gambit_overrides = Some(vec![
        rule(
            10,
            "always",
            "ability:warrior.taunt",
            "highest_threat_enemy",
        ),
        rule(
            20,
            "always",
            "ability:warrior.sunder_armor",
            "highest_threat_enemy",
        ),
    ]);
    let m = knowing(&db, m, &[("ability:warrior.sunder_armor", Rarity::Common)]);
    let rules = setup::hero_gambits(&db, &m);
    let player: Vec<_> = rules
        .iter()
        .filter(|g| g.source == GambitSource::Player)
        .filter_map(|g| g.ability)
        .collect();
    assert_eq!(
        player,
        vec![key::<idle_content::id::kind::Ability>(
            &db,
            "ability:warrior.sunder_armor"
        )]
    );
    assert_eq!(m.gambit_overrides.as_ref().unwrap().len(), 2);
}

/// One cast of `ability` by unit 0 (spell power 5000, no variance or crit)
/// on unit `target` (500,000 of 1,000,000 HP), then its aura's first periodic
/// tick: `(cast amounts, tick amounts)` of unit 0's `Damage` and `Heal`.
fn cast_and_tick(
    spec: &str,
    ability: &str,
    quality: Rarity,
    target: u32,
    every: u64,
) -> (Vec<u32>, Vec<u32>) {
    let db = db();
    let m = member(&db, spec, 13, &["aura:test.steady"]);
    let m = knowing(&db, m, &[(ability, quality)]);
    let mut w = World::new(11);
    w.start(&[m], "pack:test.dummy");
    w.drain();
    w.combat.unit_mut(UnitId(0)).unwrap().stats.spell_power = 5_000;
    let t = w.combat.unit_mut(UnitId(target)).unwrap();
    t.stats.health = 1_000_000;
    t.hp = 500_000;
    let k: AbilityKey = key(&db, ability);
    abilities::resolve(&mut w.ctx(), UnitId(0), k, vec![UnitId(target)]).unwrap();
    let amounts = |events: Vec<Event>| -> Vec<u32> {
        events
            .into_iter()
            .filter_map(|e| match e.kind {
                EventKind::Damage { source, amount, .. }
                | EventKind::Heal { source, amount, .. }
                    if source == UnitId(0) =>
                {
                    Some(amount)
                }
                _ => None,
            })
            .collect()
    };
    let cast = amounts(w.drain());
    w.now = Tick(w.now.0 + every);
    auras::tick(&mut w.ctx()).unwrap();
    (cast, amounts(w.drain()))
}

fn scaled(common: &[u32], bp: u32) -> Vec<u32> {
    common.iter().map(|&a| a * bp / 10_000).collect()
}

// [ABIL-064] Same seed, same fight: an Epic Fireball's hit and its DoT tick
// are 145% of a Common one's, truncated (integer-exact).
#[test]
fn an_epic_fireball_hits_and_burns_for_145_percent() {
    let fireball = |q| cast_and_tick("spec:mage.fire", "ability:mage.fireball", q, 1, 20);
    let (hit, tick) = fireball(Rarity::Common);
    assert_eq!(hit.len(), 1);
    assert_eq!(tick.len(), 1);
    assert!(hit[0] > 1_000 && tick[0] > 100, "{hit:?} {tick:?}");
    let epic = db().tuning().abilities.quality_power_bp.epic;
    assert_eq!(epic, 14_500);
    assert_eq!(
        fireball(Rarity::Epic),
        (scaled(&hit, epic), scaled(&tick, epic))
    );
}

// [ABIL-064] A Rare Renew's tick heals 125% of a Common one's.
#[test]
fn a_rare_renew_ticks_for_125_percent() {
    let renew = |q| cast_and_tick("spec:priest.holy", "ability:priest.renew", q, 0, 30);
    let (cast, tick) = renew(Rarity::Common);
    assert!(cast.is_empty());
    assert_eq!(tick.len(), 1);
    assert!(tick[0] > 100, "{tick:?}");
    let rare = db().tuning().abilities.quality_power_bp.rare;
    assert_eq!(rare, 12_500);
    assert_eq!(renew(Rarity::Rare), (Vec::new(), scaled(&tick, rare)));
}

// [ABIL-064] A shield the cast sizes (Power Word: Shield) holds the quality
// factor; the unit's quality map leaves Common out.
#[test]
fn a_quality_shield_and_the_units_factor_map() {
    let db = db();
    let shield = |q| {
        let m = member(&db, "spec:priest.holy", 13, &["aura:test.steady"]);
        let m = knowing(&db, m, &[("ability:priest.power_word_shield", q)]);
        let mut w = World::new(3);
        w.start(&[m], "pack:test.dummy");
        w.combat.unit_mut(UnitId(0)).unwrap().stats.spell_power = 5_000;
        let k: AbilityKey = key(&db, "ability:priest.power_word_shield");
        let quality = w.unit(0).quality.clone();
        abilities::resolve(&mut w.ctx(), UnitId(0), k, vec![UnitId(0)]).unwrap();
        let left = w.unit(0).auras.iter().map(|a| a.absorb_left).max().unwrap();
        (left, quality)
    };
    let (common, map) = shield(Rarity::Common);
    assert!(common > 0);
    assert!(map.is_empty());
    let (epic, map) = shield(Rarity::Epic);
    assert_eq!(epic, common * 14_500 / 10_000);
    assert_eq!(map.values().copied().collect::<Vec<_>>(), [14_500]);
}

// [PRES-140] The hotbar's inputs: a party unit's `UnitSpawn` lists its learned
// abilities in learn order with their quality, a creature's none; and each
// `CooldownStarted.ready_at` is the tick the unit's cooldown map holds for it.
#[test]
fn spawns_list_learned_abilities_and_cooldowns_match_the_map() {
    let db = db();
    let learned = [
        ("ability:warrior.taunt", Rarity::Rare),
        ("ability:warrior.sunder_armor", Rarity::Common),
    ];
    let m = knowing(
        &db,
        member(&db, "spec:warrior.protection", 13, &[]),
        &learned,
    );
    let mut w = World::new(7);
    w.start(&[m], "pack:test.caster");
    let units = w
        .drain()
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::CombatStarted { units, .. } => Some(units),
            _ => None,
        })
        .expect("CombatStarted");
    let want: Vec<(String, Rarity)> = learned.iter().map(|&(a, q)| (a.to_owned(), q)).collect();
    assert_eq!(units[0].abilities, want);
    assert!(units[1..].iter().all(|u| u.abilities.is_empty()));

    let mut seen = Vec::new();
    for t in 1..400 {
        w.run_to(t);
        for e in w.drain() {
            if let EventKind::CooldownStarted {
                unit,
                ability,
                ready_at,
            } = e.kind
            {
                assert!(ready_at > e.tick, "a cooldown ends after it starts");
                let k: AbilityKey = key(&db, &ability);
                assert_eq!(
                    w.combat.unit(unit).unwrap().cooldowns.get(&k),
                    Some(&ready_at),
                    "{ability} on {unit:?}"
                );
                seen.push((unit, ability));
            }
        }
    }
    assert!(
        seen.iter()
            .any(|(u, a)| *u == UnitId(1) && a == "ability:test.slow_bolt"),
        "Slow Bolt (cooldown 60) went on cooldown: {seen:?}"
    );
}
