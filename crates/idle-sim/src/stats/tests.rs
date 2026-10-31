//! Spec 04 §3.1–§3.3 worked examples and the composition-order property.

use idle_content::abilities::Modifier;
use idle_content::common::{BaseStats, Stat};
use idle_content::id::kind;
use idle_content::progression::{ItemDef, RawWowStats};
use idle_content::tuning::{CombatTuning, ConversionGroup};
use idle_content::{ClassDef, ContentDb, CreatureDef};

use super::*;
use crate::tests::content;

fn tuning(db: &ContentDb) -> &CombatTuning {
    &db.tuning().combat
}

fn spec(db: &ContentDb, id: &str) -> SpecKey {
    db.table().key_str(id).expect("spec in content/base")
}

fn item(db: &ContentDb, raw: RawWowStats) -> ItemDef {
    let (_, def) = db.table::<kind::Item>().iter().next().expect("an item");
    ItemDef { raw, ..def.clone() }
}

fn group<'a>(db: &'a ContentDb, name: &str) -> &'a ConversionGroup {
    &db.tuning().stat_conversion.groups[name]
}

fn base(health: u32, attack_power: u32) -> BaseStats {
    BaseStats {
        health,
        attack_power,
        ..Default::default()
    }
}

fn add(stat: Stat, amount: i32) -> Modifier {
    Modifier::StatAdd { stat, amount }
}

fn mult(stat: Stat, bp: i32) -> Modifier {
    Modifier::StatMult { stat, bp }
}

// [COMBAT-011] Spec 04 §3.3: "1 Strength → 2 Attack Power", "10 HP per
// Stamina", "15 mana per Intellect", rates per 100 of the source stat.
#[test]
fn conversion_worked_examples() {
    let db = content();
    let table = &db.tuning().stat_conversion;
    let raw = RawWowStats {
        str: 10,
        agi: 20,
        sta: 7,
        intellect: 4,
        spirit: 50,
        ..Default::default()
    };
    let warrior = convert_item(&item(&db, raw.clone()), group(&db, "melee_str"), table);
    assert_eq!(warrior.attack_power, 20, "10 Str * 2");
    assert_eq!(warrior.health, 70, "7 Sta * 10");
    assert_eq!(warrior.crit_bp, 5, "20 Agi * 25 / 100");
    assert_eq!(warrior.armor, 0, "20 Agi * 2 / 100 truncates to 0");
    assert_eq!(warrior.resource_max, 0, "melee_str has no int_to_mana");

    let mage = convert_item(&item(&db, raw), group(&db, "caster"), table);
    assert_eq!(mage.resource_max, 60, "4 Int * 15");
    assert_eq!(mage.spell_power, 4, "4 Int * 1");
    assert_eq!(mage.regen_bp, 2, "50 Spi * 4 / 100");
    assert_eq!(mage.attack_power, 0);
}

// [COMBAT-011] Item-side rates: weapon DPS 9.00 → 14 AP per DPS, healing
// at 55%, armor and crit rating 1:1, haste passes through.
#[test]
fn conversion_item_rates() {
    let db = content();
    let table = &db.tuning().stat_conversion;
    let raw = RawWowStats {
        dps_x100: 900,
        healing: 33,
        spell_power: 5,
        armor: 120,
        crit_bp: 100,
        haste_bp: 300,
        mp5: 4,
        hp5: 3,
        ..Default::default()
    };
    let adds = convert_item(&item(&db, raw), group(&db, "healer"), table);
    assert_eq!(adds.attack_power, 126, "900 * 1400 / 10000");
    assert_eq!(adds.spell_power, 5 + 18, "5 SP + 33 * 55 / 100");
    assert_eq!(adds.armor, 120);
    assert_eq!(adds.crit_bp, 100);
    assert_eq!(adds.haste_bp, 300);
    assert_eq!(adds.mana_per_5s, 4, "ADR-0012: mp5 1:1");
    assert_eq!(adds.hp_per_5s, 3, "ADR-0012: hp5 1:1");
    assert_eq!(
        adds,
        StatAdds {
            attack_power: 126,
            spell_power: 23,
            armor: 120,
            crit_bp: 100,
            haste_bp: 300,
            mana_per_5s: 4,
            hp_per_5s: 3,
            ..Default::default()
        }
    );
}

