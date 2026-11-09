//! Spec 05 §4.1 aura engine tests (task 1.3.3): tick, periodic, expiry,
//! triggers, scopes, recomposition, `[SIM-053]` coalescing, and the
//! boss-phase-by-aura acceptance test.

use super::*;
use crate::abilities::triggers::{self, Fired};

impl World {
    fn at(&mut self, tick: u64) -> &mut Self {
        self.now = Tick(tick);
        self
    }

    fn tick(&mut self) {
        auras::tick(&mut self.ctx()).unwrap();
    }

    /// Ticks `from..=to` and returns every event.
    fn tick_through(&mut self, from: u64, to: u64) -> Vec<EventKind> {
        for t in from..=to {
            self.at(t).tick();
        }
        self.drain()
    }

    fn give_from(&mut self, target: u32, id: &str, source: u32) {
        let key = aura(&self.db, id);
        auras::apply(
            &mut self.ctx(),
            UnitId(target),
            key,
            1,
            None,
            Some(UnitId(source)),
            0,
        )
        .unwrap();
        self.drain();
    }

    fn hit(&mut self, source: u32, target: u32, flat: i32) -> Vec<EventKind> {
        self.run(
            &dmg(School::Shadow, DamageKind::Spell, flat, 0),
            source,
            &[target],
        )
        .unwrap();
        self.drain()
    }
}

fn applied(events: &[EventKind], id: &str) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, EventKind::AuraApplied { aura, .. } | EventKind::AuraRefreshed { aura, .. } if aura == id))
        .count()
}

fn heals(events: &[EventKind]) -> Vec<(u32, u32, u32)> {
    events
        .iter()
        .filter_map(|e| match e {
            EventKind::Heal {
                source,
                target,
                amount,
                ..
            } => Some((source.0, target.0, *amount)),
            _ => None,
        })
        .collect()
}

// [ABIL-020] Renew (150 ticks, every 30) heals 5 times, then expires with
// AuraExpired after its last tick in the same tick.
#[test]
fn periodic_fires_every_period_then_expires() {
    let mut w = world();
    w.um(0).hp = 100;
    w.give_from(0, "aura:priest.renew", 1);
    let events = w.tick_through(101, 260);
    assert_eq!(heals(&events).len(), 5, "{events:?}");
    let expired: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, EventKind::AuraExpired { target: UnitId(0), aura } if aura == "aura:priest.renew"))
        .collect();
    assert_eq!(expired.len(), 1);
    assert!(w.has(0, "aura:priest.renew").is_none());
    // The last heal and the expiry share tick 250: heal first.
    let last_heal = events
        .iter()
        .rposition(|e| matches!(e, EventKind::Heal { .. }));
    let exp = events
        .iter()
        .position(|e| matches!(e, EventKind::AuraExpired { .. }));
    assert!(last_heal < exp);
}

// [ABIL-020] spec 05 §10 Q1: periodic effects use the source's power
// snapshot from application, not its live stats.
#[test]
fn periodic_uses_the_power_snapshot() {
    let amount = |sp_at_apply: u32, sp_later: u32| {
        let mut w = world();
        w.um(0).hp = 100;
        w.um(1).stats.spell_power = sp_at_apply;
        w.give_from(0, "aura:priest.renew", 1);
        w.um(1).stats.spell_power = sp_later;
        heals(&w.tick_through(101, 130))[0].2
    };
    assert_eq!(amount(100, 100), amount(100, 900));
    assert!(amount(900, 100) > amount(100, 100));
}

