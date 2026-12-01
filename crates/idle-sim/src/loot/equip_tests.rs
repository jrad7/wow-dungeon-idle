//! Spec 08 §3.4, §3.6, §3.8 tests (task 1.7.2, issue #33): `Equip` and its
//! rejections, the two-hand rule, `Unequip`, `SellItem`, `DestroyItem`,
//! score monotonicity, auto-equip at run end, and the snapshot's upgrade
//! markers, all on each hero's own inventory (`[PROG-058]`). Content is
//! `content/base` plus the `tests/packs/gear` layer.

use std::sync::Arc;

use idle_content::ContentDb;
use idle_content::id::{ClassId, DungeonId, ItemId, RaceId, SpecId};
use idle_content::progression::{ItemDef, Slot};

use super::{SLOTS, auto_equip};
use crate::loot::gear::score;
use crate::loot::gear::tests::db;
use crate::state::{Appearance, Hero, HeroId, ItemInstance, ItemInstanceId, Origin, RunId, Tick};
use crate::{Command, CommandError, EquipRefusal, Event, EventKind, Game};

const MAGE: HeroId = HeroId(50);

fn item_id(id: &str) -> ItemId {
    ItemId::new(&format!("item:test.{id}")).unwrap()
}

fn def<'a>(db: &'a ContentDb, id: &str) -> &'a ItemDef {
    db.by_id(&item_id(id)).unwrap()
}

/// Grom (orc protection warrior, 13) with his starter kit taken off and
/// his trait picked, plus a level-13 fire mage on the bench; empty bags and
/// an empty bank. Auto-equip is off, as in every new game.
fn founded() -> (Game, HeroId) {
    founded_in(db())
}

/// [`founded`] over `content`.
fn founded_in(content: Arc<ContentDb>) -> (Game, HeroId) {
    let mut game = Game::new(content, 5);
    game.apply(Command::CreateHero {
        name: "grom".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance: Appearance::default(),
    })
    .unwrap();
    let choice = game.pending_choice().unwrap().id;
    game.apply(Command::ResolveChoice {
        choice,
        option: 0,
        payload: None,
    })
    .unwrap();
    let g = game.state.guild.as_mut().unwrap();
    let grom = g.roster[0];
    g.heroes.get_mut(&grom).unwrap().equipment.clear();
    let mut mage = Hero::stand_in("spec:mage.fire", 13);
    mage.id = MAGE;
    mage.origin = Origin::Recruited {
        run: RunId(0),
        tick: Tick(0),
    };
    g.heroes.insert(MAGE, mage);
    g.roster.push(MAGE);
    g.bank.items.clear();
    game.drain_events();
    (game, grom)
}

/// A new instance of `item:test.<id>` (count `count`), bound to `to`.
fn instance(game: &mut Game, id: &str, count: u16, to: Option<HeroId>) -> ItemInstance {
    ItemInstance {
        id: game.state.ids.item(),
        def: item_id(id),
        count,
        obtained: (RunId(0), Tick(0)),
        bound_to: to,
        quarantined: false,
        merged: 0,
    }
}

/// Puts a new instance of `item:test.<id>` (count `count`) in `to`'s own
/// inventory, bound to it (Bind on Pickup, `[PROG-058]`).
fn give_n(game: &mut Game, to: HeroId, id: &str, count: u16) -> ItemInstanceId {
    let item = instance(game, id, count, Some(to));
    let iid = item.id;
    let g = game.state.guild.as_mut().unwrap();
    g.heroes.get_mut(&to).unwrap().inventory.push(item);
    iid
}

fn give(game: &mut Game, to: HeroId, id: &str) -> ItemInstanceId {
    give_n(game, to, id, 1)
}

/// Puts a new instance in the legacy guild bank (an old save's leftovers).
fn bank(game: &mut Game, id: &str) -> ItemInstanceId {
    let item = instance(game, id, 1, None);
    let iid = item.id;
    game.state.guild.as_mut().unwrap().bank.items.push(item);
    iid
}

fn hero(game: &Game, id: HeroId) -> &Hero {
    &game.state.guild.as_ref().unwrap().heroes[&id]
}

/// The ids in `h`'s own inventory, in order.
fn bag_ids(game: &Game, h: HeroId) -> Vec<ItemInstanceId> {
    hero(game, h).inventory.iter().map(|i| i.id).collect()
}

fn bank_ids(game: &Game) -> Vec<ItemInstanceId> {
    let g = game.state.guild.as_ref().unwrap();
    g.bank.items.iter().map(|i| i.id).collect()
}

/// Turns auto-equip on (it is off in a new game since issue #33).
fn auto_on(game: &mut Game) {
    game.state.settings.auto_equip = true;
}

fn kinds(events: &[Event]) -> Vec<EventKind> {
    events.iter().map(|e| e.kind.clone()).collect()
}

fn equip(game: &mut Game, hero: HeroId, item: ItemInstanceId) -> Result<(), CommandError> {
    game.apply(Command::Equip { hero, item })
}