// [COMBAT-010] A spec-id match wins over a class match; otherwise the
// class decides.
#[test]
fn conversion_group_spec_beats_class() {
    let db = content();
    let by_spec = conversion_group(&db, spec(&db, "spec:priest.holy")).unwrap();
    assert_eq!(by_spec, group(&db, "healer"));
    let by_class = conversion_group(&db, spec(&db, "spec:mage.fire")).unwrap();
    assert_eq!(by_class, group(&db, "caster"));
    assert_eq!(
        conversion_group(&db, spec(&db, "spec:warrior.protection")).unwrap(),
        group(&db, "melee_str")
    );
}

// [COMBAT-011] Gear is the sum of per-item conversions.
#[test]
fn gear_sums_items() {
    let db = content();
    let a = item(
        &db,
        RawWowStats {
            str: 3,
            sta: 2,
            ..Default::default()
        },
    );
    let b = item(
        &db,
        RawWowStats {
            str: 1,
            armor: 40,
            ..Default::default()
        },
    );
    let adds = gear(&db, spec(&db, "spec:warrior.protection"), [&a, &b]);
    assert_eq!(
        adds,
        StatAdds {
            attack_power: 8,
            health: 20,
            armor: 40,
            ..Default::default()
        }
    );
}

// [PROG-004] Base stats are the class row for the level.
#[test]
fn class_base_reads_the_level_row() {
    let db = content();
    let warrior: &ClassDef = {
        let t = db.table::<kind::Class>();
        t.get(t.key_str("class:warrior").unwrap())
    };
    assert_eq!(class_base(warrior, 1), warrior.base_stats[0].stats);
    assert_eq!(class_base(warrior, 25), warrior.base_stats[24].stats);
    assert_eq!(
        class_base(warrior, 60),
        warrior.base_stats[24].stats,
        "past the table: last row"
    );
    let creature: &CreatureDef = db.table::<kind::Creature>().iter().next().unwrap().1;
    assert_eq!(creature_base(creature, creature.level[1]), creature.stats);
}

// [COMBAT-001] base → gear → adds → multipliers, truncating at each factor.
#[test]
fn compose_worked_example() {
    let db = content();
    let gear = StatAdds {
        attack_power: 10,
        health: 50,
        ..Default::default()
    };
    let mods = [
        mult(Stat::AttackPower, 1000),
        add(Stat::AttackPower, 5),
        mult(Stat::AttackPower, 1000),
    ];
    let s = compose(&base(100, 24), &gear, &mods, tuning(&db));
    // (24 + 10 + 5) = 39; 39 * 1.1 = 42 (42.9); 42 * 1.1 = 46 (46.2).
    assert_eq!(s.attack_power, 46);
    assert_eq!(s.health, 150);
    // One combined factor would give 39 * 12100 / 10000 = 47: not the rule.
    assert_ne!(s.attack_power, 47);
}

// [COMBAT-001] Adds are summed before any multiplier wherever they sit in
// the modifier list; multipliers apply in list order.
#[test]
fn compose_adds_before_multipliers_property() {
    let db = content();
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    for _ in 0..500 {
        let b = base(
            1 + u32::try_from(next(5000)).unwrap(),
            u32::try_from(next(500)).unwrap(),
        );
        let mut mods = Vec::new();
        let mut adds = 0i64;
        let mut mults = Vec::new();
        for _ in 0..next(8) {
            if next(2) == 0 {
                let a = i32::try_from(next(400)).unwrap() - 100;
                adds += i64::from(a);
                mods.push(add(Stat::AttackPower, a));
            } else {
                let bp = i32::try_from(next(6000)).unwrap() - 3000;
                mults.push(i64::from(bp));
                mods.push(mult(Stat::AttackPower, bp));
            }
        }
        let mut want = i64::from(b.attack_power) + adds;
        for bp in &mults {
            want = want * (10000 + bp) / 10000;
        }
        let got = compose(&b, &StatAdds::default(), &mods, tuning(&db));
        assert_eq!(i64::from(got.attack_power), want.max(0), "mods {mods:?}");
        assert_eq!(got.health, b.health, "other stats untouched");
    }
}

