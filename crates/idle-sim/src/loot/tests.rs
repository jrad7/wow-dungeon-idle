//! Spec 08 §3.7 loot roll tests (task 1.5.2): group semantics, weights
//! within tolerance, counts, coin, the loot multiplier, and the stream.
//! Content is `content/base` plus the `tests/packs/loot` layer.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::id::LootId;
use idle_content::key::LootTableKey;

use super::{coin, roll};
use crate::rng::{Rng, Stream};

fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let layer = root.join("tests/packs/loot");
        Arc::new(idle_content::load_dirs(&[&base, &layer]).expect("base + loot layer loads"))
    })
    .clone()
}

fn table(db: &ContentDb, id: &str) -> LootTableKey {
    db.key(&LootId::new(id).unwrap()).expect(id)
}

const N: u32 = 20_000;

/// Item id → (rolls it dropped in, total count) over `N` rolls.
fn tally(table_id: &str, mult_bp: u32, seed: u64) -> BTreeMap<String, (u32, u64)> {
    let db = db();
    let t = table(&db, table_id);
    let mut rng = Rng::new(seed);
    let mut out: BTreeMap<String, (u32, u64)> = BTreeMap::new();
    for _ in 0..N {
        let mut seen = Vec::new();
        for d in roll(&db, &mut rng, Stream::Loot, t, mult_bp) {
            let id = db.get(d.item).id.as_str().to_owned();
            let e = out.entry(id.clone()).or_default();
            e.1 += u64::from(d.count);
            if !seen.contains(&id) {
                e.0 += 1;
                seen.push(id);
            }
        }
    }
    out
}

/// `rolls` is within `tol_bp` of `expected_bp` of `N`.
fn near(what: &str, rolls: u32, expected_bp: u32, tol_bp: u32) {
    let got_bp = u64::from(rolls) * 10_000 / u64::from(N);
    let (lo, hi) = (
        u64::from(expected_bp.saturating_sub(tol_bp)),
        u64::from(expected_bp + tol_bp),
    );
    assert!(
        (lo..=hi).contains(&got_bp),
        "{what}: {got_bp} bp, expected {expected_bp} ± {tol_bp}"
    );
}

fn rolls(t: &BTreeMap<String, (u32, u64)>, item: &str) -> u32 {
    t.get(item).map_or(0, |e| e.0)
}

// [PROG-050] A group with explicit and equal-chance entries gives exactly
// one item per roll: the explicit ones at their chance (one roll against
// the running sum), the rest split evenly among the equal-chance entries.
#[test]
fn grouped_table_weights_within_tolerance() {
    let t = tally("loot:test.group", 10_000, 1);
    let total: u32 = t.values().map(|e| e.0).sum();
    assert_eq!(total, N, "one item per roll: {t:?}");
    near(
        "chanting_blade",
        rolls(&t, "item:chanting_blade"),
        3000,
        150,
    );
    near("bracers", rolls(&t, "item:cavedweller_bracers"), 2000, 150);
    near("cape", rolls(&t, "item:subterranean_cape"), 2500, 150);
    near("felblade", rolls(&t, "item:cursed_felblade"), 2500, 150);
}

// [PROG-050] Group 0 entries roll independently; a reference that hits
// rolls its table (here: a sure stackable and an equal-chance group).
#[test]
fn independent_entries_and_references_within_tolerance() {
    let t = tally("loot:test.independent", 10_000, 2);
    near(
        "chanting_blade",
        rolls(&t, "item:chanting_blade"),
        2500,
        150,
    );
    near("bracers", rolls(&t, "item:cavedweller_bracers"), 500, 100);
    near("reference", rolls(&t, "item:test.potion"), 5000, 150);
    near("cape", rolls(&t, "item:subterranean_cape"), 2500, 150);
    near("felblade", rolls(&t, "item:cursed_felblade"), 2500, 150);
    // Nested drops come only with the reference.
    assert_eq!(
        rolls(&t, "item:subterranean_cape") + rolls(&t, "item:cursed_felblade"),
        rolls(&t, "item:test.potion")
    );
}

// [PROG-050] A group of only explicit-chance entries can give nothing.
#[test]
fn explicit_only_group_can_drop_nothing() {
    let t = tally("loot:test.explicit_only", 10_000, 3);
    near(
        "chanting_blade",
        rolls(&t, "item:chanting_blade"),
        3000,
        150,
    );
    near("bracers", rolls(&t, "item:cavedweller_bracers"), 6000, 150);
    let total: u32 = t.values().map(|e| e.0).sum();
    near("anything", total, 9000, 150);
}

// [PROG-050] The loot multiplier scales explicit chances, capped at 100%:
// ×2 doubles group 0 and the reference (5000 → 10000), and leaves
// equal-chance picks even.
#[test]
fn loot_multiplier_scales_chances_with_a_cap() {
    let t = tally("loot:test.independent", 20_000, 4);
    near(
        "chanting_blade",
        rolls(&t, "item:chanting_blade"),
        5000,
        150,
    );
    near("bracers", rolls(&t, "item:cavedweller_bracers"), 1000, 100);
    assert_eq!(rolls(&t, "item:test.potion"), N, "capped at 10000");
    near("cape", rolls(&t, "item:subterranean_cape"), 5000, 150);
}

