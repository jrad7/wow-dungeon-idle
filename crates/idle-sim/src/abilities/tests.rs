//! Spec 05 §3 effect engine tests: each effect variant on a synthetic
//! combat, the damage/heal path against `combat::formulas`, and the HP
//! bounds property. Content is `content/base` plus the
//! `tests/packs/effects` layer (auras and abilities base does not need).

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::abilities::{DispelFilter, Effect, Scaling, Who};
use idle_content::common::{BaseStats, DamageKind, Resource, Role, School};
use idle_content::id::Id;
use idle_content::key::{AbilityKey, AuraKey};
use idle_content::{AbilityDef, ContentDb};

use super::effects::{self, EffectError, Scope};
use super::*;
use crate::combat::formulas::{self, Inputs};
use crate::combat::unit::{AuraInstance, Combat, Team, Unit, UnitSource, UnitState};
use crate::events::{Event, EventBuffer, EventKind};
use crate::rng::{Rng, Stream};
use crate::state::{Tick, UnitId};
use crate::stats::StatBlock;
use idle_content::run::Row;

fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let layer = root.join("tests/packs/effects");
        Arc::new(idle_content::load_dirs(&[&base, &layer]).expect("base + effects layer loads"))
    })
    .clone()
}

fn aura(db: &ContentDb, id: &str) -> AuraKey {
    db.key(&Id::<idle_content::id::kind::Aura>::new(id).unwrap())
        .unwrap_or_else(|| panic!("{id}"))
}

fn ability(db: &ContentDb, id: &str) -> AbilityKey {
    db.key(&Id::<idle_content::id::kind::Ability>::new(id).unwrap())
        .unwrap_or_else(|| panic!("{id}"))
}

fn ability_def<'a>(db: &'a ContentDb, id: &str) -> &'a AbilityDef {
    db.get(ability(db, id))
}

/// A level-10 unit: 1000 HP, 100 AP/SP, no armor or crit, 1000 mana.
fn unit(id: u32, team: Team) -> Unit {
    let db = db();
    let creature = db
        .key(&Id::<idle_content::id::kind::Creature>::new("creature:ragefire_trogg").unwrap())
        .unwrap();
    Unit {
        id: UnitId(id),
        team,
        source: UnitSource::Creature { creature, index: 0 },
        row: Row::Front,
        role: None,
        level: 10,
        base: BaseStats {
            health: 1000,
            resource_max: 1000,
            attack_power: 100,
            spell_power: 100,
            ..BaseStats::default()
        },
        gear: Default::default(),
        stats: StatBlock {
            health: 1000,
            resource_max: 1000,
            attack_power: 100,
            spell_power: 100,
            armor: 0,
            haste_bp: 0,
            crit_bp: 0,
            speed_bp: 10000,
        },
        hp: 1000,
        resource_kind: Some(Resource::Mana),
        resource: 1000,
        atb: 0,
        state: UnitState::Ready,
        auras: Vec::new(),
        cooldowns: Default::default(),
        inactive: false,
        basic_attack: ability(&db, "ability:warrior.strike"),
        quality: Default::default(),
        gambits: Vec::new(),
        forced_target: None,
        cast_targets: Vec::new(),
        regen_carry: 0,
        spent: Vec::new(),
        down_since: None,
        killer: None,
        optional: false,
        totals: crate::events::UnitTotals::new(UnitId(id)),
    }
}

struct World {
    db: Arc<ContentDb>,
    combat: Combat,
    rng: Rng,
    events: EventBuffer,
    now: Tick,
}

/// Units 0–1 party (0 is the tank), 2–3 enemies.
fn world() -> World {
    let mut tank = unit(0, Team::Party);
    tank.role = Some(Role::Tank);
    let mut healer = unit(1, Team::Party);
    healer.role = Some(Role::Healer);
    World {
        db: db(),
        combat: Combat {
            units: vec![tank, healer, unit(2, Team::Enemy), unit(3, Team::Enemy)],
            started: Tick(0),
            ..Default::default()
        },
        rng: Rng::new(7),
        events: EventBuffer::default(),
        now: Tick(100),
    }
}

impl World {
    fn ctx(&mut self) -> EffectCtx<'_> {
        EffectCtx {
            content: &self.db,
            combat: &mut self.combat,
            rng: &mut self.rng,
            events: &mut self.events,
            now: self.now,
        }
    }

    fn run(&mut self, effect: &Effect, caster: u32, targets: &[u32]) -> Result<(), EffectError> {
        let scope = scope(caster, targets);
        effects::execute(&mut self.ctx(), effect, &scope)
    }

    fn u(&self, id: u32) -> &Unit {
        self.combat.unit(UnitId(id)).unwrap()
    }

    fn um(&mut self, id: u32) -> &mut Unit {
        self.combat.unit_mut(UnitId(id)).unwrap()
    }

    fn drain(&mut self) -> Vec<EventKind> {
        self.events
            .drain()
            .into_iter()
            .map(|e: Event| e.kind)
            .collect()
    }

    fn give(&mut self, target: u32, id: &str) {
        let key = aura(&self.db, id);
        auras::apply(&mut self.ctx(), UnitId(target), key, 1, None, None, 0).unwrap();
        self.drain();
    }

    fn has(&self, target: u32, id: &str) -> Option<&AuraInstance> {
        let key = aura(&self.db, id);
        self.u(target).auras.iter().find(|a| a.def == key)
    }

    /// The two `combat` rolls the next damage/heal will draw.
    fn next_rolls(&self) -> (u32, u32) {
        let mut r = self.rng.clone();
        (
            r.roll_bp(Stream::Combat, "v"),
            r.roll_bp(Stream::Combat, "c"),
        )
    }
}

fn scope(caster: u32, targets: &[u32]) -> Scope {
    Scope::new(
        UnitId(caster),
        targets.iter().map(|&t| UnitId(t)).collect(),
        School::Holy,
    )
}

fn dmg(school: School, kind: DamageKind, flat: i32, coef_bp: i32) -> Effect {
    Effect::Damage {
        school,
        kind,
        flat,
        coef_bp,
        scaling: Scaling::AttackPower,
        crit_bonus_bp: 0,
        threat_bp: 10000,
    }
}

fn heal(flat: i32, coef_bp: i32) -> Effect {
    Effect::Heal {
        flat,
        coef_bp,
        scaling: Scaling::SpellPower,
        crit_bonus_bp: 0,
    }
}

