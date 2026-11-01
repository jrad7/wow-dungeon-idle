//! Spec 08 §3.4, §3.6 tests (task 1.6.1): equip rules, score, and random
//! starter gear. Content is `content/base` plus the `tests/packs/gear`
//! layer (random_gear items in an 11–14 band; the layer's `tuning:loot`
//! splits base's 10–14 band so base's own pool never competes).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::Rarity;
use idle_content::id::{ClassId, ItemId, SpecId};
use idle_content::progression::Slot;

use super::{GearFor, can_equip, roll_random_gear, score};
use crate::rng::Rng;
use crate::state::{IdCounters, RunId, Tick};

pub(crate) fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let layer = root.join("tests/packs/gear");
        Arc::new(idle_content::load_dirs(&[&base, &layer]).expect("base + gear layer loads"))
    })
    .clone()
}

fn item<'a>(db: &'a ContentDb, id: &str) -> &'a idle_content::progression::ItemDef {
    db.by_id(&ItemId::new(&format!("item:test.{id}")).unwrap())
        .unwrap()
}

// [PROG-021] The §3.4 rules without the bank: slot fit, level, armor and
// weapon proficiency; a one-hander fits the off hand of a dual-wielder only.
#[test]
fn equip_rules() {
    let db = db();
    let mage = db.by_id(&ClassId::new("class:mage").unwrap()).unwrap();
    let warrior = db.by_id(&ClassId::new("class:warrior").unwrap()).unwrap();
    assert!(can_equip(item(&db, "cloth_robe"), mage, 13, Slot::Chest));
    assert!(!can_equip(item(&db, "cloth_robe"), mage, 13, Slot::Legs));
    assert!(
        !can_equip(item(&db, "cloth_robe"), mage, 10, Slot::Chest),
        "level"
    );
    assert!(
        !can_equip(item(&db, "mail_hauberk"), mage, 13, Slot::Chest),
        "armor"
    );
    assert!(
        !can_equip(item(&db, "axe"), mage, 13, Slot::MainHand),
        "weapon"
    );
    assert!(can_equip(item(&db, "staff"), mage, 13, Slot::MainHand));
    assert!(
        !can_equip(item(&db, "staff"), mage, 13, Slot::OffHand),
        "two-hand"
    );
    assert!(!can_equip(item(&db, "dagger"), mage, 13, Slot::OffHand));
    assert!(
        can_equip(item(&db, "axe"), warrior, 13, Slot::OffHand),
        "dual wield"
    );
}

// [PROG-040] Score grows with the spec's weighted stats and item level.
#[test]
fn score_follows_weights() {
    let db = db();
    let fire = db.key(&SpecId::new("spec:mage.fire").unwrap()).unwrap();
    let plain = score(&db, item(&db, "cloth_robe"), fire, 13);
    let green = score(&db, item(&db, "cloth_robe_green"), fire, 13);
    let blue = score(&db, item(&db, "cloth_robe_blue"), fire, 13);
    assert!(
        plain > 0 && plain < green && green < blue,
        "{plain} {green} {blue}"
    );
}

// [PROG-040] ADR-0041: scoring follows conversion, so a ranged-slot weapon's
// DPS is worth AP to a ranged attacker and nothing to a melee one, which
// scores the bow on its Agility and item level alone.
#[test]
fn score_counts_ranged_slot_dps_only_for_a_ranged_basic_attack() {
    let db = db();
    let bow = db
        .by_id(&ItemId::new("item:bracket_blue.l17.bow").unwrap())
        .unwrap();
    let plain = idle_content::progression::ItemDef {
        raw: idle_content::progression::RawWowStats {
            dps_x100: 0,
            ..bow.raw.clone()
        },
        ..bow.clone()
    };
    let at = |id: &str, item| {
        let spec = db.key(&SpecId::new(id).unwrap()).unwrap();
        score(&db, item, spec, 20)
    };
    assert_eq!(
        at("spec:rogue.combat", bow),
        at("spec:rogue.combat", &plain),
        "the DPS adds nothing for a melee attacker"
    );
    assert_eq!(
        at("spec:warrior.protection", bow),
        at("spec:warrior.protection", &plain)
    );
    assert!(at("spec:rogue.combat", bow) > 0, "still worth wearing");
    assert!(
        at("spec:hunter.marksmanship", bow) > at("spec:hunter.marksmanship", &plain),
        "the DPS adds AP for a ranged attacker"
    );
}

