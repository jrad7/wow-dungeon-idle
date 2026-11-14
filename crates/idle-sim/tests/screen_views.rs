//! The numbers the screens read: an item's stats and lines, a hero's `StatBlock`, the
//! guild's history, and the settings commands (spec 03 §5, §7.1, spec 08 §3.4,
//! spec 10 §3.7, §3.8, spec 11 §4.1). Tags: PRES-050, PRES-063, COMBAT-001, COMBAT-011,
//! GUILD-030, SIM-003, SIM-031, SIM-054, SIM-061.

use std::sync::Arc;

use idle_content::ContentDb;
use idle_content::common::Faction;
use idle_content::id::{ClassId, DungeonId, RaceId, SpecId};
use idle_content::progression::ArmorType;
use idle_sim::commands::CommandKind;
use idle_sim::events::SettingChange;
use idle_sim::harness::{HarnessParty, start_run};
use idle_sim::snapshot::ItemView;
use idle_sim::state::Appearance;
use idle_sim::{Command, CommandError, EventKind, Game, Phase};

fn content() -> Arc<ContentDb> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
    Arc::new(idle_content::load_dir(std::path::Path::new(dir)).expect("content/base"))
}

fn appearance() -> Appearance {
    Appearance {
        gender: 0,
        skin: 0,
        face: 0,
        hair_style: 0,
        hair_color: 0,
        facial_feature: 0,
    }
}

/// A founded guild: one created undead of `class` and `spec`, with auto-pick on.
fn guild(content: &Arc<ContentDb>, class: &str, spec: &str) -> Game {
    let mut game = Game::new(content.clone(), 3);
    game.apply(Command::CreateHero {
        name: "Sheet".into(),
        race: RaceId::new("race:undead").unwrap(),
        class: ClassId::new(class).unwrap(),
        spec: SpecId::new(spec).unwrap(),
        appearance: appearance(),
    })
    .unwrap();
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    to_hub(&mut game);
    game
}

/// Lets the policy answer what the hub asks: a starter trait, a queued recruit.
fn to_hub(game: &mut Game) {
    for _ in 0..1000 {
        if game.phase() == Phase::Hub {
            return;
        }
        game.tick();
    }
    panic!("stuck in {:?}", game.phase());
}

/// Plays until the guild has finished `runs` runs of `dungeon`.
fn finish_runs(game: &mut Game, dungeon: &str, runs: u32) {
    let hero = game.snapshot().roster[0].id;
    for _ in 0..runs {
        game.apply(Command::StartRun {
            dungeon: DungeonId::new(dungeon).unwrap(),
            guild_members: vec![hero],
            modifiers: Vec::new(),
        })
        .unwrap();
        for _ in 0..2_000_000 {
            if game.phase() == Phase::Finished {
                break;
            }
            game.tick();
        }
        assert_eq!(game.phase(), Phase::Finished, "the run ends");
        game.apply(Command::AcknowledgeSummary).unwrap();
        to_hub(game);
    }
}

fn worn_weapon(view: &idle_sim::snapshot::HeroView) -> &ItemView {
    view.equipment
        .iter()
        .map(|e| &e.item)
        .find(|i| i.weapon_type.is_some())
        .expect("the hero holds a weapon")
}

// [PRES-063] A worn weapon's tooltip: its icon, raw stats, speed and DPS, and one
// contribution, its wearer's.
#[test]
fn a_worn_weapon_shows_its_raw_stats_and_conversion() {
    let content = content();
    let game = guild(&content, "class:mage", "spec:mage.fire");
    let snap = game.snapshot();
    let hero = &snap.roster[0];
    let staff = worn_weapon(hero);
    assert!(staff.icon.as_deref().is_some_and(|i| !i.is_empty()));
    let raw = staff.raw.as_ref().expect("known to content");
    assert!(raw.dps_x100 > 0 && raw.speed_ms > 0, "{raw:?}");
    let [c] = staff.contributions.as_slice() else {
        panic!("one wearer: {:?}", staff.contributions);
    };
    assert_eq!(c.hero, hero.id);
}