// [ABIL-020] spec 05 §10 Q1 (task 1.3.6): a periodic `TriggerAbility` cast by
// the aura's caster inherits the power snapshot and the stack multiplier,
// so the source's SP changing after application does not change the heal.
#[test]
fn periodic_trigger_ability_inherits_the_snapshot() {
    let amount = |sp_at_apply: u32, sp_later: u32, stacks: u8| {
        let mut w = world();
        w.um(0).hp = 100;
        w.um(1).stats.spell_power = sp_at_apply;
        let key = aura(&w.db, "aura:test.relay");
        auras::apply(
            &mut w.ctx(),
            UnitId(0),
            key,
            stacks,
            None,
            Some(UnitId(1)),
            0,
        )
        .unwrap();
        w.drain();
        w.um(1).stats.spell_power = sp_later;
        let h = heals(&w.tick_through(101, 130));
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!((h[0].0, h[0].1), (1, 0), "the source heals the holder");
        h[0].2
    };
    let base = amount(100, 100, 1);
    assert!(base > 0);
    assert_eq!(base, amount(100, 300, 1), "live SP is ignored");
    assert!(amount(300, 100, 1) > base, "the snapshot is used");
    let two = amount(100, 100, 2);
    assert!(two.abs_diff(2 * base) <= 1, "{base} {two}");
}

// [ABIL-020] spec 05 §10 Q1 (task 1.3.6): a periodic `TriggerAbility` cast by
// another unit (`as_caster: target`, the holder) uses that unit's live
// stats and one stack; the snapshot belongs to the aura's caster.
#[test]
fn periodic_trigger_ability_by_another_caster_uses_live_stats() {
    let amount = |holder_sp: u32, stacks: u8| {
        let mut w = world();
        w.um(0).hp = 100;
        w.um(1).stats.spell_power = 300;
        let key = aura(&w.db, "aura:test.self_relay");
        auras::apply(
            &mut w.ctx(),
            UnitId(0),
            key,
            stacks,
            None,
            Some(UnitId(1)),
            0,
        )
        .unwrap();
        w.drain();
        w.um(0).stats.spell_power = holder_sp;
        let h = heals(&w.tick_through(101, 130));
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!((h[0].0, h[0].1), (0, 0), "the holder heals itself");
        h[0].2
    };
    let base = amount(100, 1);
    assert!(amount(200, 1) > base, "the holder's live SP is used");
    assert_eq!(base, amount(100, 2), "stacks do not carry over");
}

// [ABIL-020] `scales_with_stacks`: two stacks of Bazzalan's poison tick
// for twice one stack (flat 0, so only rounding differs).
#[test]
fn periodic_scales_with_stacks() {
    let tick_with = |stacks: u8| {
        let mut w = world();
        let key = aura(&w.db, "aura:creature.bazzalan_poison");
        auras::apply(
            &mut w.ctx(),
            UnitId(0),
            key,
            stacks,
            None,
            Some(UnitId(2)),
            0,
        )
        .unwrap();
        w.drain();
        damage_events(&w.tick_through(101, 130))[0].1
    };
    let (one, two) = (tick_with(1), tick_with(2));
    assert!(one > 0);
    assert!(two.abs_diff(2 * one) <= 1, "{one} {two}");
}

// [COMBAT-050] Spec 04 §3.7: a DoT's periodic damage is its source's, so the
// threat lands on the source's row (the tank's role multiplier, 30000 since
// task 5.2.4, included).
#[test]
fn periodic_damage_threat_goes_to_the_source() {
    let mut w = world();
    w.um(0).stats.spell_power = 500;
    w.give_from(2, "aura:creature.immolate", 0);
    let dealt: i64 = w
        .tick_through(101, 130)
        .iter()
        .filter_map(|e| match e {
            EventKind::Damage { source, amount, .. } if source.0 == 0 => Some(i64::from(*amount)),
            _ => None,
        })
        .sum();
    assert!(dealt > 0);
    assert_eq!(
        w.combat.threat.get(UnitId(2), UnitId(0)),
        dealt * 30000 / 10000
    );
    assert_eq!(w.combat.threat.row(UnitId(2)).count(), 1);
}

// [ABIL-020] A DoT stays its caster's after the caster dies: the source is
// still the Damage source.
#[test]
fn periodic_keeps_a_dead_source() {
    let mut w = world();
    w.give_from(2, "aura:creature.immolate", 0);
    w.um(0).state = UnitState::Dead;
    w.um(0).hp = 0;
    let events = w.tick_through(101, 130);
    let srcs: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            EventKind::Damage { source, .. } => Some(source.0),
            _ => None,
        })
        .collect();
    assert_eq!(srcs, [0]);
}