// [PROG-040] (review of 1.6.1) `score()` is 0 for an item the hero cannot
// equip: mail on a mage, an axe a mage cannot wield, a robe above its level.
#[test]
fn score_is_zero_when_the_hero_cannot_equip() {
    let db = db();
    let fire = db.key(&SpecId::new("spec:mage.fire").unwrap()).unwrap();
    assert_eq!(score(&db, item(&db, "mail_hauberk"), fire, 13), 0);
    assert_eq!(score(&db, item(&db, "axe"), fire, 13), 0);
    assert_eq!(score(&db, item(&db, "cloth_robe_blue"), fire, 12), 0);
    assert!(score(&db, item(&db, "cloth_robe_blue"), fire, 13) > 0);
}

fn kit(db: &ContentDb, seed: u64, rarity: Rarity) -> std::collections::BTreeMap<Slot, String> {
    let fire = db.key(&SpecId::new("spec:mage.fire").unwrap()).unwrap();
    let mut rng = Rng::new(seed);
    let mut ids = IdCounters::default();
    let gear = roll_random_gear(
        db,
        &mut rng,
        &mut ids,
        &GearFor {
            spec: fire,
            level: 13,
            rarity,
            obtained: (RunId(4), Tick(8)),
        },
    );
    for i in gear.values() {
        assert_eq!(
            (i.count, i.obtained, i.bound_to),
            (1, (RunId(4), Tick(8)), None)
        );
    }
    gear.into_iter()
        .map(|(s, i)| {
            (
                s,
                i.def.as_str().trim_start_matches("item:test.").to_owned(),
            )
        })
        .collect()
}

// [PROG-042] Over 400 seeds, a level-13 Fire Mage's kit: weapons always
// filled (the best-scoring staff, the wand); chest and legs at the
// rarity's fill rate; only `random_gear` items it can wear from its band
// (never the mail, the axe, the level-15 pants, or the untagged epic); a
// Common hero takes the lowest quality tier, a Rare or Epic upgrades its
// first slot that has a higher tier (the chest) to the next tier only.
#[test]
fn starter_kits() {
    let db = db();
    let fill = &db.tuning().loot.random_gear_fill_bp;
    for rarity in [Rarity::Common, Rarity::Rare, Rarity::Epic] {
        let mut chests = 0u32;
        let n = 400u32;
        for seed in 0..u64::from(n) {
            let k = kit(&db, seed, rarity);
            assert_eq!(k.get(&Slot::MainHand).map(String::as_str), Some("staff"));
            assert_eq!(k.get(&Slot::Ranged).map(String::as_str), Some("wand"));
            if let Some(legs) = k.get(&Slot::Legs) {
                assert_eq!(legs, "cloth_pants");
            }
            if let Some(chest) = k.get(&Slot::Chest) {
                chests += 1;
                let want = if rarity == Rarity::Common {
                    "cloth_robe"
                } else {
                    "cloth_robe_green"
                };
                assert_eq!(chest, want, "{rarity:?}");
            }
            assert_eq!(
                k.len(),
                2 + k.contains_key(&Slot::Chest) as usize + k.contains_key(&Slot::Legs) as usize
            );
        }
        let got = chests * 10_000 / n;
        let want = *fill.get(rarity);
        assert!(
            got.abs_diff(want) <= 800,
            "{rarity:?} chest fill {got} vs {want}"
        );
    }
}

/// `content/base` + `tests/packs/gear` + `tests/packs/gear_2h` (a
/// random_gear two-hander that beats the one-hander + buckler pair).
fn db_2h() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let gear = root.join("tests/packs/gear");
        let big = root.join("tests/packs/gear_2h");
        Arc::new(idle_content::load_dirs(&[&base, &gear, &big]).expect("base + layers load"))
    })
    .clone()
}