// Done (1.7.2) [PROG-021] [SIM-003] `Equip` enforces every §3.4 rule with
// a typed error and leaves state and events unchanged on rejection: not in
// the roster, not in the hero's own inventory (an equipped item is not),
// unknown content, a consumable, level, armor and weapon proficiency, class
// mask, and an off-hand item while a two-hander is held.
#[test]
fn equip_rejections_change_nothing() {
    let (mut game, grom) = founded();
    let robe = give(&mut game, MAGE, "cloth_robe");
    let late = give(&mut game, MAGE, "cloth_pants_late");
    let hauberk = give(&mut game, grom, "mail_hauberk");
    let mage_hauberk = give(&mut game, MAGE, "mail_hauberk");
    let axe = give(&mut game, grom, "axe");
    let mage_axe = give(&mut game, MAGE, "axe");
    let cloak = give(&mut game, grom, "priest_cloak");
    let tonic = give(&mut game, grom, "tonic");
    let shield = give(&mut game, grom, "shield");
    let great = give(&mut game, grom, "great_axe");
    let ghost = give(&mut game, grom, "no_such_item");
    equip(&mut game, grom, great).unwrap();
    game.drain_events();

    let cannot = |hero, item: &str, reason| CommandError::CannotEquip {
        hero,
        item: format!("item:test.{item}"),
        reason,
    };
    let cases = [
        (HeroId(99), robe, CommandError::NotInRoster(HeroId(99))),
        (
            grom,
            ItemInstanceId(999),
            CommandError::ItemNotHeld(ItemInstanceId(999)),
        ),
        (grom, great, CommandError::ItemNotHeld(great)),
        (
            grom,
            ghost,
            CommandError::UnknownContent("item:test.no_such_item".into()),
        ),
        (
            grom,
            tonic,
            cannot(grom, "tonic", EquipRefusal::NotEquipment),
        ),
        (
            MAGE,
            late,
            cannot(
                MAGE,
                "cloth_pants_late",
                EquipRefusal::Level { required: 15 },
            ),
        ),
        (
            MAGE,
            mage_hauberk,
            cannot(MAGE, "mail_hauberk", EquipRefusal::ArmorProficiency),
        ),
        (
            MAGE,
            mage_axe,
            cannot(MAGE, "axe", EquipRefusal::WeaponProficiency),
        ),
        (
            grom,
            cloak,
            cannot(grom, "priest_cloak", EquipRefusal::ClassMask),
        ),
        (
            grom,
            shield,
            cannot(grom, "shield", EquipRefusal::TwoHandHeld),
        ),
    ];
    for (h, item, err) in cases {
        let before = game.state_hash();
        assert_eq!(equip(&mut game, h, item), Err(err.clone()), "{err}");
        assert_eq!(game.state_hash(), before, "{err}");
        assert!(game.drain_events().is_empty(), "{err}");
    }
    // The passing side of each rule.
    equip(&mut game, MAGE, robe).unwrap();
    equip(&mut game, grom, hauberk).unwrap();
    equip(&mut game, grom, axe).unwrap();
    equip(&mut game, grom, shield).unwrap();
    assert_eq!(hero(&game, MAGE).equipment[&Slot::Chest].id, robe);
    let g = hero(&game, grom);
    assert_eq!(g.equipment[&Slot::Chest].id, hauberk);
    assert_eq!(
        g.equipment[&Slot::MainHand].id,
        axe,
        "a one-hander replaces the two-hander"
    );
    assert_eq!(g.equipment[&Slot::OffHand].id, shield);
    assert!(bag_ids(&game, grom).contains(&great));

    // Unequip an empty slot and sell/destroy an equipped item: rejected.
    let before = game.state_hash();
    assert_eq!(
        game.apply(Command::Unequip {
            hero: MAGE,
            slot: Slot::Head
        }),
        Err(CommandError::SlotEmpty {
            hero: MAGE,
            slot: Slot::Head
        })
    );
    assert_eq!(
        game.apply(Command::Unequip {
            hero: HeroId(99),
            slot: Slot::Head
        }),
        Err(CommandError::NotInRoster(HeroId(99)))
    );
    assert_eq!(
        game.apply(Command::SellItem { item: robe }),
        Err(CommandError::ItemNotHeld(robe))
    );
    assert_eq!(
        game.apply(Command::DestroyItem { item: robe }),
        Err(CommandError::ItemNotHeld(robe))
    );
    assert_eq!(game.state_hash(), before);
}

// [PROG-022] [PROG-058] A two-hander into the main hand sends the main and
// off hand to the hero's inventory in the same command: `ItemUnequipped` for
// each, then `ItemEquipped`; the item is bound to the hero.
#[test]
fn two_hander_clears_the_off_hand() {
    let (mut game, grom) = founded();
    let axe = give(&mut game, grom, "axe");
    let shield = give(&mut game, grom, "shield");
    let great = give(&mut game, grom, "great_axe");
    equip(&mut game, grom, axe).unwrap();
    equip(&mut game, grom, shield).unwrap();
    game.drain_events();
    equip(&mut game, grom, great).unwrap();
    assert_eq!(
        kinds(&game.drain_events()),
        vec![
            EventKind::ItemUnequipped {
                hero: grom,
                slot: Slot::MainHand,
                item: axe
            },
            EventKind::ItemUnequipped {
                hero: grom,
                slot: Slot::OffHand,
                item: shield
            },
            EventKind::ItemEquipped {
                hero: grom,
                slot: Slot::MainHand,
                item: great,
                def: "item:test.great_axe".into()
            },
        ]
    );
    let g = hero(&game, grom);
    assert_eq!(g.equipment.len(), 1);
    assert_eq!(g.equipment[&Slot::MainHand].bound_to, Some(grom));
    assert_eq!(bag_ids(&game, grom), vec![axe, shield]);
}

// [PROG-021] [PROG-022] [PROG-058] Slot choice: a dual-wielder's second
// one-hander goes to the empty off hand; `Unequip` returns an item to the
// hero's own inventory, never the bank.
#[test]
fn unequip_returns_to_the_heros_inventory() {
    let (mut game, grom) = founded();
    let a = give(&mut game, grom, "axe");
    let b = give(&mut game, grom, "axe");
    equip(&mut game, grom, a).unwrap();
    equip(&mut game, grom, b).unwrap();
    assert_eq!(hero(&game, grom).equipment[&Slot::MainHand].id, a);
    assert_eq!(hero(&game, grom).equipment[&Slot::OffHand].id, b);
    game.drain_events();
    game.apply(Command::Unequip {
        hero: grom,
        slot: Slot::OffHand,
    })
    .unwrap();
    assert_eq!(
        kinds(&game.drain_events()),
        vec![EventKind::ItemUnequipped {
            hero: grom,
            slot: Slot::OffHand,
            item: b
        }]
    );
    assert_eq!(bag_ids(&game, grom), vec![b]);
    assert!(bank_ids(&game).is_empty());
    assert_eq!(hero(&game, grom).inventory[0].bound_to, Some(grom));
    assert_eq!(hero(&game, grom).equipment[&Slot::MainHand].id, a);
}