// [SIM-053] Aura ticks coalesce per unit per tick: two fire DoTs from one
// source make one Damage event; another source's HoT stays its own.
#[test]
fn aura_ticks_coalesce_per_unit_per_tick() {
    let mut w = world();
    w.give_from(2, "aura:creature.immolate", 0); // every 30
    w.give_from(2, "aura:mage.fireball", 0); // every 20
    w.give_from(2, "aura:priest.renew", 3); // every 30
    w.um(2).hp = 500;
    // Tick 160 is due for all three (130 and 120 have passed undue ticks).
    let mut events = Vec::new();
    for t in 101..=160 {
        w.at(t).tick();
        if t == 160 {
            events = w.events.drain();
        } else {
            w.drain();
        }
    }
    let kinds: Vec<_> = events.iter().map(|e| &e.kind).collect();
    let damage: Vec<_> = kinds
        .iter()
        .filter(|e| matches!(e, EventKind::Damage { .. }))
        .collect();
    assert_eq!(damage.len(), 1, "{kinds:?}");
    assert_eq!(
        heals(&events.iter().map(|e| e.kind.clone()).collect::<Vec<_>>()).len(),
        1
    );
    let seqs: Vec<u32> = events.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, (0..events.len() as u32).collect::<Vec<_>>());
    // The merged event carries the final HP.
    let last_hp = events
        .iter()
        .rev()
        .find_map(|e| match e.kind {
            EventKind::Damage { hp, .. } | EventKind::Heal { hp, .. } => Some(hp),
            _ => None,
        })
        .unwrap();
    assert_eq!(last_hp, w.u(2).hp);
}

