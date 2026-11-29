//! Spec 08 §3.7 `[PROG-062]` tests (issue #50, task I50.2): the boss loot
//! floor. A boss kill whose own table gave no Uncommon-or-better equipment
//! rolls the dungeon's `boss_loot_floor` once; a boss whose table gave gear,
//! and every non-boss kill, get nothing more. Played out on Zul'Farrak, with
//! the shipped data and with the same data minus the floor, seed for seed:
//! the floor's draw comes after the kill's own, so the two runs agree up to it.

use super::*;
use crate::state::ItemInstanceId;
use idle_content::id::ItemId;

const ZF: &str = "dungeon:zul_farrak";
const THEKA: &str = "creature:theka_the_martyr";
const ANTUSUL: &str = "creature:antusul";
const UKORZ: &str = "creature:chief_ukorz_sandscalp";
const SEEDS: u64 = 50;

/// [`full_db`] with no `boss_loot_floor` on any dungeon.
fn no_floor_db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        crate::tests::edited_packs(&["../../content/base", "tests/packs/combat"], |_, v| {
            if v["kind"] != "dungeon" {
                return;
            }
            for d in v["items"].as_array_mut().into_iter().flatten() {
                if let Some(d) = d.as_object_mut() {
                    d.remove("boss_loot_floor");
                }
            }
        })
    })
    .clone()
}

/// The events of a Zul'Farrak run on `db` that fights `pack` (at its boss
/// node when it has one) and wins it at once, killing every enemy: the
/// fight's reward step.
pub(super) fn won(
    db: Arc<ContentDb>,
    seed: u64,
    pack: &str,
    kind: super::super::encounter::Kind,
) -> Vec<Event> {
    won_in(db, seed, (ZF, 45), pack, kind)
}

/// [`won`] in any dungeon, at the given party level.
fn won_in(
    db: Arc<ContentDb>,
    seed: u64,
    (dungeon, level): (&str, u8),
    pack: &str,
    kind: super::super::encounter::Kind,
) -> Vec<Event> {
    let mut game = Game::new(db.clone(), seed);
    start_dungeon(&mut game, level, dungeon);
    game.state.settings.auto_pick = false;
    if matches!(kind, super::super::encounter::Kind::Boss) {
        let index = super::v1::boss_segment(&db, dungeon, pack);
        game.state.run.as_mut().unwrap().segment_index = u16::try_from(index).unwrap();
    }
    let key = db.key(&PackId::new(pack).unwrap()).unwrap();
    super::super::encounter::fight(&mut game.ctx(), key, kind);
    game.drain_events();
    win_killing_all(&mut game);
    game.tick();
    game.drain_events()
}

pub(super) fn won_boss(db: Arc<ContentDb>, seed: u64, pack: &str) -> Vec<Event> {
    won(db, seed, pack, super::super::encounter::Kind::Boss)
}

/// Each `LootDropped` of `events`: instance, item, and the killed creature
/// it names (none for a chest or an event).
pub(super) fn drops(events: &[Event]) -> Vec<(ItemInstanceId, String, Option<String>)> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::LootDropped {
                item_instance,
                item,
                from,
                ..
            } => {
                let creature = match from {
                    crate::events::LootSource::Kill { creature, .. }
                    | crate::events::LootSource::SequenceKill { creature } => {
                        Some(creature.clone())
                    }
                    _ => None,
                };
                Some((*item_instance, item.clone(), creature))
            }
            _ => None,
        })
        .collect()
}

/// The items `creature`'s kill dropped, less an ability book: its draw
/// comes after the floor's (`[PROG-072]`, `books.rs`), so whether one drops
/// depends on whether the floor drew.
fn items_of(events: &[Event], creature: &str) -> Vec<String> {
    drops(events)
        .into_iter()
        .filter(|d| d.2.as_deref() == Some(creature) && d.1 != "item:tome_of_mastery")
        .map(|d| d.1)
        .collect()
}

fn gear(db: &ContentDb, item: &str) -> bool {
    db.by_id(&ItemId::new(item).unwrap())
        .unwrap()
        .is_uncommon_plus_equipment()
}

/// Over [`SEEDS`] seeds, `creature`'s kill always drops an Uncommon+
/// equipment item; returns how many seeds needed the floor to.
fn always_gear(pack: &str, creature: &str) -> u64 {
    let db = full_db();
    let mut floored = 0;
    for seed in 0..SEEDS {
        let with = items_of(&won_boss(db.clone(), seed, pack), creature);
        assert!(
            with.iter().any(|i| gear(&db, i)),
            "seed {seed}: {creature} dropped no Uncommon+ equipment: {with:?}"
        );
        let without = items_of(&won_boss(no_floor_db(), seed, pack), creature);
        if !without.iter().any(|i| gear(&db, i)) {
            floored += 1;
            // The floor's one item follows the boss's own drops.
            assert_eq!(with.len(), without.len() + 1, "seed {seed}");
            assert_eq!(with[..without.len()], without[..], "seed {seed}");
        }
    }
    floored
}