// Clamps: u32 stats floor at 0, health at 1, a factor floors at 0.
#[test]
fn compose_clamps() {
    let db = content();
    let mods = [
        add(Stat::Armor, -500),
        mult(Stat::Health, -20000),
        add(Stat::CritBp, -300),
    ];
    let b = BaseStats {
        health: 100,
        armor: 50,
        crit_bp: 100,
        ..Default::default()
    };
    let s = compose(&b, &StatAdds::default(), &mods, tuning(&db));
    assert_eq!(s.armor, 0);
    assert_eq!(s.health, 1);
    assert_eq!(
        s.crit_bp, -200,
        "i32 stats may go negative; formulas clamp chance"
    );
}

// Spec 04 §3.1/§3.4, spec 05 AtbRate: speed_bp = 10000 + haste + AtbRate,
// clamped to [atb_speed_min_bp, atb_speed_max_bp]. +50% haste → 15000.
#[test]
fn speed_bp_is_derived_and_clamped() {
    let db = content();
    let t = tuning(&db);
    let hasted = BaseStats {
        health: 1,
        haste_bp: 5000,
        ..Default::default()
    };
    assert_eq!(
        compose(&hasted, &StatAdds::default(), &[], t).speed_bp,
        15000
    );
    let rate = [Modifier::AtbRate { bp: -2000 }];
    assert_eq!(
        compose(&hasted, &StatAdds::default(), &rate, t).speed_bp,
        13000
    );
    let slow = [Modifier::AtbRate { bp: -20000 }];
    assert_eq!(
        compose(&base(1, 0), &StatAdds::default(), &slow, t).speed_bp,
        t.atb_speed_min_bp
    );
    let fast = [add(Stat::HasteBp, 90000)];
    assert_eq!(
        compose(&base(1, 0), &StatAdds::default(), &fast, t).speed_bp,
        t.atb_speed_max_bp
    );
    assert_eq!(
        compose(&base(1, 0), &StatAdds::default(), &[], t).speed_bp,
        10000
    );
}

// Modifiers outside composition (CritAdd, DamageDone, ...) are ignored.
#[test]
fn compose_ignores_formula_modifiers() {
    let db = content();
    let mods = [
        Modifier::CritAdd {
            kind: None,
            bp: 500,
        },
        Modifier::DamageDone {
            school: None,
            bp: 5000,
        },
    ];
    let b = BaseStats {
        health: 10,
        crit_bp: 100,
        ..Default::default()
    };
    let s = compose(&b, &StatAdds::default(), &mods, tuning(&db));
    assert_eq!(s.crit_bp, 100);
}

// [COMBAT-002] Spec 04 §3.2: "if max rises by 100, current rises by 100;
// if max falls below current, current clamps to max."
#[test]
fn resize_pool_keeps_missing_amount() {
    assert_eq!(resize_pool(400, 1000, 1100), 500, "rise by 100");
    assert_eq!(resize_pool(1000, 1000, 1100), 1100, "full stays full");
    assert_eq!(
        resize_pool(400, 1000, 900),
        400,
        "fall above current: unchanged"
    );
    assert_eq!(
        resize_pool(950, 1000, 900),
        900,
        "fall below current: clamp"
    );
    assert_eq!(resize_pool(0, 1000, 1200), 200);
}