// [DOM-020] [ABIL-025] [ABIL-024] Acceptance: Taragaman's phase is an aura,
// no boss code. Crossing 30% HP fires once: Enraged on him, then Fire Nova
// on every party unit. Healing and re-crossing does not fire again (`once`).
#[test]
fn boss_phase_by_aura() {
    let mut w = world();
    w.give(2, "aura:boss.taragaman.enrage");
    w.um(2).hp = 400;
    let before = w.hit(0, 2, 50); // 350 HP = 35%: above 30%
    assert_eq!(applied(&before, "aura:generic.enraged_30"), 0);
    let events = w.hit(0, 2, 100); // 250 HP: crosses
    let order: Vec<String> = events
        .iter()
        .map(|e| match e {
            EventKind::Damage { source, target, .. } => format!("dmg {}>{}", source.0, target.0),
            EventKind::AuraApplied { target, aura, .. } => format!("aura {} {aura}", target.0),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        order,
        [
            "dmg 0>2",
            "aura 2 aura:generic.enraged_30",
            "dmg 2>0",
            "dmg 2>1"
        ]
    );
    assert!(w.has(2, "aura:generic.enraged_30").is_some());
    // Still below: nothing more.
    assert_eq!(damage_events(&w.hit(0, 2, 10)).len(), 1);
    // `once`: back above and down again does not re-fire.
    w.um(2).hp = 1000;
    let again = w.hit(0, 2, 900);
    assert_eq!(damage_events(&again).len(), 1);
    assert_eq!(applied(&again, "aura:generic.enraged_30"), 0);
}

// [ABIL-024] "A triggered ability's own triggers may fire": Fire Nova,
// triggered by Taragaman's phase aura (level 1), fires the triggers of the
// units it hits at level 2. Echo on the tank answers once; Echo's own
// damage (level 3) fires nothing.
#[test]
fn triggered_ability_fires_its_targets_triggers() {
    let mut w = world();
    w.give(2, "aura:boss.taragaman.enrage");
    w.give(0, "aura:test.echo");
    w.um(2).hp = 400;
    let events = w.hit(1, 2, 150); // 250 HP: crosses 30%
    let hits: Vec<(u32, u32)> = events
        .iter()
        .filter_map(|e| match e {
            EventKind::Damage { source, target, .. } => Some((source.0, target.0)),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [(1, 2), (2, 0), (0, 0), (2, 1)], "{events:?}");
}

// [ABIL-025] A `once: false` threshold (trait Brave, 35%) re-arms when HP
// rises back above it and fires again on the next crossing. Permanent
// auras attach without events ([ABIL-023]).
#[test]
fn hp_threshold_rearms_when_not_once() {
    let mut w = world();
    let brave = aura(&w.db, "aura:trait.brave");
    let now = w.now;
    let db = w.db.clone();
    auras::attach_permanent(&db, w.um(0), [brave], now);
    assert!(w.drain().is_empty(), "permanent auras are not announced");
    w.um(0).hp = 400;
    assert_eq!(applied(&w.hit(2, 0, 100), "aura:trait.brave_surge"), 1);
    assert_eq!(applied(&w.hit(2, 0, 10), "aura:trait.brave_surge"), 0);
    w.run(&heal(800, 0), 1, &[0]).unwrap();
    w.drain();
    let again = w.hit(2, 0, 800);
    assert_eq!(applied(&again, "aura:trait.brave_surge"), 1, "{again:?}");
}

// [ABIL-024] Recursion guard: an aura that damages its holder whenever it
// is damaged stops after `trigger_recursion_max` (2) levels.
#[test]
fn self_triggering_aura_terminates_at_depth_two() {
    let mut w = world();
    w.give(2, "aura:test.echo");
    let events = w.hit(0, 2, 50);
    let max = usize::from(w.db.tuning().combat.trigger_recursion_max);
    assert_eq!(max, 2);
    assert_eq!(damage_events(&events).len(), 1 + max, "{events:?}");
}

// [ABIL-024] `cooldown_ticks` is per instance; `chance_bp` takes one
// combat draw when the trigger is ready, none while it cools down.
#[test]
fn trigger_cooldown_and_chance_draws() {
    let mut w = world();
    w.give(0, "aura:test.lucky"); // on shadow hit: test.once on the victim, cd 30
    let mut plain = world();
    let r0 = w.rng.clone();
    assert_eq!(r0, plain.rng);
    w.hit(0, 2, 10);
    plain.hit(0, 2, 10);
    assert!(
        w.has(2, "aura:test.once").is_some(),
        "Target = the unit hit"
    );
    let mut expect = plain.rng.clone();
    expect.roll_bp(Stream::Combat, "aura.trigger");
    assert_eq!(w.rng, expect, "one trigger draw");
    // On cooldown at +10: no draw, nothing fires on unit 3.
    w.at(110);
    plain.at(110);
    w.hit(0, 3, 10);
    plain.hit(0, 3, 10);
    assert!(w.has(3, "aura:test.once").is_none());
    let mut expect = plain.rng.clone();
    expect.roll_bp(Stream::Combat, "aura.trigger");
    assert_eq!(w.rng, expect, "still only the first draw");
    // Ready again at +30.
    w.at(130).hit(0, 3, 10);
    assert!(w.has(3, "aura:test.once").is_some());
}

// [ABIL-061] Fire Shield: `Who::Attacker` is the unit that hit the holder.
#[test]
fn on_damaged_targets_the_attacker() {
    let mut w = world();
    w.give(2, "aura:creature.fire_shield"); // on physical damage only
    assert_eq!(damage_events(&w.hit(1, 2, 10)).len(), 1, "shadow: no burn");
    w.run(&dmg(School::Physical, DamageKind::Melee, 10, 0), 1, &[2])
        .unwrap();
    let events = w.drain();
    let hits: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            EventKind::Damage { source, target, .. } => Some((source.0, target.0)),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [(1, 2), (2, 1)]);
}

// [ABIL-060] Asleep breaks on damage taken; a hit that does nothing
// (immune) does not wake.
#[test]
fn asleep_breaks_on_damage() {
    let mut w = world();
    w.give(2, "aura:test.sleep");
    w.give(2, "aura:test.fire_ward");
    w.run(&dmg(School::Fire, DamageKind::Spell, 50, 0), 0, &[2])
        .unwrap();
    w.drain();
    assert!(w.has(2, "aura:test.sleep").is_some());
    let events = w.hit(0, 2, 10);
    assert!(w.has(2, "aura:test.sleep").is_none());
    assert!(matches!(
        events.as_slice(),
        [EventKind::Damage { .. }, EventKind::AuraRemoved { aura, .. }] if aura == "aura:test.sleep"
    ));
}

// [ABIL-021] OnStackMax fires once as stacks reach max_stacks.
#[test]
fn on_stack_max_fires_at_max() {
    let mut w = world();
    for _ in 0..2 {
        w.give_from(0, "aura:test.stacking", 1);
    }
    assert!(w.has(1, "aura:test.once").is_none());
    w.give_from(0, "aura:test.stacking", 1);
    assert_eq!(w.has(0, "aura:test.stacking").unwrap().stacks, 3);
    assert!(w.has(1, "aura:test.once").is_some(), "caster = source");
    w.um(1).auras.clear();
    w.give_from(0, "aura:test.stacking", 1);
    assert!(w.has(1, "aura:test.once").is_none(), "already at max");
}

// [ABIL-020] OnTick every 20 ticks since application; OnExpire after the
// AuraExpired event.
#[test]
fn on_tick_and_on_expire() {
    let mut w = world();
    w.give(0, "aura:test.ticker");
    let events = w.tick_through(101, 140);
    let deltas: Vec<i32> = events
        .iter()
        .filter_map(|e| match e {
            EventKind::ResourceChanged { delta, .. } => Some(*delta),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, [-10, -10]);
    let mut w = world();
    w.give(0, "aura:test.fading"); // 50 ticks
    assert!(w.tick_through(101, 149).is_empty());
    let events = w.tick_through(150, 150);
    assert!(matches!(
        events.as_slice(),
        [EventKind::AuraExpired { aura, .. }, EventKind::AuraApplied { aura: once, .. }]
            if aura == "aura:test.fading" && once == "aura:test.once"
    ));
}

// [ABIL-024] Combat-start/end, death and kill triggers fire through the
// same entry point (combat calls it from 1.4.1/1.4.4).
#[test]
fn combat_start_trigger_fires() {
    let mut w = world();
    let eager = aura(&w.db, "aura:trait.eager");
    let now = w.now;
    let db = w.db.clone();
    auras::attach_permanent(&db, w.um(0), [eager], now);
    triggers::fire(&mut w.ctx(), UnitId(0), Fired::CombatStart, None, 1).unwrap();
    assert_eq!(applied(&w.drain(), "aura:trait.eager_burst"), 1);
}

// [COMBAT-001] [COMBAT-002] [COMBAT-003] Stat auras recompose the cached
// stats; stacks multiply amounts (one +2000 factor for 2 × +1000); the
// missing HP is kept; expiry recomposes back.
#[test]
fn stat_auras_recompose_keeping_missing_hp() {
    let mut w = world();
    w.um(0).hp = 600;
    w.give(0, "aura:test.vigor");
    assert_eq!(w.u(0).hp_max(), (1000 + 100) * 11000 / 10000);
    assert_eq!(w.u(0).hp, 600 + 210);
    w.give(0, "aura:test.vigor");
    assert_eq!(w.u(0).hp_max(), (1000 + 200) * 12000 / 10000);
    assert_eq!(w.u(0).hp, 810 + 230);
    let events = w.tick_through(101, 400);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EventKind::AuraExpired { .. }))
    );
    assert_eq!(w.u(0).hp_max(), 1000);
    assert_eq!(w.u(0).hp, 1000, "clamped to the new max");
}