// [PROG-058] Spec 08 §3.8: `SellItem` finds the item on whichever roster
// hero holds it and pays `sell_price × count` into the shared gold
// (`ItemSold`, `GoldGained`); `DestroyItem` refunds nothing. An item an old
// save left in the legacy bank still sells from there.
#[test]
fn sell_and_destroy_find_the_item_on_its_holder() {
    let (mut game, grom) = founded();
    let tonics = give_n(&mut game, MAGE, "tonic", 4);
    let shield = give(&mut game, grom, "shield");
    let old = bank(&mut game, "tonic");
    let gold = game.state.guild.as_ref().unwrap().gold_copper;
    game.apply(Command::SellItem { item: tonics }).unwrap();
    assert_eq!(
        kinds(&game.drain_events()),
        vec![
            EventKind::ItemSold {
                item: tonics,
                copper: 12
            },
            EventKind::GoldGained { amount: 12 },
        ]
    );
    game.apply(Command::DestroyItem { item: shield }).unwrap();
    assert_eq!(
        kinds(&game.drain_events()),
        vec![EventKind::ItemDestroyed { item: shield }]
    );
    assert!(bag_ids(&game, MAGE).is_empty());
    assert!(bag_ids(&game, grom).is_empty());
    assert_eq!(game.state.guild.as_ref().unwrap().gold_copper, gold + 12);
    game.apply(Command::SellItem { item: old }).unwrap();
    assert!(bank_ids(&game).is_empty());
    assert_eq!(game.state.guild.as_ref().unwrap().gold_copper, gold + 15);
}

// [PROG-021] [PROG-058] `Equip` takes from the hero's own inventory: an
// item another hero holds is `ItemNotHeld` and nothing changes. An older
// save's item in the legacy bank may still be equipped from it (spec 08
// §3.8, issue #33 D2): one bound to another hero is refused, an unbound one
// goes on and binds to its wearer.
#[test]
fn equip_takes_from_the_heros_own_inventory_or_the_legacy_bank() {
    let (mut game, grom) = founded();
    let robe = give(&mut game, grom, "cloth_robe");
    let theirs = bank(&mut game, "cloth_robe");
    game.state.guild.as_mut().unwrap().bank.items[0].bound_to = Some(grom);
    let banked = bank(&mut game, "cloth_robe_blue");
    game.drain_events();
    for item in [robe, theirs] {
        let before = game.state_hash();
        assert_eq!(
            equip(&mut game, MAGE, item),
            Err(CommandError::ItemNotHeld(item))
        );
        assert_eq!(game.state_hash(), before);
        assert!(game.drain_events().is_empty());
    }
    equip(&mut game, grom, robe).unwrap();
    assert_eq!(hero(&game, grom).equipment[&Slot::Chest].id, robe);
    assert!(bag_ids(&game, grom).is_empty());

    equip(&mut game, MAGE, banked).unwrap();
    let worn = &hero(&game, MAGE).equipment[&Slot::Chest];
    assert_eq!((worn.id, worn.bound_to), (banked, Some(MAGE)));
    assert_eq!(bank_ids(&game), vec![theirs]);
}

// [PROG-041] A new game has auto-equip off (issue #33 reverses decision
// 1.1.5), and with it off run end equips nothing.
#[test]
fn new_game_has_auto_equip_off() {
    assert!(!Game::new(db(), 1).state.settings.auto_equip);
    let (mut game, grom) = founded();
    let robe = give(&mut game, grom, "mail_hauberk");
    run_and_settle(&mut game, grom);
    assert_eq!(bag_ids(&game, grom), vec![robe]);
    assert!(
        !game
            .drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::ItemEquipped { .. }))
    );
}

// Done (1.7.2) [PROG-040] Score is monotonic in the weighted stats: raising
// any raw stat of any test item never lowers its score for any spec whose
// weights are all ≥ 0, and raising stamina (health, weighted by every v1
// spec) raises it.
#[test]
fn score_is_monotonic_in_weighted_stats() {
    let db = db();
    let specs: Vec<_> = db.table::<idle_content::id::kind::Spec>().iter().collect();
    assert!(!specs.is_empty());
    let items: Vec<&ItemDef> = db
        .table::<idle_content::id::kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .filter(|i| i.id.as_str().starts_with("item:test."))
        .collect();
    for (key, spec) in specs {
        let w = &spec.stat_weights;
        let weights = [
            w.health,
            w.resource_max,
            w.attack_power,
            w.spell_power,
            w.armor,
            w.haste_bp,
            w.crit_bp,
        ];
        assert!(weights.iter().all(|&x| x >= 0), "{}", spec.id.as_str());
        for item in &items {
            let base = score(&db, item, key, 20);
            if base == 0 {
                continue; // cannot equip: always 0 ([PROG-040])
            }
            for bump in 0..13 {
                let mut up = (*item).clone();
                let r = &mut up.raw;
                let field = match bump {
                    0 => &mut r.str,
                    1 => &mut r.agi,
                    2 => &mut r.sta,
                    3 => &mut r.intellect,
                    4 => &mut r.spirit,
                    5 => &mut r.armor,
                    6 => &mut r.dps_x100,
                    7 => &mut r.spell_power,
                    8 => &mut r.healing,
                    9 => &mut r.crit_bp,
                    10 => &mut r.haste_bp,
                    11 => &mut r.mp5,
                    _ => &mut r.hp5,
                };
                *field += 100;
                let raised = score(&db, &up, key, 20);
                assert!(
                    raised >= base,
                    "{} {} bump {bump}: {raised} < {base}",
                    spec.id.as_str(),
                    item.id.as_str()
                );
                if bump == 2 {
                    assert!(raised > base, "{} sta", spec.id.as_str());
                }
            }
        }
    }
}

/// Starts RFC with Grom and four randoms and settles it as abandoned;
/// returns each random's slot and equipped item ids.
fn run_and_settle(game: &mut Game, grom: HeroId) -> Vec<(u8, Vec<ItemInstanceId>)> {
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![grom],
        modifiers: vec![],
    })
    .unwrap();
    let randoms = game
        .state
        .run
        .as_ref()
        .unwrap()
        .party
        .iter()
        .enumerate()
        .filter(|(_, m)| m.guild_hero().is_none())
        .map(|(slot, m)| {
            (
                u8::try_from(slot).unwrap(),
                m.hero.equipment.values().map(|i| i.id).collect(),
            )
        })
        .collect();
    game.drain_events();
    crate::run::finish::settle(&mut game.ctx(), crate::state::RunOutcome::Abandoned);
    randoms
}