fn damage_events(events: &[EventKind]) -> Vec<(u32, u32, u32, u32)> {
    events
        .iter()
        .filter_map(|e| match e {
            EventKind::Damage {
                target,
                amount,
                absorbed,
                overkill,
                ..
            } => Some((target.0, *amount, *absorbed, *overkill)),
            _ => None,
        })
        .collect()
}

// [COMBAT-030] [COMBAT-032] [COMBAT-090] The Damage effect is the formula
// with the source's stats and the next two `combat` draws (variance, then
// crit), drawn even at 0 crit chance; the event carries the school.
#[test]
fn damage_is_the_formula_with_two_draws() {
    let mut w = world();
    w.um(0).stats.crit_bp = 2500;
    let (v, c) = w.next_rolls();
    let expected = formulas::damage(
        &Inputs {
            flat: 11,
            coef_bp: 9000,
            scaling_stat: 100,
            crit_chance_bp: 2500,
            variance_roll: v,
            crit_roll: c,
            kind: DamageKind::Melee,
            armor: Some(0),
            source_level: 10,
            ..Inputs::default()
        },
        &w.db.tuning().combat,
    );
    let mut after = w.rng.clone();
    after.roll_bp(Stream::Combat, "v");
    after.roll_bp(Stream::Combat, "c");
    w.run(&dmg(School::Physical, DamageKind::Melee, 11, 9000), 0, &[2])
        .unwrap();
    assert_eq!(w.rng, after, "exactly two combat draws");
    let amount = u32::try_from(expected.amount).unwrap();
    assert_eq!(
        w.drain(),
        [EventKind::Damage {
            source: UnitId(0),
            target: UnitId(2),
            amount,
            school: School::Physical,
            crit: expected.crit,
            absorbed: 0,
            overkill: 0,
            hp: 1000 - amount,
        }]
    );
    assert_eq!(w.u(2).hp, 1000 - amount);

    // A cannot-crit effect still draws both rolls.
    let mut after = w.rng.clone();
    after.roll_bp(Stream::Combat, "v");
    after.roll_bp(Stream::Combat, "c");
    let no_crit = Effect::Damage {
        school: School::Fire,
        kind: DamageKind::Spell,
        flat: 8,
        coef_bp: 0,
        scaling: Scaling::None,
        crit_bonus_bp: -100_000,
        threat_bp: 10000,
    };
    w.run(&no_crit, 2, &[0]).unwrap();
    assert_eq!(w.rng, after);
}

// [COMBAT-031] Armor reduces physical damage only; the source's level
// sets K.
#[test]
fn armor_applies_to_physical_only() {
    let t = db().tuning().combat.clone();
    for (school, mitigated) in [(School::Physical, true), (School::Fire, false)] {
        let mut w = world();
        w.um(2).stats.armor = 1250;
        let (v, c) = w.next_rolls();
        let expected = formulas::damage(
            &Inputs {
                flat: 100,
                variance_roll: v,
                crit_roll: c,
                kind: DamageKind::Melee,
                armor: mitigated.then_some(1250),
                source_level: 10,
                ..Inputs::default()
            },
            &t,
        );
        w.run(&dmg(school, DamageKind::Melee, 100, 0), 0, &[2])
            .unwrap();
        let got = damage_events(&w.drain())[0].1;
        assert_eq!(i64::from(got), expected.amount, "{school:?}");
        if mitigated {
            assert!(got <= 56, "about half of 90..110: {got}");
        }
    }
}

// [COMBAT-033] Overkill is reported and HP stops at 0.
#[test]
fn overkill_is_reported_and_hp_stops_at_zero() {
    let mut w = world();
    w.um(2).hp = 5;
    w.run(&dmg(School::Shadow, DamageKind::Spell, 100, 0), 0, &[2])
        .unwrap();
    let (_, amount, _, overkill) = damage_events(&w.drain())[0];
    assert_eq!(w.u(2).hp, 0);
    assert_eq!(overkill, amount - 5);
    assert!(!w.u(2).alive());
}

// [ABIL-011] A later effect sees the earlier one's result: a killed target
// gets no debuff, and draws nothing more.
#[test]
fn later_effects_skip_a_target_killed_earlier() {
    let mut w = world();
    w.um(2).hp = 1;
    let sunder = Effect::ApplyAura {
        aura: Id::new("aura:warrior.sunder_armor").unwrap(),
        stacks: 1,
        duration_override_ticks: None,
        on: Who::Target,
    };
    let scope = scope(0, &[2, 3]);
    effects::execute_all(
        &mut w.ctx(),
        &[dmg(School::Physical, DamageKind::Melee, 50, 0), sunder],
        &scope,
    )
    .unwrap();
    assert!(w.has(2, "aura:warrior.sunder_armor").is_none());
    assert!(w.has(3, "aura:warrior.sunder_armor").is_some());
    w.drain();
    let rng_before = w.rng.clone();
    w.run(&dmg(School::Physical, DamageKind::Melee, 50, 0), 0, &[2])
        .unwrap();
    assert!(w.drain().is_empty());
    assert_eq!(w.rng, rng_before, "dead targets draw nothing");
}

// [COMBAT-030] Absorb shields soak damage oldest first, only for their
// school, and go away at 0 with AuraRemoved (spec 05 §10 Q2).
#[test]
fn shields_absorb_oldest_first_by_school() {
    let mut w = world();
    w.um(2).stats.spell_power = 0; // PW:S is its flat 120 (task 5.2.4), any school
    w.give(2, "aura:priest.power_word_shield");
    w.give(2, "aura:test.frost_shield"); // 30, frost only
    // Fire skips the frost shield: PW:S takes 120 and breaks.
    w.run(&dmg(School::Fire, DamageKind::Spell, 200, 0), 0, &[2])
        .unwrap();
    let events = w.drain();
    let (_, amount, absorbed, _) = damage_events(&events)[0];
    assert_eq!(absorbed, 120);
    assert_eq!(w.u(2).hp, 1000 - amount);
    assert!(events.contains(&EventKind::AuraRemoved {
        target: UnitId(2),
        aura: "aura:priest.power_word_shield".into()
    }));
    assert!(w.has(2, "aura:priest.power_word_shield").is_none());
    assert_eq!(w.has(2, "aura:test.frost_shield").unwrap().absorb_left, 30);
    // Fire again: nothing covers it.
    w.run(&dmg(School::Fire, DamageKind::Spell, 100, 0), 0, &[2])
        .unwrap();
    assert_eq!(damage_events(&w.drain())[0].2, 0);
    // Frost 5..6 (5 ± 10%): the frost shield soaks it all and stays.
    w.run(&dmg(School::Frost, DamageKind::Spell, 5, 0), 0, &[2])
        .unwrap();
    let (_, amount, absorbed, _) = damage_events(&w.drain())[0];
    assert_eq!(amount, 0);
    assert!((4..=6).contains(&absorbed));
    assert_eq!(
        w.has(2, "aura:test.frost_shield").unwrap().absorb_left,
        30 - i64::from(absorbed)
    );
}