// spec 04 §3.6: a Rage unit's pool is tuning `rage_max`, not a stat.
#[test]
fn rage_pool_comes_from_tuning() {
    let mut w = world();
    w.um(0).resource_kind = Some(Resource::Rage);
    let s = auras::composed(&w.db, w.u(0));
    assert_eq!(s.resource_max, w.db.tuning().combat.rage_max);
}

// [ABIL-050] Run holders without a Unit use the same stack and
// unique-group rules; [ABIL-023] combat end drops Combat auras only.
#[test]
fn run_holder_and_combat_end_scopes() {
    let w = world();
    let cry = aura(&w.db, "aura:test.rival_cry");
    let shout = aura(&w.db, "aura:test.rival_shout");
    let mut list = Vec::new();
    let out = auras::apply_outside(&w.db, &mut list, cry, 1, Tick(5));
    assert!(out.change.is_some() && out.removed.is_empty());
    let out = auras::apply_outside(&w.db, &mut list, shout, 1, Tick(6));
    assert_eq!(out.removed, [cry], "newer wins in the unique group");
    assert_eq!(list.len(), 1);

    let mut w = world();
    w.give(0, "aura:test.rival_cry");
    w.give(0, "aura:priest.renew");
    w.give(2, "aura:test.fading");
    auras::end_combat(&mut w.ctx());
    let events = w.drain();
    let gone: Vec<_> = events
        .iter()
        .map(|e| match e {
            EventKind::AuraRemoved { target, aura } => (target.0, aura.as_str()),
            other => panic!("only AuraRemoved: {other:?}"),
        })
        .collect();
    assert_eq!(gone, [(0, "aura:priest.renew"), (2, "aura:test.fading")]);
    assert!(w.has(0, "aura:test.rival_cry").is_some());
    assert!(w.has(1, "aura:test.once").is_none(), "no OnExpire");
}