// Done (1.7.2) [PROG-041] With `auto_equip` on, run end equips the best
// items from each hero's own inventory: the run's guild member first, then
// the bench in roster order, slot by slot; two-hand vs main hand + off hand
// compares `score(2h)` with `score(mh) + score(oh)`; randoms are never
// touched; running auto-equip again changes nothing.
#[test]
fn auto_equip_at_run_end() {
    let (mut game, grom) = founded();
    auto_on(&mut game);
    for id in [
        "cloth_robe",
        "mail_hauberk",
        "cloth_robe_blue",
        "great_axe",
        "axe",
        "shield",
        "staff",
        "tonic",
        "priest_cloak",
    ] {
        give(&mut game, grom, id);
    }
    for id in ["cloth_robe", "cloth_robe_blue", "staff"] {
        give(&mut game, MAGE, id);
    }
    let randoms = run_and_settle(&mut game, grom);

    let db = db();
    let prot = db
        .key(&SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    let fire = db.key(&SpecId::new("spec:mage.fire").unwrap()).unwrap();
    let s = |spec, id: &str| score(&db, def(&db, id), spec, 13);
    let on = |h: HeroId, slot| {
        hero(&game, h)
            .equipment
            .get(&slot)
            .map(|i| i.def.as_str().to_owned())
    };
    let best_chest = ["cloth_robe", "mail_hauberk", "cloth_robe_blue"]
        .into_iter()
        .fold(("", 0), |b, id| {
            if s(prot, id) > b.1 {
                (id, s(prot, id))
            } else {
                b
            }
        })
        .0;
    assert_eq!(
        on(grom, Slot::Chest),
        Some(format!("item:test.{best_chest}"))
    );
    // Grom's hands: the great axe alone vs the axe and the shield.
    if s(prot, "great_axe") > s(prot, "axe") + s(prot, "shield") {
        assert_eq!(
            on(grom, Slot::MainHand).as_deref(),
            Some("item:test.great_axe")
        );
        assert_eq!(on(grom, Slot::OffHand), None);
    } else {
        assert_eq!(on(grom, Slot::MainHand).as_deref(), Some("item:test.axe"));
        assert_eq!(on(grom, Slot::OffHand).as_deref(), Some("item:test.shield"));
    }
    // The mage (benched) takes the best cloth chest of its own, and its staff.
    let mage_chest = ["cloth_robe", "cloth_robe_blue"]
        .into_iter()
        .fold(("", 0), |b, id| {
            if s(fire, id) > b.1 {
                (id, s(fire, id))
            } else {
                b
            }
        })
        .0;
    assert_eq!(
        on(MAGE, Slot::Chest),
        Some(format!("item:test.{mage_chest}"))
    );
    assert_eq!(on(MAGE, Slot::MainHand).as_deref(), Some("item:test.staff"));
    // Nothing goes on Grom that a priest or a consumable owns.
    for slot in SLOTS {
        assert_ne!(on(grom, slot).as_deref(), Some("item:test.priest_cloak"));
        assert_ne!(on(grom, slot).as_deref(), Some("item:test.tonic"));
    }
    // Randoms keep their own kits.
    let party = &game.state.run.as_ref().unwrap().party;
    for (slot, ids) in randoms {
        let now: Vec<_> = party[usize::from(slot)]
            .hero
            .equipment
            .values()
            .map(|i| i.id)
            .collect();
        assert_eq!(now, ids);
    }
    // Idempotent.
    let before = game.state_hash();
    let order = game.state.guild.as_ref().unwrap().roster.clone();
    let tick = game.state.tick;
    let mut events = crate::EventBuffer::default();
    auto_equip(
        &db,
        game.state.guild.as_mut().unwrap(),
        &order,
        &mut game.state.ids,
        &mut events,
        tick,
    );
    assert!(events.drain().is_empty());
    assert_eq!(game.state_hash(), before);
}

// [PROG-041] Auto-equip emits `ItemEquipped` only for roster heroes, and
// with `Settings.auto_equip` off the inventories are left alone.
#[test]
fn auto_equip_events_and_setting() {
    let (mut on, grom) = founded();
    auto_on(&mut on);
    give(&mut on, grom, "shield");
    give(&mut on, MAGE, "cloth_robe");
    run_and_settle(&mut on, grom);
    let equipped: Vec<HeroId> = on
        .drain_events()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::ItemEquipped { hero, .. } => Some(hero),
            _ => None,
        })
        .collect();
    assert!(!equipped.is_empty());
    assert!(equipped.iter().all(|h| *h == grom || *h == MAGE));

    let (mut game, grom) = founded();
    give(&mut game, grom, "shield");
    give(&mut game, MAGE, "cloth_robe");
    game.state.settings.auto_equip = false;
    let before = (bag_ids(&game, grom), bag_ids(&game, MAGE));
    run_and_settle(&mut game, grom);
    assert_eq!((bag_ids(&game, grom), bag_ids(&game, MAGE)), before);
    assert!(
        !game
            .drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::ItemEquipped { .. }))
    );
}

// Spec 08 §3.6 upgrade markers, spec 10 guild bank: the snapshot lists
// each legacy bank item with its details and the heroes it would raise, and
// each hero's equipment.
#[test]
fn snapshot_shows_items_and_upgrades() {
    let (mut game, grom) = founded();
    let robe = bank(&mut game, "cloth_robe");
    let shield = bank(&mut game, "shield");
    let snap = game.snapshot();
    let items = &snap.inventory.items;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, robe);
    assert_eq!(items[0].holder, None);
    assert_eq!(items[0].name.as_deref(), Some("Plain Robe"));
    let robe_for: Vec<HeroId> = items[0].upgrades.iter().map(|u| u.hero).collect();
    assert!(robe_for.contains(&MAGE), "{:?}", items[0].upgrades);
    let shield_for: Vec<HeroId> = items[1].upgrades.iter().map(|u| u.hero).collect();
    assert_eq!(shield_for, vec![grom], "a mage cannot use a shield");
    assert!(items[1].upgrades[0].delta > 0);
    // Moved into Grom's bags (as an old item equipped by hand would be).
    let item = game.state.guild.as_mut().unwrap().bank.items.remove(1);
    game.state
        .guild
        .as_mut()
        .unwrap()
        .heroes
        .get_mut(&grom)
        .unwrap()
        .inventory
        .push(item);

    equip(&mut game, grom, shield).unwrap();
    let snap = game.snapshot();
    assert_eq!(snap.inventory.items.len(), 1);
    assert_eq!(snap.inventory.items[0].id, robe);
    let g = snap.roster.iter().find(|h| h.id == grom).unwrap();
    assert_eq!(g.equipment.len(), 1);
    assert_eq!(g.equipment[0].slot, Slot::OffHand);
    assert_eq!(g.equipment[0].item.bound_to, Some(grom));
}