// [COMBAT-030] ADR-0039 (1): a shield is `amount + coef_bp x scaling / 10000`
// of the caster's power when it lands, through the abilities `content/base`
// ships: Shield Block 60 + 20% AP, Power Word: Shield 40 + 30% SP, Holy Shield
// 40 + 15% SP (spec 05 §6). Each reads its own stat and truncates; Power Word:
// Shield, cast on another unit, ignores the holder's power.
#[test]
fn shield_size_follows_the_casters_power_at_apply() {
    let shield = |ability_id: &str, aura_id: &str, ap: u32, sp: u32, target: u32| {
        let mut w = world();
        w.um(1).stats.attack_power = ap;
        w.um(1).stats.spell_power = sp;
        let db = w.db.clone();
        for effect in &db.get(ability(&db, ability_id)).effects {
            w.run(effect, 1, &[target]).unwrap();
        }
        w.has(target, aura_id).unwrap().absorb_left
    };
    let block = |ap, sp| {
        shield(
            "ability:warrior.shield_block",
            "aura:warrior.shield_block",
            ap,
            sp,
            1,
        )
    };
    let pws = |ap, sp| {
        shield(
            "ability:priest.power_word_shield",
            "aura:priest.power_word_shield",
            ap,
            sp,
            2,
        )
    };
    let holy = |ap, sp| {
        shield(
            "ability:paladin.holy_shield",
            "aura:paladin.holy_shield",
            ap,
            sp,
            1,
        )
    };
    assert_eq!(block(0, 999), 60);
    assert_eq!(block(100, 0), 60 + 20);
    assert_eq!(block(333, 0), 60 + 66); // 66.6 truncates
    // PW:S is 120 + 90% SP since task 5.2.4 (healers' heals and absorbs x3).
    assert_eq!(pws(999, 0), 120);
    assert_eq!(pws(0, 100), 120 + 90);
    assert_eq!(pws(0, 333), 120 + 299); // 299.7 truncates
    assert_eq!(holy(999, 0), 40);
    assert_eq!(holy(0, 100), 40 + 15);
    assert_eq!(holy(0, 333), 40 + 49); // 49.95 truncates
}

// [ABIL-014] Immunity to a school zeroes the hit but still emits it.
#[test]
fn immune_school_takes_zero() {
    let mut w = world();
    w.give(2, "aura:test.fire_ward");
    w.run(&dmg(School::Fire, DamageKind::Spell, 100, 0), 0, &[2])
        .unwrap();
    assert_eq!(damage_events(&w.drain()), [(2, 0, 0, 0)]);
    w.run(&dmg(School::Frost, DamageKind::Spell, 100, 0), 0, &[2])
        .unwrap();
    assert!(damage_events(&w.drain())[0].1 > 0);
}

// [ABIL-060] ADR-0039 (6): `OnDamaged` looks at the hit before absorption and
// needs it above 0. An immune hit is 0, so it leaves Shadowmeld up; the next
// hit is soaked whole and still ends it.
#[test]
fn on_damaged_fires_for_an_absorbed_hit_but_not_an_immune_one() {
    let mut w = world();
    w.give(2, "aura:racial.shadowmeld_evade");
    w.give(2, "aura:test.fire_ward");
    w.run(&dmg(School::Fire, DamageKind::Spell, 100, 0), 0, &[2])
        .unwrap();
    assert_eq!(damage_events(&w.drain()), [(2, 0, 0, 0)]);
    assert!(w.has(2, "aura:racial.shadowmeld_evade").is_some());
    w.run(&dmg(School::Frost, DamageKind::Spell, 100, 0), 0, &[2])
        .unwrap();
    let (_, amount, absorbed, _) = damage_events(&w.drain())[0];
    assert_eq!(amount, 0);
    assert!(absorbed > 0);
    assert!(w.has(2, "aura:racial.shadowmeld_evade").is_none());
    assert_eq!(w.u(2).hp, 1000);
}

// [ABIL-014] [COMBAT-090] Healing a full-HP unit still emits Heal, all
// overheal; heals carry the scope's school; HP never exceeds max.
#[test]
fn heal_reports_overheal_and_caps_at_max() {
    let mut w = world();
    w.run(&heal(50, 0), 1, &[0]).unwrap();
    match &w.drain()[..] {
        [
            EventKind::Heal {
                amount,
                overheal,
                hp,
                school,
                ..
            },
        ] => {
            assert_eq!(amount, overheal);
            assert_eq!(*hp, 1000);
            assert_eq!(*school, School::Holy);
        }
        other => panic!("{other:?}"),
    }
    w.um(0).hp = 980;
    w.run(&heal(50, 0), 1, &[0]).unwrap();
    match &w.drain()[..] {
        [
            EventKind::Heal {
                amount,
                overheal,
                hp,
                ..
            },
        ] => {
            assert_eq!(*hp, 1000);
            assert_eq!(*overheal, amount - 20);
        }
        other => panic!("{other:?}"),
    }
}

// [ABIL-027] Formula inputs come from modifiers: DamageDone on the
// source, DamageTaken on the target, each counted once per stack.
#[test]
fn modifiers_feed_the_formula_per_stack() {
    let mut w = world();
    w.give(0, "aura:generic.enraged_30"); // damage_done +3000
    for _ in 0..3 {
        w.give(2, "aura:mage.fire_vulnerability"); // fire taken +300 per stack
    }
    assert_eq!(w.has(2, "aura:mage.fire_vulnerability").unwrap().stacks, 3);
    let (v, c) = w.next_rolls();
    let expected = formulas::damage(
        &Inputs {
            flat: 100,
            done_mod_bp: 3000,
            taken_mod_bp: 900,
            variance_roll: v,
            crit_roll: c,
            kind: DamageKind::Spell,
            source_level: 10,
            ..Inputs::default()
        },
        &w.db.tuning().combat,
    );
    w.run(&dmg(School::Fire, DamageKind::Spell, 100, 0), 0, &[2])
        .unwrap();
    assert_eq!(i64::from(damage_events(&w.drain())[0].1), expected.amount);
}