/// Combat draws taken between two RNG states.
fn draws_between(before: &crate::rng::Rng, after: &crate::rng::Rng) -> usize {
    let mut r = before.clone();
    for n in 0..10_000 {
        if &r == after {
            return n;
        }
        r.roll_bp(Stream::Combat, "probe");
    }
    usize::MAX
}

// [ABIL-024] An `OnTick { every_ticks: 20 }` trigger is one event per
// period: a failed `chance_bp` roll waits for the next period instead of
// drawing again every tick.
#[test]
fn on_tick_chance_draws_once_per_period() {
    let mut w = world();
    w.give(0, "aura:test.rare_ticker");
    let r0 = w.rng.clone();
    w.tick_through(101, 200);
    assert_eq!(draws_between(&r0, &w.rng), 5);
}

// [ABIL-024] Triggers fire only on a living holder: a trigger that kills
// its holder stops the holder's later triggers for the same event.
#[test]
fn dead_holder_fires_no_more_triggers() {
    let mut w = world();
    w.give(2, "aura:test.suicide");
    w.give(2, "aura:test.afterlife");
    w.hit(0, 2, 10);
    assert_eq!(w.u(2).hp, 0);
    assert!(w.has(0, "aura:test.once").is_none());
    assert!(w.has(1, "aura:test.once").is_none());
    let mut fresh = world();
    fresh.give(2, "aura:test.suicide");
    fresh.hit(0, 2, 10);
    assert_eq!(w.rng, fresh.rng, "no draw for the dead holder's trigger");
}

// [ABIL-025] The latch resets only when HP rises *above* the threshold:
// sitting exactly on 35% keeps it, so going below again does not re-fire.
#[test]
fn hp_latch_resets_only_above_the_threshold() {
    let mut w = world();
    let brave = aura(&w.db, "aura:trait.brave");
    let now = w.now;
    let db = w.db.clone();
    auras::attach_permanent(&db, w.um(0), [brave], now);
    let max = w.u(0).hp_max();
    let set_hp = |w: &mut World, bp: u32| {
        w.um(0).hp = max * bp / 10_000;
        triggers::hp_changed(&mut w.ctx(), UnitId(0), 1).unwrap();
        applied(&w.drain(), "aura:trait.brave_surge")
    };
    assert_eq!(set_hp(&mut w, 3400), 1);
    assert_eq!(set_hp(&mut w, 3500), 0);
    assert_eq!(set_hp(&mut w, 3400), 0, "at the threshold is not above it");
    assert_eq!(set_hp(&mut w, 3600), 0);
    assert_eq!(set_hp(&mut w, 3400), 1);
}