// [PROG-058] Spec 08 §3.6: an item in a hero's bags names its holder, and
// its upgrade marker and stat contributions are for that holder only, even
// when another roster hero would gain more from it; the inventory view lists
// each roster hero's bags in roster order, then the legacy bank.
#[test]
fn item_view_names_its_holder_and_marks_only_its_upgrades() {
    let (mut game, grom) = founded();
    let robe = give(&mut game, grom, "cloth_robe");
    let staff = give(&mut game, MAGE, "staff");
    let banked = bank(&mut game, "cloth_robe_blue");
    let snap = game.snapshot();
    let items = &snap.inventory.items;
    let ids: Vec<_> = items.iter().map(|i| i.id).collect();
    assert_eq!(ids, vec![robe, staff, banked]);
    assert_eq!(items[0].holder, Some(grom));
    let only = |v: &crate::snapshot::ItemView| -> Vec<HeroId> {
        v.upgrades.iter().map(|u| u.hero).collect()
    };
    let db = db();
    let robe_def = def(&db, "cloth_robe");
    assert!(super::upgrade_delta(&db, hero(&game, MAGE), robe_def).is_some());
    assert_eq!(only(&items[0]), vec![grom], "the mage wants it too");
    assert!(items[0].contributions.iter().all(|c| c.hero == grom));
    assert!(!items[0].contributions.is_empty());
    assert_eq!(items[1].holder, Some(MAGE));
    assert_eq!(only(&items[1]), vec![MAGE]);
    // A legacy bank item is marked for every roster hero it would raise.
    assert_eq!(items[2].holder, None);
    let banked_for = only(&items[2]);
    assert!(banked_for.contains(&grom) && banked_for.contains(&MAGE));
}

/// The hero's summed score over every slot.
fn total_score(game: &Game, h: HeroId) -> i64 {
    let db = db();
    let hero = hero(game, h);
    let spec = db.key(&hero.spec).unwrap();
    hero.equipment
        .values()
        .map(|i| score(&db, db.by_id(&i.def).unwrap(), spec, hero.level))
        .sum()
}

// [PROG-021] Review of 1.7.2: with every slot its kind fits full, `Equip`
// replaces the lowest-scoring one, the slot the snapshot's upgrade marker
// scored, so equipping a marked item raises the hero's score by the
// marker's delta (a dual-wielder's second axe replaces the dagger, not
// the identical main-hand axe).
#[test]
fn equip_replaces_the_slot_the_marker_scored() {
    let (mut game, grom) = founded();
    let axe = give(&mut game, grom, "axe");
    let dagger = give(&mut game, grom, "dagger");
    equip(&mut game, grom, axe).unwrap();
    equip(&mut game, grom, dagger).unwrap();
    assert_eq!(hero(&game, grom).equipment[&Slot::OffHand].id, dagger);
    let axe2 = give(&mut game, grom, "axe");
    let snap = game.snapshot();
    let delta = snap.inventory.items[0]
        .upgrades
        .iter()
        .find(|u| u.hero == grom)
        .expect("the axe beats the dagger")
        .delta;
    let before = total_score(&game, grom);
    equip(&mut game, grom, axe2).unwrap();
    assert_eq!(total_score(&game, grom) - before, delta);
    assert_eq!(hero(&game, grom).equipment[&Slot::MainHand].id, axe);
    assert_eq!(hero(&game, grom).equipment[&Slot::OffHand].id, axe2);
    assert_eq!(bag_ids(&game, grom), vec![dagger]);
}

// [PROG-041] Review of 1.7.2: both sides of the hands comparison. A pair
// from the hero's bags replaces a held two-hander when `score(mh) + score(oh)`
// beats it; a two-hander from the bags replaces a held one-hander when it
// beats `score(mh) + score(oh)`.
#[test]
fn auto_equip_compares_the_two_hander_with_the_pair_both_ways() {
    let db = db();
    let prot = db
        .key(&SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    let fire = db.key(&SpecId::new("spec:mage.fire").unwrap()).unwrap();
    let s = |spec, id: &str| score(&db, def(&db, id), spec, 13);
    assert!(s(prot, "axe") + s(prot, "shield") > s(prot, "great_axe"));
    assert!(s(fire, "staff") > s(fire, "dagger"));

    let (mut game, grom) = founded();
    auto_on(&mut game);
    let great = give(&mut game, grom, "great_axe");
    let dagger = give(&mut game, MAGE, "dagger");
    equip(&mut game, grom, great).unwrap();
    equip(&mut game, MAGE, dagger).unwrap();
    let axe = give(&mut game, grom, "axe");
    let shield = give(&mut game, grom, "shield");
    let staff = give(&mut game, MAGE, "staff");
    run_and_settle(&mut game, grom);
    let g = hero(&game, grom);
    assert_eq!(g.equipment[&Slot::MainHand].id, axe);
    assert_eq!(g.equipment[&Slot::OffHand].id, shield);
    let m = hero(&game, MAGE);
    assert_eq!(m.equipment[&Slot::MainHand].id, staff);
    assert!(!m.equipment.contains_key(&Slot::OffHand));
    assert_eq!(bag_ids(&game, grom), vec![great]);
    assert_eq!(bag_ids(&game, MAGE), vec![dagger]);
}

// [PROG-041] [PROG-058] Auto-equip picks from each hero's own inventory: a
// robe both heroes want, in Grom's bags, goes on Grom whether he ran or sat
// on the bench, and never on the mage.
#[test]
fn auto_equip_picks_from_each_heros_own_inventory() {
    let db = db();
    let prot = db
        .key(&SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    let fire = db.key(&SpecId::new("spec:mage.fire").unwrap()).unwrap();
    assert!(score(&db, def(&db, "cloth_robe_blue"), prot, 13) > 0);
    assert!(score(&db, def(&db, "cloth_robe_blue"), fire, 13) > 0);
    for runner in [true, false] {
        let (mut game, grom) = founded();
        auto_on(&mut game);
        let robe = give(&mut game, grom, "cloth_robe_blue");
        let on_run = if runner { grom } else { MAGE };
        run_and_settle(&mut game, on_run);
        assert_eq!(hero(&game, grom).equipment[&Slot::Chest].id, robe);
        assert!(!hero(&game, MAGE).equipment.contains_key(&Slot::Chest));
        assert!(bag_ids(&game, MAGE).is_empty());
    }
}

/// Sets every key of every `key` object under `v` to `to`.
fn set_all(v: &mut serde_json::Value, key: &str, fields: &[&str], to: i32) {
    match v {
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::Object(inner)) = map.get_mut(key) {
                for f in fields {
                    inner.insert((*f).into(), to.into());
                }
            }
            for (_, child) in map.iter_mut() {
                set_all(child, key, fields, to);
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                set_all(child, key, fields, to);
            }
        }
        _ => {}
    }
}