// [ABIL-021] Stack rules: refresh, add-stack (capped, no refresh),
// add-stack-refresh, ignore; re-applying emits AuraRefreshed.
#[test]
fn stack_rules() {
    let mut w = world();
    let renew = aura(&w.db, "aura:priest.renew");
    auras::apply(&mut w.ctx(), UnitId(0), renew, 1, None, Some(UnitId(1)), 0).unwrap();
    assert!(matches!(
        &w.drain()[..],
        [EventKind::AuraApplied {
            until: Some(Tick(250)),
            ..
        }]
    ));
    w.now = Tick(200);
    auras::apply(&mut w.ctx(), UnitId(0), renew, 1, None, Some(UnitId(1)), 0).unwrap();
    assert!(matches!(
        &w.drain()[..],
        [EventKind::AuraRefreshed {
            until: Some(Tick(350)),
            stacks: 1,
            ..
        }]
    ));
    assert_eq!(w.u(0).auras.len(), 1);

    let bolstered = aura(&w.db, "aura:modifier.bolstered"); // add_stack, max 10
    for _ in 0..12 {
        auras::apply(&mut w.ctx(), UnitId(2), bolstered, 1, None, None, 0).unwrap();
        w.now = Tick(w.now.0 + 1);
    }
    let inst = w.has(2, "aura:modifier.bolstered").unwrap();
    assert_eq!(inst.stacks, 10);
    assert_eq!(
        inst.expires_at,
        Some(Tick(200 + 18000)),
        "add_stack keeps the first duration"
    );

    let vuln = aura(&w.db, "aura:mage.fire_vulnerability"); // add_stack_refresh, max 5
    auras::apply(&mut w.ctx(), UnitId(3), vuln, 4, None, None, 0).unwrap();
    w.now = Tick(300);
    auras::apply(&mut w.ctx(), UnitId(3), vuln, 4, None, None, 0).unwrap();
    let inst = w.has(3, "aura:mage.fire_vulnerability").unwrap();
    assert_eq!((inst.stacks, inst.expires_at), (5, Some(Tick(600))));

    let enrage = aura(&w.db, "aura:test.once"); // ignore
    auras::apply(&mut w.ctx(), UnitId(3), enrage, 1, None, None, 0).unwrap();
    w.drain();
    auras::apply(&mut w.ctx(), UnitId(3), enrage, 1, None, None, 0).unwrap();
    assert!(w.drain().is_empty(), "ignore emits nothing");
}

// [ABIL-022] A newer aura in a unique_group replaces the older one.
#[test]
fn unique_group_newer_wins() {
    let mut w = world();
    w.give(0, "aura:warrior.battle_shout");
    let rival = aura(&w.db, "aura:test.rival_shout");
    auras::apply(&mut w.ctx(), UnitId(0), rival, 1, None, None, 0).unwrap();
    let events = w.drain();
    assert_eq!(
        events[0],
        EventKind::AuraRemoved {
            target: UnitId(0),
            aura: "aura:warrior.battle_shout".into()
        }
    );
    assert!(matches!(events[1], EventKind::AuraApplied { .. }));
    assert!(w.has(0, "aura:warrior.battle_shout").is_none());
    assert!(w.has(0, "aura:test.rival_shout").is_some());
}

// [ABIL-010] RemoveAura by id and by dispel filter (harmful, dispellable
// only), oldest first, up to `max`.
#[test]
fn remove_aura_by_id_and_dispel() {
    let mut w = world();
    w.give(0, "aura:warrior.sunder_armor"); // debuff, not dispellable
    w.give(0, "aura:creature.immolate"); // debuff, dispellable
    w.give(0, "aura:creature.curse_of_weakness"); // debuff, dispellable
    w.give(0, "aura:priest.renew"); // buff, dispellable
    let dispel = Effect::RemoveAura {
        aura: None,
        dispel: Some(DispelFilter {
            school: None,
            harmful: Some(true),
            dispellable_only: true,
        }),
        max: 1,
        on: Who::Target,
    };
    w.run(&dispel, 1, &[0]).unwrap();
    assert_eq!(
        w.drain(),
        [EventKind::AuraRemoved {
            target: UnitId(0),
            aura: "aura:creature.immolate".into()
        }]
    );
    w.run(&dispel, 1, &[0]).unwrap();
    assert!(w.has(0, "aura:creature.curse_of_weakness").is_none());
    w.drain();
    w.run(&dispel, 1, &[0]).unwrap();
    assert!(w.drain().is_empty(), "sunder is not dispellable");
    let by_id = Effect::RemoveAura {
        aura: Some(Id::new("aura:priest.renew").unwrap()),
        dispel: None,
        max: 1,
        on: Who::Target,
    };
    w.run(&by_id, 1, &[0]).unwrap();
    assert!(w.has(0, "aura:priest.renew").is_none());
    assert!(w.has(0, "aura:warrior.sunder_armor").is_some());
}

// [COMBAT-041] ModifyResource: flat + % of max, clamped, only to the
// named resource.
#[test]
fn modify_resource_clamps_and_matches_kind() {
    let mut w = world();
    w.um(0).resource = 100;
    let gain = |resource, flat, max_bp| Effect::ModifyResource {
        resource,
        flat,
        max_bp,
        on: Who::Caster,
    };
    w.run(&gain(Some(Resource::Mana), 50, 1000), 0, &[])
        .unwrap();
    assert_eq!(
        w.drain(),
        [EventKind::ResourceChanged {
            unit: UnitId(0),
            delta: 150,
            now: 250
        }]
    );
    w.run(&gain(None, 5000, 0), 0, &[]).unwrap();
    assert_eq!(
        w.drain(),
        [EventKind::ResourceChanged {
            unit: UnitId(0),
            delta: 750,
            now: 1000
        }]
    );
    w.run(&gain(None, -2000, 0), 0, &[]).unwrap();
    assert_eq!(w.u(0).resource, 0);
    w.drain();
    w.run(&gain(Some(Resource::Rage), 50, 0), 0, &[]).unwrap();
    assert!(w.drain().is_empty(), "a mana user gains no rage");
}

// [ABIL-012] Chance draws exactly once, hit or miss.
#[test]
fn chance_draws_once() {
    for (bp, hits) in [(0, false), (10000, true)] {
        let mut w = world();
        let mut after = w.rng.clone();
        after.roll_bp(Stream::Combat, "chance");
        let effect = Effect::Chance {
            bp,
            then: vec![Effect::ModifyResource {
                resource: None,
                flat: -1,
                max_bp: 0,
                on: Who::Caster,
            }],
        };
        w.run(&effect, 0, &[]).unwrap();
        assert_eq!(w.rng, after);
        assert_eq!(w.u(0).resource == 999, hits);
    }
}