fn forced_crit(school: School) -> Effect {
    Effect::Damage {
        school,
        kind: DamageKind::Spell,
        flat: 10,
        coef_bp: 0,
        scaling: Scaling::None,
        crit_bonus_bp: 100_000,
        threat_bp: 10000,
    }
}

// [ABIL-024] `OnCrit` fires on the source when it crits another unit and,
// like `OnHit`, not when it hits itself.
#[test]
fn on_crit_fires_on_the_source() {
    let mut w = world();
    w.give(0, "aura:test.keen");
    w.run(&forced_crit(School::Shadow), 0, &[0]).unwrap();
    w.drain();
    assert!(w.has(0, "aura:test.once").is_none(), "self-crit");
    w.run(&forced_crit(School::Shadow), 0, &[2]).unwrap();
    w.drain();
    assert!(w.has(2, "aura:test.once").is_some(), "victim is the target");
}

// [ABIL-024] `OnHealed` fires on the healed holder.
#[test]
fn on_healed_fires_on_the_holder() {
    let mut w = world();
    w.give(0, "aura:test.grateful");
    w.um(0).hp = 100;
    w.run(&heal(50, 0), 1, &[0]).unwrap();
    w.drain();
    assert!(w.has(0, "aura:test.once").is_some());
}

// [ABIL-023] A permanent aura (talent, trait, item) is recomposed from its
// source, so an unfiltered RemoveAura (oldest first), a dispel, and combat
// end all leave it in place. (A permanent aura with a `unique_group` is
// invalid content since ADR-0028, so the sim's same-group backstop has no
// loadable fixture.)
#[test]
fn permanent_auras_survive_removal() {
    let mut w = world();
    let devotion = aura(&w.db, "aura:test.devotion");
    let db = w.db.clone();
    auras::attach_permanent(&db, w.um(0), [devotion], Tick(0));
    let ap = w.u(0).stats.attack_power;
    w.give(0, "aura:priest.renew");
    let remove_any = Effect::RemoveAura {
        aura: None,
        dispel: None,
        max: 1,
        on: Who::Target,
    };
    w.run(&remove_any, 1, &[0]).unwrap();
    assert_eq!(
        w.drain(),
        [EventKind::AuraRemoved {
            target: UnitId(0),
            aura: "aura:priest.renew".into()
        }],
        "the oldest removable aura goes, not the older permanent one"
    );
    w.run(&remove_any, 1, &[0]).unwrap();
    let dispel = Effect::RemoveAura {
        aura: Some(Id::new("aura:test.devotion").unwrap()),
        dispel: Some(DispelFilter {
            school: None,
            harmful: Some(false),
            dispellable_only: true,
        }),
        max: 1,
        on: Who::Target,
    };
    w.run(&dispel, 1, &[0]).unwrap();
    assert!(w.drain().is_empty(), "nothing removable is left");
    auras::end_combat(&mut w.ctx());
    assert!(w.has(0, "aura:test.devotion").is_some(), "combat end");
    assert_eq!(w.u(0).stats.attack_power, ap, "its stats stay");
}

/// A filler instance of `def`, as the save loader builds one.
fn instance(def: AuraKey) -> AuraInstance {
    AuraInstance {
        def,
        source: None,
        stacks: 1,
        applied_at: Tick(0),
        expires_at: None,
        next_tick_at: None,
        power: Default::default(),
        absorb_left: 0,
        triggers: Vec::new(),
    }
}