// [PRES-063] [COMBAT-011] What a tooltip says an item gives is spec 04 §3.3's table
// applied to its raw stats, read here against the content's own rates.
#[test]
fn a_contribution_is_the_tables_conversion() {
    let content = content();
    let mut game = guild(&content, "class:warrior", "spec:warrior.protection");
    finish_runs(&mut game, "dungeon:ragefire_chasm", 1);
    let snap = game.snapshot();
    let hero = &snap.roster[0];
    let tuning = &content.tuning().stat_conversion;
    let group = tuning
        .groups
        .values()
        .find(|g| g.classes.iter().any(|c| c.as_str() == "class:warrior"))
        .expect("warriors have a group");
    let mut checked = 0;
    for item in hero.equipment.iter().map(|e| &e.item) {
        let raw = item.raw.as_ref().expect("known");
        let [c] = item.contributions.as_slice() else {
            panic!("{}: {:?}", item.item, item.contributions);
        };
        // Each term truncates on its own (spec 04 §3.3).
        assert_eq!(
            i64::from(c.adds.health),
            i64::from(raw.sta) * i64::from(group.sta_to_health) / 100,
            "{}",
            item.item
        );
        assert_eq!(
            i64::from(c.adds.armor),
            i64::from(raw.agi) * i64::from(group.agi_to_armor) / 100
                + i64::from(raw.armor) * i64::from(tuning.item_armor_to_armor) / 100,
            "{}",
            item.item
        );
        checked += 1;
    }
    assert!(checked > 0);
}

// [PRES-063] The bank says what an item gives each hero who could wear it, and no one
// else: plate means nothing to a mage.
#[test]
fn a_bank_item_lists_only_heroes_who_could_equip_it() {
    let content = content();
    let mut game = guild(&content, "class:mage", "spec:mage.fire");
    finish_runs(&mut game, "dungeon:ragefire_chasm", 3);
    let snap = game.snapshot();
    let mage = snap.roster[0].id;
    assert!(!snap.inventory.items.is_empty(), "three runs left no loot");
    let (mut refused, mut listed) = (0, 0);
    for item in &snap.inventory.items {
        let heavy = matches!(
            item.armor_type,
            Some(ArmorType::Leather | ArmorType::Mail | ArmorType::Plate | ArmorType::Shield)
        );
        let lists_mage = item.contributions.iter().any(|c| c.hero == mage);
        if heavy {
            assert!(!lists_mage, "{} is not for a mage", item.item);
            refused += 1;
        }
        listed += usize::from(lists_mage);
        // An upgrade is something the hero could wear.
        for up in &item.upgrades {
            assert!(
                item.contributions.iter().any(|c| c.hero == up.hero),
                "{}: upgrade for a hero with no contribution",
                item.item
            );
        }
    }
    assert!(
        refused > 0 && listed > 0,
        "refused {refused}, listed {listed}"
    );
}

// [PRES-050] [COMBAT-001] The sheet's `StatBlock` is what the next fight starts with:
// a hero's unit at `CombatStarted`, first fight, no run auras yet.
#[test]
fn a_hero_views_stats_are_those_the_fight_starts_with() {
    let content = content();
    let mut game = guild(&content, "class:warrior", "spec:warrior.protection");
    let sheet = game.snapshot().roster[0].stats;
    assert!(sheet.health > 1 && sheet.attack_power > 0, "{sheet:?}");
    let hero = game.snapshot().roster[0].id;
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![hero],
        modifiers: Vec::new(),
    })
    .unwrap();
    for _ in 0..100_000 {
        game.tick();
        for event in game.drain_events() {
            if let EventKind::CombatStarted { units, .. } = event.kind {
                let unit = units.iter().find(|u| u.name == "Sheet").expect("in it");
                assert_eq!(unit.hp_max, sheet.health);
                assert_eq!(unit.resource_max, sheet.resource_max);
                return;
            }
        }
    }
    panic!("no fight");
}

// [GUILD-030] [PRES-050] History reads a finished run with content's names, totals sum
// the runs, and a dungeon's id is not what the screen shows.
#[test]
fn history_lists_finished_runs_with_names() {
    let content = content();
    let mut game = guild(&content, "class:warrior", "spec:warrior.protection");
    assert!(game.snapshot().guild.unwrap().history.is_empty());
    finish_runs(&mut game, "dungeon:ragefire_chasm", 2);
    let snap = game.snapshot();
    let g = snap.guild.expect("a guild");
    assert_eq!(g.history.len(), 2);
    assert_eq!(g.totals.runs, 2);
    for r in &g.history {
        assert_eq!(r.dungeon_name, "Ragefire Chasm");
        assert_eq!(r.record.dungeon.as_str(), "dungeon:ragefire_chasm");
        assert_eq!(r.boon_names.len(), r.record.boons.len());
        assert!(
            r.boon_names.iter().all(|b| !b.starts_with("boon:")),
            "{r:?}"
        );
    }
    let kills: u64 = g.history.iter().map(|r| u64::from(r.record.kills)).sum();
    assert_eq!(g.totals.kills, kills);
}