// [PROG-062] Issue #50: Theka the Martyr's exported table holds only world
// drops (about 2 % Uncommon+ per kill); with the floor, every kill gives an
// Uncommon-or-better item.
#[test]
fn zf_theka_always_drops_an_uncommon_or_better_item() {
    let floored = always_gear("pack:zf.theka", THEKA);
    assert!(floored > SEEDS / 2, "the floor rarely fired: {floored}");
}

// [PROG-062] Issue #50: Antu'sul's table gives nothing one kill in four (the
// exporter skips Vice Grips); with the floor, every kill gives an item.
#[test]
fn zf_antusul_always_drops_an_uncommon_or_better_item() {
    let floored = always_gear("pack:zf.antusul", ANTUSUL);
    assert!(floored > 0, "no seed needed the floor");
}

// [PROG-062] Chief Ukorz's own table gives gear on most kills (his reference
// 30202 is always rolled); on those kills the floor gives nothing, so his drops
// are exactly those the same seed gives with no floor at all.
#[test]
fn boss_floor_skipped_when_the_boss_table_already_gave_gear() {
    let db = full_db();
    let mut seen = 0;
    for seed in 0..SEEDS {
        let without = items_of(&won_boss(no_floor_db(), seed, "pack:zf.ukorz"), UKORZ);
        if !without.iter().any(|i| gear(&db, i)) {
            continue;
        }
        seen += 1;
        let with = items_of(&won_boss(db.clone(), seed, "pack:zf.ukorz"), UKORZ);
        assert_eq!(with, without, "seed {seed}: a floor item after gear");
    }
    assert!(seen > 0, "Ukorz's table never gave gear");
}

// [PROG-062] Trash kills get no floor: a Zul'Farrak trash fight drops the
// same items, seed for seed, with or without the dungeon's floor.
#[test]
fn trash_kills_get_no_floor() {
    use super::super::encounter::Kind;
    for pack in [
        "pack:zf.shadowcasters",
        "pack:zf.scarabs",
        "pack:zf.sandcrawlers",
    ] {
        for seed in 0..20 {
            let with = drops(&won(full_db(), seed, pack, Kind::Random));
            let without = drops(&won(no_floor_db(), seed, pack, Kind::Random));
            let names = |d: &[(ItemInstanceId, String, Option<String>)]| {
                d.iter()
                    .map(|d| (d.1.clone(), d.2.clone()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(names(&with), names(&without), "{pack} seed {seed}");
        }
    }
}

// [PROG-062] [PROG-053] A floor item after Theka is held for the boss loot
// roll like the boss's own drops, when a party member can wear it.
#[test]
fn floor_item_is_held_for_the_loot_roll() {
    let mut held = 0;
    for seed in 0..SEEDS {
        let with = won_boss(full_db(), seed, "pack:zf.theka");
        let without = items_of(&won_boss(no_floor_db(), seed, "pack:zf.theka"), THEKA);
        let theka: Vec<_> = drops(&with)
            .into_iter()
            .filter(|d| d.2.as_deref() == Some(THEKA) && d.1 != "item:tome_of_mastery")
            .collect();
        if theka.len() == without.len() {
            continue;
        }
        let floor_item = theka.last().unwrap().0;
        let held_now = with.iter().any(|e| {
            matches!(&e.kind, EventKind::LootRollsHeld { items } if items.contains(&floor_item))
        });
        if held_now {
            held += 1;
        }
    }
    assert!(held > 0, "no floor item was ever held for a roll");
}

// [PROG-053] [DGN-066] Issue #51: Noxxion's three Spawn (his 50 % wave) drop
// no items, only coin (`overrides/loot/maraudon.json`); the fight's one item
// is Noxxion's own pick of his three Rares.
#[test]
fn mar_noxxion_spawn_drop_coin_only() {
    use super::super::encounter::Kind;
    let db = full_db();
    for seed in 0..20 {
        let events = won_in(
            db.clone(),
            seed,
            ("dungeon:maraudon", 48),
            "pack:mar.noxxion",
            Kind::Boss,
        );
        let spawn = items_of(&events, "creature:noxxions_spawn");
        assert_eq!(spawn, Vec::<String>::new(), "seed {seed}");
        let noxxion = items_of(&events, "creature:noxxion");
        assert_eq!(noxxion.len(), 1, "seed {seed}: {noxxion:?}");
        // Noxxion's table has no coin: the fight's coin is the Spawn's.
        let gold: u64 = events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::GoldGained { amount } => Some(amount),
                _ => None,
            })
            .sum();
        assert!(gold > 0, "seed {seed}: the Spawn paid no coin");
    }
}