/// A level-13 Protection Warrior's starter hands for `seed`: (main hand, off
/// hand) as `item:test.<name>`.
fn prot_hands(db: &ContentDb, seed: u64, rarity: Rarity) -> (String, Option<String>) {
    let prot = db
        .key(&SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    let mut rng = Rng::new(seed);
    let mut ids = IdCounters::default();
    let gear = roll_random_gear(
        db,
        &mut rng,
        &mut ids,
        &GearFor {
            spec: prot,
            level: 13,
            rarity,
            obtained: (RunId(1), Tick(0)),
        },
    );
    let name = |s| {
        gear.get(&s).map(|i: &crate::state::ItemInstance| {
            i.def.as_str().trim_start_matches("item:test.").to_owned()
        })
    };
    (
        name(Slot::MainHand).expect("weapons always filled"),
        name(Slot::OffHand),
    )
}

fn prot_score(db: &ContentDb, name: &str) -> i64 {
    let prot = db
        .key(&SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    score(db, item(db, name), prot, 13)
}

// [PROG-042] Task 1.6.4 (spec 08 §3.6): with both hands in its
// `starter_slots`, a level-13 Protection Warrior weighs the best two-hander
// against the best one-hander + off hand. In the gear layer the axe +
// buckler outscore the staff, so the kit holds the pair.
#[test]
fn starter_hands_take_the_pair_when_it_scores_higher() {
    let db = db();
    let pair = prot_score(&db, "axe") + prot_score(&db, "buckler");
    assert!(
        pair > prot_score(&db, "staff"),
        "pair {pair} vs staff {}",
        prot_score(&db, "staff")
    );
    for rarity in [Rarity::Common, Rarity::Epic] {
        for seed in 0..50 {
            assert_eq!(
                prot_hands(&db, seed, rarity),
                ("axe".to_owned(), Some("buckler".to_owned())),
                "{rarity:?} seed {seed}"
            );
        }
    }
}

// [PROG-042] Task 1.6.4: when the best two-hander outscores the pair, the
// kit holds the two-hander and leaves the off hand empty (spec 08 §3.4).
#[test]
fn starter_hands_take_the_two_hander_when_it_scores_higher() {
    let db = db_2h();
    let pair = prot_score(&db, "axe") + prot_score(&db, "buckler");
    assert!(
        prot_score(&db, "big_axe") > pair,
        "big axe {} vs pair {pair}",
        prot_score(&db, "big_axe")
    );
    for rarity in [Rarity::Common, Rarity::Epic] {
        for seed in 0..50 {
            assert_eq!(
                prot_hands(&db, seed, rarity),
                ("big_axe".to_owned(), None),
                "{rarity:?} seed {seed}"
            );
        }
    }
}

/// A gear set over the gear layer's `item:test.<name>` items.
fn set(starter_kit: bool, items: &[&str]) -> idle_content::tuning::GearSet {
    idle_content::tuning::GearSet {
        starter_kit,
        items: items
            .iter()
            .map(|i| ItemId::new(&format!("item:test.{i}")).unwrap())
            .collect(),
    }
}

/// Wears `set` on `hero`; its equipment as slot → `item:test.` suffix.
fn wear(
    db: &ContentDb,
    hero: &mut crate::state::Hero,
    set: &idle_content::tuning::GearSet,
) -> BTreeMap<Slot, String> {
    let mut ids = IdCounters::default();
    super::wear_gear_set(db, &mut ids, hero, set, (RunId(1), Tick(0)));
    hero.equipment
        .iter()
        .map(|(s, i)| (*s, i.def.as_str()["item:test.".len()..].to_owned()))
        .collect()
}

/// Puts `item:test.<name>` in `slot`.
fn put(hero: &mut crate::state::Hero, slot: Slot, name: &str) {
    hero.equipment.insert(
        slot,
        crate::state::ItemInstance {
            id: crate::state::ItemInstanceId(900),
            def: ItemId::new(&format!("item:test.{name}")).unwrap(),
            count: 1,
            obtained: (RunId(0), Tick(0)),
            bound_to: None,
            quarantined: false,
        },
    );
}

// [TEST-043] Task 1.1.7: a `tuning:gear_presets` set dresses a hero slot by
// slot with the best-scoring item it can equip there; the mail, the axe,
// the untagged-but-wearable epic all follow the same equip rules as any
// item, and a level gate keeps the late pants off a level-13 mage.
#[test]
fn a_gear_set_dresses_by_slot_and_equip_rules() {
    let db = db();
    let mut mage = crate::state::Hero::stand_in("spec:mage.fire", 13);
    let all = [
        "mail_hauberk",
        "cloth_robe",
        "cloth_robe_blue",
        "cloth_pants_late",
        "axe",
        "dagger",
        "staff",
        "wand",
        "tonic",
    ];
    let got = wear(&db, &mut mage, &set(false, &all));
    let want: BTreeMap<Slot, String> = [
        (Slot::Chest, "cloth_robe_blue"),
        (Slot::MainHand, "staff"),
        (Slot::Ranged, "wand"),
    ]
    .into_iter()
    .map(|(s, i)| (s, i.to_owned()))
    .collect();
    assert_eq!(got, want);
    // Every instance gets a fresh id and the given stamp.
    let ids: BTreeSet<_> = mage.equipment.values().map(|i| i.id).collect();
    assert_eq!(ids.len(), 3);
    assert!(
        mage.equipment
            .values()
            .all(|i| i.obtained == (RunId(1), Tick(0)))
    );
    // At 15 the late pants fit too.
    let mut mage = crate::state::Hero::stand_in("spec:mage.fire", 15);
    assert_eq!(
        wear(&db, &mut mage, &set(false, &all))
            .get(&Slot::Legs)
            .map(String::as_str),
        Some("cloth_pants_late")
    );
}

// [TEST-043] `starter_kit: true` keeps the kit and only upgrades it: a
// worse set item leaves the slot alone, a better one replaces it, and
// `false` strips the kit first. An item is worn once, so a dual-wielding
// warrior's one dagger fills only the main hand.
#[test]
fn a_gear_set_keeps_or_strips_the_starter_kit() {
    let db = db();
    let kit = |hero: &mut crate::state::Hero| {
        put(hero, Slot::Chest, "cloth_robe_green");
        put(hero, Slot::Legs, "cloth_pants");
    };
    let mut mage = crate::state::Hero::stand_in("spec:mage.fire", 13);
    kit(&mut mage);
    let got = wear(&db, &mut mage, &set(true, &["cloth_robe", "staff"]));
    assert_eq!(
        got.get(&Slot::Chest).map(String::as_str),
        Some("cloth_robe_green")
    );
    assert_eq!(
        got.get(&Slot::Legs).map(String::as_str),
        Some("cloth_pants")
    );
    assert_eq!(got.get(&Slot::MainHand).map(String::as_str), Some("staff"));
    let mut mage = crate::state::Hero::stand_in("spec:mage.fire", 13);
    kit(&mut mage);
    let got = wear(&db, &mut mage, &set(true, &["cloth_robe_blue"]));
    assert_eq!(
        got.get(&Slot::Chest).map(String::as_str),
        Some("cloth_robe_blue")
    );
    let mut mage = crate::state::Hero::stand_in("spec:mage.fire", 13);
    kit(&mut mage);
    let got = wear(&db, &mut mage, &set(false, &["cloth_robe"]));
    assert_eq!(got.len(), 1);
    assert_eq!(
        got.get(&Slot::Chest).map(String::as_str),
        Some("cloth_robe")
    );
    let mut warrior = crate::state::Hero::stand_in("spec:warrior.fury", 13);
    let got = wear(&db, &mut warrior, &set(false, &["dagger"]));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got.get(&Slot::MainHand).map(String::as_str), Some("dagger"));
}

// [TEST-043] Spec 08 §3.4/§3.6 in a gear set: the hands are one step, a
// two-hander against `score(mh) + score(oh)`. A Fury Warrior's great axe
// (22413) beats axe + dagger (8813 + 7013) and empties the off hand; a
// Protection Warrior keeps axe + shield (3533 + 20013) over it (11733).
// Review of 1.1.7: the set compared the two-hander with the main hand
// only, so the Protection Warrior lost his shield.
#[test]
fn a_gear_set_weighs_a_two_hander_against_both_hands() {
    let db = db();
    let mut fury = crate::state::Hero::stand_in("spec:warrior.fury", 13);
    put(&mut fury, Slot::MainHand, "axe");
    put(&mut fury, Slot::OffHand, "dagger");
    let got = wear(&db, &mut fury, &set(true, &["great_axe"]));
    assert_eq!(
        got.get(&Slot::MainHand).map(String::as_str),
        Some("great_axe")
    );
    assert!(!got.contains_key(&Slot::OffHand), "{got:?}");
    let mut prot = crate::state::Hero::stand_in("spec:warrior.protection", 13);
    put(&mut prot, Slot::MainHand, "axe");
    put(&mut prot, Slot::OffHand, "shield");
    let got = wear(&db, &mut prot, &set(true, &["great_axe", "shield"]));
    assert_eq!(got.get(&Slot::MainHand).map(String::as_str), Some("axe"));
    assert_eq!(got.get(&Slot::OffHand).map(String::as_str), Some("shield"));
}

// [TEST-043] The reverse, and a displaced kit item: a Fury Warrior holding
// a staff (11213) takes the set's axe + dagger pair (8813 + 7013), which
// neither hand alone beats; one holding a dagger takes the set's axe in the
// main hand and moves the dagger to the off hand rather than dropping it.
// Review of 1.1.7: the off hand was skipped behind the kit's two-hander,
// and a replaced kit item was thrown away.
#[test]
fn a_gear_set_fills_the_pair_and_keeps_displaced_kit_items() {
    let db = db();
    let mut fury = crate::state::Hero::stand_in("spec:warrior.fury", 13);
    put(&mut fury, Slot::MainHand, "staff");
    let got = wear(&db, &mut fury, &set(true, &["axe", "dagger"]));
    assert_eq!(got.get(&Slot::MainHand).map(String::as_str), Some("axe"));
    assert_eq!(got.get(&Slot::OffHand).map(String::as_str), Some("dagger"));
    let mut fury = crate::state::Hero::stand_in("spec:warrior.fury", 13);
    put(&mut fury, Slot::MainHand, "dagger");
    let kit_dagger = fury.equipment[&Slot::MainHand].id;
    let got = wear(&db, &mut fury, &set(true, &["axe"]));
    assert_eq!(got.get(&Slot::MainHand).map(String::as_str), Some("axe"));
    assert_eq!(got.get(&Slot::OffHand).map(String::as_str), Some("dagger"));
    assert_eq!(fury.equipment[&Slot::OffHand].id, kit_dagger);
}

/// `content/base` + `tests/packs/gear` + `tests/packs/gear_tier` (the
/// staff is the band's only two-hander and is Uncommon).
fn db_tier() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let gear = root.join("tests/packs/gear");
        let tier = root.join("tests/packs/gear_tier");
        Arc::new(idle_content::load_dirs(&[&base, &gear, &tier]).expect("base + layers load"))
    })
    .clone()
}