// [COMBAT-022] Interrupt cancels a cast; Flee respects CannotFlee;
// Resurrect respects NoResurrect and gives at least 1 HP; Activate wakes
// inactive allies of the caster.
#[test]
fn state_effects() {
    let mut w = world();
    let fireball = ability(&w.db, "ability:mage.fireball");
    w.um(2).state = UnitState::Casting {
        ability: fireball,
        ends_at: Tick(120),
    };
    w.um(2).atb = 500;
    w.run(&Effect::Interrupt, 0, &[2, 3]).unwrap();
    assert_eq!(w.drain(), [EventKind::CastInterrupted { unit: UnitId(2) }]);
    assert_eq!((w.u(2).state, w.u(2).atb), (UnitState::Ready, 0));

    w.give(3, "aura:test.soulbound");
    w.run(&Effect::Flee { on: Who::Caster }, 3, &[]).unwrap();
    w.run(&Effect::Flee { on: Who::Caster }, 2, &[]).unwrap();
    assert_eq!(w.drain(), [EventKind::UnitFled { unit: UnitId(2) }]);
    assert_eq!(w.u(2).state, UnitState::Fled);
    assert_eq!(w.u(3).state, UnitState::Ready);

    w.um(0).state = UnitState::Dead;
    w.um(0).hp = 0;
    w.run(
        &Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 2500,
        },
        1,
        &[0],
    )
    .unwrap();
    // [PRES-040] the raise's resource change is announced (issue #52 I52.6).
    assert_eq!(
        w.drain(),
        [
            EventKind::UnitResurrected {
                unit: UnitId(0),
                hp: 500
            },
            EventKind::ResourceChanged {
                unit: UnitId(0),
                delta: -750,
                now: 250
            }
        ]
    );
    assert_eq!((w.u(0).state, w.u(0).resource), (UnitState::Ready, 250));
    w.um(0).state = UnitState::Dead;
    w.um(0).hp = 0;
    w.run(
        &Effect::Resurrect {
            hp_bp: 0,
            resource_bp: 0,
        },
        1,
        &[0],
    )
    .unwrap();
    assert_eq!(w.u(0).hp, 1, "at least 1 HP");
    w.um(1).state = UnitState::Dead;
    w.um(1).hp = 0;
    let soulbound = aura(&w.db, "aura:test.soulbound");
    w.um(1).auras.push(AuraInstance {
        def: soulbound,
        source: None,
        stacks: 1,
        applied_at: Tick(0),
        expires_at: None,
        next_tick_at: None,
        power: Default::default(),
        absorb_left: 0,
        triggers: Vec::new(),
    });
    w.drain();
    w.run(
        &Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 0,
        },
        0,
        &[1],
    )
    .unwrap();
    assert!(w.drain().is_empty(), "NoResurrect");

    let mut w = world();
    w.um(3).inactive = true;
    w.run(&Effect::Activate { on: Who::AllAllies }, 2, &[])
        .unwrap();
    assert_eq!(w.drain(), [EventKind::UnitActivated { unit: UnitId(3) }]);
    assert!(!w.u(3).inactive);
}

