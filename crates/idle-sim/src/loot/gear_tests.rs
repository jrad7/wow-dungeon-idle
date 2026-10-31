//! Spec 08 §3.4, §3.6 tests (task 1.6.1): equip rules, score, and random
//! starter gear. Content is `content/base` plus the `tests/packs/gear`
//! layer (random_gear items in the 10–14 band).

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

// [PROG-042] Review of 1.6.1: a starter kit obeys the spec 08 §3.4 equip
// rules, so a two-hander in the main hand leaves the off hand empty. A
// level-13 Protection Warrior's best main hand in the gear layer is the
// staff (two-hand, first of the tied scores).
#[test]
fn two_hander_leaves_the_off_hand_empty() {
    use idle_content::progression::SlotKind;
    let db = db();
    let prot = db
        .key(&SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    for seed in 0..50 {
        let mut rng = Rng::new(seed);
        let mut ids = IdCounters::default();
        let gear = roll_random_gear(
            &db,
            &mut rng,
            &mut ids,
            &GearFor {
                spec: prot,
                level: 13,
                rarity: Rarity::Common,
                obtained: (RunId(1), Tick(0)),
            },
        );
        let main = gear.get(&Slot::MainHand).expect("weapons always filled");
        let main = db.by_id(&main.def).unwrap();
        if main.slot_kind == SlotKind::TwoHand {
            assert!(
                !gear.contains_key(&Slot::OffHand),
                "seed {seed}: two-hander {} with off hand {:?}",
                main.id.as_str(),
                gear.get(&Slot::OffHand).map(|i| i.def.as_str())
            );
        }
    }
}