// [SIM-054] However much a snapshot now composes, it changes nothing: not in the hub, a
// walk, or a fight, nor the RNG's next draw.
#[test]
fn a_snapshot_mutates_nothing() {
    let content = content();
    let run = || {
        let mut game = Game::new(content.clone(), 7);
        game.apply(Command::SetAutoPick { enabled: true }).unwrap();
        let party = HarnessParty {
            faction: Faction::Horde,
            level: 16,
            specs: Vec::new(),
            gear: "starter".into(),
        };
        start_run(
            &mut game,
            &DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            &party,
            None,
        )
        .unwrap();
        game
    };
    let (mut game, mut twin) = (run(), run());
    let mut in_fight = 0;
    for _ in 0..4000 {
        let before = game.state_hash();
        let snap = game.snapshot();
        assert_eq!(game.state_hash(), before);
        in_fight += usize::from(snap.combat.is_some());
        game.tick();
        twin.tick();
    }
    assert!(in_fight > 0, "the test saw a fight");
    assert_eq!(game.state_hash(), twin.state_hash());
    assert_eq!(game.drain_events(), twin.drain_events());
}

// [SIM-031] Each new setting is accepted in every phase, sets its field, and says so.
#[test]
fn the_setting_commands_set_and_announce() {
    let content = content();
    let mut game = guild(&content, "class:warrior", "spec:warrior.protection");
    let hours = content.tuning().save.offline_cap_hours_default;
    let s = game.snapshot().settings;
    // Auto-equip is off in a new game since issue #33 ([PROG-041]).
    assert!(!s.skip_combat && !s.auto_equip);
    assert_eq!(s.offline_cap_hours, hours);
    game.drain_events();

    game.apply(Command::SetSkipCombat { enabled: true })
        .unwrap();
    game.apply(Command::SetOfflineCap { hours: 168 }).unwrap();
    game.apply(Command::SetAutoEquip { enabled: true }).unwrap();
    let s = game.snapshot().settings;
    assert!(s.skip_combat && s.auto_equip);
    assert_eq!(s.offline_cap_hours, 168);
    let changes: Vec<_> = game
        .drain_events()
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::SettingChanged { setting } => Some(setting),
            _ => None,
        })
        .collect();
    assert_eq!(
        changes,
        [
            SettingChange::SkipCombat { enabled: true },
            SettingChange::OfflineCapHours { hours: 168 },
            SettingChange::AutoEquip { enabled: true },
        ]
    );
    for kind in [
        CommandKind::SetSkipCombat,
        CommandKind::SetOfflineCap,
        CommandKind::SetAutoEquip,
    ] {
        assert_eq!(idle_sim::commands::valid_phases(kind), Phase::ALL);
    }
}

// [SIM-003] [SIM-061] A cap outside spec 11 §4.1's range is refused, changes nothing and
// says nothing; both ends are in.
#[test]
fn an_offline_cap_out_of_range_is_refused() {
    let content = content();
    let mut game = guild(&content, "class:warrior", "spec:warrior.protection");
    game.drain_events();
    let before = game.state_hash();
    for hours in [0, 169, u16::MAX] {
        assert_eq!(
            game.apply(Command::SetOfflineCap { hours }),
            Err(CommandError::OfflineCapOutOfRange {
                hours,
                min: 1,
                max: 168
            })
        );
    }
    assert_eq!(game.state_hash(), before);
    assert!(game.drain_events().is_empty());
    for hours in [1, 168] {
        game.apply(Command::SetOfflineCap { hours }).unwrap();
    }
}

// [SIM-061] The cap the command set is the one offline catch-up clamps to.
#[test]
fn the_set_cap_is_the_one_offline_reads() {
    let content = content();
    let mut game = guild(&content, "class:warrior", "spec:warrior.protection");
    game.apply(Command::SetOfflineCap { hours: 2 }).unwrap();
    assert_eq!(
        idle_sim::offline::catch_up_ticks(&game, 0, 100 * 3600),
        2 * 3600 * 10
    );
}

// [PROG-041] `SetAutoEquip` off is read at run end: gear stays as it was.
// With it on, the piece the hero took off into its own bags goes back on.
#[test]
fn auto_equip_off_leaves_gear_alone() {
    let content = content();
    let mut on = guild(&content, "class:warrior", "spec:warrior.protection");
    let mut off = guild(&content, "class:warrior", "spec:warrior.protection");
    on.apply(Command::SetAutoEquip { enabled: true }).unwrap();
    off.apply(Command::SetAutoEquip { enabled: false }).unwrap();
    for game in [&mut on, &mut off] {
        let hero = game.snapshot().roster[0].id;
        let slot = game.snapshot().roster[0].equipment[0].slot;
        game.apply(Command::Unequip { hero, slot }).unwrap();
    }
    on.drain_events();
    off.drain_events();
    let start: Vec<_> = off.snapshot().roster[0]
        .equipment
        .iter()
        .map(|e| (e.slot, e.item.id))
        .collect();
    finish_runs(&mut on, "dungeon:ragefire_chasm", 4);
    finish_runs(&mut off, "dungeon:ragefire_chasm", 4);
    let saw_equip = |game: &mut Game| {
        game.drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::ItemEquipped { .. }))
    };
    assert!(saw_equip(&mut on), "with it on, the same runs do equip");
    assert!(!saw_equip(&mut off));
    let now: Vec<_> = off.snapshot().roster[0]
        .equipment
        .iter()
        .map(|e| (e.slot, e.item.id))
        .collect();
    assert_eq!(now, start);
}