// [ABIL-010] Who resolution: side picks skip dead and inactive units;
// Tank and LowestHpAlly pick one ally.
#[test]
fn who_resolution() {
    let mut w = world();
    w.um(3).inactive = true;
    w.um(1).hp = 400;
    let ctx = w.ctx();
    let s = scope(2, &[0]);
    let ids = |who| {
        effects::resolve_who(&ctx, who, &s)
            .iter()
            .map(|u| u.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(Who::AllEnemies), [0, 1]);
    assert_eq!(ids(Who::AllAllies), [2], "inactive skipped");
    assert_eq!(ids(Who::Caster), [2]);
    assert_eq!(ids(Who::Target), [0]);
    assert_eq!(ids(Who::Attacker), Vec::<u32>::new());
    let s = scope(1, &[]);
    let ids = |who| {
        effects::resolve_who(&ctx, who, &s)
            .iter()
            .map(|u| u.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(Who::Tank), [0]);
    assert_eq!(ids(Who::LowestHpAlly), [1]);
}

// [ABIL-024] TriggerAbility runs another ability's effects from the
// resolved caster on `on` (Taragaman's Fire Nova on all enemies), and a
// self-triggering ability stops at trigger_recursion_max.
#[test]
fn trigger_ability_targets_and_recursion_guard() {
    let mut w = world();
    let nova = Effect::TriggerAbility {
        ability: Id::new("ability:creature.taragaman_fire_nova").unwrap(),
        on: Who::AllEnemies,
        as_caster: Who::Caster,
    };
    w.run(&nova, 2, &[]).unwrap();
    let hit: Vec<u32> = damage_events(&w.drain()).iter().map(|d| d.0).collect();
    assert_eq!(hit, [0, 1]);

    let echo = ability(&w.db, "ability:test.echo");
    resolve(&mut w.ctx(), UnitId(0), echo, vec![UnitId(2)]).unwrap();
    let max = usize::from(w.db.tuning().combat.trigger_recursion_max);
    assert_eq!(damage_events(&w.drain()).len(), max + 1);
}

/// The `(source, target, amount)` of every `Damage` or `Heal` event.
fn amounts(events: &[EventKind]) -> Vec<(u32, u32, i64)> {
    events
        .iter()
        .filter_map(|e| match e {
            EventKind::Damage {
                source,
                target,
                amount,
                ..
            } => Some((source.0, target.0, i64::from(*amount))),
            EventKind::Heal {
                source,
                target,
                amount,
                overheal,
                ..
            } => Some((source.0, target.0, i64::from(*amount - *overheal))),
            _ => None,
        })
        .collect()
}

fn threat(w: &World, enemy: u32, party: u32) -> i64 {
    w.combat.threat.get(UnitId(enemy), UnitId(party))
}

// [COMBAT-050] Spec 04 §3.7: party damage adds `amount × threat_bp ×
// threat_mult_bp / 10000²`; the tank's role multiplier is 30000 (13000 until task 5.2.4), a
// `ThreatMod` aura scales it; enemy damage and friendly fire add nothing.
#[test]
fn damage_threat_uses_role_effect_and_aura_multipliers() {
    let mut w = world();
    let sunder = Effect::Damage {
        school: School::Physical,
        kind: DamageKind::Melee,
        flat: 50,
        coef_bp: 0,
        scaling: Scaling::AttackPower,
        crit_bonus_bp: 0,
        threat_bp: 20000,
    };
    w.run(&sunder, 0, &[2]).unwrap();
    let (_, _, a) = amounts(&w.drain())[0];
    assert_eq!(threat(&w, 2, 0), a * 20000 * 30000 / 100_000_000);

    // Healer role (10000) with no aura: threat = amount.
    w.run(&dmg(School::Holy, DamageKind::Spell, 50, 0), 1, &[3])
        .unwrap();
    let (_, _, b) = amounts(&w.drain())[0];
    assert_eq!(threat(&w, 3, 1), b);

    // ThreatMod −30% on the tank: 30000 × 7000 / 10000 = 21000 (task 5.2.4).
    w.give(0, "aura:test.calm");
    let before = threat(&w, 3, 0);
    w.run(&dmg(School::Physical, DamageKind::Melee, 50, 0), 0, &[3])
        .unwrap();
    let (_, _, c) = amounts(&w.drain())[0];
    assert_eq!(threat(&w, 3, 0) - before, c * 21000 / 10000);

    // Enemy hitting the party and the party hitting itself: no rows.
    let rows = w.combat.threat.clone();
    w.run(&dmg(School::Physical, DamageKind::Melee, 50, 0), 2, &[0])
        .unwrap();
    w.run(&dmg(School::Physical, DamageKind::Melee, 50, 0), 0, &[1])
        .unwrap();
    assert_eq!(w.combat.threat, rows);
}

// [COMBAT-050] Spec 04 §3.7 + Done criterion of task 1.4.2: healing threat
// is split across every living enemy, `effective × 5000 / 10000 / count`,
// counting HP restored and not the overheal; an inactive enemy gets none.
#[test]
fn healer_threat_splits_across_living_enemies() {
    let mut w = world();
    w.um(0).hp = 500;
    w.run(&heal(301, 0), 1, &[0]).unwrap();
    let (_, _, h) = amounts(&w.drain())[0];
    assert!(h > 0 && h < 500);
    assert_eq!(threat(&w, 2, 1), h * 5000 / 10000 / 2);
    assert_eq!(threat(&w, 3, 1), h * 5000 / 10000 / 2);

    // An overheal: the tank is 10 HP short, so 10 HP of threat budget.
    w.um(0).hp = 990;
    let (t2, t3) = (threat(&w, 2, 1), threat(&w, 3, 1));
    w.run(&heal(301, 0), 1, &[0]).unwrap();
    assert_eq!(amounts(&w.drain())[0].2, 10);
    assert_eq!((threat(&w, 2, 1) - t2, threat(&w, 3, 1) - t3), (2, 2));

    // Enemy 3 benched: all of it goes to enemy 2.
    w.um(3).inactive = true;
    w.um(0).hp = 500;
    let t2 = threat(&w, 2, 1);
    w.run(&heal(301, 0), 1, &[0]).unwrap();
    let (_, _, h) = amounts(&w.drain())[0];
    assert_eq!(threat(&w, 2, 1) - t2, h * 5000 / 10000);
    assert_eq!(threat(&w, 3, 1), t3 + 2);
}

// [COMBAT-050] Spec 04 §3.7 + Done criterion of task 1.4.2: Taunt sets the
// taunter to the top threat × 11000 / 10000 and forces the enemy onto it
// for `taunt_ticks` (30).
#[test]
fn taunt_takes_top_threat_plus_ten_percent_and_forces_the_target() {
    let mut w = world();
    w.combat.threat.set(UnitId(2), UnitId(1), 1000);
    w.combat.threat.set(UnitId(2), UnitId(0), 200);
    w.run(&Effect::Taunt, 0, &[2]).unwrap();
    assert_eq!(threat(&w, 2, 0), 1100);
    assert_eq!(threat(&w, 2, 1), 1000);
    assert_eq!(w.u(2).forced_target, Some((UnitId(0), Tick(130))));
    // On an empty table the taunter gets 0 threat but still the force.
    w.run(&Effect::Taunt, 0, &[3]).unwrap();
    assert_eq!(threat(&w, 3, 0), 0);
    assert_eq!(w.u(3).forced_target, Some((UnitId(0), Tick(130))));
    // An enemy cannot taunt the party.
    w.run(&Effect::Taunt, 2, &[0]).unwrap();
    assert_eq!(w.u(0).forced_target, None);
}

// [COMBAT-050] spec 05 §3 `ModifyThreat` (Gouge, Distracting Pain): an
// enemy caster sets or scales its own row for the target; the value never
// goes below 0; a same-side pair is ignored.
#[test]
fn modify_threat_sets_and_scales_the_casters_row() {
    use idle_content::abilities::ThreatOp;
    let mut w = world();
    w.combat.threat.set(UnitId(2), UnitId(0), 1000);
    w.combat.threat.set(UnitId(3), UnitId(0), 1000);
    let op = |op| Effect::ModifyThreat {
        on: Who::Target,
        op,
    };
    w.run(&op(ThreatOp::ScaleBp(5000)), 2, &[0]).unwrap();
    assert_eq!((threat(&w, 2, 0), threat(&w, 3, 0)), (500, 1000));
    w.run(&op(ThreatOp::ScaleBp(-5000)), 2, &[0]).unwrap();
    assert_eq!(threat(&w, 2, 0), 0);
    w.run(&op(ThreatOp::Set(0)), 3, &[0]).unwrap();
    assert_eq!(threat(&w, 3, 0), 0);
    // A party caster names the enemy: its own row on that enemy.
    w.run(&op(ThreatOp::Set(70)), 1, &[3]).unwrap();
    assert_eq!(threat(&w, 3, 1), 70);
    let rows = w.combat.threat.clone();
    w.run(&op(ThreatOp::Set(999)), 0, &[1]).unwrap();
    assert_eq!(w.combat.threat, rows);
}

// [COMBAT-050] A fleeing unit drops its rows on both sides.
#[test]
fn flee_drops_threat_rows() {
    let mut w = world();
    for (e, p) in [(2, 0), (2, 1), (3, 0), (3, 1)] {
        w.combat.threat.set(UnitId(e), UnitId(p), 10);
    }
    w.run(&Effect::Flee { on: Who::Caster }, 1, &[]).unwrap();
    w.run(&Effect::Flee { on: Who::Caster }, 3, &[]).unwrap();
    let rows: Vec<(UnitId, i64)> = w.combat.threat.row(UnitId(2)).collect();
    assert_eq!(rows, [(UnitId(0), 10)]);
    assert_eq!(w.combat.threat.row(UnitId(3)).count(), 0);
}

fn threat_events(w: &mut World) -> Vec<(u32, u32, i64)> {
    crate::combat::threat::flush(&mut w.combat.threat, &mut w.events, w.now);
    w.drain()
        .into_iter()
        .filter_map(|e| match e {
            EventKind::ThreatChanged { unit, target, now } => Some((unit.0, target.0, now)),
            _ => None,
        })
        .collect()
}

// [COMBAT-051] `ThreatChanged` only announces a value that differs from
// the one the last flush left: setting an absent row to 0 (Gouge on a unit
// with no threat) or going A → B → A within a tick emits nothing.
#[test]
fn threat_changed_skips_values_that_did_not_change() {
    use idle_content::abilities::ThreatOp;
    let mut w = world();
    let gouge = Effect::ModifyThreat {
        on: Who::Target,
        op: ThreatOp::Set(0),
    };
    w.run(&gouge, 2, &[0]).unwrap();
    assert_eq!(threat_events(&mut w), []);

    w.combat.threat.set(UnitId(2), UnitId(0), 100);
    assert_eq!(threat_events(&mut w), [(2, 0, 100)]);
    w.combat.threat.set(UnitId(2), UnitId(0), 200);
    w.combat.threat.set(UnitId(2), UnitId(0), 100);
    assert_eq!(threat_events(&mut w), []);
    w.combat.threat.set(UnitId(2), UnitId(0), 300);
    assert_eq!(threat_events(&mut w), [(2, 0, 300)]);
}

// [COMBAT-050] Spec 13 §8.1: an inactive unit has no threat, so a benched
// party unit's damage and healing add none.
#[test]
fn inactive_party_unit_generates_no_threat() {
    let mut w = world();
    w.um(1).inactive = true;
    w.um(0).hp = 500;
    w.run(&dmg(School::Holy, DamageKind::Spell, 50, 0), 1, &[2])
        .unwrap();
    w.run(&heal(301, 0), 1, &[0]).unwrap();
    assert_eq!(w.combat.threat.row(UnitId(2)).count(), 0);
    assert_eq!(w.combat.threat.row(UnitId(3)).count(), 0);
}

// [COMBAT-050] Taunt on a dead or inactive enemy: no row and no force.
#[test]
fn taunt_ignores_dead_and_inactive_enemies() {
    let mut w = world();
    w.um(2).state = UnitState::Dead;
    w.um(2).hp = 0;
    w.um(3).inactive = true;
    w.run(&Effect::Taunt, 0, &[2, 3]).unwrap();
    for e in [2, 3] {
        assert_eq!(w.u(e).forced_target, None);
        assert_eq!(w.combat.threat.row(UnitId(e)).count(), 0);
    }
}

// [ABIL-030] [COMBAT-040] execute: checks, pays the % mana cost, starts
// the cooldown; CostMod/CooldownMod scale both; a failed check changes
// nothing.
#[test]
fn execute_pays_cost_and_cooldown() {
    let mut w = world();
    let blast = ability(&w.db, "ability:mage.fire_blast"); // 8% mana, cd 80
    assert_eq!(
        ability_def(&w.db, "ability:mage.fire_blast").cooldown_ticks,
        80
    );
    assert_eq!(
        execute(&mut w.ctx(), UnitId(0), blast, vec![UnitId(1)]),
        Err(ExecuteError::BadTargets)
    );
    assert!(w.drain().is_empty());
    execute(&mut w.ctx(), UnitId(0), blast, vec![UnitId(2)]).unwrap();
    let events = w.drain();
    // [PRES-140] The cooldown's start, with its end, for the hotbar.
    assert_eq!(
        events[0],
        EventKind::CooldownStarted {
            unit: UnitId(0),
            ability: "ability:mage.fire_blast".to_owned(),
            ready_at: Tick(180)
        }
    );
    assert_eq!(
        events[1],
        EventKind::ResourceChanged {
            unit: UnitId(0),
            delta: -80,
            now: 920
        }
    );
    assert!(matches!(events[2], EventKind::Damage { .. }));
    assert_eq!(w.u(0).cooldowns[&blast], Tick(180));
    assert_eq!(
        execute(&mut w.ctx(), UnitId(0), blast, vec![UnitId(2)]),
        Err(ExecuteError::OnCooldown)
    );
    w.now = Tick(180);
    w.um(0).resource = 79;
    assert_eq!(
        execute(&mut w.ctx(), UnitId(0), blast, vec![UnitId(2)]),
        Err(ExecuteError::NotAffordable)
    );
    w.give(0, "aura:test.cheap"); // cost and cooldown -50%
    execute(&mut w.ctx(), UnitId(0), blast, vec![UnitId(2)]).unwrap();
    assert_eq!(w.u(0).resource, 39);
    assert_eq!(w.u(0).cooldowns[&blast], Tick(220));
    // A rage ability is not affordable for a mana user.
    let sunder = ability(&w.db, "ability:warrior.sunder_armor");
    assert_eq!(
        check(&w.ctx(), UnitId(0), sunder, &[UnitId(2)]),
        Err(ExecuteError::NotAffordable)
    );
    // Dead casters cannot act.
    w.um(0).state = UnitState::Dead;
    assert_eq!(
        check(&w.ctx(), UnitId(0), blast, &[UnitId(2)]),
        Err(ExecuteError::NotUsable)
    );
}

// [COMBAT-030] [COMBAT-033] Property: random damage and heal effects with
// any flat/coef (negative included) keep 0 <= hp <= hp_max, and every
// event's numbers agree with the HP change.
#[test]
fn hp_stays_in_bounds() {
    let mut w = world();
    let mut g = Rng::new(1234);
    let mut pick = |lo: i32, hi: i32| g.range(Stream::Misc, "test", lo..=hi);
    for _ in 0..3000 {
        let target = u32::try_from(pick(0, 3)).unwrap();
        let caster = u32::try_from(pick(0, 3)).unwrap();
        {
            let u = w.um(target);
            u.stats.health = u32::try_from(pick(1, 5000)).unwrap();
            u.hp = u32::try_from(pick(1, 5000)).unwrap().min(u.stats.health);
            u.stats.armor = u32::try_from(pick(0, 3000)).unwrap();
            u.stats.crit_bp = pick(-5000, 20000);
        }
        let flat = pick(-2000, 4000);
        let coef = pick(-30000, 30000);
        let school = if pick(0, 1) == 0 {
            School::Physical
        } else {
            School::Shadow
        };
        let effect = if pick(0, 1) == 0 {
            dmg(school, DamageKind::Melee, flat, coef)
        } else {
            heal(flat, coef)
        };
        let before = w.u(target).hp;
        w.run(&effect, caster, &[target]).unwrap();
        let (hp_now, max) = (w.u(target).hp, w.u(target).hp_max());
        assert!(hp_now <= max, "hp {hp_now} > max {max}");
        for e in w.drain() {
            match e {
                EventKind::Damage {
                    amount,
                    overkill,
                    hp,
                    ..
                } => {
                    assert_eq!(hp, before.saturating_sub(amount));
                    assert_eq!(overkill, amount.saturating_sub(before));
                }
                EventKind::Heal {
                    amount,
                    overheal,
                    hp,
                    ..
                } => {
                    assert_eq!(hp, (before + amount).min(max));
                    assert_eq!(overheal, before + amount - hp);
                }
                other => panic!("{other:?}"),
            }
        }
        // Revive for the next case.
        w.um(target).hp = w.u(target).hp.max(1);
    }
}

// Every ability in content/base resolves on the synthetic combat (since
// task 1.4.3 nothing in content is unsupported).
#[test]
fn every_content_ability_resolves() {
    use idle_content::abilities::{Side, Targeting};
    let content = db();
    let mut unsupported = Vec::new();
    for (key, def) in content.table::<idle_content::id::kind::Ability>().iter() {
        let mut w = world();
        let (caster, allies, enemies) = if def.id.as_str().contains("creature") {
            (2, [2, 3], [0, 1])
        } else {
            (0, [0, 1], [2, 3])
        };
        let targets: Vec<u32> = match def.targeting {
            Targeting::SelfOnly => vec![caster],
            Targeting::Single {
                side: Side::Enemies,
            } => vec![enemies[0]],
            Targeting::Single { side: Side::Allies } => vec![allies[1]],
            Targeting::Side {
                side: Side::Enemies,
                ..
            }
            | Targeting::PrimaryPlusAdjacent {
                side: Side::Enemies,
                ..
            } => enemies.to_vec(),
            Targeting::Side {
                side: Side::Allies, ..
            }
            | Targeting::PrimaryPlusAdjacent {
                side: Side::Allies, ..
            } => allies.to_vec(),
            Targeting::DeadAlly => vec![],
        };
        let targets = targets.into_iter().map(UnitId).collect();
        if let Err(EffectError::Unsupported { effect, task }) =
            resolve(&mut w.ctx(), UnitId(caster), key, targets)
        {
            unsupported.push((def.id.as_str().to_owned(), effect, task));
        }
    }
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

// [ABIL-021] `Ignore` does nothing: re-applying from another source keeps
// the first source (trigger effects fire as `aura.source`, [ABIL-024]).
#[test]
fn ignore_keeps_the_first_source() {
    let mut w = world();
    let once = aura(&w.db, "aura:test.once");
    auras::apply(&mut w.ctx(), UnitId(0), once, 1, None, Some(UnitId(2)), 0).unwrap();
    auras::apply(&mut w.ctx(), UnitId(0), once, 1, None, Some(UnitId(3)), 0).unwrap();
    assert_eq!(w.has(0, "aura:test.once").unwrap().source, Some(UnitId(2)));
}

// [ABIL-030] A target set naming one unit twice does not fit `Side`
// targeting (it would hit that unit twice).
#[test]
fn side_targets_must_be_distinct() {
    let mut w = world();
    let nova = ability(&w.db, "ability:creature.taragaman_fire_nova");
    assert_eq!(
        check(&w.ctx(), UnitId(2), nova, &[UnitId(0), UnitId(1)]),
        Ok(())
    );
    assert_eq!(
        check(&w.ctx(), UnitId(2), nova, &[UnitId(0), UnitId(0)]),
        Err(ExecuteError::BadTargets)
    );
}

// [COMBAT-061] A dead unit receives no effect but Resurrect: Activate
// passes it over.
#[test]
fn activate_skips_dead_targets() {
    let mut w = world();
    w.um(3).inactive = true;
    w.um(3).hp = 0;
    w.um(3).state = UnitState::Dead;
    w.run(&Effect::Activate { on: Who::Target }, 2, &[3])
        .unwrap();
    assert!(w.u(3).inactive);
    assert!(w.drain().is_empty());
}

// [COMBAT-061] A dead unit takes no actions: it cannot be the caster of a
// triggered ability.
#[test]
fn trigger_ability_needs_a_living_caster() {
    let mut w = world();
    w.um(2).hp = 0;
    w.um(2).state = UnitState::Dead;
    let nova = Effect::TriggerAbility {
        ability: Id::new("ability:creature.taragaman_fire_nova").unwrap(),
        on: Who::AllEnemies,
        as_caster: Who::Target,
    };
    w.run(&nova, 3, &[2]).unwrap();
    assert!(damage_events(&w.drain()).is_empty());
}

mod engine;

// [ABIL-052] A reference that does not resolve is skipped, never a panic: the
// effect does nothing to the fight, and a `sim-trace` build says so in a `Trace`
// event (`just test` runs this under both builds).
#[test]
fn a_reference_that_does_not_resolve_is_skipped() {
    let aura = idle_content::id::AuraId::new("aura:lost_in_a_migration").unwrap();
    let ability = idle_content::id::AbilityId::new("ability:lost_in_a_migration").unwrap();
    let cases = [
        (
            aura.as_str(),
            Effect::ApplyAura {
                aura: aura.clone(),
                stacks: 1,
                duration_override_ticks: None,
                on: Who::Target,
            },
        ),
        (
            aura.as_str(),
            Effect::RemoveAura {
                aura: Some(aura.clone()),
                dispel: None,
                max: 1,
                on: Who::Target,
            },
        ),
        (
            ability.as_str(),
            Effect::TriggerAbility {
                ability: ability.clone(),
                on: Who::Target,
                as_caster: Who::Caster,
            },
        ),
    ];
    for (id, effect) in &cases {
        let mut w = world();
        w.give(2, "aura:test.fire_ward");
        let before = w.combat.clone();
        w.run(effect, 0, &[2]).unwrap();
        assert_eq!(w.combat, before, "{effect:?} changed the fight");
        let events = w.drain();
        #[cfg(feature = "sim-trace")]
        assert!(
            matches!(&events[..], [EventKind::Trace { msg }] if msg.contains(id)),
            "{events:?}"
        );
        #[cfg(not(feature = "sim-trace"))]
        {
            let _ = id;
            assert_eq!(events, []);
        }
    }
}