/// `content/base` + the gear layer with every spec's `stat_weights` set
/// to `weight` and every item's raw stats to `i32::MAX`.
fn extreme_db(weight: i32) -> Arc<ContentDb> {
    const WEIGHTS: &[&str] = &[
        "health",
        "resource_max",
        "attack_power",
        "spell_power",
        "armor",
        "haste_bp",
        "crit_bp",
    ];
    const RAW: &[&str] = &[
        "str",
        "agi",
        "sta",
        "intellect",
        "spirit",
        "armor",
        "dps_x100",
        "spell_power",
        "healing",
        "crit_bp",
        "haste_bp",
        "mp5",
        "hp5",
    ];
    crate::tests::edited_packs(&["../../content/base", "tests/packs/gear"], |_, v| {
        set_all(v, "stat_weights", WEIGHTS, weight);
        if v.get("kind").and_then(|k| k.as_str()) == Some("item") {
            set_all(v, "raw", RAW, i32::MAX);
        }
    })
}

// Done (1.7.4) Review of 1.7.2: item score never panics on content
// (docs/DEVELOPMENT.md §3.1). With every `stat_weights` entry at
// `i32::MAX` (then `i32::MIN`) and every raw item stat at `i32::MAX`,
// `score` saturates, and the paths that add and subtract scores (starter
// kits, `Equip`, the snapshot's upgrade markers, auto-equip with the
// hands comparison) run without overflowing. [PROG-040] [PROG-041]
#[test]
fn extreme_weights_and_stats_never_panic() {
    for weight in [i32::MAX, i32::MIN] {
        let db = extreme_db(weight);
        let fire = db.key(&SpecId::new("spec:mage.fire").unwrap()).unwrap();
        let robe = score(&db, def(&db, "cloth_robe"), fire, 13);
        // The weighted stats saturate; the item-level term still counts.
        if weight > 0 {
            assert_eq!(robe, i64::MAX);
        } else {
            assert!(robe < i64::MIN / 2, "{robe}");
        }
        for (spec, _) in db.table::<idle_content::id::kind::Spec>().iter() {
            for (_, item) in db.table::<idle_content::id::kind::Item>().iter() {
                score(&db, item, spec, 60);
            }
        }
        // Founding rolls Grom's starter kit (the hands comparison).
        let (mut game, grom) = founded_in(db.clone());
        let axe = give(&mut game, grom, "axe");
        give(&mut game, grom, "axe");
        give(&mut game, grom, "shield");
        give(&mut game, grom, "great_axe");
        give(&mut game, MAGE, "staff");
        give(&mut game, MAGE, "dagger");
        give(&mut game, MAGE, "cloth_robe_blue");
        bank(&mut game, "cloth_robe_blue");
        equip(&mut game, grom, axe).unwrap();
        let snap = game.snapshot();
        assert!(!snap.inventory.items.is_empty());
        let mut events = crate::EventBuffer::default();
        let state = &mut game.state;
        let guild = state.guild.as_mut().unwrap();
        super::auto_equip(
            &db,
            guild,
            &[grom, MAGE],
            &mut state.ids,
            &mut events,
            Tick(0),
        );
        game.snapshot();
        let g = game.state.guild.as_ref().unwrap();
        for h in g.heroes.values() {
            super::hero_score(&db, h);
        }
    }
}

// [PROG-054] [ARCH-040] issue #11: the slots a held loot item would fill
// or empty, per hero, follow spec 08 §3.4. The gear pack has no ring, so
// the trinket stands for the two-slot kinds (the same `fits` rule).
#[test]
fn replaced_slots_follow_the_slot_table() {
    use super::replaced_slots;
    let (mut game, grom) = founded();
    let db = game.content().clone();
    let slots = |game: &Game, h: HeroId, id: &str| replaced_slots(&db, hero(game, h), def(&db, id));
    assert_eq!(
        slots(&game, grom, "tonic"),
        vec![Slot::Trinket1, Slot::Trinket2]
    );
    // The warrior dual-wields; the mage does not.
    assert_eq!(
        slots(&game, grom, "axe"),
        vec![Slot::MainHand, Slot::OffHand]
    );
    assert_eq!(slots(&game, MAGE, "dagger"), vec![Slot::MainHand]);
    // A two-hander fills the main hand and empties the off hand.
    assert_eq!(
        slots(&game, grom, "great_axe"),
        vec![Slot::MainHand, Slot::OffHand]
    );
    assert_eq!(
        slots(&game, MAGE, "staff"),
        vec![Slot::MainHand, Slot::OffHand]
    );
    // Holding a two-hander closes the off hand to a one-hander.
    let great = give(&mut game, grom, "great_axe");
    equip(&mut game, grom, great).unwrap();
    assert_eq!(slots(&game, grom, "axe"), vec![Slot::MainHand]);
    assert_eq!(
        slots(&game, grom, "great_axe"),
        vec![Slot::MainHand, Slot::OffHand]
    );
}