// Done (1.5.5): [PROG-050] ADR-0019 item 3, as vmangos: the multiplier
// scales only entries that roll on their own, so ×2 leaves a group's
// weights where they were (3000 / 2000 / 2500 / 2500), one item a roll.
#[test]
fn loot_multiplier_leaves_group_weights_alone() {
    let t = tally("loot:test.group", 20_000, 1);
    let total: u32 = t.values().map(|e| e.0).sum();
    assert_eq!(total, N, "one item per roll: {t:?}");
    near("blade", rolls(&t, "item:chanting_blade"), 3000, 150);
    near("bracers", rolls(&t, "item:cavedweller_bracers"), 2000, 150);
    near("cape", rolls(&t, "item:subterranean_cape"), 2500, 150);
    near("felblade", rolls(&t, "item:cursed_felblade"), 2500, 150);
}

// Done (1.5.5): [PROG-050] [PROG-052] ADR-0019 item 2, as vmangos: a
// reference that hits is processed `count` max times (`[3, 3]`: its table
// rolls 3 times), and a reference in group N rolls on its own and then
// processes only group N of its table (no group-0 potion, no group-1 cape).
#[test]
fn references_follow_vmangos_count_and_group() {
    let db = db();
    let mut rng = Rng::new(9);
    let ids = |db: &ContentDb, t: &str, rng: &mut Rng| -> Vec<String> {
        roll(db, rng, Stream::Loot, table(db, t), 10_000)
            .iter()
            .map(|d| db.get(d.item).id.as_str().to_owned())
            .collect()
    };
    for _ in 0..100 {
        assert_eq!(
            ids(&db, "loot:test.ref_count", &mut rng),
            vec!["item:chanting_blade"; 3]
        );
        assert_eq!(
            ids(&db, "loot:test.grouped_ref", &mut rng),
            vec!["item:cursed_felblade"; 2]
        );
    }
}
// [PROG-050] Counts stay in `[min, max]` and cover it; equipment is one.
#[test]
fn counts_stay_in_range_and_equipment_is_one() {
    let db = db();
    let t = table(&db, "loot:test.independent");
    let mut rng = Rng::new(5);
    let mut seen = [false; 6];
    for _ in 0..5_000 {
        for d in roll(&db, &mut rng, Stream::Loot, t, 10_000) {
            let def = db.get(d.item);
            if def.max_stack == 1 {
                assert_eq!(d.count, 1, "{}", def.id.as_str());
            } else {
                assert!((2..=5).contains(&d.count), "count {}", d.count);
                seen[usize::from(d.count)] = true;
            }
        }
    }
    assert!(
        seen[2..=5].iter().all(|&s| s),
        "every count in [2, 5] occurs"
    );
}

// [PROG-050] Coin is uniform in `coin_copper`, scaled by the multiplier
// after the draw; a table without coin gives 0 and draws nothing.
#[test]
fn coin_is_in_range_and_scaled() {
    let db = db();
    let t = table(&db, "loot:test.independent");
    let mut rng = Rng::new(6);
    let mut sum = 0u64;
    let mut hit = [false; 21];
    for _ in 0..N {
        let c = coin(&db, &mut rng, Stream::Loot, t, 10_000);
        assert!((10..=20).contains(&c), "coin {c}");
        hit[usize::try_from(c).unwrap()] = true;
        sum += c;
    }
    assert!(hit[10..=20].iter().all(|&h| h));
    let mean_x100 = sum * 100 / u64::from(N);
    assert!((1450..=1550).contains(&mean_x100), "mean {mean_x100}");

    let (mut a, mut b) = (Rng::new(7), Rng::new(7));
    for _ in 0..100 {
        let raw = coin(&db, &mut a, Stream::Loot, t, 10_000);
        assert_eq!(
            coin(&db, &mut b, Stream::Loot, t, 15_000),
            raw * 15_000 / 10_000
        );
    }

    let none = table(&db, "loot:test.group");
    let before = rng.clone();
    assert_eq!(coin(&db, &mut rng, Stream::Loot, none, 10_000), 0);
    assert_eq!(rng, before);
}

// [PROG-050] Rolls draw from the `loot` stream only.
#[test]
fn rolls_draw_only_from_the_loot_stream() {
    let db = db();
    let mut rng = Rng::new(8);
    rng.begin_run(8);
    let before = serde_json::to_value(&rng).unwrap();
    for id in [
        "loot:test.independent",
        "loot:test.group",
        "loot:chest.ragefire_chasm",
    ] {
        let t = table(&db, id);
        for _ in 0..50 {
            roll(&db, &mut rng, Stream::Loot, t, 10_000);
            coin(&db, &mut rng, Stream::Loot, t, 10_000);
        }
    }
    let after = serde_json::to_value(&rng).unwrap();
    let streams = |v: &serde_json::Value| -> BTreeMap<String, serde_json::Value> {
        serde_json::from_value(v.clone()).unwrap()
    };
    let (b, a) = (streams(&before), streams(&after));
    assert_eq!(b.keys().collect::<Vec<_>>(), a.keys().collect::<Vec<_>>());
    for (name, state) in &b {
        if name == "loot" {
            assert_ne!(state, &a[name], "loot advanced");
        } else {
            assert_eq!(state, &a[name], "{name} untouched");
        }
    }
}

// [PROG-050] Same seed, same drops (fixed-seed regression on base content:
// the RFC clear chest gives exactly one boss item via its reference).
#[test]
fn clear_chest_gives_one_boss_item() {
    let db = db();
    let t = table(&db, "loot:chest.ragefire_chasm");
    let mut a = Rng::new(9);
    let mut b = Rng::new(9);
    for _ in 0..200 {
        let d = roll(&db, &mut a, Stream::Loot, t, 10_000);
        assert_eq!(d.len(), 1);
        assert_eq!(d, roll(&db, &mut b, Stream::Loot, t, 10_000));
    }
}