// [PROG-042] Review of 1.6.4 (spec 07 §3.4 step 8): the hands' quality
// tiers are the main hand's, not each item type's. With an Uncommon staff
// as the band's only two-hander, a Common Protection Warrior (no upgrade
// slots) stays in the Common tier and takes axe + buckler, although the
// staff outscores them; a Rare one spends its upgrade on the staff.
#[test]
fn starter_hands_keep_the_main_hand_quality_tier() {
    let db = db_tier();
    let pair = prot_score(&db, "axe") + prot_score(&db, "buckler");
    assert!(
        prot_score(&db, "staff") > pair,
        "staff must outscore the pair"
    );
    for seed in 0..50 {
        assert_eq!(
            prot_hands(&db, seed, Rarity::Common),
            ("axe".to_owned(), Some("buckler".to_owned())),
            "Common seed {seed}"
        );
        assert_eq!(
            prot_hands(&db, seed, Rarity::Rare),
            ("staff".to_owned(), None),
            "Rare seed {seed}"
        );
    }
}

/// A level-13 Protection Warrior's kit over `content/base` alone (its
/// 10–14 band has Common `w.` and Uncommon `g.` hands, chest and legs), as
/// slot → `item:random_gear.l10.` suffix.
fn base_prot_kit(seed: u64, rarity: Rarity) -> BTreeMap<Slot, String> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    let db = DB.get_or_init(|| {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dirs(&[&base]).expect("base loads"))
    });
    let prot = db
        .key(&SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    let mut rng = Rng::new(seed);
    let mut ids = IdCounters::default();
    roll_random_gear(
        db,
        &mut rng,
        &mut ids,
        &GearFor {
            spec: prot,
            level: 13,
            rarity,
            obtained: (RunId(1), Tick(0)),
        },
    )
    .into_iter()
    .map(|(s, i)| {
        (
            s,
            i.def.as_str()["item:random_gear.l10.".len()..].to_owned(),
        )
    })
    .collect()
}

// [PROG-042] Review of 1.6.4: the hands step keeps the upgrade-tier rule.
// A Protection Warrior lists main hand, off hand, chest, legs, so its
// upgrade slots go to the hands first: a Common one takes no upgrade, a
// Rare one (1 slot) upgrades the mace only, an Epic one (2 slots) the mace
// and the shield; the chest and legs stay Common for all three.
#[test]
fn starter_hands_spend_the_upgrade_slots_in_order() {
    for seed in 0..50 {
        for (rarity, mh, oh) in [
            (Rarity::Common, "w.mace", "w.shield"),
            (Rarity::Rare, "g.mace", "w.shield"),
            (Rarity::Epic, "g.mace", "g.shield"),
        ] {
            let kit = base_prot_kit(seed, rarity);
            assert_eq!(kit.get(&Slot::MainHand).map(String::as_str), Some(mh));
            assert_eq!(kit.get(&Slot::OffHand).map(String::as_str), Some(oh));
            for slot in [Slot::Chest, Slot::Legs] {
                if let Some(i) = kit.get(&slot) {
                    assert!(i.starts_with("w."), "{rarity:?} seed {seed}: {slot:?} {i}");
                }
            }
        }
    }
}
