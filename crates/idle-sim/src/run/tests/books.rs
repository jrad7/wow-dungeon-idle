//! Spec 08 §3.7 `[PROG-072]` tests (issue #68, task I68.6): the ability
//! book. Each boss kill makes one `loot` draw against `book_drop_bp` after
//! every other loot draw, so with the chance at 10000 a boss fight drops what
//! it drops at 0 plus one book per boss; trash never drops one; the book is
//! never held for a roll, and at run end it goes unbound into the guild bank,
//! stacking, whatever party the run had.

use super::floor::{drops, won, won_boss};
use super::*;
use crate::state::ItemInstance;
use idle_content::id::ItemId;

const BOOK: &str = "item:tome_of_mastery";

/// [`full_db`] with `tuning:loot.book_drop_bp` set to `bp` (0 or 10000).
fn book_db(bp: u32) -> Arc<ContentDb> {
    static ALWAYS: OnceLock<Arc<ContentDb>> = OnceLock::new();
    static NEVER: OnceLock<Arc<ContentDb>> = OnceLock::new();
    let cell = match bp {
        10_000 => &ALWAYS,
        0 => &NEVER,
        _ => unreachable!("only 0 and 10000 are cached"),
    };
    cell.get_or_init(|| {
        crate::tests::edited_packs(&["../../content/base", "tests/packs/combat"], |_, v| {
            if v["kind"] != "tuning" {
                return;
            }
            for t in v["items"].as_array_mut().into_iter().flatten() {
                if t["id"] == "tuning:loot" {
                    t["book_drop_bp"] = serde_json::json!(bp);
                }
            }
        })
    })
    .clone()
}

fn names(events: &[Event]) -> Vec<(String, Option<String>)> {
    drops(events).into_iter().map(|d| (d.1, d.2)).collect()
}

// [PROG-072] With `book_drop_bp` 10000 every boss kill drops one book, after
// the boss's own drops and its loot floor, which are those of the same seed
// at 0; at 0 no book drops. The book is never held for a loot roll.
#[test]
fn every_boss_kill_drops_one_book_at_10000_and_none_at_0() {
    for seed in 0..10 {
        let always = won_boss(book_db(10_000), seed, "pack:zf.theka");
        let never = won_boss(book_db(0), seed, "pack:zf.theka");
        let (with, without) = (names(&always), names(&never));
        assert!(
            without.iter().all(|d| d.0 != BOOK),
            "seed {seed}: a book at 0: {without:?}"
        );
        assert_eq!(with.len(), without.len() + 1, "seed {seed}: {with:?}");
        assert_eq!(with[..without.len()], without[..], "seed {seed}");
        let last = with.last().unwrap();
        assert_eq!(last.0, BOOK, "seed {seed}");
        assert_eq!(
            last.1.as_deref(),
            Some("creature:theka_the_martyr"),
            "seed {seed}: the book names the kill"
        );
        let book_id = drops(&always).last().unwrap().0;
        assert!(
            !always.iter().any(|e| matches!(
                &e.kind,
                EventKind::LootRollsHeld { items } if items.contains(&book_id)
            )),
            "seed {seed}: the book was held for a roll"
        );
    }
}

// [PROG-072] Trash kills make no book draw: a trash fight drops the same
// items at 10000 as at 0.
#[test]
fn trash_kills_drop_no_book() {
    use super::super::encounter::Kind;
    for seed in 0..10 {
        let always = names(&won(book_db(10_000), seed, "pack:zf.scarabs", Kind::Random));
        let never = names(&won(book_db(0), seed, "pack:zf.scarabs", Kind::Random));
        assert_eq!(always, never, "seed {seed}");
    }
}

// [PROG-072] At run end the book goes unbound into the guild bank, onto the
// bank's book stack, even from a party of randoms (whose other loot leaves
// with them), on an abandon as on a clear.
#[test]
fn a_book_settles_into_the_guild_bank_and_stacks() {
    let db = book_db(10_000);
    let mut game = Game::new(db.clone(), 3);
    start_dungeon(&mut game, 45, "dungeon:zul_farrak");
    game.state.settings.auto_pick = false;
    let book = ItemId::new(BOOK).unwrap();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .bank
        .items
        .push(ItemInstance {
            id: crate::state::ItemInstanceId(900_000),
            def: book.clone(),
            count: 1,
            obtained: (crate::state::RunId(0), Tick::ZERO),
            bound_to: None,
            quarantined: false,
            merged: 0,
        });
    let index = super::v1::boss_segment(&db, "dungeon:zul_farrak", "pack:zf.theka");
    game.state.run.as_mut().unwrap().segment_index = u16::try_from(index).unwrap();
    let key = db.key(&PackId::new("pack:zf.theka").unwrap()).unwrap();
    super::super::encounter::fight(&mut game.ctx(), key, super::super::encounter::Kind::Boss);
    win_killing_all(&mut game);
    game.tick();
    let run = game.state.run.as_ref().unwrap();
    assert!(
        run.loot_bag.iter().any(|i| i.def == book),
        "no book in the bag: {:?}",
        run.loot_bag
    );
    super::super::finish::abandon(&mut game.ctx());
    let bank = &game.state.guild.as_ref().unwrap().bank.items;
    assert_eq!(bank.len(), 1, "{bank:?}");
    assert_eq!(bank[0].def, book);
    assert_eq!(bank[0].count, 2, "the book stacked");
    assert_eq!(bank[0].bound_to, None);
}