// spec 05 §7 `aura_instance_cap_per_unit`: a new instance beyond the cap
// drops the oldest Combat-scoped debuff; with none, it is still added.
// [ABIL-023] permanent instances neither count toward the cap nor fall to it.
#[test]
fn instance_cap_drops_the_oldest_combat_debuff() {
    let w = world();
    let cap = usize::from(w.db.tuning().combat.aura_instance_cap_per_unit);
    let devotion = aura(&w.db, "aura:test.devotion");
    let renew = aura(&w.db, "aura:priest.renew");
    let sunder = aura(&w.db, "aura:warrior.sunder_armor");
    let immolate = aura(&w.db, "aura:creature.immolate");
    let new = aura(&w.db, "aura:test.calm");
    let apply = |list: &mut Vec<AuraInstance>| {
        auras::apply_to(&w.db, list, new, 1, None, None, Default::default(), Tick(5))
    };

    // At the cap: the oldest Combat debuff (sunder, before immolate) goes.
    let mut list = vec![instance(devotion), instance(renew), instance(sunder)];
    list.extend((3..cap).map(|_| instance(renew)));
    list.push(instance(immolate));
    assert_eq!(list.len(), cap + 1);
    let out = apply(&mut list);
    assert_eq!(out.removed, [sunder]);
    assert_eq!(list.len(), cap + 1);
    assert!(list.iter().any(|i| i.def == devotion));
    assert!(list.iter().any(|i| i.def == immolate));
    assert_eq!(list.last().unwrap().def, new);

    // One short of the cap once permanents are left out: nothing is dropped.
    let mut list = vec![instance(devotion), instance(sunder)];
    list.extend((2..cap).map(|_| instance(renew)));
    assert_eq!(list.len(), cap, "cap - 1 counted instances + 1 permanent");
    let out = apply(&mut list);
    assert!(out.removed.is_empty());
    assert_eq!(list.len(), cap + 1);

    // At the cap with no Combat debuff: the new aura is still added.
    let mut list: Vec<_> = (0..cap).map(|_| instance(renew)).collect();
    let out = apply(&mut list);
    assert!(out.removed.is_empty());
    assert_eq!(list.len(), cap + 1);
}

// [ABIL-023] Expiry is a removal path too: a permanent instance that was
// given an expiry (a permanent def with `duration_ticks`, or an in-combat
// `ApplyAura` refresh with a duration override) is not taken off when it
// passes. A permanent aura applied at the cap does not evict a debuff,
// since it does not count toward the cap.
#[test]
fn permanent_auras_do_not_expire_or_evict() {
    let mut w = world();
    let devotion = aura(&w.db, "aura:test.devotion");
    let db = w.db.clone();
    auras::attach_permanent(&db, w.um(0), [devotion], Tick(0));
    auras::apply(
        &mut w.ctx(),
        UnitId(0),
        devotion,
        1,
        Some(5),
        Some(UnitId(1)),
        0,
    )
    .unwrap();
    w.drain();
    let now = w.now.0;
    let events = w.tick_through(now + 1, now + 20);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, EventKind::AuraExpired { .. })),
        "{events:?}"
    );
    assert!(w.has(0, "aura:test.devotion").is_some());

    let cap = usize::from(db.tuning().combat.aura_instance_cap_per_unit);
    let sunder = aura(&db, "aura:warrior.sunder_armor");
    let renew = aura(&db, "aura:priest.renew");
    let mut list = vec![instance(sunder)];
    list.extend((1..cap).map(|_| instance(renew)));
    let out = auras::apply_to(
        &db,
        &mut list,
        devotion,
        1,
        None,
        None,
        Default::default(),
        Tick(5),
    );
    assert!(out.removed.is_empty(), "{:?}", out.removed);
    assert_eq!(list.len(), cap + 1);
}

// [COMBAT-030] The size is fixed at apply: later power changes leave it, a
// refresh takes the new caster's power, and with no caster the holder's counts.
#[test]
fn shield_size_is_a_snapshot_a_refresh_retakes() {
    let pws = "aura:priest.power_word_shield";
    let mut w = world();
    w.um(1).stats.spell_power = 100;
    w.um(2).stats.spell_power = 1000;
    w.give_from(2, pws, 1);
    assert_eq!(w.has(2, pws).unwrap().absorb_left, 210); // 120 + 90% of 100 (task 5.2.4)
    w.um(1).stats.spell_power = 500;
    assert_eq!(w.has(2, pws).unwrap().absorb_left, 210); // 120 + 90% of 100 (task 5.2.4)
    w.give_from(2, pws, 1);
    assert_eq!(w.has(2, pws).unwrap().absorb_left, 120 + 450);
    w.give(2, pws);
    assert_eq!(w.has(2, pws).unwrap().absorb_left, 120 + 900);
}