// [PROG-021] issue #26: the public `slot_fits` is the rule `Equip` checks: for every equipment item in
// the pack, every slot and both a dual-wielding class and one that is not, it says yes exactly where
// `check_equip` does not refuse with `WrongSlot`.
#[test]
fn slot_fits_is_the_equip_rule() {
    let db = db();
    let mut checked = 0;
    for class in ["class:warrior", "class:mage"] {
        let class = db.by_id(&ClassId::new(class).unwrap()).unwrap();
        for (_, item) in db.table::<idle_content::id::kind::Item>().iter() {
            if !item.is_equipment() {
                continue;
            }
            for slot in SLOTS {
                let refused = crate::loot::gear::check_equip(item, class, 255, slot)
                    == Err(EquipRefusal::WrongSlot);
                assert_eq!(
                    crate::slot_fits(item.slot_kind, slot, class),
                    !refused,
                    "{} in {slot:?}",
                    item.id
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
    // A ring in either finger; a one-hander in the off hand only for a dual-wielder.
    let warrior = db.by_id(&ClassId::new("class:warrior").unwrap()).unwrap();
    let mage = db.by_id(&ClassId::new("class:mage").unwrap()).unwrap();
    use idle_content::progression::SlotKind;
    assert!(crate::slot_fits(SlotKind::Finger, Slot::Finger1, mage));
    assert!(crate::slot_fits(SlotKind::Finger, Slot::Finger2, mage));
    assert!(warrior.dual_wield && !mage.dual_wield);
    assert!(crate::slot_fits(SlotKind::OneHand, Slot::OffHand, warrior));
    assert!(!crate::slot_fits(SlotKind::OneHand, Slot::OffHand, mage));
}

// [PROG-075] Issue #71: a worn item's score counts its rank, so a new rank-0
// item must beat the ranked one to be an upgrade, and the hero's stats grow.
#[test]
fn upgrade_delta_counts_the_worn_items_rank() {
    let (mut game, _) = founded();
    let robe = give(&mut game, MAGE, "cloth_robe");
    equip(&mut game, MAGE, robe).unwrap();
    let db = db();
    let blue = def(&db, "cloth_robe_blue");
    let rank0 = super::upgrade_delta(&db, hero(&game, MAGE), blue)
        .expect("the blue robe beats a rank-0 robe");
    let health = |game: &Game| {
        let snap = game.snapshot();
        let h = snap.roster.iter().find(|h| h.id == MAGE).unwrap();
        h.stats.resource_max
    };
    let before = health(&game);
    let set_merged = |game: &mut Game, merged: u32| {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&MAGE).unwrap();
        h.equipment
            .values_mut()
            .find(|i| i.id == robe)
            .unwrap()
            .merged = merged;
    };
    // 20 + 40 + 80 = 140 copies is rank 3, 175 % of the robe's stats.
    set_merged(&mut game, 140);
    let rank3 = super::upgrade_delta(&db, hero(&game, MAGE), blue).unwrap_or(0);
    assert!(
        rank3 < rank0,
        "a +3 robe narrows the gap: {rank3} vs {rank0}"
    );
    // u32::MAX copies is rank 27, 775 %.
    set_merged(&mut game, u32::MAX);
    assert_eq!(
        super::upgrade_delta(&db, hero(&game, MAGE), blue),
        None,
        "a +27 robe outscores the blue one"
    );
    assert!(health(&game) > before, "the ranked robe adds more mana");
}

// [PROG-076] Equipping from a stack of copies takes one off it as a new
// instance (count 1, unranked, bound) and leaves the rest under the stack's
// id; `Unequip` brings it back as its own instance.
#[test]
fn equip_from_a_stack_takes_one() {
    let (mut game, _) = founded();
    let stack = give_n(&mut game, MAGE, "cloth_robe", 3);
    equip(&mut game, MAGE, stack).unwrap();
    let h = hero(&game, MAGE);
    let worn = &h.equipment[&Slot::Chest];
    assert_ne!(worn.id, stack);
    assert_eq!((worn.count, worn.merged, worn.bound_to), (1, 0, Some(MAGE)));
    assert_eq!(bag_ids(&game, MAGE), vec![stack]);
    assert_eq!(hero(&game, MAGE).inventory[0].count, 2);
    let worn = worn.id;
    let events = kinds(&game.drain_events());
    assert!(events.contains(&EventKind::ItemEquipped {
        hero: MAGE,
        slot: Slot::Chest,
        item: worn,
        def: "item:test.cloth_robe".to_owned(),
    }));
    game.apply(Command::Unequip {
        hero: MAGE,
        slot: Slot::Chest,
    })
    .unwrap();
    assert_eq!(bag_ids(&game, MAGE), vec![stack, worn]);
    assert!(
        hero(&game, MAGE)
            .inventory
            .iter()
            .all(|i| i.id == stack || i.count == 1)
    );
}

// [PROG-058] [PROG-076] Selling a stack of equipment copies pays
// `sell_price_copper × count`.
#[test]
fn selling_a_stack_of_copies_pays_for_each() {
    let (mut game, grom) = founded();
    let shields = give_n(&mut game, grom, "shield", 3);
    let price = game
        .content
        .by_id(&item_id("shield"))
        .unwrap()
        .sell_price_copper;
    assert!(price > 0);
    let gold = game.state.guild.as_ref().unwrap().gold_copper;
    game.apply(Command::SellItem { item: shields }).unwrap();
    assert_eq!(
        game.state.guild.as_ref().unwrap().gold_copper,
        gold + u64::from(price) * 3
    );
    assert!(bag_ids(&game, grom).is_empty());
}

/// MAGE wears a fresh `cloth_robe` (taken from a stack of 1) with
/// `merged` set to `merged`; returns the worn id.
fn wear_robe(game: &mut Game, merged: u32) -> ItemInstanceId {
    let robe = give(game, MAGE, "cloth_robe");
    equip(game, MAGE, robe).unwrap();
    let g = game.state.guild.as_mut().unwrap();
    let worn = g
        .heroes
        .get_mut(&MAGE)
        .unwrap()
        .equipment
        .get_mut(&Slot::Chest)
        .unwrap();
    worn.merged = merged;
    let id = worn.id;
    game.drain_events();
    id
}

fn merge(game: &mut Game) -> Result<(), CommandError> {
    game.apply(Command::MergeItem {
        hero: MAGE,
        slot: Slot::Chest,
    })
}

fn worn_merged(game: &Game) -> u32 {
    hero(game, MAGE).equipment[&Slot::Chest].merged
}

// [PROG-078] `MergeItem` pours every bag copy of the worn item into it, in
// inventory order, leaves other items alone, and emits one `ItemRanked`.
#[test]
fn merge_pours_bag_copies_into_the_worn_item() {
    let (mut game, _) = founded();
    let worn = wear_robe(&mut game, 0);
    let a = give_n(&mut game, MAGE, "cloth_robe", 15);
    let other = give(&mut game, MAGE, "shield");
    let b = give_n(&mut game, MAGE, "cloth_robe", 7);
    merge(&mut game).unwrap();
    assert_eq!(worn_merged(&game), 22);
    assert_eq!(bag_ids(&game, MAGE), vec![other]);
    assert_eq!(
        kinds(&game.drain_events()),
        vec![EventKind::ItemRanked {
            hero: MAGE,
            item: worn,
            merged: 22,
            rank_before: 0,
            rank: 1,
            consumed: vec![a, b],
        }]
    );
}

// [PROG-078] [PROG-074] One merge can cross several ranks (20 + 40 + 80).
#[test]
fn merge_can_cross_several_ranks() {
    let (mut game, _) = founded();
    wear_robe(&mut game, 5);
    give_n(&mut game, MAGE, "cloth_robe", 140);
    merge(&mut game).unwrap();
    let events = kinds(&game.drain_events());
    assert!(matches!(
        events.as_slice(),
        [EventKind::ItemRanked {
            merged: 145,
            rank_before: 0,
            rank: 3,
            ..
        }]
    ));
}

// [PROG-078] Too few copies for a rank still count: progress is kept.
#[test]
fn merge_with_too_few_copies_keeps_progress() {
    let (mut game, _) = founded();
    wear_robe(&mut game, 0);
    give_n(&mut game, MAGE, "cloth_robe", 12);
    merge(&mut game).unwrap();
    assert_eq!(worn_merged(&game), 12);
    give_n(&mut game, MAGE, "cloth_robe", 3);
    merge(&mut game).unwrap();
    assert_eq!(worn_merged(&game), 15);
    let events = kinds(&game.drain_events());
    assert!(events.iter().all(|e| matches!(
        e,
        EventKind::ItemRanked {
            rank: 0,
            rank_before: 0,
            ..
        }
    )));
}

// [PROG-078] [SIM-003] No copy in the bags, an empty slot, a quarantined
// copy only, or a hero off the roster: refused, nothing changes.
#[test]
fn merge_with_no_copies_is_refused() {
    let (mut game, _) = founded();
    assert_eq!(
        merge(&mut game),
        Err(CommandError::SlotEmpty {
            hero: MAGE,
            slot: Slot::Chest
        })
    );
    wear_robe(&mut game, 3);
    give(&mut game, MAGE, "shield");
    let q = give(&mut game, MAGE, "cloth_robe");
    game.state
        .guild
        .as_mut()
        .unwrap()
        .heroes
        .get_mut(&MAGE)
        .unwrap()
        .inventory
        .iter_mut()
        .find(|i| i.id == q)
        .unwrap()
        .quarantined = true;
    let before = game.state_hash();
    assert_eq!(
        merge(&mut game),
        Err(CommandError::NothingToMerge {
            hero: MAGE,
            slot: Slot::Chest
        })
    );
    assert_eq!(game.state_hash(), before);
    assert_eq!(
        game.apply(Command::MergeItem {
            hero: HeroId(999),
            slot: Slot::Chest
        }),
        Err(CommandError::NotInRoster(HeroId(999)))
    );
    assert!(game.drain_events().is_empty());
}

// [PROG-078] An old save's separate copies (and a copy that was itself
// ranked) are taken too: each adds `count + merged`.
#[test]
fn merge_takes_old_separate_copies() {
    let (mut game, _) = founded();
    wear_robe(&mut game, 0);
    let a = give(&mut game, MAGE, "cloth_robe");
    let b = give(&mut game, MAGE, "cloth_robe");
    let c = give(&mut game, MAGE, "cloth_robe");
    game.state
        .guild
        .as_mut()
        .unwrap()
        .heroes
        .get_mut(&MAGE)
        .unwrap()
        .inventory
        .iter_mut()
        .find(|i| i.id == c)
        .unwrap()
        .merged = 30;
    merge(&mut game).unwrap();
    assert_eq!(worn_merged(&game), 33);
    assert!(bag_ids(&game, MAGE).is_empty());
    let events = kinds(&game.drain_events());
    assert!(matches!(
        events.as_slice(),
        [EventKind::ItemRanked { consumed, rank: 1, .. }] if consumed == &vec![a, b, c]
    ));
}

// [PROG-078] The rank stays on the item through `Unequip`, re-`Equip` and a
// save round trip.
#[test]
fn rank_survives_unequip_and_a_save_round_trip() {
    let (mut game, _) = founded();
    let worn = wear_robe(&mut game, 0);
    give_n(&mut game, MAGE, "cloth_robe", 25);
    merge(&mut game).unwrap();
    game.apply(Command::Unequip {
        hero: MAGE,
        slot: Slot::Chest,
    })
    .unwrap();
    let held = |g: &Game| {
        hero(g, MAGE)
            .inventory
            .iter()
            .find(|i| i.id == worn)
            .map(|i| i.merged)
    };
    assert_eq!(held(&game), Some(25));
    let bytes = crate::save::encode(&game, 1, 2, crate::save::Style::Compact);
    let loaded = crate::save::decode(game.content.clone(), &bytes).expect("loads");
    assert_eq!(held(&loaded.game), Some(25));
    let mut game = loaded.game;
    equip(&mut game, MAGE, worn).unwrap();
    assert_eq!(worn_merged(&game), 25);
}