// [PRES-050] [PROG-053] Paused on a boss `LootRoll`, the snapshot lists every held item in drop order
// (the pending choice's first) with who may roll: slot order, guild flags, an upgrade marker only for
// a guild hero, and `guild_can_roll` matching the Roll option.
#[test]
fn a_loot_roll_pause_lists_the_held_items_and_their_rollers() {
    use idle_content::common::ChoiceKind;
    use idle_sim::state::ChoiceContext;
    let content = content();
    let mut game = guild(&content, "class:warrior", "spec:warrior.protection");
    game.apply(Command::SetAutoPick { enabled: false }).unwrap();
    let hero = game.snapshot().roster[0].id;
    let mut found = false;
    let mut runs = 0;
    for _ in 0..2_000_000 {
        if game.phase() == Phase::Hub {
            // Runs until one reaches a boss with a drop someone can wear.
            runs += 1;
            assert!(runs <= 10, "no boss loot roll in 10 runs");
            game.apply(Command::StartRun {
                dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
                guild_members: vec![hero],
                modifiers: Vec::new(),
            })
            .unwrap();
            continue;
        }
        match game.pending_choice().cloned() {
            Some(c) if c.kind == ChoiceKind::LootRoll => {
                found = true;
                break;
            }
            Some(c) => {
                let option = c.options.iter().position(|o| o.enabled).unwrap();
                game.apply(Command::ResolveChoice {
                    choice: c.id,
                    option: u8::try_from(option).unwrap(),
                    payload: None,
                })
                .unwrap();
            }
            None if game.phase() == Phase::Finished => {
                game.apply(Command::AcknowledgeSummary).unwrap();
            }
            None => game.tick(),
        }
    }
    assert!(found, "the run reached a boss loot roll");
    let snap = game.snapshot();
    let choice = snap.pending_choice.clone().unwrap();
    let run = snap.run.as_ref().unwrap();
    assert!(!run.loot_rolls.is_empty());
    let Some(ChoiceContext::LootRoll {
        item_instance,
        item,
    }) = &choice.context
    else {
        panic!("a LootRoll has its context");
    };
    let first = &run.loot_rolls[0];
    assert_eq!(
        (first.item.id, first.item.item.as_str()),
        (*item_instance, item.as_str())
    );
    assert!(first.item.name.is_some() && first.item.icon.is_some());
    assert_eq!(first.guild_can_roll, choice.options[0].enabled);
    for held in &run.loot_rolls {
        assert!(
            !held.rollers.is_empty(),
            "only items someone may roll on are held"
        );
        let slots: Vec<u8> = held.rollers.iter().map(|r| r.slot).collect();
        let mut sorted = slots.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(slots, sorted, "slot order");
        for r in &held.rollers {
            let member = &run.party[usize::from(r.slot)];
            assert_eq!(r.is_guild, member.hero.is_some());
            assert_eq!(r.hero, member.hero);
            assert_eq!(r.name, member.name);
            assert!(r.is_guild || r.upgrade.is_none());
            assert!(r.upgrade.is_none_or(|u| u > 0));
            // [PRES-113] issue #11: a guild roller names the slots the item would fill or
            // empty and what it wears there; a random names none. Gear does not change during
            // a run, so the roster's view shows what the run's copy wears.
            assert_eq!(r.is_guild, !r.worn.is_empty(), "{}", r.name);
            if let Some(id) = r.hero {
                let roster = snap.roster.iter().find(|h| h.id == id).unwrap();
                for w in &r.worn {
                    let wears = roster.equipment.iter().find(|e| e.slot == w.slot);
                    assert_eq!(
                        w.item.as_ref().map(|i| i.id),
                        wears.map(|e| e.item.id),
                        "{:?}",
                        w.slot
                    );
                }
            }
        }
        assert_eq!(held.guild_can_roll, held.rollers.iter().any(|r| r.is_guild));
    }
}
