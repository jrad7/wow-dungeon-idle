//! The shipped pack, `content/base` (spec 09 §3): it must pass
//! `validate --strict` (zero errors, zero warnings) and hold the Phase 1
//! minimal set (task 1.1.3) plus the nine v1 class kits (task 1.10.1).

use std::path::Path;

use std::collections::{BTreeMap, BTreeSet};

use idle_content::abilities::{Side, Targeting, Who};
use idle_content::combat::{AbilityRef, EnemyWho};
use idle_content::common::Role;
use idle_content::id::{AbilityId, DungeonId, GambitListId, TraitId, kind};
use idle_content::progression::{ArmorType, Quality, Slot, SlotKind};
use idle_content::{Condition, ContentDb, Effect, Modifier, load_dir};

fn base() -> ContentDb {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    match load_dir(dir) {
        Ok(db) => db,
        Err(errors) => {
            let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
            panic!("content/base failed:\n{}", lines.join("\n"));
        }
    }
}

// [CONTENT-020] [CONTENT-023] CI validates content/base with --strict.
#[test]
fn base_pack_is_strict_clean() {
    let db = base();
    let warnings: Vec<String> = db.warnings().iter().map(ToString::to_string).collect();
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(db.packs().len(), 1);
    assert_eq!(db.packs()[0].id, "base");
}

// [ABIL-062] [ABIL-066] [PROG-072] Issue #68: every shipped spec names a
// role-safety `core` inside its pool, `tuning:abilities` loads with spec 05
// §5.3's numbers, and the pack has its one ability book, which is not equipment.
#[test]
fn base_pack_has_cores_ability_tuning_and_a_book() {
    let db = base();
    for (_, spec) in db.table::<kind::Spec>().iter() {
        assert!(!spec.core.is_empty(), "{} has no core", spec.id);
        assert!(
            spec.core.iter().all(|a| spec.kit.contains(a)),
            "{} core outside its kit",
            spec.id
        );
    }
    let a = &db.tuning().abilities;
    assert_eq!(
        (a.start_count, a.learn_levels.as_slice(), a.ability_max),
        (2, [20, 30, 40].as_slice(), 5)
    );
    assert_eq!(
        [
            a.quality_weights_bp.common,
            a.quality_weights_bp.uncommon,
            a.quality_weights_bp.rare,
            a.quality_weights_bp.epic
        ],
        [6000, 3000, 850, 150]
    );
    assert_eq!(
        [
            a.quality_power_bp.common,
            a.quality_power_bp.uncommon,
            a.quality_power_bp.rare,
            a.quality_power_bp.epic
        ],
        [10000, 11000, 12500, 14500]
    );
    assert_eq!(db.tuning().loot.book_drop_bp, 25);
    let books: Vec<_> = db
        .table::<kind::Item>()
        .iter()
        .filter(|(_, i)| i.ability_book.is_some())
        .map(|(_, i)| i)
        .collect();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id.as_str(), "item:tome_of_mastery");
    assert_eq!(books[0].ability_book, Some(1));
    assert!(!books[0].is_equipment());
}

// [ABIL-040] [ABIL-041] Spec 05 §6: the nine v1 classes and their sixteen
// specs (task 1.10.1).
#[test]
fn base_pack_has_every_v1_class_and_spec() {
    let db = base();
    let classes: Vec<&str> = db.table::<kind::Class>().ids().collect();
    assert_eq!(
        classes,
        [
            "class:druid",
            "class:hunter",
            "class:mage",
            "class:paladin",
            "class:priest",
            "class:rogue",
            "class:shaman",
            "class:warlock",
            "class:warrior"
        ]
    );
    let specs: Vec<(&str, Role)> = db
        .table::<kind::Spec>()
        .iter()
        .map(|(_, s)| (s.id.as_str(), s.role))
        .collect();
    assert_eq!(
        specs,
        [
            ("spec:druid.balance", Role::Dps),
            ("spec:druid.feral", Role::Tank),
            ("spec:druid.restoration", Role::Healer),
            ("spec:hunter.marksmanship", Role::Dps),
            ("spec:mage.fire", Role::Dps),
            ("spec:paladin.holy", Role::Healer),
            ("spec:paladin.protection", Role::Tank),
            ("spec:paladin.retribution", Role::Dps),
            ("spec:priest.holy", Role::Healer),
            ("spec:priest.shadow", Role::Dps),
            ("spec:rogue.combat", Role::Dps),
            ("spec:shaman.enhancement", Role::Dps),
            ("spec:shaman.restoration", Role::Healer),
            ("spec:warlock.affliction", Role::Dps),
            ("spec:warrior.fury", Role::Dps),
            ("spec:warrior.protection", Role::Tank)
        ]
    );
}

// Spec 05 §11: every ability in a spec's kit appears in its default gambit
// list, so the AI can use the whole kit.
#[test]
fn every_kit_ability_is_in_its_gambit_list() {
    let db = base();
    let mut unused = Vec::new();
    for (_, spec) in db.table::<kind::Spec>().iter() {
        let list = db.by_id(&spec.gambits).unwrap();
        for ability in &spec.kit {
            let used = list
                .gambits
                .iter()
                .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a == ability));
            if !used {
                unused.push(format!("{} {}", spec.id, ability));
            }
        }
    }
    assert_eq!(unused, Vec::<String>::new());
}

// [ABIL-040] [ABIL-062] Issue #68 (task I68.5): every class's spec pools
// hold at least 10 distinct abilities and every spec pool at least 8, each
// unlocking at level 1 (the field no longer gates a pool ability).
#[test]
fn base_pools_meet_the_learned_ability_sizes() {
    let db = base();
    let mut by_class: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        Default::default();
    let mut bad = Vec::new();
    for (_, class) in db.table::<kind::Class>().iter() {
        for spec in &class.specs {
            if spec.kit.len() < 8 {
                bad.push(format!("{} pool {}", spec.id, spec.kit.len()));
            }
            for a in &spec.kit {
                if db.by_id(a).unwrap().unlock_level != 1 {
                    bad.push(format!("{} {a} unlock_level", spec.id));
                }
            }
            by_class
                .entry(class.id.as_str())
                .or_default()
                .extend(spec.kit.iter().map(|a| a.as_str()));
        }
    }
    for (class, pool) in &by_class {
        if pool.len() < 10 {
            bad.push(format!("{class} pool {}", pool.len()));
        }
    }
    assert_eq!(by_class.len(), 9);
    assert_eq!(bad, Vec::<String>::new());
}

// [PROG-011] Spec 08 §3.3: every spec offers 2–3 talents at each
// `talent_tiers` tier, and its `default_talents` name one of them per tier,
// in tier order.
#[test]
fn every_spec_has_talents_and_defaults_per_tier() {
    let db = base();
    let tiers = &db.tuning().progression.talent_tiers;
    let mut bad = Vec::new();
    for (_, spec) in db.table::<kind::Spec>().iter() {
        let mut defaults = Vec::new();
        for &tier in tiers {
            let offered: Vec<&str> = db
                .table::<kind::Talent>()
                .iter()
                .filter(|(_, t)| t.spec == spec.id && t.tier == tier)
                .map(|(_, t)| t.id.as_str())
                .collect();
            if !(2..=3).contains(&offered.len()) {
                bad.push(format!("{} tier {tier}: {offered:?}", spec.id));
            }
            if let Some(d) = spec
                .default_talents
                .iter()
                .find(|d| offered.contains(&d.as_str()))
            {
                defaults.push(d.as_str());
            }
        }
        let listed: Vec<&str> = spec.default_talents.iter().map(|d| d.as_str()).collect();
        if defaults != listed || listed.len() != tiers.len() {
            bad.push(format!("{} default_talents {listed:?}", spec.id));
        }
    }
    assert_eq!(bad, Vec::<String>::new());
}

// [ABIL-020] Review of 1.10.1: a combat buff that speeds or crits "the
// next cast" (a `CastTimeMod` or `CritAdd` with a duration) outlasts one
// ATB refill at base speed. Auras expire before the bar fills, so a buff
// lasting exactly one refill is gone before the cast it is meant for.
#[test]
fn next_cast_buffs_outlast_one_atb_refill() {
    let db = base();
    let fill = db.tuning().combat.atb_base_fill;
    let refill = 10_000u32.div_ceil(fill);
    let mut short = Vec::new();
    for (_, a) in db.table::<kind::Aura>().iter() {
        let next_cast = a.modifiers.iter().any(|m| {
            matches!(
                m,
                Modifier::CastTimeMod { bp, .. } | Modifier::CritAdd { bp, .. } if *bp != 0
            )
        });
        if let (true, Some(d)) = (next_cast, a.duration_ticks)
            && d <= refill
        {
            short.push(format!("{} {d} <= {refill}", a.id));
        }
    }
    assert_eq!(short, Vec::<String>::new());
}

// [GUILD-011] Spec 07 §3.4: each faction can generate every role, Paladins
// only for the Alliance and Shamans only for the Horde.
#[test]
fn faction_class_split() {
    let db = base();
    let mut by_faction: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (_, race) in db.table::<kind::Race>().iter() {
        let set = by_faction.entry(format!("{:?}", race.faction)).or_default();
        set.extend(race.allowed_classes.iter().map(|c| c.as_str()));
    }
    let alliance = &by_faction["Alliance"];
    let horde = &by_faction["Horde"];
    assert!(alliance.contains("class:paladin") && !horde.contains("class:paladin"));
    assert!(horde.contains("class:shaman") && !alliance.contains("class:shaman"));
    assert_eq!(alliance.len(), 8);
    assert_eq!(horde.len(), 8);
}

// [SIM-041] every ChoiceKind ships a default policy; spec 13: RFC is the root
// dungeon; spec 07 §5.1: both faction rosters can be generated. [DGN-006]
// Every `dungeons/<d>/` folder holds `dungeon:<d>` and every dungeon has a
// folder, so a new dungeon needs no edit here.
#[test]
fn base_pack_covers_policies_dungeon_and_races() {
    let db = base();
    assert_eq!(db.table::<kind::Policy>().len(), 8);
    let dungeons: BTreeSet<String> = db
        .table::<kind::Dungeon>()
        .ids()
        .map(str::to_owned)
        .collect();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base/dungeons");
    let folders: BTreeSet<String> = std::fs::read_dir(&dir)
        .expect("content/base/dungeons")
        .map(|e| e.expect("dir entry"))
        .filter(|e| e.path().is_dir())
        .map(|e| format!("dungeon:{}", e.file_name().to_string_lossy()))
        .collect();
    assert_eq!(dungeons, folders, "dungeon ids vs dungeons/<slug>/ folders");
    assert!(dungeons.contains("dungeon:ragefire_chasm"));
    let rfc = db
        .by_id(&DungeonId::new("dungeon:ragefire_chasm").unwrap())
        .unwrap();
    assert!(
        rfc.unlock_requires.is_empty(),
        "RFC must be the root dungeon"
    );
    assert_eq!(db.table::<kind::Race>().len(), 8);
    // Issue #31 (D1) raised the cap from 25 to 30, issue #40 (D1) to 35, issue #43 (D1) to 40,
    // issue #45 (D1) to 45, issue #47 (D1) to 50, issue #49 (D1) to 55, issue #53 (D5) to 60.
    assert_eq!(db.tuning().progression.level_cap, 60);
}

// [ABIL-024] [V1-004] An aura that triggers an enemy-side ability aims it at
// the enemies (review of 1.1.3: Taragaman's enrage Fire Nova defaulted to
// `on: caster` and hit Taragaman).
#[test]
fn triggered_enemy_abilities_target_enemies() {
    let db = base();
    let mut bad = Vec::new();
    for (_, aura) in db.table::<kind::Aura>().iter() {
        let trigger_effects = aura.triggers.iter().flat_map(|t| &t.effects);
        let periodic_effects = aura.periodic.iter().flat_map(|p| &p.effects);
        for effect in trigger_effects.chain(periodic_effects) {
            let Effect::TriggerAbility { ability, on, .. } = effect else {
                continue;
            };
            let def = db.by_id(ability).unwrap();
            let enemy_side = matches!(
                def.targeting,
                Targeting::Single {
                    side: Side::Enemies
                } | Targeting::Side {
                    side: Side::Enemies,
                    ..
                } | Targeting::PrimaryPlusAdjacent {
                    side: Side::Enemies,
                    ..
                }
            );
            if enemy_side && !matches!(on, Who::AllEnemies | Who::Target | Who::Attacker) {
                bad.push(format!("{} -> {} on {on:?}", aura.id, ability));
            }
        }
    }
    assert_eq!(bad, Vec::<String>::new());
}

// [V1-004] [ABIL-034] Spec 13 §4.3: Oggleflint's Cleave is the primary target
// plus one adjacent.
#[test]
fn oggleflint_cleave_is_primary_plus_one_adjacent() {
    let db = base();
    let cleave = db
        .by_id(&AbilityId::new("ability:creature.oggleflint_cleave").unwrap())
        .unwrap();
    assert_eq!(
        cleave.targeting,
        Targeting::PrimaryPlusAdjacent {
            side: Side::Enemies,
            n: 1
        }
    );
}

// [V1-004] Spec 13 §4.3: Taragaman uses Uppercut only while his target is
// above 50% hp.
#[test]
fn taragaman_uppercut_waits_for_target_above_half() {
    let db = base();
    let list = db
        .by_id(&GambitListId::new("gambit:creature.taragaman.default").unwrap())
        .unwrap();
    let uppercut = list
        .gambits
        .iter()
        .find(|g| {
            matches!(&g.ability, AbilityRef::Ability(id) if id.as_str() == "ability:creature.taragaman_uppercut")
        })
        .unwrap();
    let Condition::Not(inner) = &uppercut.condition else {
        panic!("uppercut condition is {:?}", uppercut.condition);
    };
    assert!(matches!(
        **inner,
        Condition::EnemyHpBelowBp {
            bp: 5000,
            who: EnemyWho::HighestThreat
        }
    ));
}

// [GUILD-005] [GUILD-031] Spec 07 §3.3 starting curve, 25 entries for v1.
#[test]
fn guild_xp_curve_matches_spec_prefix() {
    let db = base();
    let curve = &db.tuning().guild.guild_xp_curve;
    assert_eq!(curve.len(), 25);
    assert_eq!(
        curve[..11],
        [0, 200, 500, 900, 1400, 2000, 2800, 3800, 5000, 6500, 8200]
    );
}

// [COMBAT-074] Every gambit list is used by a spec, a creature, or an
// aura's `gambit_override` (Lord Cobrahn's serpent form, spec 13 §8.4).
#[test]
fn every_gambit_list_is_referenced() {
    let db = base();
    let overrides = db.table::<kind::Aura>().iter().flat_map(|(_, a)| {
        a.modifiers.iter().filter_map(|m| match m {
            Modifier::GambitOverride { gambit_list } => Some(gambit_list.as_str()),
            _ => None,
        })
    });
    let used: BTreeSet<&str> = db
        .table::<kind::Spec>()
        .iter()
        .map(|(_, s)| s.gambits.as_str())
        .chain(
            db.table::<kind::Creature>()
                .iter()
                .map(|(_, c)| c.gambits.as_str()),
        )
        .chain(overrides)
        .collect();
    let unused: Vec<&str> = db
        .table::<kind::GambitList>()
        .ids()
        .filter(|id| !used.contains(id))
        .collect();
    assert_eq!(unused, Vec::<&str>::new());
}

// [RUN-009] Spec 06 §3.6, §5.1 (task 1.10.2): the v1 boon set, about 24
// vanilla-themed boons spread over every category, so a three-boon slate
// can always balance categories; every cursed boon carries its downside.
#[test]
fn base_pack_has_the_v1_boon_set() {
    use idle_content::run::BoonCategory;
    let db = base();
    let boons = db.table::<kind::Boon>();
    assert_eq!(boons.len(), 24);
    let mut per_category: BTreeMap<String, usize> = BTreeMap::new();
    for (_, b) in boons.iter() {
        *per_category.entry(format!("{:?}", b.category)).or_default() += 1;
        if b.category == BoonCategory::Cursed {
            assert!(b.downside.is_some(), "{} has no downside", b.id);
            assert!(b.tags.iter().any(|t| t == "cursed"), "{} untagged", b.id);
        } else {
            assert!(b.tags.iter().any(|t| t == "safe"), "{} untagged", b.id);
        }
    }
    assert_eq!(per_category.len(), 5, "{per_category:?}");
    assert!(per_category.values().all(|&n| n >= 4), "{per_category:?}");
}

// Spec 06 §3.7, §4.4, §5.1, ADR-0020 (task 1.10.2): the six v1 events, each
// in Ragefire Chasm's event table, each with an option that needs nothing
// and costs nothing (so the choice always resolves); Suspicious Chest's
// "Open it" carries §4.4's `greedy` tag. A dungeon's own fixed node event
// (Zul'Farrak's `event:zf.pyramid_stairs`, spec 14 §12.1, the temple's
// `event:st.eternal_flames`, §14.3, and the Detention Block's
// `event:brdd.ring_of_law`, §15.3, and Upper Blackrock Spire's Rookery and
// Stadium, §18.3) is not one of them, nor is a prelude.
#[test]
fn base_pack_has_the_v1_events() {
    let db = base();
    let events: BTreeSet<&str> = db
        .table::<kind::Event>()
        .ids()
        .filter(|id| {
            !id.starts_with("event:prelude.")
                && !id.starts_with("event:zf.")
                && !id.starts_with("event:st.")
                && !id.starts_with("event:brdd.")
                && !id.starts_with("event:ubrs.")
        })
        .collect();
    let want: BTreeSet<&str> = [
        "event:goblin_vendor",
        "event:suspicious_chest",
        "event:wandering_rare",
        "event:forgotten_shrine",
        "event:pressure_trap",
        "event:lost_adventurer",
    ]
    .into();
    assert_eq!(events, want);
    for (_, e) in db.table::<kind::Event>().iter() {
        assert!(
            e.options
                .iter()
                .any(|o| o.requirement.is_none() && o.cost.is_none()),
            "{} has no free option",
            e.id
        );
    }
    let rfc = db
        .by_id(&DungeonId::new("dungeon:ragefire_chasm").unwrap())
        .unwrap();
    let table: BTreeSet<&str> = rfc.event_table.iter().map(|e| e.event.as_str()).collect();
    assert_eq!(table, want, "every v1 event can come up in RFC");
    let chest = db
        .by_id(&idle_content::id::EventId::new("event:suspicious_chest").unwrap())
        .unwrap();
    let open = chest.options.iter().find(|o| o.label == "Open it").unwrap();
    assert!(open.tags.iter().any(|t| t == "greedy"), "{:?}", open.tags);
    // ADR-0027 (b): the Forgotten Shrine has spec 06 §3.7's two choices,
    // pray (`offer_boon`) or move on.
    let shrine = db
        .by_id(&idle_content::id::EventId::new("event:forgotten_shrine").unwrap())
        .unwrap();
    let labels: Vec<&str> = shrine.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Kneel and pray", "Move on"]);
}

// [RUN-026] [RUN-027] [DGN-003] Spec 06 §3.11 (issue #17, I17.2, D4): every
// dungeon has an entrance table of the five shared events at weight 10 and
// its own at 15, listed by no other dungeon; each listed event exists, has a
// free option, and starts no fight and costs no gold.
#[test]
fn every_dungeon_has_prelude_events() {
    let db = base();
    let shared = [
        "event:prelude.meeting_stone",
        "event:prelude.pull_plan",
        "event:prelude.loot_rules",
        "event:prelude.refreshment_table",
        "event:prelude.entrance_quest",
    ];
    let mut owners: BTreeMap<&str, &str> = BTreeMap::new();
    for (_, def) in db.table::<kind::Dungeon>().iter() {
        let dungeon = def.id.as_str();
        let table: Vec<(&str, u32)> = def
            .prelude_events
            .iter()
            .map(|e| (e.event.as_str(), e.weight))
            .collect();
        let own: Vec<&str> = table
            .iter()
            .map(|&(e, _)| e)
            .filter(|e| !shared.contains(e))
            .collect();
        assert_eq!(own.len(), 1, "{dungeon}: one prelude event of its own");
        let mut want: Vec<(&str, u32)> = shared.iter().map(|&e| (e, 10)).collect();
        want.push((own[0], 15));
        assert_eq!(table, want, "{dungeon}");
        if let Some(other) = owners.insert(own[0], dungeon) {
            panic!("{} is listed by {other} and {dungeon}", own[0]);
        }
        for e in &def.prelude_events {
            let ev = db.by_id(&e.event).expect("listed prelude event exists");
            assert!(
                ev.options
                    .iter()
                    .any(|o| o.requirement.is_none() && o.cost.is_none()),
                "{} has no free option",
                ev.id
            );
            assert_eq!(ev.options.len(), 2, "{}", ev.id);
        }
    }
}

// [RUN-014] Spec 06 §3.8, spec 13 §3.1 (task 1.10.2): the v1 run modifiers,
// each with a reward multiplier in 10 500–13 000 bp; the boss/non-boss
// affixes say which creatures they go on.
#[test]
fn base_pack_has_the_v1_run_modifiers() {
    use idle_content::id::ModifierId;
    use idle_content::run::ModifierEnemies;
    let db = base();
    let mods = db.table::<kind::Modifier>();
    assert!(mods.len() >= 5);
    for (_, m) in mods.iter() {
        assert!(
            (10_500..=13_000).contains(&m.reward_mult_bp),
            "{} pays {}",
            m.id,
            m.reward_mult_bp
        );
    }
    let enemies = |id: &str| db.by_id(&ModifierId::new(id).unwrap()).unwrap().enemies;
    assert_eq!(enemies("modifier:fortified"), ModifierEnemies::NonBosses);
    assert_eq!(enemies("modifier:tyrannical"), ModifierEnemies::Bosses);
    assert_eq!(
        enemies("modifier:enraged_final_boss"),
        ModifierEnemies::FinalBoss
    );
    for id in [
        "modifier:bolstering",
        "modifier:hasty",
        "modifier:no_resurrection",
        "modifier:venomous",
    ] {
        assert!(db.by_id(&ModifierId::new(id).unwrap()).is_some(), "{id}");
    }
    let nores = db
        .by_id(&ModifierId::new("modifier:no_resurrection").unwrap())
        .unwrap();
    let aura = db.by_id(nores.on_party.as_ref().unwrap()).unwrap();
    assert!(aura.modifiers.iter().any(|m| matches!(
        m,
        Modifier::Flag {
            flag: idle_content::abilities::UnitFlag::NoResurrect
        }
    )));
}

// Spec 07 §3.5 (tasks 1.10.2, 1.1.17): the whole trait catalog, 13 common,
// 5 rare, one racial per race; Bloodthirsty and Meditative offered only to
// heroes of their resources.
#[test]
fn base_pack_has_the_v1_traits() {
    use idle_content::guild::TraitPool;
    let db = base();
    let traits = db.table::<kind::Trait>();
    let count = |p: TraitPool| traits.iter().filter(|(_, t)| t.pool == p).count();
    assert_eq!(count(TraitPool::Common), 13);
    assert_eq!(count(TraitPool::Rare), 5);
    assert_eq!(count(TraitPool::Racial), 8);
    let def = |id: &str| db.by_id(&TraitId::new(id).unwrap()).unwrap();
    use idle_content::common::Resource::{Energy, Mana, Rage};
    let bloodthirsty = def("trait:bloodthirsty");
    assert_eq!(bloodthirsty.filter.resources, Some(vec![Rage, Energy]));
    assert_eq!(bloodthirsty.pool, TraitPool::Common);
    let meditative = def("trait:meditative");
    assert_eq!(meditative.filter.resources, Some(vec![Mana]));
    assert_eq!(meditative.exclusive_group, bloodthirsty.exclusive_group);
    let patient = def("trait:patient");
    assert_eq!(patient.pool, TraitPool::Rare);
    assert_eq!(patient.exclusive_group, def("trait:eager").exclusive_group);
}

// [V1-001] [V1-002] [V1-004] [V1-005] [V1-006] [V1-007] Spec 13 §3, §7.3
// and §9 (task 1.10.3), carried to every dungeon by spec 14 §3: the v1
// dungeons keep map ids 389/43/36; every dungeon is both factions; every
// boss segment is an encounter-free approach; every trash zone has 3–6
// packs whose weights sum to 100; every boss has two non-basic abilities or
// a scripted opening aura. The unlock chain is `dungeons_form_one_unlock_chain`.
#[test]
fn v1_dungeons_follow_spec_13() {
    use idle_content::run::{BossNode, Classification, Node};
    let db = base();
    let v1_maps = [
        ("dungeon:ragefire_chasm", 389),
        ("dungeon:wailing_caverns", 43),
        ("dungeon:deadmines", 36),
    ];
    for (id, map_id) in v1_maps {
        let d = db.by_id(&DungeonId::new(id).unwrap()).unwrap();
        assert_eq!(d.interior.map_id, map_id, "{id}");
    }
    for (_, d) in db.table::<kind::Dungeon>().iter() {
        let id = d.id.as_str();
        assert_eq!(d.factions.len(), 2, "{id}: faction both");
        let mut weights: BTreeMap<&str, (u32, usize)> = BTreeMap::new();
        for e in &d.pack_table {
            for z in &e.zones {
                let w = weights.entry(z.as_str()).or_default();
                w.0 += e.weight;
                w.1 += 1;
            }
        }
        for (zone, (sum, packs)) in &weights {
            assert_eq!(*sum, 100, "{id} zone {zone}");
            assert!((3..=6).contains(packs), "{id} zone {zone}: {packs} packs");
        }
        for s in &d.segments {
            let Some(Node::Boss(boss)) = &s.node else {
                continue;
            };
            assert!(!s.encounters, "{id} {}: boss approach rolls", s.id);
            let packs = match boss {
                BossNode::Single(p) => vec![p],
                BossNode::Sequence(ps) => ps.iter().collect(),
            };
            for p in packs {
                let pack = db.by_id(p).unwrap();
                for u in &pack.units {
                    let c = db.by_id(&u.creature).unwrap();
                    if c.classification == Classification::Boss {
                        assert!(
                            c.abilities.len() >= 2 || !pack.opening_auras.is_empty(),
                            "{}: fewer than two mechanics",
                            c.id
                        );
                    }
                }
            }
        }
    }
}

// [DGN-001] [DGN-012] Spec 14 §3.1/§4.3: Shadowfang Keep's eight bosses are
// exported as `Boss` at their vmangos levels, every other creature spec 14
// §4.2 names as `Elite`, and Archmage Arugal's kit holds the threat wipe.
#[test]
fn sfk_creatures_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let bosses = [
        ("rethilgore", 20),
        ("razorclaw_the_butcher", 22),
        ("baron_silverlaine", 24),
        ("commander_springvale", 24),
        ("odo_the_blindwatcher", 24),
        ("fenrus_the_devourer", 25),
        ("wolf_master_nandos", 25),
        ("archmage_arugal", 26),
    ];
    for (slug, level) in bosses {
        let c = db
            .by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap();
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
    }
    let trash = [
        "shadowfang_whitescalp",
        "bleak_worg",
        "slavering_worg",
        "shadowfang_moonwalker",
        "haunted_servitor",
        "shadowfang_darksoul",
        "shadowfang_glutton",
        "fel_steed",
        "shadow_charger",
        "shadowfang_wolfguard",
        "wolfguard_worg",
        "wailing_guardsman",
        "tormented_officer",
        "vile_bat",
        "blood_seeker",
        "son_of_arugal",
        "lupine_horror",
        "shadowfang_ragetooth",
    ];
    for slug in trash {
        let c = db
            .by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap();
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert!((18..=25).contains(&c.level[0]), "{slug}: {:?}", c.level);
    }
    let arugal = db
        .by_id(&CreatureId::new("creature:archmage_arugal").unwrap())
        .unwrap();
    let wipes_threat = arugal.abilities.iter().any(|a| {
        let ability = db.by_id(a).unwrap();
        matches!(
            ability.targeting,
            Targeting::Side {
                side: Side::Enemies,
                ..
            }
        ) && ability.effects.iter().any(|e| {
            matches!(
                e,
                Effect::ModifyThreat {
                    op: idle_content::abilities::ThreatOp::Set(0),
                    ..
                }
            )
        })
    });
    assert!(wipes_threat, "Arugal has no party-wide threat wipe");
}

// [DGN-001] [DGN-022] Spec 14 §5.2/§5.3: Blackfathom Deeps' seven bosses are
// exported as `Boss` at their vmangos levels, every other creature §5.2 names
// as `Elite` in the 22–27 band, and Lorgus Jett's Lightning Shield answers
// damage taken with a trigger.
#[test]
fn bfd_creatures_follow_spec_14() {
    use idle_content::abilities::TriggerEvent;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap()
    };
    let bosses = [
        ("ghamoo_ra", 25),
        ("lady_sarevess", 25),
        ("gelihast", 26),
        ("lorgus_jett", 26),
        ("twilight_lord_kelris", 27),
        ("old_serrakis", 26),
        ("akumai", 28),
    ];
    for (slug, level) in bosses {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
    }
    let trash = [
        "blindlight_murloc",
        "blindlight_oracle",
        "blindlight_muckdweller",
        "murkshallow_snapclaw",
        "snapping_crustacean",
        "skittering_crustacean",
        "akumai_fisher",
        "blackfathom_myrmidon",
        "blackfathom_sea_witch",
        "fallenroot_shadowstalker",
        "fallenroot_hellcaller",
        "twilight_reaver",
        "twilight_acolyte",
        "twilight_aquamancer",
        "twilight_loreseeker",
        "twilight_shadowmage",
        "twilight_elementalist",
        "deep_pool_threshfin",
        "barbed_crustacean",
        "akumai_snapjaw",
    ];
    for slug in trash {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert!(
            (22..=27).contains(&c.level[0]) && (22..=27).contains(&c.level[1]),
            "{slug}: {:?}",
            c.level
        );
    }
    let shield_answers = creature("lorgus_jett").abilities.iter().any(|a| {
        db.by_id(a).unwrap().effects.iter().any(|e| {
            let Effect::ApplyAura { aura, .. } = e else {
                return false;
            };
            db.by_id(aura).unwrap().triggers.iter().any(|t| {
                matches!(t.on, TriggerEvent::OnDamaged { .. })
                    && t.effects
                        .iter()
                        .any(|e| matches!(e, Effect::TriggerAbility { .. }))
            })
        })
    });
    assert!(shield_answers, "Lorgus Jett's shield answers no damage");
}

// [DGN-001] Spec 14 §6.2/§6.3: Razorfen Kraul's six bosses are exported as
// `Boss` at their vmangos levels, every other creature §6.2 names as `Elite` in
// the 24–32 band, and each boss has at least one ability of its own besides the
// basic attack (Aggem's boar and Agathelos's enrage are pack auras, I40.5).
#[test]
fn rfk_creatures_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap()
    };
    let bosses = [
        ("roogug", 28),
        ("aggem_thorncurse", 30),
        ("death_speaker_jargba", 30),
        ("overlord_ramtusk", 32),
        ("agathelos_the_raging", 33),
        ("charlga_razorflank", 33),
    ];
    for (slug, level) in bosses {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
        assert!(!c.abilities.is_empty(), "{slug} has no ability");
    }
    let trash = [
        "razorfen_defender",
        "razorfen_quilguard",
        "razorfen_warrior",
        "razorfen_geomancer",
        "razorfen_handler",
        "razorfen_groundshaker",
        "deaths_head_adept",
        "deaths_head_acolyte",
        "razorfen_dustweaver",
        "razorfen_beast_trainer",
        "razorfen_beastmaster",
        "razorfen_totemic",
        "agamar",
        "raging_agamar",
        "rotting_agamar",
        "razorfen_earthbreaker",
        "deaths_head_seer",
        "quilguard_champion",
        "blood_of_agamaggan",
        "kraul_bat",
        "greater_kraul_bat",
        "deaths_head_sage",
        "razorfen_warden",
        "deaths_head_priest",
        "razorfen_stalker",
        "ward_guardian",
    ];
    for slug in trash {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert!(
            (24..=32).contains(&c.level[0]) && (24..=32).contains(&c.level[1]),
            "{slug}: {:?}",
            c.level
        );
    }
    // Charlga's Purity is the priest Dispel shape: it removes a harmful aura.
    let purifies = creature("charlga_razorflank").abilities.iter().any(|a| {
        db.by_id(a).unwrap().effects.iter().any(|e| {
            matches!(
                e,
                Effect::RemoveAura {
                    dispel: Some(_),
                    ..
                }
            )
        })
    });
    assert!(purifies, "Charlga Razorflank cleanses nothing");
}

// [DGN-001] Spec 14 §7.2/§7.3: the Scarlet Monastery Library's two bosses are
// exported as `Boss` at their vmangos levels, its seven trash creatures as
// `Elite` in the 33–36 band, and each boss has abilities of its own besides the
// basic attack. Arcanist Doan carries his bubble, an immunity to every school,
// for the below-50 % trigger his pack's opening aura fires (I43.6, `[DGN-042]`).
#[test]
fn sml_creatures_follow_spec_14() {
    use idle_content::abilities::UnitFlag;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap()
    };
    for (slug, level) in [("houndmaster_loksey", 34), ("arcanist_doan", 37)] {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
        assert!(!c.abilities.is_empty(), "{slug} has no ability");
    }
    let trash = [
        "scarlet_gallant",
        "scarlet_adept",
        "scarlet_tracking_hound",
        "scarlet_beastmaster",
        "scarlet_diviner",
        "scarlet_chaplain",
        "scarlet_monk",
    ];
    for slug in trash {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert!(
            (33..=36).contains(&c.level[0]) && (33..=36).contains(&c.level[1]),
            "{slug}: {:?}",
            c.level
        );
    }
    let bubbles = creature("arcanist_doan").abilities.iter().any(|a| {
        db.by_id(a).unwrap().effects.iter().any(|e| {
            let Effect::ApplyAura { aura, .. } = e else {
                return false;
            };
            db.by_id(aura).unwrap().modifiers.iter().any(|m| {
                matches!(
                    m,
                    Modifier::Flag {
                        flag: UnitFlag::Immune(None)
                    }
                )
            })
        })
    });
    assert!(bubbles, "Arcanist Doan has no immunity bubble");
}

// [DGN-001] Spec 14 §8.2/§8.3: the Scarlet Monastery Armory's one boss, Herod, is
// exported as `Boss` at 40, its seven trash creatures as `Elite` in the 35–38 band,
// and Herod has abilities of his own besides the basic attack, his Whirlwind hitting
// the whole party.
#[test]
fn sma_creatures_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap()
    };
    let herod = creature("herod");
    assert_eq!(herod.classification, Classification::Boss);
    assert_eq!(herod.level, [40, 40]);
    assert!(herod.abilities.len() >= 2, "Herod has too few abilities");
    let trash = [
        "scarlet_soldier",
        "scarlet_conjuror",
        "scarlet_evoker",
        "scarlet_guardsman",
        "scarlet_protector",
        "scarlet_myrmidon",
        "scarlet_defender",
    ];
    for slug in trash {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert!(
            (35..=38).contains(&c.level[0]) && (35..=38).contains(&c.level[1]),
            "{slug}: {:?}",
            c.level
        );
    }
    let whirls = herod.abilities.iter().any(|a| {
        let a = db.by_id(a).unwrap();
        a.name == "Whirlwind"
            && matches!(
                a.targeting,
                Targeting::Side {
                    side: Side::Enemies,
                    max: 0
                }
            )
    });
    assert!(whirls, "Herod's Whirlwind does not hit the whole party");
}

// [DGN-001] Spec 14 §9.2/§9.3: the Scarlet Monastery Cathedral's three bosses are exported
// as `Boss` (Fairbanks at 40, Mograine and Whitemane at 42), its five new trash creatures
// as `Elite` in the 37–40 band (the Myrmidon, Defender, Monk and Chaplain keep their own
// wings' kits, §9.2 "Reused creatures"), and Whitemane carries the finale's two spells:
// Deep Sleep on the whole party and Scarlet Resurrection on a dead ally.
#[test]
fn smc_creatures_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap()
    };
    for (slug, level) in [
        ("high_inquisitor_fairbanks", 40),
        ("scarlet_commander_mograine", 42),
        ("high_inquisitor_whitemane", 42),
    ] {
        let boss = creature(slug);
        assert_eq!(boss.classification, Classification::Boss, "{slug}");
        assert_eq!(boss.level, [level, level], "{slug}");
        assert!(boss.abilities.len() >= 2, "{slug} has too few abilities");
    }
    let trash = [
        "scarlet_centurion",
        "scarlet_wizard",
        "scarlet_sorcerer",
        "scarlet_champion",
        "scarlet_abbot",
    ];
    for slug in trash {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert!(
            (37..=40).contains(&c.level[0]) && (37..=40).contains(&c.level[1]),
            "{slug}: {:?}",
            c.level
        );
    }
    let whitemane = creature("high_inquisitor_whitemane");
    let ability = |name: &str| {
        whitemane
            .abilities
            .iter()
            .map(|a| db.by_id(a).unwrap())
            .find(|a| a.name == name)
            .unwrap_or_else(|| panic!("Whitemane has no {name}"))
    };
    let sleep = ability("Deep Sleep");
    assert!(matches!(
        sleep.targeting,
        Targeting::Side {
            side: Side::Enemies,
            max: 0
        }
    ));
    let raise = ability("Scarlet Resurrection");
    assert_eq!(raise.targeting, Targeting::DeadAlly);
    assert!(matches!(
        raise.effects.as_slice(),
        [Effect::Resurrect { hp_bp: 5000, .. }]
    ));
}

// [DGN-001] Spec 14 §10.2: Razorfen Downs' 16 trash creatures are exported at their
// dump levels (34-40), elite or normal as the dump ranks them (issue #46, I46.2).
#[test]
fn rfd_trash_follows_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("withered_warrior", [34, 35]),
        ("withered_spearhide", [34, 35]),
        ("deaths_head_geomancer", [35, 36]),
        ("withered_quilguard", [35, 36]),
        ("withered_reaver", [35, 36]),
        ("deaths_head_necromancer", [36, 37]),
        ("thorn_eater_ghoul", [37, 38]),
        ("frozen_soul", [37, 38]),
        ("skeletal_frostweaver", [37, 38]),
        ("boneflayer_ghoul", [38, 39]),
        ("skeletal_summoner", [39, 40]),
        ("freezing_spirit", [39, 40]),
    ];
    let normal = [
        ("withered_battle_boar", [34, 34]),
        ("splinterbone_skeleton", [35, 35]),
        ("splinterbone_warrior", [37, 38]),
        ("splinterbone_centurion", [38, 39]),
    ];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    // The four Withered fighters enrage below 30 % health, once a fight.
    for slug in [
        "withered_warrior",
        "withered_spearhide",
        "withered_quilguard",
        "withered_reaver",
    ] {
        assert!(
            creature(slug)
                .abilities
                .iter()
                .any(|a| a.as_str() == "ability:creature.enrage"),
            "{slug} has no enrage"
        );
    }
}

// [DGN-001] Spec 14 §10.3: Razorfen Downs' five bosses are exported as `Boss` at their dump
// levels (Mordresh 39, Tuten'kash, Glutton and Plaguemaw 40, Amnennar 41), each with two
// mechanics of its own, and Amnennar's Frost Spectre exists as a `Normal` add (issue #46,
// I46.3). Glutton frenzies twice: once at 50 % and once at 15 % health.
#[test]
fn rfd_bosses_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level) in [
        ("tutenkash", 40),
        ("mordresh_fire_eye", 39),
        ("glutton", 40),
        ("plaguemaw_the_rotting", 40),
        ("amnennar_the_coldbringer", 41),
    ] {
        let boss = creature(slug);
        assert_eq!(boss.classification, Classification::Boss, "{slug}");
        assert_eq!(boss.level, [level, level], "{slug}");
        assert!(!boss.abilities.is_empty(), "{slug} has no abilities");
        assert!(boss.loot.is_some(), "{slug} drops nothing");
    }
    let spectre = creature("frost_spectre");
    assert_eq!(spectre.classification, Classification::Normal);
    let glutton = creature("glutton");
    let list = db.by_id(&glutton.gambits).unwrap();
    let thresholds: Vec<i32> = list
        .gambits
        .iter()
        .filter_map(|g| match g.condition {
            idle_content::combat::Condition::SelfHpBelowBp { bp } => Some(bp),
            _ => None,
        })
        .collect();
    assert_eq!(thresholds, [1500, 5000]);
}

// [DGN-001] Spec 14 §11.2: Uldaman's 18 trash creatures are exported at their dump
// levels (35-45), elite or normal as the dump ranks them (issue #47, I47.4).
#[test]
fn uld_trash_follows_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("stonevault_rockchewer", [36, 37]),
        ("stonevault_oracle", [37, 38]),
        ("stonevault_cave_lurker", [38, 39]),
        ("shrike_bat", [38, 39]),
        ("jadespine_basilisk", [39, 40]),
        ("shadowforge_relic_hunter", [39, 40]),
        ("stonevault_brawler", [43, 44]),
        ("stonevault_geomancer", [43, 44]),
        ("stone_steward", [44, 44]),
        ("stonevault_mauler", [44, 45]),
        ("stonevault_flameweaver", [44, 45]),
    ];
    let normal = [
        ("cleft_scorpid", [35, 36]),
        ("stonevault_ambusher", [35, 35]),
        ("earthen_rocksmasher", [42, 43]),
        ("earthen_sculptor", [42, 43]),
        ("deadly_cleft_scorpid", [42, 43]),
        ("earthen_stonebreaker", [44, 45]),
        ("earthen_stonecarver", [44, 45]),
    ];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    // The Stonevault fighters enrage below 50 % health, once a fight (spec 14 §11.2).
    for slug in [
        "stonevault_ambusher",
        "stonevault_rockchewer",
        "stonevault_brawler",
        "stonevault_mauler",
    ] {
        let c = creature(slug);
        assert!(
            c.abilities
                .iter()
                .any(|a| a.as_str() == "ability:creature.enrage"),
            "{slug} has no enrage"
        );
        let list = db.by_id(&c.gambits).unwrap();
        assert!(
            list.gambits.iter().any(|g| matches!(
                g.condition,
                idle_content::combat::Condition::SelfHpBelowBp { bp: 5000 }
            ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.enrage")),
            "{slug} does not enrage at 50 %"
        );
    }
}

// [DGN-001] Spec 14 §12.2: Zul'Farrak's 14 trash creatures, the pyramid's event-only waves
// among them, are exported at their dump levels (42-47), elite or normal as the dump ranks
// them (issue #48, I48.2).
#[test]
fn zf_trash_follows_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("sandfury_shadowcaster", [43, 44]),
        ("sandfury_blood_drinker", [44, 45]),
        ("sandfury_witch_doctor", [44, 45]),
        ("sandfury_shadowhunter", [45, 46]),
        ("sullithuz_sandcrawler", [45, 47]),
        ("sandfury_soul_eater", [45, 46]),
        ("sandfury_guardian", [45, 46]),
        ("sullithuz_abomination", [47, 47]),
        ("sandfury_cretin", [43, 45]),
    ];
    let normal = [
        ("scarab", [44, 46]),
        ("sandfury_slave", [43, 44]),
        ("sandfury_drudge", [44, 45]),
        ("sandfury_zealot", [44, 45]),
        ("sandfury_acolyte", [42, 44]),
    ];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    // The Sandfury Zealot enrages below 30 % health, once a fight (spec 14 §12.2).
    let zealot = creature("sandfury_zealot");
    let list = db.by_id(&zealot.gambits).unwrap();
    assert!(
        list.gambits.iter().any(|g| matches!(
            g.condition,
            idle_content::combat::Condition::SelfHpBelowBp { bp: 3000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.enrage")),
        "the Zealot does not enrage at 30 %"
    );
}

// [DGN-001] Spec 14 §13.2: Maraudon's 15 outer trash creatures (the Wicked Grotto, Foulspore
// Cavern and the central caverns) are exported at their dump levels (42-47), elite or normal
// as the dump ranks them; the Deeprot Stomper's War Stomp waits for 50 % health (issue #49,
// I49.4).
#[test]
fn mar_outer_trash_follows_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("putridus_satyr", [43, 44]),
        ("putridus_trickster", [44, 45]),
        ("putridus_shadowstalker", [42, 44]),
        ("deeprot_stomper", [43, 44]),
        ("deeprot_tangler", [44, 45]),
        ("constrictor_vine", [45, 46]),
        ("barbed_lasher", [44, 45]),
        ("celebrian_dryad", [45, 46]),
        ("noxious_slime", [46, 47]),
        ("creeping_sludge", [45, 46]),
        ("sister_of_celebrian", [46, 47]),
        ("cavern_lurker", [45, 46]),
    ];
    let normal = [
        ("poison_sprite", [42, 43]),
        ("corruptor", [42, 43]),
        ("vile_larva", [45, 47]),
    ];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    let stomper = creature("deeprot_stomper");
    let list = db.by_id(&stomper.gambits).unwrap();
    assert!(
        list.gambits.iter().any(|g| matches!(
            g.condition,
            idle_content::combat::Condition::SelfHpBelowBp { bp: 5000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.war_stomp")),
        "the Stomper does not stomp at 50 %"
    );
}

// [DGN-001] Spec 14 §13.2: Earth Song Falls' 7 trash creatures are exported at their dump
// levels (46-49), elite or normal as the dump ranks them; the Theradrim Shardling that
// Landslide's wave reuses is among them (issue #49, I49.5).
#[test]
fn mar_inner_trash_follows_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("subterranean_diemetradon", [46, 48]),
        ("theradrim_guardian", [47, 48]),
        ("primordial_behemoth", [48, 49]),
        ("thessala_hydra", [46, 47]),
    ];
    let normal = [
        ("deep_borer", [46, 48]),
        ("theradrim_shardling", [46, 46]),
        ("stolid_snapjaw", [46, 47]),
    ];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    // Shared Knockdown, authored for the Cavern Lurker (I49.4), is the Guardian's.
    let guardian = creature("theradrim_guardian");
    let list = db.by_id(&guardian.gambits).unwrap();
    assert!(
        list.gambits.iter().any(
            |g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.knockdown")
        ),
        "the Guardian does not knock down"
    );
}

// [DGN-001] Spec 14 §13.3: Maraudon's eight boss units are exported as `Boss` at their dump
// levels (Vyletongue 47, Noxxion and Razorlash 48, Celebras 49, Landslide, Gizlock and Rotgrip
// 50, Princess Theradras 51), each with its own abilities; the two wave creatures that are not
// trash (Noxxion's Spawn, the Corrupt Force of Nature) exist, and Noxxion and his Spawn hit in
// nature, their dump `damage_school` (issue #49, I49.6).
#[test]
fn mar_bosses_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level, ability) in [
        ("lord_vyletongue", 47, "ability:creature.smoke_bomb"),
        ("noxxion", 48, "ability:creature.toxic_volley"),
        ("razorlash", 48, "ability:creature.puncture"),
        ("celebras_the_cursed", 49, "ability:creature.wrath"),
        ("landslide", 50, "ability:creature.knock_away"),
        ("tinkerer_gizlock", 50, "ability:creature.goblin_dragon_gun"),
        ("rotgrip", 50, "ability:creature.fatal_bite"),
        ("princess_theradras", 51, "ability:creature.boulder"),
    ] {
        let boss = creature(slug);
        assert_eq!(boss.classification, Classification::Boss, "{slug}");
        assert_eq!(boss.level, [level, level], "{slug}");
        let list = db.by_id(&boss.gambits).unwrap();
        assert!(
            list.gambits
                .iter()
                .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not use {ability}"
        );
        assert!(
            matches!(
                &list.gambits.last().unwrap().ability,
                AbilityRef::BasicAttack
            ),
            "{slug}'s basic attack is not last"
        );
    }
    for (slug, level) in [("noxxions_spawn", 46), ("corrupt_force_of_nature", 44)] {
        let add = creature(slug);
        assert_eq!(add.classification, Classification::Normal, "{slug}");
        assert_eq!(add.level, [level, level], "{slug}");
    }
    for slug in ["noxxion", "noxxions_spawn"] {
        assert_eq!(
            creature(slug).basic_attack.as_str(),
            "ability:creature.nature_melee",
            "{slug}"
        );
    }
}

// [DGN-001] Spec 14 §14.2: the Temple of Atal'Hakkar's 9 ring trash creatures (the upper
// ring and balconies, the lower ring and pit) are exported at their dump levels (45-50), elite
// or normal as the dump ranks them; the Corpse Eater feeds and the Unliving enrage at 30 %
// health (issue #52, I52.2).
#[test]
fn st_ring_trash_follows_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("atalai_warrior", [48, 49]),
        ("atalai_witch_doctor", [49, 50]),
        ("atalai_corpse_eater", [49, 50]),
        ("unliving_atalai", [48, 49]),
        ("murk_worm", [47, 48]),
        ("deep_lurker", [47, 49]),
        ("saturated_ooze", [47, 48]),
    ];
    let normal = [("atalai_slave", [46, 47]), ("slime_maggot", [45, 46])];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    for (slug, ability) in [
        ("atalai_corpse_eater", "ability:creature.corpse_eat"),
        ("unliving_atalai", "ability:creature.enrage"),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits.iter().any(|g| matches!(
                g.condition,
                Condition::SelfHpBelowBp { bp: 3000 }
            ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not use {ability} at 30 %"
        );
    }
}

// [DGN-001] Spec 14 §14.2: the Temple of Atal'Hakkar's 9 inner trash creatures (the Lair of
// the Chosen, the middle level, the Sanctum) are exported at their dump levels (46-51), elite
// but the Nightmare Whelp, each with the kit §14.2 names; the High Priest heals the most
// wounded ally (issue #52, I52.3).
#[test]
fn st_inner_trash_follows_spec_14() {
    use idle_content::combat::TargetSelector;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let kits: [(&str, [u8; 2], &[&str]); 9] = [
        (
            "atalai_deathwalker",
            [50, 51],
            &["shadow_word_pain", "terrify"],
        ),
        ("mummified_atalai", [46, 47], &["fevered_plague"]),
        (
            "atalai_high_priest",
            [50, 51],
            &["whitemane_heal", "renew", "shadow_bolt"],
        ),
        ("nightmare_whelp", [49, 50], &[]),
        ("nightmare_scalebane", [50, 51], &["improved_blocking"]),
        ("nightmare_wyrmkin", [50, 51], &["sleep", "acid_spit"]),
        ("nightmare_wanderer", [49, 50], &["pierce_armor", "strike"]),
        (
            "hakkari_frostwing",
            [49, 50],
            &["frost_nova", "frostbolt_volley"],
        ),
        ("hakkari_sapper", [49, 50], &["mana_burn", "wing_flap"]),
    ];
    for (slug, level, abilities) in kits {
        let c = creature(slug);
        let class = if slug == "nightmare_whelp" {
            Classification::Normal
        } else {
            Classification::Elite
        };
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
        let used: Vec<&str> = db
            .by_id(&c.gambits)
            .unwrap()
            .gambits
            .iter()
            .filter_map(|g| match &g.ability {
                AbilityRef::Ability(a) => a.as_str().strip_prefix("ability:creature."),
                _ => None,
            })
            .collect();
        assert_eq!(used, abilities, "{slug}'s gambits");
    }
    let priest = db.by_id(&creature("atalai_high_priest").gambits).unwrap();
    assert!(
        priest.gambits.iter().any(|g| matches!(
            &g.ability,
            AbilityRef::Ability(a) if a.as_str() == "ability:creature.whitemane_heal"
        ) && matches!(g.target, TargetSelector::LowestHpAlly)),
        "the High Priest heals the most wounded ally"
    );
}

// [DGN-001] Spec 14 §14.3: the Temple of Atal'Hakkar's fifteen boss units (Atal'alarion, the
// six defenders, Jammal'an and Ogom, issue #52 I52.4; the four green dragons, the Avatar of
// Hakkar and the Shade of Eranikus, I52.5) are `boss` at their dump levels, Eranikus the top at
// 55, each with two mechanics and the kit §14.3 names; Jammal'an heals the most wounded ally;
// the flames event's three creatures exist at their ranks.
#[test]
fn st_bosses_follow_spec_14() {
    use idle_content::combat::TargetSelector;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let bosses: [(&str, u8, &[&str]); 15] = [
        ("atalalarion", 50, &["ground_tremor", "sweeping_slam"]),
        (
            "hukku",
            52,
            &["curse_of_blood", "shadow_bolt_volley", "shadow_bolt"],
        ),
        ("loro", 51, &["improved_blocking", "shield_slam"]),
        ("gasher", 51, &["heavy_strike", "strike"]),
        ("zolo", 51, &["chain_lightning", "lightning_bolt"]),
        ("zullor", 52, &["frailty", "cleave"]),
        (
            "mijan",
            52,
            &["thorns", "healing_wave", "healing_ward", "renew"],
        ),
        (
            "jammalan_the_prophet",
            54,
            &[
                "healing_wave",
                "hex_of_jammalan",
                "earthgrab",
                "flamestrike",
            ],
        ),
        (
            "ogom_the_wretched",
            53,
            &["curse_of_weakness", "shadow_word_pain", "shadow_bolt"],
        ),
        ("dreamscythe", 53, &["acid_breath", "wing_flap"]),
        ("weaver", 51, &["acid_breath", "wing_flap"]),
        ("morphaz", 52, &["acid_breath", "wing_flap"]),
        ("hazzas", 53, &["acid_breath", "wing_flap"]),
        (
            "avatar_of_hakkar",
            50,
            &["curse_of_tongues", "cause_insanity", "lash"],
        ),
        (
            "shade_of_eranikus",
            55,
            &["deep_slumber", "war_stomp", "acid_breath", "thrash"],
        ),
    ];
    for (slug, level, abilities) in bosses {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
        let list = &db.by_id(&c.gambits).unwrap().gambits;
        let used: Vec<&str> = list
            .iter()
            .filter_map(|g| match &g.ability {
                AbilityRef::Ability(a) => a.as_str().strip_prefix("ability:creature."),
                _ => None,
            })
            .collect();
        assert_eq!(used, abilities, "{slug}'s gambits");
        // Bael'Gar's second mechanic is his Spawn wave, an opening aura on his pack (I53.9).
        if slug != "baelgar" {
            assert!(used.len() >= 2, "{slug} has two mechanics (spec 13 §7.3)");
        }
        assert!(
            matches!(
                list.last().map(|g| &g.ability),
                Some(AbilityRef::BasicAttack)
            ),
            "{slug}'s basic attack is last"
        );
    }
    let jammalan = db.by_id(&creature("jammalan_the_prophet").gambits).unwrap();
    assert!(
        jammalan.gambits.iter().any(|g| matches!(
            &g.ability,
            AbilityRef::Ability(a) if a.as_str() == "ability:creature.healing_wave"
        ) && matches!(g.target, TargetSelector::LowestHpAlly)),
        "Jammal'an heals the most wounded ally"
    );
    // The flames event's three creatures (I52.5): no spawn row, kitted for I52.6's packs.
    for (slug, class, level) in [
        ("hakkari_bloodkeeper", Classification::Elite, [49, 50]),
        ("nightmare_suppressor", Classification::Elite, [49, 50]),
        ("hakkari_minion", Classification::Normal, [45, 46]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
}

// [DGN-001] Spec 14 §15.2: the Blackrock Depths Detention Block's 16 trash creatures (the
// detention block, the Ring of Law's three beasts, Shadowforge City and the Highway) are exported
// at their dump levels (48-54), elite or normal as the dump ranks them; the Soldier enrages and
// the Officer heals himself at 30 % health, and the Fireguards hit in fire (issue #53, I53.5).
#[test]
fn brdd_lower_trash_follows_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("anvilrage_overseer", [48, 49]),
        ("anvilrage_warden", [49, 50]),
        ("anvilrage_guardsman", [50, 51]),
        ("twilights_hammer_torturer", [50, 51]),
        ("anvilrage_footman", [51, 52]),
        ("anvilrage_soldier", [52, 53]),
        ("anvilrage_medic", [52, 53]),
        ("fireguard", [50, 52]),
        ("blazing_fireguard", [52, 54]),
        ("twilight_emissary", [52, 53]),
        ("anvilrage_officer", [53, 54]),
        ("warbringer_construct", [53, 54]),
    ];
    let normal = [
        ("bloodhound", [49, 50]),
        ("dredge_worm", [50, 52]),
        ("deep_stinger", [50, 52]),
        ("cave_creeper", [50, 52]),
    ];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    for (slug, ability) in [
        ("anvilrage_soldier", "ability:creature.enrage"),
        ("anvilrage_officer", "ability:creature.holy_light"),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits.iter().any(|g| matches!(
                g.condition,
                Condition::SelfHpBelowBp { bp: 3000 }
            ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not use {ability} at 30 %"
        );
    }
    for slug in ["fireguard", "blazing_fireguard"] {
        assert_eq!(
            creature(slug).basic_attack.as_str(),
            "ability:creature.fire_melee",
            "{slug}"
        );
    }
}

// [DGN-001] Spec 14 §16.2: the Blackrock Depths Upper City's 11 trash creatures (the West
// Garrison, the Manufactory and the imperial seat) are exported at their dump levels (54-56),
// elite or normal as the dump ranks them; the Ragereaver Golem enrages at 20 % health, the
// Fireguard Destroyer hits in fire, and the new shared abilities are on their kits (issue #53,
// I53.6).
#[test]
fn brdu_trash_follows_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let elite = [
        ("anvilrage_marshal", [54, 55]),
        ("doomforge_dragoon", [54, 55]),
        ("ragereaver_golem", [54, 55]),
        ("wrath_hammer_construct", [55, 56]),
        ("fireguard_destroyer", [54, 56]),
        ("molten_war_golem", [55, 56]),
    ];
    let normal = [
        ("doomforge_arcanasmith", [54, 55]),
        ("anvilrage_reservist", [54, 55]),
        ("shadowforge_flame_keeper", [54, 55]),
        ("shadowforge_senator", [55, 56]),
        ("twilights_hammer_ambassador", [54, 55]),
    ];
    for (slugs, class) in [
        (elite.as_slice(), Classification::Elite),
        (normal.as_slice(), Classification::Normal),
    ] {
        for (slug, level) in slugs {
            let c = creature(slug);
            assert_eq!(c.classification, class, "{slug}");
            assert_eq!(c.level, *level, "{slug}");
        }
    }
    let golem = db.by_id(&creature("ragereaver_golem").gambits).unwrap();
    assert!(
        golem.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::SelfHpBelowBp { bp: 2000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.enrage")),
        "the Ragereaver Golem does not enrage at 20 %"
    );
    assert_eq!(
        creature("fireguard_destroyer").basic_attack.as_str(),
        "ability:creature.fire_melee"
    );
    for (slug, ability) in [
        ("doomforge_arcanasmith", "ability:creature.arcane_bolt"),
        ("wrath_hammer_construct", "ability:creature.flame_cannon"),
        ("fireguard_destroyer", "ability:creature.fireball_volley"),
        ("shadowforge_senator", "ability:creature.curse_of_agony"),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits
                .iter()
                .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not use {ability}"
        );
    }
}

// [DGN-001] Spec 14 §15.3: the Blackrock Depths Detention Block's first ten boss units (the
// detention block's Gerstahn, Roccor and Grebmar, the Ring of Law's six champions and
// Loregrain) are `Boss` at their dump levels, with their gambit lists in order, two mechanics
// or more each and the basic attack last; the once-below-N % rules are fight-long, and
// Gorosh's Mortal Strike cuts healing taken (issue #53, I53.7). I53.8 adds Stilgiss, Verek,
// Fineous, Incendius and Bael'Gar (whose second mechanic, the Spawn wave, is his pack's
// opening aura, I53.9) and the Spawn of Bael'Gar, a `Normal` add.
#[test]
fn brdd_bosses_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::{AbilityId, AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let bosses: [(&str, u8, &[&str]); 15] = [
        (
            "high_interrogator_gerstahn",
            52,
            &[
                "power_word_shield",
                "psychic_scream",
                "mana_burn",
                "shadow_word_pain",
            ],
        ),
        (
            "lord_roccor",
            51,
            &["ground_tremor", "flame_shock", "earth_shock", "earth_shock"],
        ),
        (
            "houndmaster_grebmar",
            52,
            &["lasting_bloodlust", "kick", "demoralizing_shout"],
        ),
        (
            "gorosh_the_dervish",
            56,
            &["lasting_bloodlust", "whirlwind", "mortal_strike"],
        ),
        ("grizzle", 54, &["enrage", "ground_tremor"]),
        (
            "eviscerator",
            54,
            &["anti_magic_shield", "shadow_bolt_volley", "rend"],
        ),
        (
            "okthor_the_breaker",
            53,
            &["polymorph", "arcane_explosion", "slow", "arcane_bolt"],
        ),
        (
            "anubshiah",
            54,
            &[
                "curse_of_tongues",
                "curse_of_weakness",
                "web_spray",
                "shadow_bolt",
            ],
        ),
        (
            "hedrum_the_creeper",
            53,
            &["paralyzing_poison", "web_spray", "poison"],
        ),
        (
            "pyromancer_loregrain",
            52,
            &["scorching_totem", "flame_shock", "molten_blast"],
        ),
        (
            "warder_stilgiss",
            56,
            &["frost_armor", "frost_nova", "frostbolt"],
        ),
        ("verek", 55, &["enrage", "curse_of_blood"]),
        (
            "fineous_darkvire",
            54,
            &[
                "fineous_holy_light_40",
                "fineous_holy_light_60",
                "seal_of_reckoning",
                "devotion_aura",
                "holy_strike",
            ],
        ),
        (
            "lord_incendius",
            55,
            &[
                "curse_of_the_elemental_lord",
                "fiery_burst",
                "flamestrike",
                "heavy_strike",
            ],
        ),
        ("baelgar", 54, &["magma_splash"]),
    ];
    for (slug, level, abilities) in bosses {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
        let list = &db.by_id(&c.gambits).unwrap().gambits;
        let used: Vec<&str> = list
            .iter()
            .filter_map(|g| match &g.ability {
                AbilityRef::Ability(a) => a.as_str().strip_prefix("ability:creature."),
                _ => None,
            })
            .collect();
        assert_eq!(used, abilities, "{slug}'s gambits");
        // Bael'Gar's second mechanic is his Spawn wave, an opening aura on his pack (I53.9).
        if slug != "baelgar" {
            assert!(used.len() >= 2, "{slug} has two mechanics (spec 13 §7.3)");
        }
        assert!(
            matches!(
                list.last().map(|g| &g.ability),
                Some(AbilityRef::BasicAttack)
            ),
            "{slug}'s basic attack is last"
        );
    }
    // The once-below-N % rules: Gorosh's Bloodlust and Grizzle's Frenzy at 51 %, Grebmar's
    // Bloodlust and Verek's Enrage at 30 %, Fineous' Holy Light at 60 % and 40 % and his Seal
    // of Reckoning at 20 %, each with a cooldown no fight outlasts.
    for (slug, ability, bp) in [
        (
            "gorosh_the_dervish",
            "ability:creature.lasting_bloodlust",
            5100,
        ),
        ("grizzle", "ability:creature.enrage", 5100),
        (
            "houndmaster_grebmar",
            "ability:creature.lasting_bloodlust",
            3000,
        ),
        ("verek", "ability:creature.enrage", 3000),
        (
            "fineous_darkvire",
            "ability:creature.fineous_holy_light_60",
            6000,
        ),
        (
            "fineous_darkvire",
            "ability:creature.fineous_holy_light_40",
            4000,
        ),
        (
            "fineous_darkvire",
            "ability:creature.seal_of_reckoning",
            2000,
        ),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits.iter().any(|g| matches!(
                g.condition,
                Condition::SelfHpBelowBp { bp: b } if b == bp
            ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not cast {ability} below {bp} bp"
        );
        let cd = db
            .by_id(&AbilityId::new(ability).unwrap())
            .unwrap()
            .cooldown_ticks;
        assert!(cd >= 18000, "{ability} recasts in a fight ({cd} ticks)");
    }
    let wound = db
        .by_id(&AuraId::new("aura:creature.mortal_strike").unwrap())
        .unwrap();
    assert!(
        wound
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::HealingTaken { bp: -5000 })),
        "Mortal Strike does not halve healing taken"
    );
    let spawn = creature("spawn_of_baelgar");
    assert_eq!(spawn.classification, Classification::Normal);
    assert_eq!(spawn.level, [49, 50]);
}

// [DGN-001] Spec 14 §16.3: the Blackrock Depths Upper City's first seven boss units (General
// Angerforge, Golem Lord Argelmach, Ribbly Screwspigot, Hurley Blackbreath, Plugger
// Spazzring, Phalanx and Ambassador Flamelash) are `Boss` at their dump levels (Angerforge,
// Argelmach and Flamelash 57), with their gambit lists in order, two mechanics or more each
// and the basic attack last; Angerforge's and Hurley's enrages are fight-long below 30 %,
// Phalanx's volley comes below 51 %, Flamelash's Burning Spirit stacks to 5; the Cronies are
// `Elite` adds (issue #53, I53.10; `brdu_bosses_part_2_follow_spec_14` has the rest).
#[test]
fn brdu_bosses_follow_spec_14() {
    use idle_content::id::{AbilityId, AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let bosses: [(&str, u8, &[&str]); 7] = [
        ("general_angerforge", 57, &["enrage", "sunder_armor"]),
        (
            "golem_lord_argelmach",
            57,
            &["lightning_shield", "chain_lightning", "shock"],
        ),
        ("ribbly_screwspigot", 53, &["hamstring", "strike"]),
        ("hurley_blackbreath", 55, &["enrage", "flame_breath"]),
        (
            "plugger_spazzring",
            55,
            &["demon_armor", "curse_of_tongues", "immolate", "shadow_bolt"],
        ),
        (
            "phalanx",
            55,
            &["fireball_volley", "thunderclap", "heavy_strike"],
        ),
        (
            "ambassador_flamelash",
            57,
            &["burning_spirit", "fire_blast"],
        ),
    ];
    for (slug, level, abilities) in bosses {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
        let list = &db.by_id(&c.gambits).unwrap().gambits;
        let used: Vec<&str> = list
            .iter()
            .filter_map(|g| match &g.ability {
                AbilityRef::Ability(a) => a.as_str().strip_prefix("ability:creature."),
                _ => None,
            })
            .collect();
        assert_eq!(used, abilities, "{slug}'s gambits");
        assert!(used.len() >= 2, "{slug} has two mechanics (spec 13 §7.3)");
        assert!(
            matches!(
                list.last().map(|g| &g.ability),
                Some(AbilityRef::BasicAttack)
            ),
            "{slug}'s basic attack is last"
        );
    }
    // Angerforge's Flurry and Enrage and Hurley's Drunken Rage once below 30 %, fight-long;
    // Phalanx's Fireball Volley below 51 % on its own cooldown.
    for (slug, ability, bp, fight_long) in [
        ("general_angerforge", "ability:creature.enrage", 3000, true),
        ("hurley_blackbreath", "ability:creature.enrage", 3000, true),
        ("phalanx", "ability:creature.fireball_volley", 5100, false),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits.iter().any(|g| matches!(
                g.condition,
                Condition::SelfHpBelowBp { bp: b } if b == bp
            ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not cast {ability} below {bp} bp"
        );
        let cd = db
            .by_id(&AbilityId::new(ability).unwrap())
            .unwrap()
            .cooldown_ticks;
        assert_eq!(cd >= 18000, fight_long, "{ability}'s cooldown ({cd} ticks)");
    }
    let spirit = db
        .by_id(&AuraId::new("aura:creature.burning_spirit").unwrap())
        .unwrap();
    assert_eq!(spirit.max_stacks, 5, "Burning Spirit stacks to 5");
    assert!(
        spirit
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::DamageDone { bp: 1000, .. })),
        "Burning Spirit is not +10 % damage done a stack"
    );
    for (slug, abilities) in [
        ("ribblys_crony", ["eviscerate", "sinister_strike"]),
        ("blackbreath_crony", ["rupture", "sinister_strike"]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        let used: Vec<&str> = db
            .by_id(&c.gambits)
            .unwrap()
            .gambits
            .iter()
            .filter_map(|g| match &g.ability {
                AbilityRef::Ability(a) => a.as_str().strip_prefix("ability:creature."),
                _ => None,
            })
            .collect();
        assert_eq!(used, abilities, "{slug}'s gambits");
    }
    assert_eq!(creature("ribblys_crony").level, [48, 52]);
    assert_eq!(creature("blackbreath_crony").level, [53, 53]);
}

// [DGN-001] [PROG-062] Spec 14 §16.3: the Upper City's other ten boss units (the Seven's six
// brothers, Doom'rel, Magmus, Emperor Dagran Thaurissan 59 and Princess Moira 58) are `Boss`
// at their dump levels, with their gambit lists in order, two mechanics or more each and the
// basic attack last; Gloom'rel's enrage is fight-long below 30 %, Magmus' War Stomp comes below
// 51 %, Vile'rel and Moira heal the most wounded ally, the Hand of Thaurissan stuns. The
// brothers have no loot; Doom'rel's authored table is the Chest of the Seven, one pick from
// each group of four Rares (issue #53, I53.11).
#[test]
fn brdu_bosses_part_2_follow_spec_14() {
    use idle_content::abilities::UnitFlag;
    use idle_content::combat::TargetSelector;
    use idle_content::id::{AuraId, CreatureId, LootId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    let bosses: [(&str, u8, &[&str]); 10] = [
        ("angerrel", 55, &["improved_blocking", "sunder_armor"]),
        ("seethrel", 56, &["frost_nova", "frostbolt"]),
        ("doperel", 56, &["gouge", "backstab", "sinister_strike"]),
        ("gloomrel", 56, &["enrage", "mortal_strike", "cleave"]),
        (
            "vilerel",
            56,
            &["abbot_heal", "power_word_shield", "mind_blast"],
        ),
        ("haterel", 55, &["mana_burn", "shadow_bolt"]),
        (
            "doomrel",
            57,
            &["curse_of_weakness", "shadow_bolt_volley", "immolate"],
        ),
        ("magmus", 57, &["war_stomp", "fiery_burst"]),
        (
            "emperor_dagran_thaurissan",
            59,
            &["hand_of_thaurissan", "avatar_of_flame", "heavy_strike"],
        ),
        (
            "princess_moira_bronzebeard",
            58,
            &["abbot_heal", "shadow_word_pain", "mind_blast", "holy_smite"],
        ),
    ];
    for (slug, level, abilities) in bosses {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [level, level], "{slug}");
        let list = &db.by_id(&c.gambits).unwrap().gambits;
        let used: Vec<&str> = list
            .iter()
            .filter_map(|g| match &g.ability {
                AbilityRef::Ability(a) => a.as_str().strip_prefix("ability:creature."),
                _ => None,
            })
            .collect();
        assert_eq!(used, abilities, "{slug}'s gambits");
        assert!(used.len() >= 2, "{slug} has two mechanics (spec 13 §7.3)");
        assert!(
            matches!(
                list.last().map(|g| &g.ability),
                Some(AbilityRef::BasicAttack)
            ),
            "{slug}'s basic attack is last"
        );
    }
    for (slug, bp) in [("gloomrel", 3000), ("magmus", 5100)] {
        assert!(
            db.by_id(&creature(slug).gambits)
                .unwrap()
                .gambits
                .iter()
                .any(|g| matches!(g.condition, Condition::SelfHpBelowBp { bp: b } if b == bp)),
            "{slug} has no rule below {bp} bp"
        );
    }
    for slug in ["vilerel", "princess_moira_bronzebeard"] {
        assert!(
            db.by_id(&creature(slug).gambits)
                .unwrap()
                .gambits
                .iter()
                .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.abbot_heal")
                    && matches!(g.target, TargetSelector::LowestHpAlly)),
            "{slug} does not heal the most wounded ally"
        );
    }
    let hand = db
        .by_id(&AuraId::new("aura:creature.hand_of_thaurissan").unwrap())
        .unwrap();
    assert!(
        hand.modifiers.iter().any(|m| matches!(
            m,
            Modifier::Flag {
                flag: UnitFlag::Stunned
            }
        )),
        "Hand of Thaurissan does not stun"
    );
    for slug in [
        "angerrel", "seethrel", "doperel", "gloomrel", "vilerel", "haterel",
    ] {
        assert!(
            creature(slug).loot.is_none(),
            "{slug} has no loot (`loot_id` 0)"
        );
    }
    let doomrel = creature("doomrel");
    assert_eq!(
        doomrel.loot.as_ref().map(|l| l.as_str()),
        Some("loot:doomrel")
    );
    let chest = db.by_id(&LootId::new("loot:doomrel").unwrap()).unwrap();
    let group = |n: u8| -> Vec<&str> {
        chest
            .entries
            .iter()
            .filter(|e| e.group == n)
            .filter_map(|e| e.item.as_ref().map(|i| i.as_str()))
            .collect()
    };
    assert_eq!(
        group(1),
        [
            "item:wraith_scythe",
            "item:the_hammer_of_grace",
            "item:deathdealer_breastplate",
            "item:haunting_specter_leggings"
        ]
    );
    assert_eq!(
        group(2),
        [
            "item:impervious_giant",
            "item:blood_etched_blade",
            "item:ghostshroud",
            "item:legplates_of_the_eternal_guardian"
        ]
    );
    assert_eq!(
        chest.entries.len(),
        8,
        "the chest's eight Rares and nothing else"
    );
}

/// A generated spawns file's spawn ids, each with the creature entries it can hold.
fn generated_spawns(slug: &str) -> BTreeMap<String, BTreeSet<i64>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../content/base/generated/spawns/{slug}.json"));
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let creatures = s["creatures"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_i64().unwrap())
                .collect();
            (s["id"].as_str().unwrap().to_owned(), creatures)
        })
        .collect()
}

// [DGN-072] Spec 14 §3.2, §15, §16: map 230's spawns split between the two Blackrock Depths
// parts. The two generated spawns files share no spawn id, and every boss with a spawn row
// (Ribbly's Cronies counted with him) is in its own part's file only (issue #53, I53.5).
#[test]
fn brd_parts_split_map_230() {
    let lower = generated_spawns("blackrock_depths_detention_block");
    let upper = generated_spawns("blackrock_depths_upper_city");
    assert!(!lower.is_empty() && !upper.is_empty());
    let shared: Vec<&String> = lower.keys().filter(|id| upper.contains_key(*id)).collect();
    assert!(shared.is_empty(), "spawns in both parts: {shared:?}");
    let holds = |part: &BTreeMap<String, BTreeSet<i64>>, entry: i64| {
        part.values().any(|creatures| creatures.contains(&entry))
    };
    // Gerstahn, Roccor, Grebmar, Loregrain, Stilgiss, Verek, Fineous, Incendius, Bael'Gar.
    let lower_bosses = [9018, 9025, 9319, 9024, 9041, 9042, 9056, 9017, 9016];
    // Angerforge, Argelmach, Ribbly and his Crony, Plugger, Phalanx, Flamelash, the Seven,
    // Magmus, the Emperor, Moira. Hurley has no spawn row (he comes with his keg).
    let upper_bosses = [
        9033, 8983, 9543, 10043, 9499, 9502, 9156, 9034, 9035, 9036, 9037, 9038, 9039, 9040, 9938,
        9019, 8929,
    ];
    for entry in lower_bosses {
        assert!(holds(&lower, entry), "{entry} not in the Detention Block");
        assert!(!holds(&upper, entry), "{entry} in the Upper City");
    }
    for entry in upper_bosses {
        assert!(holds(&upper, entry), "{entry} not in the Upper City");
        assert!(!holds(&lower, entry), "{entry} in the Detention Block");
    }
}

// [DGN-072] [DGN-083] Spec 14 §3.2, §17, §18: map 229's spawns split between Lower and Upper
// Blackrock Spire at the Dragonspine Door. The two generated spawns files share no spawn id, and
// every boss with a spawn row is in its own part's file only (issue #54, I54.2).
#[test]
fn brs_parts_split_map_229() {
    let lower = generated_spawns("blackrock_spire_lower");
    let upper = generated_spawns("blackrock_spire_upper");
    assert!(!lower.is_empty() && !upper.is_empty());
    let shared: Vec<&String> = lower.keys().filter(|id| upper.contains_key(*id)).collect();
    assert!(shared.is_empty(), "spawns in both parts: {shared:?}");
    let holds = |part: &BTreeMap<String, BTreeSet<i64>>, entry: i64| {
        part.values().any(|creatures| creatures.contains(&entry))
    };
    // Omokk, Vosh'gajin, Voone, Smolderweb, Zigris, Halycon, Wyrmthalak. Gizrul has no spawn
    // row (he comes when Halycon dies).
    let lower_bosses = [9196, 9236, 9237, 10596, 9736, 10220, 9568];
    // Emberseer, Goraluk, Rend, The Beast, Drakkisath. Solakar and Gyth have no spawn row.
    let upper_bosses = [9816, 10899, 10429, 10430, 10363];
    for entry in lower_bosses {
        assert!(holds(&lower, entry), "{entry} not in Lower Blackrock Spire");
        assert!(!holds(&upper, entry), "{entry} in Upper Blackrock Spire");
    }
    for entry in upper_bosses {
        assert!(holds(&upper, entry), "{entry} not in Upper Blackrock Spire");
        assert!(!holds(&lower, entry), "{entry} in Lower Blackrock Spire");
    }
}

// [DGN-072] [DGN-091] Spec 14 §3.2, §19-§21: map 429's spawns split between Dire Maul's three
// wings by three 2D boxes. The three generated spawns files share no spawn id, and every boss
// with a spawn row is in its own wing's file only (issue #55, I55.2).
#[test]
fn dire_maul_wings_split_map_429() {
    let wings = [
        (
            "dire_maul_east",
            // Pusillin, Zevrim, Hydrospawn, Lethtendris, Pimgib, Alzzin. The Hydrolings have no
            // spawn row.
            vec![14354, 11490, 13280, 14327, 14349, 11492],
        ),
        (
            "dire_maul_west",
            // Tendris, Illyanna, Ferra, Kalendris, Immol'thar, Tortheldrin.
            vec![11489, 11488, 14308, 11487, 11496, 11486],
        ),
        (
            "dire_maul_north",
            // Mol'dar, Kreeg, Fengus, Slip'kik, Kromcrush, King Gordok, Cho'Rush.
            vec![14326, 14322, 14321, 14323, 14325, 11501, 14324],
        ),
    ];
    let files: Vec<_> = wings
        .iter()
        .map(|(slug, _)| generated_spawns(slug))
        .collect();
    for (i, a) in files.iter().enumerate() {
        assert!(!a.is_empty(), "{} has no spawns", wings[i].0);
        for (j, b) in files.iter().enumerate().skip(i + 1) {
            let shared: Vec<&String> = a.keys().filter(|id| b.contains_key(*id)).collect();
            assert!(
                shared.is_empty(),
                "spawns in {} and {}: {shared:?}",
                wings[i].0,
                wings[j].0
            );
        }
    }
    for (i, (slug, bosses)) in wings.iter().enumerate() {
        for entry in bosses {
            for (j, file) in files.iter().enumerate() {
                let held = file.values().any(|creatures| creatures.contains(entry));
                assert_eq!(held, i == j, "{entry} of {slug} in {}: {held}", wings[j].0);
            }
        }
    }
}

// [DGN-072] [DGN-107] Spec 14 §3.2, §23-§24: map 329's spawns split between Stratholme's two
// parts by their 2D boxes (the Main Gate's one, the Service Entrance's two: Elders' Square and
// everything east of x 3770). The two generated spawns files share no spawn id, and every boss
// with a spawn row is in its own part's file only (issue #57, I57.2).
#[test]
fn stratholme_parts_split_map_329() {
    let parts = [
        (
            "stratholme_main_gate",
            // Hearthsinger (four rows), Malor, Willey, Galford, Dathrohan. The Unforgiven, Timmy,
            // Balnazzar and the Crimson Riflemen have no spawn row.
            vec![10558, 11032, 10997, 10811, 10812],
        ),
        (
            "stratholme_service_entrance",
            // Barthilas, Anastari, Nerub'enkan, Maleki, Rivendare. Ramstein has no spawn row.
            vec![10435, 10436, 10437, 10438, 10440],
        ),
    ];
    let files: Vec<_> = parts
        .iter()
        .map(|(slug, _)| generated_spawns(slug))
        .collect();
    assert!(!files[0].is_empty() && !files[1].is_empty());
    let shared: Vec<&String> = files[0]
        .keys()
        .filter(|id| files[1].contains_key(*id))
        .collect();
    assert!(shared.is_empty(), "spawns in both parts: {shared:?}");
    for (i, (slug, bosses)) in parts.iter().enumerate() {
        for entry in bosses {
            for (j, file) in files.iter().enumerate() {
                let held = file.values().any(|creatures| creatures.contains(entry));
                assert_eq!(held, i == j, "{entry} of {slug} in {}: {held}", parts[j].0);
            }
        }
    }
}

// [DGN-001] Spec 14 §19.2, §19.3: Dire Maul: East's Warpwood plants (8 trash creatures), the
// Wildspawn Imp, Pusillin and Alzzin the Wildshaper are exported at their dump levels, elite,
// normal or boss as the spec ranks them; the new shared abilities are on their kits, and Alzzin
// takes his Dire Wolf Form once below 50 % health (issue #55, I55.2).
#[test]
fn dme_plants_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("whip_lasher", Classification::Normal, [54, 54]),
        ("death_lash", Classification::Elite, [57, 58]),
        ("phase_lasher", Classification::Elite, [54, 55]),
        ("fel_lash", Classification::Elite, [56, 56]),
        ("warpwood_crusher", Classification::Elite, [56, 56]),
        ("warpwood_stomper", Classification::Elite, [57, 58]),
        ("warpwood_guardian", Classification::Elite, [57, 58]),
        ("warpwood_treant", Classification::Elite, [54, 55]),
        ("wildspawn_imp", Classification::Normal, [56, 56]),
        ("pusillin", Classification::Boss, [57, 57]),
        ("alzzin_the_wildshaper", Classification::Boss, [58, 58]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let uses = |slug: &str, ability: &str| {
        db.by_id(&creature(slug).gambits)
            .unwrap()
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("whip_lasher", "ability:creature.lash_of_pain"),
        ("warpwood_guardian", "ability:creature.regrowth"),
        ("alzzin_the_wildshaper", "ability:creature.wither"),
        ("alzzin_the_wildshaper", "ability:creature.alzzin_mangle"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let alzzin = db
        .by_id(&creature("alzzin_the_wildshaper").gambits)
        .unwrap();
    assert!(
        alzzin.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::SelfHpBelowBp { bp: 5000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.alzzin_wolf_form")),
        "Alzzin does not take his wolf form at 50 %"
    );
}

// [DGN-001] Spec 14 §19.2, §19.3: Dire Maul: East's Wildspawn satyrs (6 trash creatures),
// Zevrim Thornhoof, Hydrospawn and his Hydroling, Lethtendris and Pimgib are exported at their
// dump levels, elite, normal or boss as the spec ranks them; the new abilities are on their kits,
// Pimgib enlarges once below 50 % health, and the frost-school Hydrospawn and Hydroling swing the
// new shared frost melee (issue #55, I55.3).
#[test]
fn dme_satyrs_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("wildspawn_satyr", Classification::Elite, [55, 56]),
        ("wildspawn_felsworn", Classification::Elite, [55, 56]),
        ("wildspawn_betrayer", Classification::Elite, [55, 56]),
        ("wildspawn_hellcaller", Classification::Elite, [56, 57]),
        ("wildspawn_rogue", Classification::Elite, [56, 57]),
        ("wildspawn_shadowstalker", Classification::Elite, [56, 56]),
        ("zevrim_thornhoof", Classification::Boss, [56, 57]),
        ("hydrospawn", Classification::Boss, [57, 57]),
        ("hydroling", Classification::Normal, [57, 57]),
        ("lethtendris", Classification::Boss, [57, 57]),
        ("pimgib", Classification::Boss, [56, 56]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let uses = |slug: &str, ability: &str| {
        db.by_id(&creature(slug).gambits)
            .unwrap()
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("wildspawn_betrayer", "ability:creature.shadow_shot"),
        ("wildspawn_felsworn", "ability:creature.terrify"),
        ("zevrim_thornhoof", "ability:creature.zevrim_sacrifice"),
        ("zevrim_thornhoof", "ability:creature.zevrim_intense_pain"),
        ("hydrospawn", "ability:creature.massive_geyser"),
        ("hydrospawn", "ability:creature.hydrospawn_riptide"),
        ("lethtendris", "ability:creature.lethtendris_void_bolt"),
        ("lethtendris", "ability:creature.curse_of_thorns"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let pimgib = db.by_id(&creature("pimgib").gambits).unwrap();
    assert!(
        pimgib.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::SelfHpBelowBp { bp: 5000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.pimgib_enlarge")),
        "Pimgib does not enlarge at 50 %"
    );
    for slug in ["hydrospawn", "hydroling"] {
        assert_eq!(
            creature(slug).basic_attack.as_str(),
            "ability:creature.frost_melee",
            "{slug}"
        );
    }
}

// [DGN-001] Spec 14 §20.2, §20.3: Dire Maul: West's gardens (Petrified Treant, Petrified
// Guardian, Ironbark Protector), the arcane elementals of Immol'thar's prison (issue #55 D4 (a))
// and Tendris Warpwood are exported at their dump levels, elite, normal or boss as the spec ranks
// them; the new abilities are on their kits, the Treant hardens its skin once below 50 % health,
// and the arcane-school elementals swing the new shared arcane melee (issue #55, I55.5).
#[test]
fn dmw_gardens_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("petrified_treant", Classification::Elite, [57, 59]),
        ("petrified_guardian", Classification::Elite, [57, 59]),
        ("ironbark_protector", Classification::Elite, [57, 59]),
        ("arcane_aberration", Classification::Elite, [59, 60]),
        ("mana_remnant", Classification::Elite, [57, 59]),
        ("residual_monstrosity", Classification::Elite, [59, 60]),
        ("arcane_torrent", Classification::Elite, [59, 60]),
        ("arcane_feedback", Classification::Normal, [59, 60]),
        ("tendris_warpwood", Classification::Boss, [59, 60]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let uses = |slug: &str, ability: &str| {
        db.by_id(&creature(slug).gambits)
            .unwrap()
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("petrified_guardian", "ability:creature.thorns"),
        ("petrified_guardian", "ability:creature.regrowth"),
        ("ironbark_protector", "ability:creature.entangling_roots"),
        (
            "residual_monstrosity",
            "ability:creature.residual_arcane_blast",
        ),
        ("arcane_torrent", "ability:creature.lightning_cloud"),
        ("arcane_torrent", "ability:creature.forked_lightning"),
        ("arcane_feedback", "ability:creature.lightning_shield"),
        ("tendris_warpwood", "ability:creature.tendris_entangle"),
        (
            "tendris_warpwood",
            "ability:creature.tendris_grasping_vines",
        ),
        ("tendris_warpwood", "ability:creature.uppercut"),
        ("tendris_warpwood", "ability:creature.trample"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let treant = db.by_id(&creature("petrified_treant").gambits).unwrap();
    assert!(
        treant.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::SelfHpBelowBp { bp: 5000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.harden_skin")),
        "the Petrified Treant does not harden its skin at 50 %"
    );
    for slug in [
        "arcane_aberration",
        "mana_remnant",
        "residual_monstrosity",
        "arcane_torrent",
        "arcane_feedback",
    ] {
        assert_eq!(
            creature(slug).basic_attack.as_str(),
            "ability:creature.arcane_melee",
            "{slug}"
        );
    }
}

// [DGN-001] Spec 14 §20.2: Dire Maul: West's Highborne court (the Eldreth ghosts and the
// Highborne dead) is exported at its dump levels, elite or normal as the spec ranks it, and
// each kit uses the abilities §20.2 gives it: the casters' spells, the Spectre's heal and the
// Darter's shield on a wounded ally, the Seether's Crimson Fury and its Enrage once below 30 %
// health (issue #55, I55.6).
#[test]
fn dmw_court_follows_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("eldreth_seether", Classification::Elite, [58, 59]),
        ("eldreth_sorcerer", Classification::Elite, [58, 59]),
        ("eldreth_spectre", Classification::Elite, [58, 59]),
        ("eldreth_apparition", Classification::Elite, [57, 58]),
        ("eldreth_spirit", Classification::Elite, [57, 58]),
        ("eldreth_phantasm", Classification::Elite, [58, 59]),
        ("eldreth_darter", Classification::Elite, [58, 59]),
        ("skeletal_highborne", Classification::Normal, [57, 58]),
        ("rotting_highborne", Classification::Normal, [58, 59]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let uses = |slug: &str, ability: &str| {
        db.by_id(&creature(slug).gambits)
            .unwrap()
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("eldreth_seether", "ability:creature.crimson_fury"),
        ("eldreth_sorcerer", "ability:creature.polymorph"),
        ("eldreth_sorcerer", "ability:creature.starshards"),
        ("eldreth_sorcerer", "ability:creature.chain_lightning"),
        ("eldreth_spectre", "ability:creature.dark_offering"),
        ("eldreth_apparition", "ability:creature.cone_of_cold"),
        ("eldreth_apparition", "ability:creature.chains_of_ice"),
        ("eldreth_apparition", "ability:creature.frostbolt"),
        ("eldreth_apparition", "ability:creature.frost_armor"),
        ("eldreth_spirit", "ability:creature.ribbon_of_souls"),
        ("eldreth_spirit", "ability:creature.psychic_scream"),
        ("eldreth_phantasm", "ability:creature.shrink"),
        ("eldreth_phantasm", "ability:creature.call_of_the_grave"),
        ("eldreth_darter", "ability:creature.mana_burn"),
        ("eldreth_darter", "ability:creature.power_word_shield"),
        ("skeletal_highborne", "ability:creature.sunder_armor"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let seether = db.by_id(&creature("eldreth_seether").gambits).unwrap();
    assert!(
        seether.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::SelfHpBelowBp { bp: 3000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.enrage")),
        "the Eldreth Seether does not enrage at 30 %"
    );
}

// [DGN-001] Spec 14 §20.3: Dire Maul: West's bosses (Illyanna Ravenoak with Ferra, Magister
// Kalendris, Immol'thar with his Eyes, Prince Tortheldrin) are exported at their dump levels and
// ranks, Ferra `Elite` and the Eyes `Normal`; each kit uses the abilities §20.3 gives it, and
// Kalendris' Shadowform (60 %) and Immol'thar's Enrage (30 %) are `self_hp_below_bp` rules. The
// Eyes carry no loot table, and Ferra's drops no item (issue #55, I55.7).
#[test]
fn dmw_bosses_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("illyanna_ravenoak", Classification::Boss, [60, 60]),
        ("ferra", Classification::Elite, [60, 60]),
        ("magister_kalendris", Classification::Boss, [59, 60]),
        ("immolthar", Classification::Boss, [61, 61]),
        ("eye_of_immolthar", Classification::Normal, [59, 59]),
        ("prince_tortheldrin", Classification::Boss, [60, 61]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    assert!(
        creature("eye_of_immolthar").loot.is_none(),
        "the Eyes have no loot table"
    );
    let ferra = db.by_id(creature("ferra").loot.as_ref().unwrap()).unwrap();
    assert!(ferra.entries.is_empty(), "Ferra's table drops an item");
    let uses = |slug: &str, ability: &str| {
        db.by_id(&creature(slug).gambits)
            .unwrap()
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("illyanna_ravenoak", "ability:creature.volley"),
        ("illyanna_ravenoak", "ability:creature.multi_shot"),
        ("illyanna_ravenoak", "ability:creature.immolation_trap"),
        ("ferra", "ability:creature.charge"),
        ("ferra", "ability:creature.maul"),
        ("magister_kalendris", "ability:creature.mind_blast"),
        ("magister_kalendris", "ability:creature.mind_flay"),
        ("magister_kalendris", "ability:creature.dominate_mind"),
        ("magister_kalendris", "ability:creature.shadow_word_pain"),
        ("immolthar", "ability:creature.trample"),
        ("immolthar", "ability:creature.infected_bite"),
        ("eye_of_immolthar", "ability:creature.eye_of_immolthar"),
        ("prince_tortheldrin", "ability:creature.whirlwind"),
        (
            "prince_tortheldrin",
            "ability:creature.tortheldrin_arcane_blast",
        ),
        ("prince_tortheldrin", "ability:creature.counterspell"),
        ("prince_tortheldrin", "ability:creature.thrash"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    for (slug, bp, ability) in [
        (
            "magister_kalendris",
            6000,
            "ability:creature.kalendris_shadowform",
        ),
        ("immolthar", 3000, "ability:creature.enrage"),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits.iter().any(
                |g| matches!(g.condition, Condition::SelfHpBelowBp { bp: b } if b == bp)
                    && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
            ),
            "{slug} does not use {ability} below {bp} bp"
        );
    }
}

// [DGN-001] Spec 14 §21.2, §21.3: Dire Maul: North's Gordok (the Commons' Brutes, Mage-Lords,
// Mastiffs and Carrion Swarmers, the halls' Warlocks, Reavers and Captains), Guard Mol'dar and
// Stomper Kreeg are exported at their dump levels, elite, normal or boss as the spec ranks them;
// each kit uses the abilities §21.2/§21.3 give it, and the health marks hold: the Brute's Enrage
// at 30 % and Backhand at 15 %, the Mage-Lord's Bloodlust at 30 %, Mol'dar's Enrage at 30 %, and
// Kreeg's Enrage at 30 %, War Stomp at 50 % and Drunken Rage at 15 % (issue #55, I55.9).
#[test]
fn dmn_commons_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("gordok_brute", Classification::Elite, [57, 58]),
        ("gordok_mage_lord", Classification::Elite, [57, 58]),
        ("gordok_mastiff", Classification::Normal, [57, 59]),
        ("carrion_swarmer", Classification::Normal, [57, 58]),
        ("gordok_warlock", Classification::Elite, [59, 60]),
        ("gordok_reaver", Classification::Elite, [58, 59]),
        ("gordok_captain", Classification::Elite, [59, 60]),
        ("guard_moldar", Classification::Boss, [58, 59]),
        ("stomper_kreeg", Classification::Boss, [59, 59]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    let uses = |slug: &str, ability: &str| {
        gambits(slug)
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, abilities) in [
        ("gordok_brute", &["pummel", "uppercut"][..]),
        (
            "gordok_mage_lord",
            &["polymorph", "flamestrike", "fire_blast", "frostbolt"][..],
        ),
        ("gordok_mastiff", &["rend", "tendon_rip"][..]),
        ("carrion_swarmer", &["poison"][..]),
        (
            "gordok_warlock",
            &[
                "demon_armor",
                "banish",
                "curse_of_tongues",
                "immolate",
                "shadow_bolt",
            ][..],
        ),
        (
            "gordok_reaver",
            &["sunder_armor", "mortal_strike", "cleave"][..],
        ),
        (
            "gordok_captain",
            &[
                "demoralizing_shout",
                "terrify",
                "shadow_shock",
                "dark_strike",
            ][..],
        ),
        (
            "guard_moldar",
            &["shield_charge", "knock_away", "shield_bash"][..],
        ),
        ("stomper_kreeg", &["whirlwind", "booze_spit"][..]),
    ] {
        for a in abilities {
            let ability = format!("ability:creature.{a}");
            assert!(uses(slug, &ability), "{slug} does not use {ability}");
        }
    }
    for (slug, ability, bp) in [
        ("gordok_brute", "enrage", 3000),
        ("gordok_brute", "backhand", 1500),
        ("gordok_mage_lord", "ally_bloodlust", 3000),
        ("guard_moldar", "enrage", 3000),
        ("stomper_kreeg", "enrage", 3000),
        ("stomper_kreeg", "war_stomp", 5000),
        ("stomper_kreeg", "drunken_rage", 1500),
    ] {
        let ability = format!("ability:creature.{ability}");
        assert!(
            gambits(slug).gambits.iter().any(
                |g| matches!(g.condition, Condition::SelfHpBelowBp { bp: b } if b == bp)
                    && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
            ),
            "{slug} does not use {ability} below {bp} bp"
        );
    }
}

// [DGN-001] Spec 14 §21.3: Dire Maul: North's last five bosses (Guard Fengus, Guard Slip'kik,
// Captain Kromcrush, Cho'Rush the Observer, King Gordok) are exported at their dump levels as
// `Boss` units, and each kit uses the abilities vmangos' scripts give it, as §21.3 records:
// Fengus and Slip'kik differ from Mol'dar (Fengus Strike without Shield Charge, Slip'kik both),
// both enrage at 30 %, Kromcrush casts Retaliation once below 25 %, King Gordok stamps below
// 50 %, and Cho'Rush heals and shields the most wounded ally, which reaches the king. The Gordok
// Reavers of Kromcrush's wave never reach his one-pick items (issue #55, I55.10).
#[test]
fn dmn_bosses_follow_spec_14() {
    use idle_content::combat::{Condition, TargetSelector};
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level) in [
        ("guard_fengus", [59, 59]),
        ("guard_slipkik", [59, 59]),
        ("captain_kromcrush", [61, 61]),
        ("chorush_the_observer", [60, 60]),
        ("king_gordok", [61, 62]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, level, "{slug}");
        assert!(c.loot.is_some(), "{slug} drops nothing");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    let used = |slug: &str| -> Vec<String> {
        gambits(slug)
            .gambits
            .iter()
            .filter_map(|g| match &g.ability {
                AbilityRef::Ability(a) => a
                    .as_str()
                    .strip_prefix("ability:creature.")
                    .map(str::to_owned),
                _ => None,
            })
            .collect()
    };
    for (slug, abilities) in [
        (
            "guard_fengus",
            &["enrage", "strike", "knock_away", "shield_bash"][..],
        ),
        (
            "guard_slipkik",
            &[
                "enrage",
                "shield_charge",
                "strike",
                "knock_away",
                "shield_bash",
            ][..],
        ),
        (
            "captain_kromcrush",
            &["retaliation", "intimidating_shout", "mortal_cleave"][..],
        ),
        (
            "chorush_the_observer",
            &[
                "whitemane_heal",
                "power_word_shield",
                "psychic_scream",
                "mind_blast",
            ][..],
        ),
        (
            "king_gordok",
            &["war_stomp", "mortal_strike", "sunder_armor"][..],
        ),
    ] {
        assert_eq!(used(slug), abilities, "{slug}'s gambits");
    }
    for (slug, ability, bp) in [
        ("guard_fengus", "enrage", 3000),
        ("guard_slipkik", "enrage", 3000),
        ("captain_kromcrush", "retaliation", 2500),
        ("king_gordok", "war_stomp", 5000),
    ] {
        let ability = format!("ability:creature.{ability}");
        assert!(
            gambits(slug).gambits.iter().any(
                |g| matches!(g.condition, Condition::SelfHpBelowBp { bp: b } if b == bp)
                    && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
            ),
            "{slug} does not use {ability} below {bp} bp"
        );
    }
    for ability in ["whitemane_heal", "power_word_shield"] {
        let ability = format!("ability:creature.{ability}");
        assert!(
            gambits("chorush_the_observer")
                .gambits
                .iter()
                .any(|g| matches!(
                    &g.ability,
                    AbilityRef::Ability(a) if a.as_str() == ability
                ) && matches!(g.target, TargetSelector::LowestHpAlly)),
            "Cho'Rush does not cast {ability} on the most wounded ally"
        );
    }
    let mut picks = BTreeSet::new();
    reached_items(
        &db,
        creature("captain_kromcrush").loot.as_ref().unwrap(),
        true,
        &mut picks,
    );
    assert!(!picks.is_empty(), "Kromcrush has no one-pick items");
    let mut reaver = BTreeSet::new();
    reached_items(
        &db,
        creature("gordok_reaver").loot.as_ref().unwrap(),
        false,
        &mut reaver,
    );
    let shared: Vec<&String> = reaver.intersection(&picks).collect();
    assert!(
        shared.is_empty(),
        "the Gordok Reaver carries Kromcrush's picks {shared:?}"
    );
}

// [DGN-001] Spec 14 §22.2: Scholomance's upper halls (the Neophytes, Acolytes, Adepts,
// Necromancers, Necrolytes and Dark Summoners, the Spectral Tutors and Researchers, the Risen
// Guards) are exported elite at their dump levels; each kit uses the abilities §22.2 gives it,
// the Acolyte takes Shadowform at the pull and heals a wounded ally below 50 %, the Necrolyte
// shields itself, and the Necromancer's Call of the Grave waits for 30 % (issue #56, I56.2).
#[test]
fn scholo_upper_halls_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level) in [
        ("scholomance_neophyte", [57, 58]),
        ("scholomance_acolyte", [57, 58]),
        ("scholomance_adept", [58, 59]),
        ("scholomance_necromancer", [58, 59]),
        ("scholomance_necrolyte", [57, 58]),
        ("scholomance_dark_summoner", [58, 59]),
        ("spectral_tutor", [58, 60]),
        ("spectral_researcher", [58, 60]),
        ("risen_guard", [57, 59]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    let rule = |slug: &str, ability: &str| {
        let ability = format!("ability:creature.{ability}");
        gambits(slug)
            .gambits
            .iter()
            .find(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
            .unwrap_or_else(|| panic!("{slug} does not use {ability}"))
    };
    for (slug, abilities) in [
        ("scholomance_neophyte", &["mind_flay", "shadow_bolt"][..]),
        (
            "scholomance_acolyte",
            &[
                "shadowform",
                "whitemane_heal",
                "mana_burn",
                "mind_flay",
                "cripple",
            ][..],
        ),
        (
            "scholomance_adept",
            &["frost_shock", "cone_of_cold", "frostbolt"][..],
        ),
        (
            "scholomance_necromancer",
            &["call_of_the_grave", "shadow_bolt_volley"][..],
        ),
        (
            "scholomance_necrolyte",
            &["power_word_shield", "shadow_shock", "shadow_bolt"][..],
        ),
        (
            "scholomance_dark_summoner",
            &["curse_of_blood", "shadow_bolt"][..],
        ),
        ("spectral_tutor", &["silence", "mana_burn"][..]),
        ("spectral_researcher", &["wail_of_souls", "mana_burn"][..]),
        ("risen_guard", &["shield_slam", "sunder_armor"][..]),
    ] {
        for a in abilities {
            rule(slug, a);
        }
    }
    assert!(matches!(
        rule("scholomance_necromancer", "call_of_the_grave").condition,
        Condition::SelfHpBelowBp { bp: 3000 }
    ));
    assert!(matches!(
        rule("scholomance_acolyte", "whitemane_heal").condition,
        Condition::AllyHpBelowBp { bp: 5000, .. }
    ));
    for (slug, ability) in [
        ("scholomance_acolyte", "shadowform"),
        ("scholomance_necrolyte", "power_word_shield"),
    ] {
        assert!(
            matches!(
                rule(slug, ability).condition,
                Condition::AuraMissingOn {
                    who: idle_content::combat::ConditionWho::SelfUnit,
                    ..
                }
            ),
            "{slug} casts {ability} on itself when it lacks it"
        );
    }
}

// [DGN-001] Spec 14 §22.2: Scholomance's lower halls (the Reliquary's Risen Aberrations,
// Diseased Ghouls and Reanimated Corpses, the Ossuary's Unstable Corpses, Occultists and
// Splintered Skeletons, the Chamber of Summoning's Plagued Hatchlings, Handlers and Risen
// Constructs) are exported at their dump levels and ranks; each kit uses the abilities §22.2
// gives it, the Ghoul's Disease Cloud and the Occultist's Bone Armor go up at the pull, the
// Construct enrages and the Occultist volleys below 30 %, and the Skeleton only swings (issue
// #56, I56.3).
#[test]
fn scholo_lower_halls_follow_spec_14() {
    use idle_content::combat::ConditionWho;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level) in [
        ("risen_aberration", Classification::Normal, [57, 58]),
        ("diseased_ghoul", Classification::Elite, [58, 59]),
        ("reanimated_corpse", Classification::Normal, [58, 59]),
        ("unstable_corpse", Classification::Normal, [58, 59]),
        ("plagued_hatchling", Classification::Normal, [57, 59]),
        ("scholomance_handler", Classification::Elite, [59, 60]),
        ("risen_construct", Classification::Elite, [58, 61]),
        ("scholomance_occultist", Classification::Elite, [58, 59]),
        ("splintered_skeleton", Classification::Elite, [59, 60]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    let rule = |slug: &str, ability: &str| {
        let ability = format!("ability:creature.{ability}");
        gambits(slug)
            .gambits
            .iter()
            .find(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
            .unwrap_or_else(|| panic!("{slug} does not use {ability}"))
    };
    for (slug, abilities) in [
        ("risen_aberration", &["bloodlust"][..]),
        (
            "diseased_ghoul",
            &["disease_cloud_aura", "infected_wound"][..],
        ),
        ("reanimated_corpse", &["fevered_plague"][..]),
        ("unstable_corpse", &["fevered_plague"][..]),
        ("plagued_hatchling", &["acid_spit"][..]),
        (
            "scholomance_handler",
            &["blast_wave", "cone_of_cold", "knock_away"][..],
        ),
        ("risen_construct", &["enrage", "arcing_smash", "thrash"][..]),
        (
            "scholomance_occultist",
            &["bone_armor", "shadow_bolt_volley", "counterspell"][..],
        ),
    ] {
        for a in abilities {
            rule(slug, a);
        }
    }
    for (slug, ability) in [
        ("risen_construct", "enrage"),
        ("scholomance_occultist", "shadow_bolt_volley"),
    ] {
        assert!(
            matches!(
                rule(slug, ability).condition,
                Condition::SelfHpBelowBp { bp: 3000 }
            ),
            "{slug} casts {ability} below 30 %"
        );
    }
    for (slug, ability) in [
        ("diseased_ghoul", "disease_cloud_aura"),
        ("scholomance_occultist", "bone_armor"),
    ] {
        assert!(
            matches!(
                rule(slug, ability).condition,
                Condition::AuraMissingOn {
                    who: ConditionWho::SelfUnit,
                    ..
                }
            ),
            "{slug} casts {ability} on itself when it lacks it"
        );
    }
    let skeleton = gambits("splintered_skeleton");
    assert!(
        skeleton
            .gambits
            .iter()
            .all(|g| matches!(g.ability, AbilityRef::BasicAttack)),
        "the Splintered Skeleton has no spell"
    );
}

// [DGN-102] Spec 14 §22.3: Scholomance's first bosses. Jandice Barov, Kirtonos the Herald,
// Rattlegore, Marduk Blackpool, Vectus and Ras Frostwhisper are `boss` at their dump levels (Ras
// 62, above the band) and drop their own tables; Jandice's Illusion is a normal add with no loot.
// Each kit uses the abilities §22.3 gives it; Marduk's Defiling Aura and Shadow Shield and Ras'
// Ice Armor go up when they are down, Vectus enrages once below 25 %, and the Defiling Aura puts
// a shadow-damage-taken debuff on the whole party every 2 s (issue #56, I56.4). The Ossuary's six
// and Darkmaster Gandling are `boss` too, each of the six with two mechanics none of the others
// uses; Malicia heals herself when hurt, Krastinov enrages once below 26 %, Gandling keeps his
// Shadow Shield up; Gandling's Risen Guardian is a normal add that never reaches his picks
// (I56.5).
#[test]
fn scholo_bosses_follow_spec_14() {
    use idle_content::abilities::TriggerEvent;
    use idle_content::combat::ConditionWho;
    use idle_content::common::School;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level) in [
        ("jandice_barov", Classification::Boss, [61, 61]),
        (
            "illusion_of_jandice_barov",
            Classification::Normal,
            [61, 61],
        ),
        ("kirtonos_the_herald", Classification::Boss, [60, 60]),
        ("rattlegore", Classification::Boss, [61, 61]),
        ("marduk_blackpool", Classification::Boss, [58, 58]),
        ("vectus", Classification::Boss, [60, 60]),
        ("ras_frostwhisper", Classification::Boss, [62, 62]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
        assert_eq!(
            c.loot.is_some(),
            rank == Classification::Boss,
            "{slug}: bosses drop their own table, the Illusion nothing"
        );
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    let rule = |slug: &str, ability: &str| {
        let ability = format!("ability:creature.{ability}");
        gambits(slug)
            .gambits
            .iter()
            .find(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
            .unwrap_or_else(|| panic!("{slug} does not use {ability}"))
    };
    for (slug, abilities) in [
        ("jandice_barov", &["curse_of_blood", "banish"][..]),
        ("illusion_of_jandice_barov", &["cleave"][..]),
        (
            "kirtonos_the_herald",
            &[
                "shadow_bolt_volley",
                "dominate_mind",
                "wing_flap",
                "disarm",
                "pierce_armor",
                "curse_of_tongues",
            ][..],
        ),
        ("rattlegore", &["war_stomp", "knock_away", "strike"][..]),
        (
            "marduk_blackpool",
            &[
                "defiling_aura",
                "power_word_shield",
                "shadow_bolt_volley",
                "cleave",
            ][..],
        ),
        ("vectus", &["enrage", "flamestrike", "blast_wave"][..]),
        (
            "ras_frostwhisper",
            &[
                "frost_armor",
                "terrify",
                "freeze_solid",
                "frostbolt_volley",
                "frost_nova",
                "frostbolt",
            ][..],
        ),
    ] {
        for a in abilities {
            rule(slug, a);
        }
    }
    assert!(
        matches!(
            rule("vectus", "enrage").condition,
            Condition::SelfHpBelowBp { bp: 2500 }
        ),
        "Vectus enrages below 25 %"
    );
    // I56.5: the Ossuary's six, Gandling and his Risen Guardian.
    let ossuary: [(&str, &[&str]); 6] = [
        (
            "instructor_malicia",
            &["call_of_the_grave", "corruption", "healing_touch", "renew"],
        ),
        (
            "the_ravenian",
            &["trample", "knock_away", "sunder_armor", "cleave"],
        ),
        ("lorekeeper_polkelt", &["fevered_plague", "acid_splash"]),
        ("doctor_theolen_krastinov", &["enrage", "backhand", "rend"]),
        (
            "lady_illucia_barov",
            &["terrify", "silence", "curse_of_agony", "shadow_shock"],
        ),
        ("lord_alexei_barov", &["veil_of_shadow", "immolate"]),
    ];
    let mut seen = BTreeSet::new();
    for (slug, abilities) in ossuary {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Boss, "{slug}");
        assert_eq!(c.level, [60, 60], "{slug}");
        assert!(c.loot.is_some(), "{slug} drops its own table");
        assert!(abilities.len() >= 2, "{slug} has two mechanics");
        for a in abilities {
            rule(slug, a);
            assert!(seen.insert(*a), "{a} is used by two of the Ossuary's six");
        }
    }
    let gandling = creature("darkmaster_gandling");
    assert_eq!(gandling.classification, Classification::Boss);
    assert_eq!(gandling.level, [61, 61]);
    for a in ["power_word_shield", "curse_of_weakness", "arcane_missiles"] {
        rule("darkmaster_gandling", a);
    }
    let guardian = creature("risen_guardian");
    assert_eq!(guardian.classification, Classification::Normal);
    rule("risen_guardian", "shadow_shock");
    let mut picks = BTreeSet::new();
    reached_items(&db, gandling.loot.as_ref().unwrap(), true, &mut picks);
    let mut reached = BTreeSet::new();
    if let Some(loot) = &guardian.loot {
        reached_items(&db, loot, false, &mut reached);
    }
    assert!(
        reached.is_disjoint(&picks),
        "the Risen Guardian reaches Gandling's picks"
    );
    for (slug, ability, bp) in [
        ("doctor_theolen_krastinov", "enrage", 2600),
        ("instructor_malicia", "healing_touch", 5000),
    ] {
        assert!(
            matches!(rule(slug, ability).condition, Condition::SelfHpBelowBp { bp: b } if b == bp),
            "{slug} uses {ability} below {bp} bp"
        );
    }
    for (slug, ability) in [
        ("marduk_blackpool", "defiling_aura"),
        ("marduk_blackpool", "power_word_shield"),
        ("ras_frostwhisper", "frost_armor"),
        ("darkmaster_gandling", "power_word_shield"),
    ] {
        assert!(
            matches!(
                rule(slug, ability).condition,
                Condition::AuraMissingOn {
                    who: ConditionWho::SelfUnit,
                    ..
                }
            ),
            "{slug} casts {ability} on itself when it lacks it"
        );
    }
    let aura = |id: &str| db.by_id(&AuraId::new(id).unwrap()).unwrap();
    let defiling = aura("aura:creature.defiling_aura");
    assert!(
        defiling.triggers.iter().any(|t| {
            matches!(t.on, TriggerEvent::OnTick { every_ticks: 20 })
                && t.effects.iter().any(|e| {
                    matches!(
                        e,
                        Effect::TriggerAbility {
                            on: Who::AllEnemies,
                            ..
                        }
                    )
                })
        }),
        "Defiling Aura does not pulse on the party every 2 s"
    );
    assert!(
        aura("aura:creature.defiling_aura_debuff")
            .modifiers
            .iter()
            .any(|m| matches!(
                m,
                Modifier::DamageTaken {
                    school: Some(School::Shadow),
                    bp
                } if *bp > 0
            )),
        "Defiling Aura does not raise shadow damage taken"
    );
}

// [DGN-001] Spec 14 §23.2, §23.3: Stratholme: Main Gate's street undead (the Skeletal Guardian
// and Berserker normal, as the dump ranks them; the cadavers, Plague Ghoul and citizens elite)
// and its first three bosses, Hearthsinger Forresten, The Unforgiven and Timmy the Cruel, are
// exported at their dump levels; each kit uses the abilities §23.2-§23.3 give it, the Plague
// Ghoul enrages below 30 % and Timmy below 10 %, and the Guardian and The Unforgiven put their
// armour on at the pull (issue #57, I57.2).
#[test]
fn stratmg_streets_follow_spec_14() {
    use idle_content::combat::ConditionWho;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level) in [
        ("skeletal_guardian", Classification::Normal, [55, 56]),
        ("skeletal_berserker", Classification::Normal, [56, 57]),
        ("mangled_cadaver", Classification::Elite, [55, 56]),
        ("ravaged_cadaver", Classification::Elite, [56, 57]),
        ("plague_ghoul", Classification::Elite, [57, 58]),
        ("spectral_citizen", Classification::Elite, [55, 56]),
        ("ghostly_citizen", Classification::Elite, [56, 57]),
        ("hearthsinger_forresten", Classification::Boss, [57, 57]),
        ("the_unforgiven", Classification::Boss, [57, 57]),
        ("timmy_the_cruel", Classification::Boss, [58, 58]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    let rule = |slug: &str, ability: &str| {
        let ability = format!("ability:creature.{ability}");
        gambits(slug)
            .gambits
            .iter()
            .find(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
            .unwrap_or_else(|| panic!("{slug} does not use {ability}"))
    };
    for (slug, abilities) in [
        (
            "skeletal_guardian",
            &[
                "demon_armor",
                "arcane_explosion",
                "arcane_bolt",
                "shadow_bolt",
            ][..],
        ),
        (
            "skeletal_berserker",
            &["demoralizing_shout", "hamstring", "cleave", "strike"][..],
        ),
        ("mangled_cadaver", &["cadaver_worms"][..]),
        ("ravaged_cadaver", &["cadaver_worms", "strike"][..]),
        ("plague_ghoul", &["enrage", "ghoul_plague", "cleave"][..]),
        ("spectral_citizen", &["haunting_spirits"][..]),
        ("ghostly_citizen", &["haunting_spirits"][..]),
        (
            "hearthsinger_forresten",
            &[
                "enchanting_lullaby",
                "multi_shot",
                "demoralizing_shout",
                "shoot",
            ][..],
        ),
        (
            "the_unforgiven",
            &["frost_nova", "frost_armor", "heavy_strike"][..],
        ),
        ("timmy_the_cruel", &["ravenous_claw", "enrage"][..]),
    ] {
        for a in abilities {
            rule(slug, a);
        }
    }
    assert!(matches!(
        rule("plague_ghoul", "enrage").condition,
        Condition::SelfHpBelowBp { bp: 3000 }
    ));
    assert!(matches!(
        rule("timmy_the_cruel", "enrage").condition,
        Condition::SelfHpBelowBp { bp: 1000 }
    ));
    for (slug, ability) in [
        ("skeletal_guardian", "demon_armor"),
        ("the_unforgiven", "frost_armor"),
    ] {
        assert!(
            matches!(
                rule(slug, ability).condition,
                Condition::AuraMissingOn {
                    who: ConditionWho::SelfUnit,
                    ..
                }
            ),
            "{slug} casts {ability} on itself when it lacks it"
        );
    }
    // Hearthsinger's signature comes first (spec 13 §3.2).
    assert!(matches!(
        &gambits("hearthsinger_forresten").gambits[0].ability,
        AbilityRef::Ability(a) if a.as_str() == "ability:creature.enchanting_lullaby"
    ));
}

// [DGN-001] Spec 14 §23.2, §23.3: Stratholme: Main Gate's Scarlet Bastion (seven Crimson trash
// kits, elite) and its bosses Malor the Zealous and Archivist Galford are exported at their dump
// levels with the abilities §23.2-§23.3 give them; the Initiate and the Priest heal the most
// wounded ally, Malor heals himself below 20 % and lays on hands once below 10 %, Galford opens
// with one Pyroblast, and his Burning Winds wipes his target's threat (issue #57, I57.3).
#[test]
fn stratmg_bastion_follows_spec_14() {
    use idle_content::combat::TargetSelector;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level) in [
        ("crimson_guardsman", Classification::Elite, [57, 58]),
        ("crimson_conjuror", Classification::Elite, [57, 58]),
        ("crimson_initiate", Classification::Elite, [57, 58]),
        ("crimson_gallant", Classification::Elite, [59, 60]),
        ("crimson_defender", Classification::Elite, [58, 59]),
        ("crimson_battle_mage", Classification::Elite, [59, 60]),
        ("crimson_priest", Classification::Elite, [58, 59]),
        ("malor_the_zealous", Classification::Boss, [60, 60]),
        ("archivist_galford", Classification::Boss, [60, 60]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    let rule = |slug: &str, ability: &str| {
        let ability = format!("ability:creature.{ability}");
        gambits(slug)
            .gambits
            .iter()
            .find(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
            .unwrap_or_else(|| panic!("{slug} does not use {ability}"))
    };
    for (slug, abilities) in [
        (
            "crimson_guardsman",
            &["shield_charge", "shield_bash", "disarm"][..],
        ),
        (
            "crimson_conjuror",
            &[
                "frost_nova",
                "summoned_water_elemental",
                "scorch",
                "frostbolt",
            ][..],
        ),
        (
            "crimson_initiate",
            &["flash_heal", "renew", "mind_blast"][..],
        ),
        ("crimson_gallant", &["crusader_strike", "holy_strike"][..]),
        (
            "crimson_defender",
            &["devotion_aura", "divine_shield", "hammer_of_justice"][..],
        ),
        (
            "crimson_battle_mage",
            &["blast_wave", "arcane_explosion"][..],
        ),
        (
            "crimson_priest",
            &["heal", "power_word_shield", "holy_fire", "holy_smite"][..],
        ),
        (
            "malor_the_zealous",
            &["lay_on_hands", "holy_light", "ground_smash", "head_crack"][..],
        ),
        (
            "archivist_galford",
            &["pyroblast", "burning_winds", "fire_nova"][..],
        ),
    ] {
        for a in abilities {
            rule(slug, a);
        }
    }
    for (slug, ability) in [
        ("crimson_initiate", "flash_heal"),
        ("crimson_priest", "heal"),
    ] {
        assert!(
            matches!(rule(slug, ability).target, TargetSelector::LowestHpAlly),
            "{slug} does not heal the most wounded ally"
        );
    }
    assert!(matches!(
        rule("malor_the_zealous", "holy_light").condition,
        Condition::SelfHpBelowBp { bp: 2000 }
    ));
    assert!(matches!(
        rule("malor_the_zealous", "lay_on_hands").condition,
        Condition::SelfHpBelowBp { bp: 1000 }
    ));
    for ability in [
        "ability:creature.lay_on_hands",
        "ability:creature.pyroblast",
        "ability:creature.divine_shield",
    ] {
        let cd = db
            .by_id(&AbilityId::new(ability).unwrap())
            .unwrap()
            .cooldown_ticks;
        assert!(cd >= 18000, "{ability} recasts in a fight ({cd} ticks)");
    }
    // Galford's Pyroblast is his opener (spec 13 §3.2).
    assert!(matches!(
        &gambits("archivist_galford").gambits[0].ability,
        AbilityRef::Ability(a) if a.as_str() == "ability:creature.pyroblast"
    ));
    let winds = db
        .by_id(&AbilityId::new("ability:creature.burning_winds").unwrap())
        .unwrap();
    assert!(
        winds.effects.iter().any(|e| matches!(
            e,
            Effect::ModifyThreat {
                op: idle_content::abilities::ThreatOp::Set(0),
                ..
            }
        )),
        "Burning Winds does not wipe its target's threat"
    );
}

// [DGN-001] Spec 14 §23.3, §23.4: Stratholme: Main Gate's last bosses, Cannon Master Willey with
// his Crimson Rifleman (normal, no loot), Grand Crusader Dathrohan and Balnazzar, are exported at
// their dump levels with the abilities §23.3 gives them (Willey's and Dathrohan's from vmangos'
// C++), and Dathrohan's table, coin only by `overrides/loot/stratholme_main_gate.json`, reaches
// none of Balnazzar's items, so the one boss node pays table 10813 once (issue #57 D4, I57.4).
#[test]
fn stratmg_crusade_follows_spec_14() {
    use idle_content::id::{CreatureId, LootId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level) in [
        ("cannon_master_willey", Classification::Boss, [60, 60]),
        ("crimson_rifleman", Classification::Normal, [60, 60]),
        ("grand_crusader_dathrohan", Classification::Boss, [62, 62]),
        ("balnazzar", Classification::Boss, [62, 62]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap();
    for (slug, abilities) in [
        ("cannon_master_willey", &["pummel", "knock_away"][..]),
        ("crimson_rifleman", &["shoot"][..]),
        (
            "grand_crusader_dathrohan",
            &[
                "crusaders_hammer",
                "crusader_strike",
                "holy_strike",
                "mind_blast",
            ][..],
        ),
        (
            "balnazzar",
            &[
                "dominate_mind",
                "psychic_scream",
                "mind_blast",
                "shadow_shock",
            ][..],
        ),
    ] {
        for a in abilities {
            let ability = format!("ability:creature.{a}");
            assert!(
                gambits(slug)
                    .gambits
                    .iter()
                    .any(|g| matches!(&g.ability, AbilityRef::Ability(x) if x.as_str() == ability)),
                "{slug} does not use {ability}"
            );
        }
    }
    assert!(
        creature("crimson_rifleman").loot.is_none(),
        "the Crimson Rifleman drops nothing"
    );
    let dathrohan = creature("grand_crusader_dathrohan");
    assert_eq!(
        dathrohan.loot.as_ref().map(|l| l.as_str()),
        Some("loot:grand_crusader_dathrohan")
    );
    let mut his = BTreeSet::new();
    reached_items(&db, dathrohan.loot.as_ref().unwrap(), false, &mut his);
    assert!(his.is_empty(), "Dathrohan's table reaches items: {his:?}");
    let mut balnazzars = BTreeSet::new();
    reached_items(
        &db,
        &LootId::new("loot:balnazzar").unwrap(),
        true,
        &mut balnazzars,
    );
    assert!(
        balnazzars.contains("item:crown_of_tyranny"),
        "Balnazzar keeps the Grand Crusader's items: {balnazzars:?}"
    );
}

// [DGN-001] Spec 14 §24.2, §24.3: Stratholme: Service Entrance's Gauntlet (eight trash kits,
// elite as the dump ranks them) and Magistrate Barthilas are exported at their dump levels with
// the abilities §24.2-§24.3 give them; the Screecher's howl and the Banshee's screech reach the
// whole party, Barthilas' Draining Blow heals him and his Furious Anger stacks to 10 (issue #57,
// I57.6).
#[test]
fn stratse_gauntlet_follows_spec_14() {
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level, abilities) in [
        (
            "ghoul_ravener",
            Classification::Elite,
            [58, 59],
            &["ravenous_claw", "head_crack"][..],
        ),
        (
            "fleshflayer_ghoul",
            Classification::Elite,
            [59, 60],
            &["rend", "thrash"][..],
        ),
        (
            "rockwing_gargoyle",
            Classification::Elite,
            [57, 58],
            &["sunder_armor"][..],
        ),
        (
            "rockwing_screecher",
            Classification::Elite,
            [58, 59],
            &["terrifying_howl", "demoralizing_shout", "gargoyle_strike"][..],
        ),
        (
            "shrieking_banshee",
            Classification::Elite,
            [57, 58],
            &["deafening_screech", "banshee_wail"][..],
        ),
        (
            "wailing_banshee",
            Classification::Elite,
            [58, 59],
            &["anti_magic_shield", "banshee_curse"][..],
        ),
        (
            "crypt_crawler",
            Classification::Elite,
            [58, 59],
            &["enveloping_web", "crypt_scarabs"][..],
        ),
        (
            "crypt_beast",
            Classification::Elite,
            [59, 60],
            &["encasing_webs", "virulent_poison"][..],
        ),
        (
            "magistrate_barthilas",
            Classification::Boss,
            [58, 58],
            &[
                "furious_anger",
                "draining_blow",
                "crowd_pummel",
                "mighty_blow",
            ][..],
        ),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
        let list = db.by_id(&c.gambits).unwrap();
        for a in abilities {
            let id = format!("ability:creature.{a}");
            assert!(
                list.gambits
                    .iter()
                    .any(|g| matches!(&g.ability, AbilityRef::Ability(x) if x.as_str() == id)),
                "{slug} does not use {id}"
            );
        }
        assert!(
            matches!(
                list.gambits.last().unwrap().ability,
                AbilityRef::BasicAttack
            ),
            "{slug} ends on its basic attack"
        );
    }
    let ability = |a: &str| {
        db.by_id(&AbilityId::new(&format!("ability:creature.{a}")).unwrap())
            .unwrap_or_else(|| panic!("no ability:creature.{a}"))
    };
    for party_wide in ["terrifying_howl", "deafening_screech", "crowd_pummel"] {
        assert!(
            matches!(
                ability(party_wide).targeting,
                Targeting::Side {
                    side: Side::Enemies,
                    max: 0
                }
            ),
            "{party_wide} hits every hero"
        );
    }
    assert!(
        ability("draining_blow").effects.iter().any(|e| matches!(
            e,
            Effect::TriggerAbility { ability, on: Who::Caster, .. }
                if ability.as_str() == "ability:creature.draining_blow_heal"
        )),
        "Draining Blow heals Barthilas"
    );
    let anger = db
        .by_id(&AuraId::new("aura:creature.furious_anger").unwrap())
        .unwrap();
    assert_eq!(anger.max_stacks, 10, "Furious Anger stacks to 10");
}

// [DGN-001] Spec 14 §24.2, §24.3: Stratholme: Service Entrance's Thuzadin (the Shadowcaster and
// Necromancer elite, the Acolyte normal, as the dump ranks them) and the three ziggurat bosses,
// Baroness Anastari, Nerub'enkan and Maleki the Pallid, are exported at their dump levels with the
// abilities §24.2-§24.3 give them; Anastari's Silence reaches the whole party and she swings
// shadow, her Possess and Maleki's Ice Tomb are `stunned`, and Maleki drains life only below 60 %
// health, healing himself (issue #57, I57.7).
#[test]
fn stratse_ziggurats_follow_spec_14() {
    use idle_content::abilities::UnitFlag;
    use idle_content::combat::Condition;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level, abilities) in [
        (
            "thuzadin_shadowcaster",
            Classification::Elite,
            [58, 59],
            &["cripple", "piercing_shadow", "shadow_bolt"][..],
        ),
        (
            "thuzadin_acolyte",
            Classification::Normal,
            [59, 60],
            &[][..],
        ),
        (
            "thuzadin_necromancer",
            Classification::Elite,
            [60, 61],
            &["bone_armor", "soul_tap", "skeletal_servant"][..],
        ),
        (
            "baroness_anastari",
            Classification::Boss,
            [59, 59],
            &[
                "possess",
                "anastari_silence",
                "banshee_curse",
                "banshee_wail",
            ][..],
        ),
        (
            "nerubenkan",
            Classification::Boss,
            [60, 60],
            &["encasing_webs", "pierce_armor", "crypt_scarabs"][..],
        ),
        (
            "maleki_the_pallid",
            Classification::Boss,
            [61, 61],
            &["ice_tomb", "drain_life", "frostbolt"][..],
        ),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
        let list = db.by_id(&c.gambits).unwrap();
        for a in abilities {
            let id = format!("ability:creature.{a}");
            assert!(
                list.gambits
                    .iter()
                    .any(|g| matches!(&g.ability, AbilityRef::Ability(x) if x.as_str() == id)),
                "{slug} does not use {id}"
            );
        }
        assert!(
            matches!(
                list.gambits.last().unwrap().ability,
                AbilityRef::BasicAttack
            ),
            "{slug} ends on its basic attack"
        );
    }
    assert_eq!(
        creature("baroness_anastari").basic_attack.as_str(),
        "ability:creature.shadow_melee",
        "Anastari's melee is shadow"
    );
    let ability = |a: &str| {
        db.by_id(&AbilityId::new(&format!("ability:creature.{a}")).unwrap())
            .unwrap_or_else(|| panic!("no ability:creature.{a}"))
    };
    assert!(
        matches!(
            ability("anastari_silence").targeting,
            Targeting::Side {
                side: Side::Enemies,
                max: 0
            }
        ),
        "Anastari's Silence hits every hero"
    );
    for (a, aura) in [("possess", "possess"), ("ice_tomb", "ice_tomb")] {
        let def = db
            .by_id(&AuraId::new(&format!("aura:creature.{aura}")).unwrap())
            .unwrap();
        assert!(
            def.modifiers.iter().any(|m| matches!(
                m,
                Modifier::Flag {
                    flag: UnitFlag::Stunned
                }
            )),
            "{a} stuns"
        );
    }
    for (drain, heal) in [
        ("drain_life", "drain_life_heal"),
        ("soul_tap", "soul_tap_heal"),
    ] {
        assert!(
            ability(drain).effects.iter().any(|e| matches!(
                e,
                Effect::TriggerAbility { ability, on: Who::Caster, .. }
                    if ability.as_str() == format!("ability:creature.{heal}")
            )),
            "{drain} heals its caster"
        );
    }
    let maleki = db.by_id(&creature("maleki_the_pallid").gambits).unwrap();
    assert!(
        maleki.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::SelfHpBelowBp { bp: 6000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.drain_life")),
        "Maleki drains life below 60 %"
    );
}

// [DGN-001] Spec 14 §24.2, §24.3, §24.4: Stratholme: Service Entrance's Slaughterhouse
// abominations (the Venom Belcher and Bile Spewer, elite), Ramstein the Gorger and Baron Rivendare
// (boss), and their wave adds, the Black Guard Sentry (elite) and the Mindless Skeleton (normal, no
// loot), are exported at their dump levels with the abilities §24.2-§24.3 give them; Venom Spit
// reaches every hero, Ramstein's Knockout stuns and wipes his victim's threat, Rivendare raises his
// Unholy Aura at the pull and it pulses on the party every 2 s, and the Black Guard's table, coin
// only by `overrides/loot/stratholme_service_entrance.json`, reaches none of Ramstein's picks
// (issue #57, I57.8).
#[test]
fn stratse_slaughterhouse_follows_spec_14() {
    use idle_content::abilities::{ThreatOp, TriggerEvent, UnitFlag};
    use idle_content::combat::ConditionWho;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, rank, level, abilities) in [
        (
            "venom_belcher",
            Classification::Elite,
            [60, 61],
            &["venom_spit", "slowing_poison"][..],
        ),
        (
            "bile_spewer",
            Classification::Elite,
            [59, 60],
            &["thrash", "bile_slime"][..],
        ),
        (
            "ramstein_the_gorger",
            Classification::Boss,
            [61, 61],
            &["knockout", "trample"][..],
        ),
        (
            "black_guard_sentry",
            Classification::Elite,
            [58, 59],
            &["shadow_shock", "cleave"][..],
        ),
        (
            "baron_rivendare",
            Classification::Boss,
            [62, 62],
            &["unholy_aura", "mortal_strike", "cleave", "shadow_bolt"][..],
        ),
        (
            "mindless_skeleton",
            Classification::Normal,
            [60, 60],
            &[][..],
        ),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, rank, "{slug}");
        assert_eq!(c.level, level, "{slug}");
        let list = db.by_id(&c.gambits).unwrap();
        for a in abilities {
            let id = format!("ability:creature.{a}");
            assert!(
                list.gambits
                    .iter()
                    .any(|g| matches!(&g.ability, AbilityRef::Ability(x) if x.as_str() == id)),
                "{slug} does not use {id}"
            );
        }
        assert!(
            matches!(
                list.gambits.last().unwrap().ability,
                AbilityRef::BasicAttack
            ),
            "{slug} ends on its basic attack"
        );
    }
    let ability = |a: &str| {
        db.by_id(&AbilityId::new(&format!("ability:creature.{a}")).unwrap())
            .unwrap_or_else(|| panic!("no ability:creature.{a}"))
    };
    assert!(
        matches!(
            ability("venom_spit").targeting,
            Targeting::Side {
                side: Side::Enemies,
                max: 0
            }
        ),
        "Venom Spit hits every hero"
    );
    let knockout = ability("knockout");
    assert!(
        knockout.effects.iter().any(|e| matches!(
            e,
            Effect::ModifyThreat {
                op: ThreatOp::Set(0),
                ..
            }
        )),
        "Knockout wipes its victim's threat"
    );
    let aura = |id: &str| {
        db.by_id(&AuraId::new(&format!("aura:creature.{id}")).unwrap())
            .unwrap_or_else(|| panic!("no aura:creature.{id}"))
    };
    assert!(
        aura("knockout").modifiers.iter().any(|m| matches!(
            m,
            Modifier::Flag {
                flag: UnitFlag::Stunned
            }
        )),
        "Knockout stuns"
    );
    assert!(
        aura("unholy_aura").triggers.iter().any(|t| {
            matches!(t.on, TriggerEvent::OnTick { every_ticks: 20 })
                && t.effects.iter().any(|e| {
                    matches!(
                        e,
                        Effect::TriggerAbility { ability, on: Who::AllEnemies, .. }
                            if ability.as_str() == "ability:creature.unholy_aura_pulse"
                    )
                })
        }),
        "Unholy Aura does not pulse on the party every 2 s"
    );
    let rivendare = db.by_id(&creature("baron_rivendare").gambits).unwrap();
    assert!(
        rivendare.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::AuraMissingOn {
                who: ConditionWho::SelfUnit,
                ..
            }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.unholy_aura")),
        "Rivendare raises his Unholy Aura when he lacks it"
    );
    assert!(
        creature("mindless_skeleton").loot.is_none(),
        "the Mindless Skeleton drops nothing"
    );
    let mut guards = BTreeSet::new();
    reached_items(
        &db,
        creature("black_guard_sentry").loot.as_ref().unwrap(),
        false,
        &mut guards,
    );
    assert!(
        guards.is_empty(),
        "the Black Guard reaches items: {guards:?}"
    );
    let mut ramsteins = BTreeSet::new();
    reached_items(
        &db,
        creature("ramstein_the_gorger").loot.as_ref().unwrap(),
        true,
        &mut ramsteins,
    );
    assert!(
        ramsteins.contains("item:band_of_flesh"),
        "Ramstein keeps his items: {ramsteins:?}"
    );
}

// [DGN-111] Spec 14 §24, §24.1: the Service Entrance's walk starts at
// trigger 2214's target (3590.87, −3643.22), within a yard as the walk snaps
// it to the nav grid, and every waypoint stays inside the part's two boxes
// (`[[3560, -3800, 4200, -3560], [3770, -3559.99, 4200, -3250]]`), so it
// never goes west of Elders' Square's portcullises into the Main Gate.
#[test]
fn stratse_walk_starts_at_its_door_and_stays_in_its_boxes() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../content/base/dungeons/stratholme_service_entrance/path.json");
    let text = std::fs::read_to_string(file).expect("path.json");
    let path: serde_json::Value = serde_json::from_str(&text).expect("path.json parses");
    // A coordinate in hundredths of a yard, read from the number's text
    // (path.json writes two decimals; no floats here, [ARCH-060]).
    let centi = |v: &serde_json::Value| -> i64 {
        let text = v.to_string();
        let (neg, text) = match text.strip_prefix('-') {
            Some(t) => (true, t.to_owned()),
            None => (false, text),
        };
        let (whole, frac) = text.split_once('.').unwrap_or((text.as_str(), ""));
        let frac = format!("{frac:0<2}");
        let n = whole.parse::<i64>().unwrap() * 100 + frac[..2].parse::<i64>().unwrap();
        if neg { -n } else { n }
    };
    let waypoints: Vec<(i64, i64)> = path["items"][0]["waypoints"]
        .as_array()
        .expect("waypoints")
        .iter()
        .map(|w| (centi(&w["pos"][0]), centi(&w["pos"][1])))
        .collect();
    let (x, y) = waypoints[0];
    let (dx, dy) = (x - 359_087, y + 364_322);
    assert!(
        dx * dx + dy * dy <= 100 * 100,
        "the walk starts at ({x}, {y}) hundredths, not at trigger 2214's target"
    );
    let boxes: [[i64; 4]; 2] = [
        [356_000, -380_000, 420_000, -356_000],
        [377_000, -355_999, 420_000, -325_000],
    ];
    for (i, (x, y)) in waypoints.iter().enumerate() {
        assert!(
            boxes
                .iter()
                .any(|b| (b[0]..=b[2]).contains(x) && (b[1]..=b[3]).contains(y)),
            "waypoint {i} ({x}, {y}) hundredths is outside the Service Entrance's boxes"
        );
    }
}

// [DGN-001] Spec 14 §17.2, §17.3: Lower Blackrock Spire's Scarshield halls and Spirestone ogres
// (8 trash creatures) and Highlord Omokk are exported at their dump levels, elite, normal or boss
// as the spec ranks them; the new shared abilities are on their kits, and Omokk enrages once
// below 80 % health (issue #54, I54.2).
#[test]
fn lbrs_halls_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("scarshield_legionnaire", Classification::Elite, [54, 55]),
        ("scarshield_spellbinder", Classification::Elite, [54, 55]),
        ("scarshield_acolyte", Classification::Elite, [54, 55]),
        ("scarshield_warlock", Classification::Elite, [54, 55]),
        ("scarshield_raider", Classification::Elite, [55, 56]),
        ("scarshield_worg", Classification::Normal, [53, 54]),
        ("spirestone_warlord", Classification::Elite, [57, 58]),
        ("spirestone_ogre_magus", Classification::Elite, [54, 55]),
        ("highlord_omokk", Classification::Boss, [59, 59]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let uses = |slug: &str, ability: &str| {
        db.by_id(&creature(slug).gambits)
            .unwrap()
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("scarshield_spellbinder", "ability:creature.counterspell"),
        ("spirestone_warlord", "ability:creature.empower_will"),
        ("spirestone_ogre_magus", "ability:creature.ally_bloodlust"),
        ("highlord_omokk", "ability:creature.knock_away"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let omokk = db.by_id(&creature("highlord_omokk").gambits).unwrap();
    assert!(
        omokk.gambits.iter().any(|g| matches!(
            g.condition,
            Condition::SelfHpBelowBp { bp: 8000 }
        ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.omokk_enrage")),
        "Omokk does not enrage at 80 %"
    );
}

// [DGN-001] Spec 14 §17.2, §17.3: Lower Blackrock Spire's Smolderthorn trolls (8 trash
// creatures), Shadow Hunter Vosh'gajin and War Master Voone are exported at their dump levels,
// elite or boss as the spec ranks them; the new shared abilities are on their kits, the Seer's
// Shrink is its own 20 % damage cut, and Voone changes his blows below 65 % and 40 % health
// (issue #54, I54.3).
#[test]
fn lbrs_trolls_follow_spec_14() {
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("smolderthorn_mystic", Classification::Elite, [55, 56]),
        (
            "smolderthorn_shadow_priest",
            Classification::Elite,
            [55, 56],
        ),
        ("smolderthorn_headhunter", Classification::Elite, [56, 57]),
        (
            "smolderthorn_shadow_hunter",
            Classification::Elite,
            [56, 57],
        ),
        ("smolderthorn_witch_doctor", Classification::Elite, [56, 57]),
        ("smolderthorn_axe_thrower", Classification::Elite, [55, 56]),
        ("smolderthorn_berserker", Classification::Elite, [57, 58]),
        ("smolderthorn_seer", Classification::Elite, [56, 57]),
        ("shadow_hunter_voshgajin", Classification::Boss, [58, 58]),
        ("war_master_voone", Classification::Boss, [59, 59]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap().gambits.clone();
    let uses = |slug: &str, ability: &str| {
        gambits(slug)
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("smolderthorn_mystic", "ability:creature.chain_heal"),
        ("smolderthorn_headhunter", "ability:creature.impale"),
        ("smolderthorn_witch_doctor", "ability:creature.healing_ward"),
        (
            "smolderthorn_witch_doctor",
            "ability:creature.elemental_protection",
        ),
        ("smolderthorn_seer", "ability:creature.seer_shrink"),
        ("shadow_hunter_voshgajin", "ability:creature.curse_of_blood"),
        ("shadow_hunter_voshgajin", "ability:creature.hex"),
        ("war_master_voone", "ability:creature.throw_axe"),
        ("war_master_voone", "ability:creature.pummel"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let shrink = db
        .by_id(&AuraId::new("aura:creature.seer_shrink").unwrap())
        .unwrap();
    assert!(
        shrink
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::DamageDone { bp: -2000, .. })),
        "Shrink is not a 20 % damage cut"
    );
    // Each of Voone's phase blows is gated on his own health.
    let gated = |ability: &str, cond: &dyn Fn(&Condition) -> bool| {
        gambits("war_master_voone").iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
                && cond(&g.condition)
        })
    };
    let above_65 = |c: &Condition| matches!(c, Condition::Not(inner) if **inner == Condition::SelfHpBelowBp { bp: 6500 });
    let below_40 = |c: &Condition| *c == Condition::SelfHpBelowBp { bp: 4000 };
    let between = |c: &Condition| matches!(c, Condition::AllOf(all) if all.contains(&Condition::SelfHpBelowBp { bp: 6500 }));
    assert!(gated("ability:creature.throw_axe", &above_65));
    assert!(gated("ability:creature.mortal_strike", &between));
    assert!(gated("ability:creature.pummel", &below_40));
    assert!(gated("ability:creature.uppercut", &below_40));
}

// [DGN-001] Spec 14 §17.2, §17.3: Lower Blackrock Spire's Firebrands, the spider nest, the
// Spire Scorpid and Mother Smolderweb are exported at their dump levels, elite, normal or boss as
// the spec ranks them; Mark of Flames raises fire damage taken, Crystallize stuns the target and
// the next two heroes, and Mother's Milk is a poison that holds its hero now and then (issue #54,
// I54.4).
#[test]
fn lbrs_hordemar_follows_spec_14() {
    use idle_content::abilities::UnitFlag;
    use idle_content::common::School;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("firebrand_grunt", Classification::Elite, [56, 57]),
        ("firebrand_darkweaver", Classification::Elite, [56, 57]),
        ("firebrand_invoker", Classification::Elite, [56, 57]),
        ("firebrand_dreadweaver", Classification::Elite, [57, 58]),
        ("spire_spider", Classification::Elite, [57, 58]),
        ("spire_spiderling", Classification::Normal, [55, 56]),
        ("spire_scorpid", Classification::Normal, [58, 58]),
        ("mother_smolderweb", Classification::Boss, [59, 59]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let uses = |slug: &str, ability: &str| {
        db.by_id(&creature(slug).gambits)
            .unwrap()
            .gambits
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for slug in [
        "firebrand_grunt",
        "firebrand_darkweaver",
        "firebrand_invoker",
        "firebrand_dreadweaver",
    ] {
        assert!(uses(slug, "ability:creature.mark_of_flames"), "{slug}");
    }
    for (slug, ability) in [
        (
            "firebrand_darkweaver",
            "ability:creature.curse_of_the_firebrand",
        ),
        (
            "firebrand_dreadweaver",
            "ability:creature.curse_of_the_firebrand",
        ),
        ("firebrand_dreadweaver", "ability:creature.plague_cloud"),
        ("firebrand_invoker", "ability:creature.fire_nova"),
        ("spire_spider", "ability:creature.crystallize"),
        ("mother_smolderweb", "ability:creature.crystallize"),
        ("mother_smolderweb", "ability:creature.mothers_milk"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let aura = |id: &str| db.by_id(&AuraId::new(id).unwrap()).unwrap();
    let stuns = |id: &str| {
        aura(id).modifiers.iter().any(|m| {
            matches!(
                m,
                Modifier::Flag {
                    flag: UnitFlag::Stunned
                }
            )
        })
    };
    assert!(
        aura("aura:creature.mark_of_flames")
            .modifiers
            .iter()
            .any(|m| matches!(
                m,
                Modifier::DamageTaken {
                    school: Some(School::Fire),
                    bp
                } if *bp > 0
            )),
        "Mark of Flames does not raise fire damage taken"
    );
    assert!(stuns("aura:creature.crystallize"));
    let crystallize = db
        .by_id(&AbilityId::new("ability:creature.crystallize").unwrap())
        .unwrap();
    assert!(matches!(
        crystallize.targeting,
        Targeting::PrimaryPlusAdjacent { n: 2, .. }
    ));
    let milk = aura("aura:creature.mothers_milk");
    assert!(
        milk.dispellable,
        "Mother's Milk is a poison a healer can cure"
    );
    let holds = milk.periodic.iter().flat_map(|p| &p.effects).any(
        |e| matches!(e, Effect::ApplyAura { aura, .. } if aura.as_str() == "aura:creature.mothers_milk_stun"),
    );
    assert!(holds, "Mother's Milk does not hold its hero");
    assert!(stuns("aura:creature.mothers_milk_stun"));
}

// [DGN-001] Spec 14 §17.2, §17.3: Lower Blackrock Spire's Bloodaxe side, Quartermaster Zigris,
// Halycon and her Worg Pups, Gizrul the Slavener and Overlord Wyrmthalak are exported at their
// dump levels, elite, normal or boss as the spec ranks them (Gizrul has no spawn row); Zigris
// drinks his potion once below half health and Gizrul frenzies below a fifth, Stun Bomb stuns
// every hero, and Infected Bite is a nature damage-over-time that raises physical damage taken
// (issue #54, I54.5).
#[test]
fn lbrs_bloodaxe_follows_spec_14() {
    use idle_content::abilities::UnitFlag;
    use idle_content::common::School;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, class, level) in [
        ("bloodaxe_veteran", Classification::Elite, [58, 59]),
        ("bloodaxe_raider", Classification::Elite, [57, 58]),
        ("bloodaxe_evoker", Classification::Elite, [58, 59]),
        ("bloodaxe_worg", Classification::Normal, [56, 57]),
        ("bloodaxe_warmonger", Classification::Elite, [57, 58]),
        ("bloodaxe_summoner", Classification::Elite, [57, 58]),
        ("bloodaxe_worg_pup", Classification::Normal, [52, 53]),
        ("quartermaster_zigris", Classification::Boss, [59, 59]),
        ("halycon", Classification::Boss, [59, 59]),
        ("gizrul_the_slavener", Classification::Boss, [60, 60]),
        ("overlord_wyrmthalak", Classification::Boss, [60, 60]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap().gambits.clone();
    let uses = |slug: &str, ability: &str| {
        gambits(slug)
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("bloodaxe_veteran", "ability:creature.pummel"),
        ("bloodaxe_veteran", "ability:creature.snap_kick"),
        ("bloodaxe_raider", "ability:creature.sunder_armor"),
        ("bloodaxe_raider", "ability:creature.cleave"),
        ("bloodaxe_evoker", "ability:creature.flamecrack"),
        ("bloodaxe_evoker", "ability:creature.blast_wave"),
        ("bloodaxe_warmonger", "ability:creature.uppercut"),
        ("bloodaxe_summoner", "ability:creature.frost_nova"),
        ("bloodaxe_summoner", "ability:creature.arcane_missiles"),
        ("quartermaster_zigris", "ability:creature.stun_bomb"),
        ("quartermaster_zigris", "ability:creature.hooked_net"),
        ("quartermaster_zigris", "ability:creature.shoot"),
        ("halycon", "ability:creature.rend"),
        ("halycon", "ability:creature.thrash"),
        ("gizrul_the_slavener", "ability:creature.fatal_bite"),
        ("gizrul_the_slavener", "ability:creature.infected_bite"),
        ("overlord_wyrmthalak", "ability:creature.demoralizing_shout"),
        ("overlord_wyrmthalak", "ability:creature.knock_away"),
        ("overlord_wyrmthalak", "ability:creature.cleave"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    // The once-a-fight answers are gated on the caster's own health.
    let gated = |slug: &str, ability: &str, bp: i32| {
        gambits(slug).iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
                && g.condition == Condition::SelfHpBelowBp { bp }
        })
    };
    assert!(gated(
        "quartermaster_zigris",
        "ability:creature.drink_healing_potion",
        5000
    ));
    assert!(gated(
        "gizrul_the_slavener",
        "ability:creature.enrage",
        2000
    ));
    assert!(gated("bloodaxe_warmonger", "ability:creature.enrage", 3000));
    let aura = |id: &str| db.by_id(&AuraId::new(id).unwrap()).unwrap();
    assert!(
        aura("aura:creature.stun_bomb")
            .modifiers
            .iter()
            .any(|m| matches!(
                m,
                Modifier::Flag {
                    flag: UnitFlag::Stunned
                }
            ))
    );
    let bite = aura("aura:creature.infected_bite");
    assert!(
        bite.modifiers.iter().any(|m| matches!(
            m,
            Modifier::DamageTaken {
                school: Some(School::Physical),
                bp
            } if *bp > 0
        )),
        "Infected Bite does not raise physical damage taken"
    );
    assert!(
        bite.periodic.is_some(),
        "Infected Bite does no damage over time"
    );
}

// [DGN-001] Spec 14 §18.2: Upper Blackrock Spire's 11 trash creatures are exported elite at
// their dump levels, 58 to 62 (above the band's top of 60, issue #54 D2 (a): the exporter takes
// levels 61-62 from `creature_classlevelstats`); each kit uses the spells the dump gives it, the
// Iron Guard's Shield Wall and the Dragonspawn's Enrage wait for 30 % health, the Dragonspawn
// charges a random hero, and Backhand stuns (issue #54, I54.7).
#[test]
fn ubrs_trash_follows_spec_14() {
    use idle_content::abilities::UnitFlag;
    use idle_content::combat::TargetSelector;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level) in [
        ("blackhand_dreadweaver", [59, 60]),
        ("blackhand_summoner", [59, 60]),
        ("blackhand_veteran", [59, 60]),
        ("blackhand_elite", [60, 61]),
        ("blackhand_assassin", [60, 61]),
        ("blackhand_iron_guard", [60, 61]),
        ("rage_talon_dragonspawn", [58, 59]),
        ("rage_talon_flamescale", [58, 59]),
        ("rage_talon_dragon_guard", [60, 61]),
        ("rage_talon_captain", [62, 62]),
        ("rage_talon_fire_tongue", [60, 61]),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, Classification::Elite, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap().gambits.clone();
    let uses = |slug: &str, ability: &str| {
        gambits(slug)
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("blackhand_dreadweaver", "ability:creature.veil_of_shadow"),
        ("blackhand_dreadweaver", "ability:creature.curse_of_thorns"),
        ("blackhand_dreadweaver", "ability:creature.shadow_bolt"),
        ("blackhand_summoner", "ability:creature.frost_nova"),
        ("blackhand_summoner", "ability:creature.fireball"),
        ("blackhand_veteran", "ability:creature.shield_bash"),
        ("blackhand_veteran", "ability:creature.strike"),
        ("blackhand_elite", "ability:creature.backhand"),
        ("blackhand_elite", "ability:creature.head_crack"),
        ("blackhand_elite", "ability:creature.strike"),
        ("blackhand_assassin", "ability:creature.slice_and_dice"),
        ("blackhand_assassin", "ability:creature.gouge"),
        ("blackhand_assassin", "ability:creature.backstab"),
        ("blackhand_iron_guard", "ability:creature.shield_slam"),
        ("rage_talon_dragonspawn", "ability:creature.strike"),
        ("rage_talon_dragonspawn", "ability:creature.sunder_armor"),
        ("rage_talon_dragonspawn", "ability:creature.thrash"),
        ("rage_talon_flamescale", "ability:creature.flamestrike"),
        ("rage_talon_flamescale", "ability:creature.fireball_volley"),
        ("rage_talon_flamescale", "ability:creature.fire_nova"),
        ("rage_talon_dragon_guard", "ability:creature.shield_slam"),
        ("rage_talon_dragon_guard", "ability:creature.cleave"),
        ("rage_talon_dragon_guard", "ability:creature.sunder_armor"),
        ("rage_talon_captain", "ability:creature.arcing_smash"),
        ("rage_talon_captain", "ability:creature.mortal_strike"),
        ("rage_talon_captain", "ability:creature.knock_away"),
        ("rage_talon_fire_tongue", "ability:creature.fire_blast"),
        ("rage_talon_fire_tongue", "ability:creature.flame_buffet"),
        ("rage_talon_fire_tongue", "ability:creature.fire_nova"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    let gated = |slug: &str, ability: &str, bp: i32| {
        gambits(slug).iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
                && g.condition == Condition::SelfHpBelowBp { bp }
        })
    };
    assert!(gated(
        "blackhand_iron_guard",
        "ability:creature.shield_wall",
        3000
    ));
    assert!(gated(
        "rage_talon_dragonspawn",
        "ability:creature.enrage",
        3000
    ));
    assert!(
        gambits("rage_talon_dragonspawn").iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.charge")
                && matches!(g.target, TargetSelector::RandomEnemy)
        }),
        "the Dragonspawn charges a random hero"
    );
    let aura = |id: &str| db.by_id(&AuraId::new(id).unwrap()).unwrap();
    assert!(
        aura("aura:creature.shield_wall")
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::DamageTaken { bp, .. } if *bp < 0)),
        "Shield Wall does not lower damage taken"
    );
    assert!(
        aura("aura:creature.curse_of_thorns").periodic.is_some(),
        "Curse of Thorns does no damage over time"
    );
    let backhand = db
        .by_id(&AbilityId::new("ability:creature.backhand").unwrap())
        .unwrap();
    let stuns = backhand.effects.iter().any(|e| match e {
        Effect::ApplyAura { aura: a, .. } => db.by_id(a).unwrap().modifiers.iter().any(|m| {
            matches!(
                m,
                Modifier::Flag {
                    flag: UnitFlag::Stunned
                }
            )
        }),
        _ => false,
    });
    assert!(stuns, "Backhand does not stun");
}

// [DGN-001] Spec 14 §18.3: Upper Blackrock Spire's first bosses and their adds. Pyroguard
// Emberseer, Solakar Flamewreath and Goraluk Anvilcrack are `boss` at their dump levels (Goraluk
// at 61, above the band, issue #54 D2 (a)); the Incarcerators are normal and flee at 15 %, the
// Rookery Guardian and Hatcher elite (the dump's rank 1), the Whelp normal; Encage stuns,
// Emberseer's Flame Buffet stacks, Solakar's Flamewreath burns his melee attackers and his War
// Stomp waits for 50 % (issue #54, I54.8).
#[test]
fn ubrs_bosses_part1_follow_spec_14() {
    use idle_content::abilities::{TriggerEvent, UnitFlag};
    use idle_content::combat::TargetSelector;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level, class) in [
        ("blackhand_incarcerator", [59, 60], Classification::Normal),
        ("pyroguard_emberseer", [60, 60], Classification::Boss),
        ("rookery_guardian", [58, 59], Classification::Elite),
        ("rookery_hatcher", [58, 59], Classification::Elite),
        ("rookery_whelp", [56, 57], Classification::Normal),
        ("solakar_flamewreath", [60, 60], Classification::Boss),
        ("goraluk_anvilcrack", [61, 61], Classification::Boss),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap().gambits.clone();
    let uses = |slug: &str, ability: &str| {
        gambits(slug)
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("blackhand_incarcerator", "ability:creature.strike"),
        ("blackhand_incarcerator", "ability:creature.encage"),
        ("pyroguard_emberseer", "ability:creature.fire_nova"),
        ("pyroguard_emberseer", "ability:creature.flame_buffet"),
        ("rookery_guardian", "ability:creature.strike"),
        ("rookery_guardian", "ability:creature.sunder_armor"),
        ("rookery_hatcher", "ability:creature.sunder_armor"),
        ("rookery_hatcher", "ability:creature.strike"),
        ("solakar_flamewreath", "ability:creature.flamewreath"),
        ("goraluk_anvilcrack", "ability:creature.strike"),
        ("goraluk_anvilcrack", "ability:creature.head_crack"),
        ("goraluk_anvilcrack", "ability:creature.backhand"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    assert!(
        creature("rookery_whelp").abilities.is_empty(),
        "the Rookery Whelp only bites"
    );
    let gated = |slug: &str, ability: &str, bp: i32| {
        gambits(slug).iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
                && g.condition == Condition::SelfHpBelowBp { bp }
        })
    };
    // I54.10: no flight, or Emberseer's watch (which counts deaths) would
    // never see the fourth Incarcerator go.
    assert!(!gambits("blackhand_incarcerator").iter().any(
        |g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:common.flee")
    ));
    assert!(gated(
        "solakar_flamewreath",
        "ability:creature.war_stomp",
        5000
    ));
    assert!(
        gambits("blackhand_incarcerator").iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.encage")
                && matches!(g.target, TargetSelector::RandomEnemy)
        }),
        "the Incarcerator encages a random hero"
    );
    let aura = |id: &str| db.by_id(&AuraId::new(id).unwrap()).unwrap();
    assert!(
        aura("aura:creature.encage")
            .modifiers
            .iter()
            .any(|m| matches!(
                m,
                Modifier::Flag {
                    flag: UnitFlag::Stunned
                }
            )),
        "Encage does not stun"
    );
    let buffet = aura("aura:creature.flame_buffet");
    assert!(buffet.max_stacks > 1, "Flame Buffet does not stack");
    assert!(
        buffet
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::DamageTaken { bp, .. } if *bp > 0)),
        "Flame Buffet does not raise damage taken"
    );
    let wreath = aura("aura:creature.flamewreath");
    assert!(
        wreath.triggers.iter().any(|t| {
            matches!(t.on, TriggerEvent::OnDamaged { .. })
                && t.effects.iter().any(|e| {
                    matches!(
                        e,
                        Effect::TriggerAbility {
                            on: Who::Attacker,
                            ..
                        }
                    )
                })
        }),
        "Flamewreath does not burn the attacker"
    );
}

// [DGN-001] Spec 14 §18.3: Upper Blackrock Spire's last bosses and their adds. Gyth, Warchief
// Rend Blackhand, The Beast and General Drakkisath are `boss` at their dump levels (62, above the
// band, issue #54 D2 (a); Gyth, rank 1 in the dump, authored boss); the Stadium's Chromatic Whelp
// is normal, its Dragonspawn and Dragon Handler and Drakkisath's Elite Guards elite. The Handler
// heals the most wounded ally; Gyth's Chromatic Chaos, Drakkisath's Rage and Rend's Enrage wait
// for their marks; Freeze and Terrifying Roar stun, Corrosive Acid lowers armor, Conflagration
// burns over time and stuns (issue #54, I54.9).
#[test]
fn ubrs_bosses_part2_follow_spec_14() {
    use idle_content::abilities::UnitFlag;
    use idle_content::combat::TargetSelector;
    use idle_content::common::Stat;
    use idle_content::id::{AuraId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level, class) in [
        ("chromatic_whelp", [57, 58], Classification::Normal),
        ("chromatic_dragonspawn", [59, 60], Classification::Elite),
        ("blackhand_dragon_handler", [59, 60], Classification::Elite),
        ("gyth", [62, 62], Classification::Boss),
        ("warchief_rend_blackhand", [62, 62], Classification::Boss),
        ("the_beast", [62, 62], Classification::Boss),
        ("chromatic_elite_guard", [59, 60], Classification::Elite),
        ("general_drakkisath", [62, 62], Classification::Boss),
    ] {
        let c = creature(slug);
        assert_eq!(c.classification, class, "{slug}");
        assert_eq!(c.level, level, "{slug}");
    }
    let gambits = |slug: &str| db.by_id(&creature(slug).gambits).unwrap().gambits.clone();
    let uses = |slug: &str, ability: &str| {
        gambits(slug)
            .iter()
            .any(|g| matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability))
    };
    for (slug, ability) in [
        ("chromatic_whelp", "ability:creature.frostbolt"),
        ("chromatic_whelp", "ability:creature.fireball_volley"),
        ("chromatic_whelp", "ability:creature.lightning_bolt"),
        ("chromatic_dragonspawn", "ability:creature.strike"),
        ("chromatic_dragonspawn", "ability:creature.cleave"),
        ("gyth", "ability:creature.flame_breath"),
        ("gyth", "ability:creature.gyth_freeze"),
        ("gyth", "ability:creature.corrosive_acid_breath"),
        ("warchief_rend_blackhand", "ability:creature.whirlwind"),
        ("warchief_rend_blackhand", "ability:creature.mortal_strike"),
        ("warchief_rend_blackhand", "ability:creature.cleave"),
        ("the_beast", "ability:creature.flamebreak"),
        ("the_beast", "ability:creature.immolate"),
        ("the_beast", "ability:creature.terrifying_roar"),
        ("chromatic_elite_guard", "ability:creature.mortal_strike"),
        ("chromatic_elite_guard", "ability:creature.strike"),
        ("chromatic_elite_guard", "ability:creature.knockdown"),
        ("general_drakkisath", "ability:creature.conflagration"),
        ("general_drakkisath", "ability:creature.flamestrike"),
        ("general_drakkisath", "ability:creature.thunderclap"),
        ("general_drakkisath", "ability:creature.cleave"),
    ] {
        assert!(uses(slug, ability), "{slug} does not use {ability}");
    }
    assert!(
        gambits("blackhand_dragon_handler").iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.mend_dragon")
                && matches!(g.target, TargetSelector::LowestHpAlly)
        }),
        "the Dragon Handler does not mend the most wounded ally"
    );
    let gated = |slug: &str, ability: &str, bp: i32| {
        gambits(slug).iter().any(|g| {
            matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)
                && g.condition == Condition::SelfHpBelowBp { bp }
        })
    };
    assert!(gated("gyth", "ability:creature.chromatic_chaos", 5000));
    assert!(gated(
        "warchief_rend_blackhand",
        "ability:creature.enrage",
        2000
    ));
    assert!(gated(
        "general_drakkisath",
        "ability:creature.drakkisath_rage",
        5000
    ));
    let aura = |id: &str| db.by_id(&AuraId::new(id).unwrap()).unwrap();
    let stuns = |id: &str| {
        aura(id).modifiers.iter().any(|m| {
            matches!(
                m,
                Modifier::Flag {
                    flag: UnitFlag::Stunned
                }
            )
        })
    };
    for id in [
        "aura:creature.gyth_freeze",
        "aura:creature.terrifying_roar",
        "aura:creature.conflagration_daze",
    ] {
        assert!(stuns(id), "{id} does not stun");
    }
    assert!(
        aura("aura:creature.corrosive_acid")
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::StatMult { stat: Stat::Armor, bp } if *bp < 0)),
        "Corrosive Acid does not lower armor"
    );
    assert!(
        aura("aura:creature.conflagration").periodic.is_some(),
        "Conflagration does not burn over time"
    );
    for id in [
        "aura:creature.chromatic_chaos",
        "aura:creature.drakkisath_rage",
    ] {
        assert!(
            aura(id)
                .modifiers
                .iter()
                .any(|m| matches!(m, Modifier::DamageDone { bp, .. } if *bp > 0)),
            "{id} does not raise damage"
        );
    }
}

// [DGN-001] Spec 14 §12.3: Zul'Farrak's thirteen boss units on seven nodes (Bly's crew among
// them, the owner's D4) are `boss` at their dump levels, Antu'sul and Chief Ukorz the top at
// 48; the wave creatures exist (the Servant of Antu'sul is the creature vanilla's spell 11894
// summons); the once-a-fight rules hold (issue #48, I48.3).
#[test]
fn zf_bosses_follow_spec_14() {
    use idle_content::combat::Condition;
    use idle_content::id::{AbilityId, CreatureId};
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level) in [
        ("theka_the_martyr", [45, 46]),
        ("antusul", [48, 48]),
        ("witch_doctor_zumrah", [46, 46]),
        ("hydromancer_velratha", [46, 46]),
        ("gahzrilla", [46, 46]),
        ("nekrum_gutchewer", [45, 46]),
        ("shadowpriest_sezzziz", [47, 47]),
        ("sergeant_bly", [45, 45]),
        ("raven", [44, 44]),
        ("oro_eyegouge", [44, 44]),
        ("murta_grimgut", [44, 44]),
        ("chief_ukorz_sandscalp", [48, 48]),
        ("ruuzlu", [46, 46]),
    ] {
        let boss = creature(slug);
        assert_eq!(boss.classification, Classification::Boss, "{slug}");
        assert_eq!(boss.level, level, "{slug}");
        assert!(!boss.abilities.is_empty(), "{slug} has no abilities");
    }
    for (slug, class) in [
        ("zulfarrak_zombie", Classification::Elite),
        ("zulfarrak_dead_hero", Classification::Normal),
        ("servant_of_antusul", Classification::Elite),
    ] {
        assert_eq!(creature(slug).classification, class, "{slug}");
    }
    for (slug, bp, ability) in [
        ("theka_the_martyr", 3000, "ability:creature.theka_transform"),
        ("antusul", 3000, "ability:creature.antusul_healing_wave"),
        (
            "hydromancer_velratha",
            5000,
            "ability:creature.velratha_healing_wave",
        ),
        ("chief_ukorz_sandscalp", 6000, "ability:creature.enrage"),
        (
            "chief_ukorz_sandscalp",
            3000,
            "ability:creature.ukorz_frenzy",
        ),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits.iter().any(|g| matches!(
                g.condition,
                Condition::SelfHpBelowBp { bp: b } if b == bp
            ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not use {ability} below {bp} bp"
        );
        let id = AbilityId::new(ability).unwrap();
        assert!(
            db.by_id(&id).unwrap().cooldown_ticks >= 18000,
            "{ability} is not once a fight"
        );
    }
    // Ruuzlu executes a hero below 20 % (vanilla EventAI 779703).
    let list = db.by_id(&creature("ruuzlu").gambits).unwrap();
    assert!(list.gambits.iter().any(|g| matches!(
        g.condition,
        Condition::EnemyHpBelowBp { bp: 2000, .. }
    ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == "ability:creature.ruuzlu_execute")));
}

// [DGN-001] Spec 14 §11.3: Uldaman's nine boss units are exported as `Boss` at their dump
// levels (Revelosh, Eric, Olaf and Ironaya 40, Baelog 41, the Ancient Stone Keeper 44,
// Galgann and Grimlok 45, Archaedas 47), and Archaedas' statues exist: the Earthen Guardian
// `Normal`, the Vault Warder `Elite` (issue #47, I47.5). Ironaya stomps below 50 % and
// Grimlok bloodlusts below 30 %, each once a fight.
#[test]
fn uld_bosses_follow_spec_14() {
    use idle_content::id::CreatureId;
    use idle_content::run::Classification;
    let db = base();
    let creature = |slug: &str| {
        db.by_id(&CreatureId::new(&format!("creature:{slug}")).unwrap())
            .unwrap_or_else(|| panic!("no creature:{slug}"))
    };
    for (slug, level) in [
        ("revelosh", 40),
        ("baelog", 41),
        ("eric_the_swift", 40),
        ("olaf", 40),
        ("ironaya", 40),
        ("ancient_stone_keeper", 44),
        ("galgann_firehammer", 45),
        ("grimlok", 45),
        ("archaedas", 47),
    ] {
        let boss = creature(slug);
        assert_eq!(boss.classification, Classification::Boss, "{slug}");
        assert_eq!(boss.level, [level, level], "{slug}");
        assert!(!boss.abilities.is_empty(), "{slug} has no abilities");
        assert!(boss.loot.is_some(), "{slug} has no loot table");
    }
    assert_eq!(
        creature("earthen_guardian").classification,
        Classification::Normal
    );
    assert_eq!(
        creature("vault_warder").classification,
        Classification::Elite
    );
    for (slug, bp, ability) in [
        ("ironaya", 5000, "ability:creature.war_stomp"),
        ("grimlok", 3000, "ability:creature.grimlok_bloodlust"),
    ] {
        let list = db.by_id(&creature(slug).gambits).unwrap();
        assert!(
            list.gambits.iter().any(|g| matches!(
                g.condition,
                idle_content::combat::Condition::SelfHpBelowBp { bp: b } if b == bp
            ) && matches!(&g.ability, AbilityRef::Ability(a) if a.as_str() == ability)),
            "{slug} does not use {ability} below {bp} bp"
        );
        let id = idle_content::id::AbilityId::new(ability).unwrap();
        assert!(
            db.by_id(&id).unwrap().cooldown_ticks >= 18000,
            "{ability} is not once a fight"
        );
    }
}

// [DGN-002] Spec 14 §3.4 (generalises spec 13 §7.3's RFC → WC → DM): the
// `unlock_requires` graph of every dungeon in content is one chain rooted at
// RFC, each dungeon's tier one more than the tier of the one it requires.
#[test]
fn dungeons_form_one_unlock_chain() {
    let db = base();
    let mut dungeons: Vec<_> = db.table::<kind::Dungeon>().iter().map(|(_, d)| d).collect();
    dungeons.sort_by_key(|d| d.tier);
    let root = dungeons[0];
    assert_eq!(root.id.as_str(), "dungeon:ragefire_chasm");
    assert!(
        root.unlock_requires.is_empty(),
        "RFC must be the root dungeon"
    );
    assert_eq!(root.tier, 1);
    for pair in dungeons.windows(2) {
        let (prev, next) = (pair[0], pair[1]);
        let req: Vec<&str> = next.unlock_requires.iter().map(|r| r.as_str()).collect();
        assert_eq!(req, [prev.id.as_str()], "{} requires", next.id);
        assert_eq!(next.tier, prev.tier + 1, "{} tier", next.id);
    }
}

// [DGN-003] [V1-007] Spec 14 §3.4: every dungeon's clear chest is
// `loot:chest.<slug>`, its first roll is guaranteed and draws only Uncommon or
// better, and the first clear unlocks at least one modifier.
#[test]
fn every_dungeon_has_its_clear_chest_and_a_modifier() {
    let db = base();
    for (_, d) in db.table::<kind::Dungeon>().iter() {
        let id = d.id.as_str();
        let slug = id.strip_prefix("dungeon:").unwrap();
        assert_eq!(d.clear_loot.as_str(), format!("loot:chest.{slug}"), "{id}");
        let chest = db.by_id(&d.clear_loot).expect("chest resolves");
        let first = chest.entries.first().expect("chest has a roll");
        assert_eq!(first.chance_bp, 10000, "{id}: first roll is guaranteed");
        let mut stack = vec![first.clone()];
        let mut items = 0;
        while let Some(e) = stack.pop() {
            if let Some(i) = &e.item {
                items += 1;
                let def = db.by_id(i).expect("item resolves");
                assert!(def.quality >= Quality::Uncommon, "{id}: {i} below Uncommon");
            }
            if let Some(r) = &e.reference {
                stack.extend(db.by_id(r).expect("reference resolves").entries.clone());
            }
        }
        assert!(items > 0, "{id}: the guaranteed roll holds no item");
        assert!(!d.unlocks_modifiers.is_empty(), "{id}: unlocks no modifier");
    }
}

// [DGN-004] Spec 14 §3.4: no dungeon's level range tops the level cap.
#[test]
fn every_dungeon_fits_the_level_cap() {
    let db = base();
    let cap = db.tuning().progression.level_cap;
    for (_, d) in db.table::<kind::Dungeon>().iter() {
        let [lo, hi] = d.level_range;
        assert!(lo <= hi && hi <= cap, "{}: {lo}-{hi} vs cap {cap}", d.id);
    }
}

// [V1-011] [V1-005] Spec 13 §3.2, ADR-0048 D2 (task 5.1.1): no encounter-free
// segment but the entrance is longer than 150 ticks, so a walk is never
// minutes of corridor with nothing in it; and every zone a segment rolls
// encounters in has packs.
#[test]
fn v1_walks_have_no_long_empty_stretches() {
    let db = base();
    for (_, d) in db.table::<idle_content::id::kind::Dungeon>().iter() {
        let id = d.id.as_str();
        for s in d.segments.iter().skip(1) {
            assert!(
                s.encounters || s.length_ticks <= 150,
                "{id} {}: {} ticks with no fights",
                s.id,
                s.length_ticks
            );
            if s.encounters {
                assert!(
                    d.pack_table
                        .iter()
                        .any(|e| e.zones.iter().any(|z| z == &s.zone)),
                    "{id} {}: zone {} has no packs",
                    s.id,
                    s.zone
                );
            }
        }
    }
}

// [V1-007] Spec 13 §4.4, §5.4, §6.4 (task 2.3.5): each clear chest rolls one guaranteed
// item and its stated second chance from a pool holding the spec's named boss drops of
// Uncommon or better, WC's also holding the four quest-reward stand-ins (D11). The named
// Commons stay out, and nothing in a pool is below Uncommon. WC's and DM's pools are all
// exported items; RFC's world-drop greens are placeholders until task 2.3.6.
#[test]
fn clear_chests_hold_their_required_items() {
    use idle_content::id::LootId;
    use idle_content::progression::LootTableDef;
    struct Chest {
        id: &'static str,
        second_bp: Option<u32>,
        all_exported: bool,
        required: &'static [&'static str],
        left_out: &'static [&'static str],
    }
    let chests = [
        Chest {
            id: "loot:chest.ragefire_chasm",
            second_bp: None,
            all_exported: false,
            required: &[
                "item:subterranean_cape",
                "item:cursed_felblade",
                "item:crystalline_cuffs",
                "item:robe_of_evocation",
                "item:cavedweller_bracers",
                "item:chanting_blade",
            ],
            left_out: &[],
        },
        Chest {
            id: "loot:chest.wailing_caverns",
            second_bp: Some(2500),
            all_exported: true,
            required: &[
                "item:belt_of_the_fang",
                "item:cobrahns_grasp",
                "item:robe_of_the_moccasin",
                "item:leggings_of_the_fang",
                "item:stinging_viper",
                "item:armor_of_the_fang",
                "item:venomstrike",
                "item:savage_trodders",
                "item:footpads_of_the_fang",
                "item:serpent_gloves",
                "item:glowing_lizardscale_cloak",
                "item:tail_spike",
                "item:living_root",
                "item:seedcloud_buckler",
                "item:sporid_cape",
                "item:mutant_scale_breastplate",
                "item:slime_encrusted_pads",
                "item:deep_fathom_ring",
                "item:kreshs_back",
                // The stand-ins; Leggings of the Fang above is the fourth.
                "item:crescent_staff",
                "item:wingblade",
                "item:deviate_scale_belt",
            ],
            left_out: &["item:serpents_shoulders", "item:worn_turtle_shell_shield"],
        },
        Chest {
            id: "loot:chest.deadmines",
            second_bp: Some(3500),
            all_exported: true,
            required: &[
                "item:rockslicer",
                "item:buzz_saw",
                "item:taskmaster_axe",
                "item:gold_flecked_gloves",
                "item:lavishly_jeweled_ring",
                "item:smelting_pants",
                "item:smites_mighty_hammer",
                "item:thiefs_blade",
                "item:smites_reaver",
                "item:emberstone_staff",
                "item:blackened_defias_belt",
                "item:impaling_harpoon",
                "item:cruel_barb",
                "item:blackened_defias_armor",
                "item:cape_of_the_brotherhood",
                "item:corsairs_overshirt",
            ],
            left_out: &["item:rhahkzors_hammer", "item:buzzer_blade"],
        },
    ];
    let db = base();
    for Chest {
        id,
        second_bp,
        all_exported,
        required,
        left_out,
    } in chests
    {
        let chest: &LootTableDef = db.by_id(&LootId::new(id).unwrap()).unwrap();
        let mut rolls = chest.entries.iter().map(|e| e.chance_bp);
        assert_eq!(rolls.next(), Some(10000), "{id}: first roll is guaranteed");
        assert_eq!(rolls.next(), second_bp, "{id}: second roll");
        assert_eq!(rolls.next(), None, "{id}: extra roll");

        let mut items = BTreeSet::new();
        let mut stack = vec![chest];
        while let Some(t) = stack.pop() {
            for e in &t.entries {
                if let Some(i) = &e.item {
                    items.insert(i.as_str());
                    let def = db.by_id(i).expect("item resolves");
                    assert!(
                        def.quality >= Quality::Uncommon,
                        "{id}: {i} is below Uncommon"
                    );
                    assert!(
                        !all_exported || def.source.is_some(),
                        "{id}: {i} is not an exported item"
                    );
                }
                if let Some(r) = &e.reference {
                    stack.push(db.by_id(r).expect("reference resolves"));
                }
            }
        }
        for q in required {
            assert!(items.contains(q), "{id} lacks {q}");
        }
        for q in left_out {
            assert!(!items.contains(q), "{id} holds the Common {q}");
        }
    }
}

// [PROG-061] Spec 13 §3.1, spec 08 §3.9 (backlog 1.10.7): every
// `unlock: dungeon_clear` modifier is unlocked by some dungeon's first
// clear, and every `unlocks_modifiers` entry is such a modifier.
#[test]
fn every_dungeon_clear_modifier_has_an_unlocking_dungeon() {
    use idle_content::run::ModifierUnlock;
    let db = base();
    let unlocked: BTreeSet<&str> = db
        .table::<kind::Dungeon>()
        .iter()
        .flat_map(|(_, d)| d.unlocks_modifiers.iter().map(|m| m.as_str()))
        .collect();
    let gated: BTreeSet<&str> = db
        .table::<kind::Modifier>()
        .iter()
        .filter(|(_, m)| m.unlock == ModifierUnlock::DungeonClear)
        .map(|(_, m)| m.id.as_str())
        .collect();
    assert_eq!(unlocked, gated);
}

// [V1-004] Spec 13 §5.3/§6.3: boss control effects last as long as the
// boss table says, whether from the shared aura or an ability's
// `duration_override_ticks` (Sneed's Terrify is 30 ticks, Mutanus's 40).
#[test]
fn v1_boss_control_durations_match_spec_13() {
    use idle_content::id::{AuraId, CreatureId};
    let db = base();
    for (creature, aura, ticks) in [
        ("creature:sneed", "aura:creature.terrify", 30),
        ("creature:mutanus", "aura:creature.terrify", 40),
        ("creature:kresh", "aura:creature.tendon_rip", 200),
        ("creature:lady_anacondra", "aura:creature.sleep", 60),
        ("creature:mr_smite", "aura:creature.smite_slam_stun", 20),
        ("creature:rhahkzor", "aura:creature.smash_stun", 10),
    ] {
        let c = db.by_id(&CreatureId::new(creature).unwrap()).unwrap();
        let base_ticks = db
            .by_id(&AuraId::new(aura).unwrap())
            .unwrap()
            .duration_ticks;
        let found: Vec<Option<u32>> = c
            .abilities
            .iter()
            .flat_map(|a| db.by_id(a).unwrap().effects.iter())
            .filter_map(|e| match e {
                Effect::ApplyAura {
                    aura: a,
                    duration_override_ticks,
                    ..
                } if a.as_str() == aura => Some(duration_override_ticks.or(base_ticks)),
                _ => None,
            })
            .collect();
        assert_eq!(found, [Some(ticks)], "{creature} {aura}");
    }
}

// [V1-004] [ABIL-060] Spec 13 §6.2: Frost Nova-lite freezes the party's
// ATB for 20 ticks. An `atb_rate` modifier cannot do that (speed is
// floored at `atb_speed_min_bp`, spec 04), so the aura carries the
// `stunned` flag, which stops the bar and every action.
#[test]
fn frost_nova_freezes_the_atb() {
    use idle_content::abilities::UnitFlag;
    use idle_content::id::AuraId;
    let db = base();
    let nova = db
        .by_id(&AuraId::new("aura:creature.frost_nova").unwrap())
        .unwrap();
    assert_eq!(nova.duration_ticks, Some(20));
    assert!(nova.modifiers.iter().any(|m| matches!(
        m,
        Modifier::Flag {
            flag: UnitFlag::Stunned
        }
    )));
    assert!(
        !nova
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::AtbRate { .. }))
    );
}

/// Spec 08 §3.4: whether an item of `kind` goes into `slot` for a class
/// (a one-hander also fits the off hand of a dual-wielder).
fn fits_slot(kind: SlotKind, slot: Slot, dual_wield: bool) -> bool {
    match kind {
        SlotKind::OneHand => slot == Slot::MainHand || (slot == Slot::OffHand && dual_wield),
        SlotKind::MainHandOnly | SlotKind::TwoHand => slot == Slot::MainHand,
        SlotKind::OffHand => slot == Slot::OffHand,
        SlotKind::Ranged => slot == Slot::Ranged,
        SlotKind::Chest => slot == Slot::Chest,
        SlotKind::Legs => slot == Slot::Legs,
        SlotKind::Hands => slot == Slot::Hands,
        _ => false,
    }
}

// [PROG-042] Spec 08 §3.6, spec 07 §3.4 step 8: for every
// `random_gear_bands` band, every spec, and every slot in its
// `starter_slots`, a hero at the band's lowest level can wear at least one
// `random_gear` item from that band (so weapons are always filled and the
// fill chance alone decides the other slots). Task 1.1.10.
#[test]
fn every_band_and_starter_slot_has_random_gear() {
    let db = base();
    let gear: Vec<_> = db
        .table::<kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .filter(|i| i.tags.iter().any(|t| t == "random_gear"))
        .collect();
    assert!(!db.tuning().loot.random_gear_bands.is_empty());
    let mut missing = Vec::new();
    for &[lo, hi] in &db.tuning().loot.random_gear_bands {
        for (key, spec) in db.table::<kind::Spec>().iter() {
            let class = db.get(db.spec_class(key));
            for &slot in &spec.starter_slots {
                let wearable = gear.iter().any(|i| {
                    (lo..=hi).contains(&i.required_level)
                        && i.required_level <= lo
                        && fits_slot(i.slot_kind, slot, class.dual_wield)
                        && (i.armor_type == ArmorType::None
                            || class.armor_proficiency.contains(&i.armor_type))
                        && i.weapon_type
                            .is_none_or(|w| class.weapon_proficiency.contains(&w))
                        && i.class_mask.as_ref().is_none_or(|m| m.contains(&class.id))
                });
                if !wearable {
                    missing.push(format!("{lo}-{hi} {} {slot:?}", spec.id.as_str()));
                }
            }
        }
    }
    assert_eq!(missing, Vec::<String>::new());
}

// [V1-007] Spec 13 §4.4: RFC's clear chest draws from a reference table of the boss
// drops plus green world drops of ilvl 15–20; every such real `random_gear`
// green is in it, and a stand-in is no world drop. Tasks 1.1.10, 2.3.6.
#[test]
fn rfc_chest_references_the_world_drop_greens() {
    let db = base();
    let chest = db
        .table::<kind::Loot>()
        .iter()
        .map(|(_, t)| t)
        .find(|t| t.id.as_str() == "loot:chest.ragefire_chasm")
        .expect("RFC chest");
    let mut reachable = BTreeSet::new();
    let mut stack: Vec<_> = vec![chest];
    while let Some(t) = stack.pop() {
        for e in &t.entries {
            if let Some(i) = &e.item {
                reachable.insert(i.as_str().to_owned());
            }
            if let Some(r) = &e.reference {
                stack.push(db.by_id(r).expect("reference resolves"));
            }
        }
    }
    let greens: Vec<&str> = db
        .table::<kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .filter(|i| {
            i.quality == Quality::Uncommon
                && (15..=20).contains(&i.item_level)
                && i.tags.iter().any(|t| t == "random_gear")
                && i.source.as_ref().is_some_and(|s| s.vmangos_entry.is_some())
        })
        .map(|i| i.id.as_str())
        .collect();
    assert!(!greens.is_empty(), "no ilvl 15–20 random_gear greens");
    let unreferenced: Vec<&str> = greens
        .into_iter()
        .filter(|g| !reachable.contains(*g))
        .collect();
    assert_eq!(unreferenced, Vec::<&str>::new());
}

// [PROG-042] Task 2.3.6, D3: the gear pools are real items. An authored item in
// `random_gear` or `bracket_blue` is a stand-in, and says why no real item fits; an
// exported one carries its entry and no such note.
#[test]
fn every_gear_pool_item_is_real_or_a_stand_in_with_a_reason() {
    let db = base();
    let set = &db.tuning().gear_presets.sets["bracket_blue"].items;
    let mut stand_ins = 0;
    let mut real = 0;
    let mut wrong = Vec::new();
    for (_, i) in db.table::<kind::Item>().iter() {
        let in_pool = i.tags.iter().any(|t| t == "random_gear") || set.contains(&i.id);
        if !in_pool {
            continue;
        }
        let source = i.source.as_ref();
        if source.and_then(|s| s.vmangos_entry).is_some() {
            real += 1;
            continue;
        }
        stand_ins += 1;
        let reason = source.and_then(|s| s.notes.as_deref());
        // D3's stand-ins, and the level-30, level-35, level-40, level-45, level-50, level-55
        // and level-60 bands' (issues #31, #40, #43, #45, #47, #49, #53), each say why.
        let prefixes = [
            "Stand-in (D3, task 2.3.6): ",
            "Stand-in (issue #31, I31.6): ",
            "Stand-in (issue #40, I40.2): ",
            "Stand-in (issue #43, I43.3): ",
            "Stand-in (issue #45, I45.2): ",
            "Stand-in (issue #47, I47.2): ",
            "Stand-in (issue #49, I49.2): ",
            "Stand-in (issue #53, I53.3): ",
        ];
        if !reason.is_some_and(|n| prefixes.iter().any(|p| n.starts_with(p))) {
            wrong.push(i.id.as_str());
        }
    }
    assert_eq!(wrong, Vec::<&str>::new());
    assert!(real > stand_ins * 5, "{real} real, {stand_ins} stand-ins");
}

// [V1-003] [V1-008] Every creature a dungeon's packs can field, and anything summoned
// into a fight, came from the export: it records its vmangos entry and a real display
// id. Only the invented creatures of the event packs (`events/`, task 2.3.1) may lack
// them, and a dungeon pack may not borrow one.
#[test]
fn every_pack_creature_has_a_vmangos_entry_and_a_display_id() {
    let db = base();
    let mut event_only = BTreeSet::new();
    let mut in_dungeon_pack = BTreeSet::new();
    for (_, pack) in db.table::<kind::Pack>().iter() {
        let side = if pack.id.as_str().starts_with("pack:event.") {
            &mut event_only
        } else {
            &mut in_dungeon_pack
        };
        side.extend(pack.units.iter().map(|u| u.creature.as_str()));
    }
    assert!(!event_only.is_empty() && !in_dungeon_pack.is_empty());

    let mut checked = 0;
    let mut wrong = Vec::new();
    for (_, c) in db.table::<kind::Creature>().iter() {
        let id = c.id.as_str();
        if event_only.contains(id) && !in_dungeon_pack.contains(id) {
            continue;
        }
        checked += 1;
        let entry = c.source.as_ref().and_then(|s| s.vmangos_entry);
        if entry.is_none() || c.display.display_id == 0 {
            wrong.push(id);
        }
    }
    assert_eq!(wrong, Vec::<&str>::new());
    // Spec 13's 53 kits, spec 14's 26 for Shadowfang Keep (issue #31, I31.8), 27 for
    // Blackfathom Deeps (issue #32, I32.3), 32 for Razorfen Kraul (issue #40, I40.4) and 9 for
    // the Scarlet Monastery Library (issue #43, I43.5), 8 for the Armory (issue #44, I44.3),
    // 8 for the Cathedral (issue #45, I45.4), 16 for Razorfen Downs' trash (issue #46,
    // I46.2) and 6 for its bosses and the Frost Spectre (I46.3), 18 for Uldaman's trash
    // (issue #47, I47.4) and 11 for its bosses and Archaedas' statues (I47.5), 14 for
    // Zul'Farrak's trash (issue #48, I48.2) and 16 for its bosses and adds (I48.3), 15 for
    // Maraudon's outer trash (issue #49, I49.4), 7 for its inner trash (I49.5) and 10 for its
    // bosses and adds (I49.6), 9 for the Temple of Atal'Hakkar's ring trash (issue #52,
    // I52.2), 9 for its inner trash (I52.3), 9 for its first bosses (I52.4) and 9 for its
    // other bosses and the flames event's creatures (I52.5), 16 for the Blackrock Depths
    // Detention Block's trash (issue #53, I53.5), 11 for its Upper City's trash (I53.6), 10
    // for the Detention Block's first bosses (I53.7) and 6 for its other bosses and Bael'Gar's
    // Spawn (I53.8), 9 for the Upper City's first bosses and their Cronies (I53.10), 10 for
    // its other bosses (I53.11), 9 for Lower Blackrock Spire's Scarshield halls, Spirestone
    // ogres and Omokk (issue #54, I54.2), 10 for its Smolderthorn trolls, Vosh'gajin and Voone
    // (I54.3), 8 for its Firebrands, spiders, Scorpid and Smolderweb (I54.4), 11 for its
    // Bloodaxe side, Zigris, Halycon, Gizrul and Wyrmthalak (I54.5), 11 for Upper Blackrock
    // Spire's trash (I54.7), 7 for its Incarcerators, Emberseer, Rookery, Solakar and Goraluk
    // (I54.8), 8 for the Stadium waves, Gyth, Rend, The Beast,
    // Drakkisath and his guards (I54.9), 11 for Dire Maul: East's Warpwood, Pusillin and Alzzin
    // (issue #55, I55.2), 11 for its Wildspawn, Zevrim, Hydrospawn, Lethtendris and Pimgib
    // (I55.3), 9 for Dire Maul: West's gardens, prison elementals and Tendris Warpwood (I55.5),
    // 9 for its Highborne court (I55.6), 6 for its bosses, Ferra and the Eyes of Immol'thar (I55.7),
    // 9 for Dire Maul: North's Gordok, Guard Mol'dar and Stomper Kreeg (I55.9), 5 for its
    // Fengus, Slip'kik, Kromcrush, Cho'Rush and King Gordok (I55.10), 9 for Scholomance's upper
    // halls (issue #56, I56.2), 9 for its lower halls (I56.3), 7 for its first bosses (I56.4),
    // 8 for the Ossuary's six, Gandling and his Risen Guardian (I56.5), 10 for Stratholme: Main
    // Gate's streets, Hearthsinger, The Unforgiven and Timmy (issue #57, I57.2), 9 for its
    // Scarlet Bastion trash, Malor and Galford (I57.3), 4 for Willey, his Crimson Rifleman,
    // Dathrohan and Balnazzar (I57.4), 9 for Stratholme: Service Entrance's Gauntlet and
    // Barthilas (I57.6), 6 for its Thuzadin, Anastari, Nerub'enkan and Maleki (I57.7), 6 for its
    // abominations, Ramstein, the Black Guard, Rivendare and his skeletons (I57.8):
    // `tools/vmangos-export/creature_kits.json`.
    assert_eq!(
        checked,
        53 + 26
            + 27
            + 32
            + 9
            + 8
            + 8
            + 16
            + 6
            + 18
            + 11
            + 14
            + 16
            + 15
            + 7
            + 10
            + 9
            + 9
            + 9
            + 9
            + 16
            + 11
            + 10
            + 6
            + 9
            + 10
            + 9
            + 10
            + 8
            + 11
            + 11
            + 7
            + 8
            + 11
            + 11
            + 9
            + 9
            + 6
            + 9
            + 5
            + 9
            + 9
            + 7
            + 8
            + 10
            + 9
            + 4
            + 9
            + 6
            + 6
    );
}

// [V1-003] Spec 09 §6: everything that can be worn says what it looks like: the export's
// items, and each stand-in, whose choice of a real display carries a reason. Only a
// consumable may have no display id. `just export-check` holds the ids to the dump.
#[test]
fn every_wearable_item_has_a_display_id() {
    let db = base();
    let mut wrong = Vec::new();
    let (mut worn, mut consumables) = (0, 0);
    for (_, item) in db.table::<kind::Item>().iter() {
        if !item.is_equipment() {
            // A consumable or an ability book (issue #68): never worn.
            consumables += u32::from(item.on_use_aura.is_some());
            continue;
        }
        worn += 1;
        let stand_in = item
            .source
            .as_ref()
            .is_none_or(|s| s.vmangos_entry.is_none());
        let reason = item
            .notes
            .as_deref()
            .is_some_and(|n| n.starts_with("Looks like "));
        if item.display_id == 0 || (stand_in && !reason) {
            wrong.push(item.id.as_str());
        }
    }
    assert_eq!(wrong, Vec::<&str>::new());
    assert_eq!(consumables, 4);
    // Issue #31, I31.6: the export's 31 items of the [30,34] band and bracket_blue's level-25
    // tier, and the band's 4 stand-ins.
    // I31.8: Shadowfang Keep's 79 exported items. I32.3: Blackfathom Deeps' 55.
    // I32.6: bracket_blue's level-27 tier, 19 exported items.
    // Issue #40, I40.2: the [35,39] band's 12 exported items and 4 stand-ins, and the
    // [25,29] band's leather gloves. I40.4: Razorfen Kraul's 107 exported items.
    // I40.7: bracket_blue's level-32 tier, 16 exported items.
    // Issue #43, I43.3: the [40,44] band's 12 exported items and 5 stand-ins. I43.5: the
    // Scarlet Monastery Library's 94 exported items. I43.8: bracket_blue's level-36 tier, 26.
    // Issue #44, I44.3: the Scarlet Monastery Armory's 40 exported items. I44.6:
    // bracket_blue's level-39 tier, 22.
    // Issue #45, I45.2: the [45,49] band's 10 exported items and 7 stand-ins. I45.4: the
    // Scarlet Monastery Cathedral's 68 exported items. I45.7:
    // bracket_blue's level-41 tier, 22.
    // Issue #46, I46.2: Razorfen Downs' trash, 16 exported items. I46.3: its bosses' 8,
    // summed with issue #47, I47.2: the [50,54] band's 5 exported items and 12 stand-ins (25).
    // Issue #47, I47.4: Uldaman's trash, 152 exported items. I47.5: its bosses' 14.
    // I47.8: bracket_blue's level-46 tier, 26.
    // Issue #48, I48.2: Zul'Farrak's trash, 42 exported items. I48.3: its bosses' 17.
    // I48.6: bracket_blue's level-47 tier, 9.
    // Issue #49, I49.2: the [55,59] band's 7 exported items and 10 stand-ins. I49.5:
    // Maraudon's inner trash, 71 exported items (the outer trash's were all shared). I49.6:
    // its bosses' 26. I49.9: bracket_blue's level-50 tier, 31.
    // Issue #52, I52.2: the Temple of Atal'Hakkar's ring trash, 8 exported items. I52.3: its
    // inner trash's 50. I52.4: its first bosses' 5. I52.5: its other bosses' and the flames
    // event creatures' 15. I52.8: bracket_blue's level-54 tier, 58.
    // Issue #53, I53.3: the [60,64] band's 17 stand-ins (vanilla has no real one).
    // I53.5: the Blackrock Depths Detention Block's trash, 94 exported items.
    // I53.6: its Upper City's trash, 13 exported items. I53.7: the Detention Block's first
    // bosses' 22. I53.8: its other bosses' 10. I53.10: the Upper City's first bosses' and
    // their Cronies' 15. I53.11: its other bosses' 25 (with six of the Chest of the Seven's
    // Rares from extra_items.txt). I53.14: bracket_blue's level-55 and level-58 tiers, 32.
    // Issue #54, I54.2: Lower Blackrock Spire's Scarshield halls, Spirestone ogres and Omokk, 47.
    // I54.3: its Smolderthorn trolls, Vosh'gajin and Voone, 11. I54.4: its Firebrands, spiders,
    // Scorpid and Smolderweb, 3. I54.5: its Bloodaxe side, Zigris, Halycon,
    // Gizrul and Wyrmthalak, 48. I54.7: Upper Blackrock Spire's trash, 17. I54.8: its
    // Incarcerators, Emberseer, Rookery, Solakar and Goraluk, 12. I54.9: its Stadium waves,
    // Gyth, Rend, The Beast, Drakkisath and his guards, 33. I54.12: bracket_blue's level-59 tier, 2.
    // Issue #55, I55.2: Dire Maul: East's Warpwood, Pusillin and Alzzin, 9. I55.3: its
    // Wildspawn, Zevrim, Hydrospawn, Lethtendris and Pimgib, 15. I55.5: Dire Maul: West's gardens,
    // prison elementals and Tendris Warpwood, 8. I55.6: its Highborne court, 2. I55.7: its bosses, 28.
    // I55.9: Dire Maul: North's Gordok, Guard Mol'dar and Stomper Kreeg, 15.
    // I55.10: its Fengus, Slip'kik, Kromcrush, Cho'Rush and King Gordok, 15.
    // I55.13: bracket_blue's level-57 tier, 34 exported Rares (12 more already in the pack), and
    // 3 of the level-58 tier's extra items gone, outworn by it (Heartseeker, Wyrmtongue
    // Shoulders, Grand Crusader's Helm).
    // Issue #56, I56.2: Scholomance's upper halls, 4. I56.3: its lower halls, 4. I56.4: its first
    // bosses, 30. I56.5: the Ossuary's six and Gandling, 38.
    // Issue #57, I57.2: Stratholme: Main Gate's streets, Hearthsinger, The Unforgiven and Timmy, 16.
    // I57.3: its Scarlet Bastion trash, Malor and Galford, 6. I57.4: Willey, Dathrohan and
    // Balnazzar, 16. I57.6: Stratholme: Service Entrance's Gauntlet and Barthilas, 5. I57.7: its
    // Thuzadin, Anastari, Nerub'enkan and Maleki, 24. I57.8: its Slaughterhouse, Ramstein and
    // Rivendare, 25.
    // Issue #58, I58.1: 3 gone, the Red and Green Winter Hats and the Bouquet of Red Roses,
    // whose loot rows only roll during a game event ([PROG-031]).
    assert_eq!(
        worn,
        636 + 29
            + 79
            + 55
            + 19
            + 17
            + 107
            + 16
            + 17
            + 94
            + 26
            + 40
            + 22
            + 17
            + 68
            + 22
            + 16
            + 25
            + 152
            + 14
            + 26
            + 42
            + 17
            + 9
            + 17
            + 71
            + 26
            + 31
            + 8
            + 50
            + 5
            + 15
            + 58
            + 17
            + 94
            + 13
            + 22
            + 10
            + 15
            + 25
            + 32
            + 47
            + 11
            + 3
            + 48
            + 17
            + 12
            + 33
            + 2
            + 9
            + 15
            + 8
            + 2
            + 28
            + 15
            + 15
            + 34
            - 3
            + 4
            + 4
            + 30
            + 38
            + 16
            + 6
            + 16
            + 5
            + 24
            + 25
            - 3,
        "the export's items and the stand-ins"
    );
}

// [PRES-063] The tooltip's speed line: an item that deals damage says how fast, the
// export's from `delay` and each stand-in from the real item it looks like; an item
// that deals none has no speed. `just export-check` holds the export's to the dump.
#[test]
fn every_weapon_has_a_speed_and_nothing_else_does() {
    let db = base();
    let mut wrong = Vec::new();
    let mut weapons = 0;
    for (_, item) in db.table::<kind::Item>().iter() {
        let weapon = item.raw.dps_x100 != 0;
        weapons += usize::from(weapon);
        if weapon != (item.raw.speed_ms > 0) {
            wrong.push(item.id.as_str());
        }
    }
    assert_eq!(wrong, Vec::<&str>::new());
    assert!(weapons > 8, "more than the 8 stand-ins: {weapons}");
}

// [V1-003] Spec 09 §6: `creature_equip_template` reaches every creature that has a row
// (34 of spec 13's 53 kits, 6 of Shadowfang Keep's 26, 12 of Blackfathom Deeps' 27 and 25 of
// Razorfen Kraul's 32 (issue #40, I40.4), 7 of the Scarlet Monastery Library's 9 (issue #43, I43.5), all 8 of
// the Armory's (issue #44, I44.3), all 8 of the Cathedral's (issue #45, I45.4), 7 of
// Razorfen Downs' 16 trash (issue #46, I46.2), none of its 6 boss kits (I46.3), 12 of
// Uldaman's 18 trash (issue #47, I47.4), 7 of its 11 boss and statue kits (I47.5), 9 of
// Zul'Farrak's 14 trash (issue #48, I48.2), 13 of its 16 boss and add kits (I48.3), 5 of
// Maraudon's 15 outer trash (issue #49, I49.4), none of its 7 inner trash (I49.5), 3 of its 10 boss and add kits
// (I49.6), 3 of the Temple of Atal'Hakkar's 9 ring trash (issue #52, I52.2), 5 of its 9 inner
// trash (I52.3), 8 of its first 9 bosses (I52.4), 9 of the Blackrock Depths
// Detention Block's 16 trash (issue #53, I53.5), 7 of its Upper City's 11 trash (I53.6), 5 of the
// Detention Block's first 10 bosses (I53.7), 2 of its other 6 boss and add kits (I53.8), 8 of
// the Upper City's first 9 boss and add kits (I53.10), 8 of its other 10 bosses (I53.11), 8 of Lower
// Blackrock Spire's first 9 kits (issue #54, I54.2; the Scarshield Worg holds none), 9 of its 10
// Smolderthorn, Vosh'gajin and Voone kits (I54.3), 4 of its 8 Firebrand, spider, Scorpid and
// Smolderweb kits (I54.4: the four Firebrands; the beasts hold none), 7 of its 11
// Bloodaxe, Zigris, Halycon, Gizrul and Wyrmthalak kits (I54.5), all 11 of Upper Blackrock
// Spire's trash kits (I54.7), 5 of its 7 Incarcerator, Emberseer, Rookery, Solakar and Goraluk
// kits (I54.8: Emberseer and the Rookery Whelp hold none), 5 of its 8 Stadium, Gyth, Rend, Beast
// and Drakkisath kits (I54.9: the Chromatic Whelp, Gyth and The Beast hold none), none of Dire
// Maul: East's 11 Warpwood, Pusillin and Alzzin kits (issue #55, I55.2), 5 of its 11 Wildspawn,
// Zevrim, Hydrospawn, Lethtendris and Pimgib kits (I55.3: the Satyr, Betrayer, Rogue,
// Shadowstalker and Lethtendris), none of Dire Maul: West's 9 gardens, prison elemental and
// Tendris Warpwood kits (I55.5), 2 of its 9 Highborne court kits (I55.6: the Eldreth Seether and
// Sorcerer), 2 of its 6 boss kits (I55.7: Illyanna Ravenoak and Prince Tortheldrin), 5 of Dire
// Maul: North's 9 Gordok, Mol'dar and Kreeg kits (I55.9: the Brute, Reaver, Captain, Guard
// Mol'dar and Stomper Kreeg), all 5 of its Fengus, Slip'kik, Kromcrush, Cho'Rush and King
// Gordok kits (I55.10), 6 of Scholomance's 9 upper-hall kits (issue #56, I56.2: the Spectral
// Tutor and Researcher and the Dark Summoner hold none), 2 of its 9 lower-hall kits (I56.3: the
// Scholomance Handler and Occultist), 4 of its 7 first-boss kits (I56.4: Jandice, her Illusion,
// Kirtonos and Marduk; Rattlegore, Vectus and Ras hold none), 6 of its 8 Ossuary and Gandling
// kits (I56.5: The Ravenian and the Risen Guardian hold none), 3 of Stratholme: Main Gate's 10
// street and first-boss kits (issue #57, I57.2: the Skeletal Guardian and Berserker and
// Hearthsinger Forresten), all 9 of its Scarlet Bastion, Malor and Galford kits (I57.3), 3 of its
// 4 Crusade kits (I57.4: Balnazzar, a dreadlord, holds none), none of Stratholme: Service
// Entrance's 9 Gauntlet kits (I57.6), 4 of its 6 ziggurat kits (I57.7: the three Thuzadin and
// Maleki; Anastari and Nerub'enkan hold none), 2 of its 6 Slaughterhouse kits (I57.8: the Black
// Guard Sentry and Baron Rivendare); the exporter
// stops on one that does not resolve). The hands are the
// right way round, read from the worked cases in the dump.
#[test]
fn kit_creatures_hold_their_weapons() {
    let db = base();
    let held = |id: &str| {
        let (_, def) = db
            .table::<kind::Creature>()
            .iter()
            .find(|(_, c)| c.id.as_str() == id)
            .unwrap_or_else(|| panic!("no {id}"));
        let h = &def.display.held;
        (h.main_hand, h.off_hand, h.ranged)
    };
    let armed = db
        .table::<kind::Creature>()
        .iter()
        .filter(|(_, c)| !c.display.held.is_empty())
        .count();
    assert_eq!(
        armed,
        34 + 6
            + 12
            + 25
            + 7
            + 8
            + 8
            + 7
            + 12
            + 7
            + 9
            + 13
            + 5
            + 3
            + 3
            + 5
            + 8
            + 9
            + 7
            + 5
            + 2
            + 8
            + 8
            + 8
            + 9
            + 4
            + 7
            + 11
            + 5
            + 5
            + 5
            + 2
            + 2
            + 5
            + 5
            + 6
            + 2
            + 4
            + 6
            + 3
            + 9
            + 3
            + 4
            + 2
    );
    // Scimitar and falchion: two weapons.
    assert_eq!(
        held("creature:edwin_vancleef"),
        (Some(7420), Some(7419), None)
    );
    // Dagger and bow.
    assert_eq!(
        held("creature:defias_watchman"),
        (Some(6443), None, Some(6232))
    );
    // A mace and a shield.
    assert_eq!(
        held("creature:searing_blade_enforcer"),
        (Some(7477), Some(1755), None)
    );
    // Three rows in the dump, weighted 1, 0, 0; the others are in the export report.
    assert_eq!(held("creature:mr_smite"), (Some(7420), None, None));
    // No equipment row.
    assert_eq!(held("creature:sneeds_shredder"), (None, None, None));
}

// [PROG-021] Spec 08 §3.4 checks `armor_type` against the class's
// proficiency, and spec 09 §6 maps item class/subclass to it: a 1.12 cloak
// is Armor/Cloth (class 4, subclass 1). Every cloak must say `cloth`, authored
// or exported. Review of 1.9.6 (the `bracket_blue` cloaks said `none`).
#[test]
fn every_cloak_is_cloth() {
    let db = base();
    let wrong: Vec<&str> = db
        .table::<kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .filter(|i| i.slot_kind == SlotKind::Back && i.armor_type != ArmorType::Cloth)
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(wrong, Vec::<&str>::new());
}

// [ABIL-001] Boons, curses, run modifiers, traits, talents, racials, consumables,
// boss phases and item procs act only through auras. Each def is taken apart with
// no `..`, so a new field (a stat bump of its own, say) fails to compile here until
// someone reads this; what each one names must resolve to an `AuraDef` that is
// there to carry a modifier or an effect.
#[test]
fn every_kind_of_buff_is_an_aura() {
    use idle_content::id::{AuraId, kind};
    use idle_content::progression::{ItemDef, TalentDef, TalentGrant};
    use idle_content::run::{BoonDef, ModifierDef, PackDef};
    use idle_content::{RaceDef, TraitDef};

    let db = base();
    let auras = db.table::<kind::Aura>();
    let resolve = |aura: &AuraId| {
        let def = auras.by_id(aura).unwrap_or_else(|| panic!("{aura:?}"));
        assert!(
            !def.modifiers.is_empty() || def.periodic.is_some() || !def.triggers.is_empty(),
            "{aura:?} does nothing"
        );
    };
    let mut downsides = 0;
    for (_, boon) in db.table::<kind::Boon>().iter() {
        #[rustfmt::skip]
        let BoonDef { aura, downside, id: _, name: _, icon: _, category: _, weight: _, stackable: _,
            max_stacks: _, min_dungeon_tier: _, requires_role: _, tags: _, source: _, notes: _ } = boon;
        resolve(aura);
        downsides += u32::from(downside.is_some());
        downside.iter().for_each(resolve);
    }
    assert!(downsides > 0, "a cursed boon's curse is its downside aura");
    for (_, modifier) in db.table::<kind::Modifier>().iter() {
        #[rustfmt::skip]
        let ModifierDef { on_party, on_enemies, id: _, name: _, icon: _, enemies: _,
            reward_mult_bp: _, unlock: _, tags: _, source: _, notes: _ } = modifier;
        assert!(
            on_party.is_some() || on_enemies.is_some(),
            "{:?}",
            modifier.id
        );
        on_party.iter().chain(on_enemies).for_each(resolve);
    }
    // A trait may instead inject a gambit, which only chooses among abilities.
    for (_, t) in db.table::<kind::Trait>().iter() {
        #[rustfmt::skip]
        let TraitDef { aura, gambit_inject, id: _, name: _, flavor: _, icon: _, pool: _,
            gen_weight: _, exclusive_group: _, filter: _, tags: _, source: _, notes: _ } = t;
        assert!(aura.is_some() || gambit_inject.is_some(), "{:?}", t.id);
        aura.iter().for_each(resolve);
    }
    // A racial is a trait.
    for (_, race) in db.table::<kind::Race>().iter() {
        #[rustfmt::skip]
        let RaceDef { racial_trait, id: _, name: _, faction: _, allowed_classes: _, names: _,
            appearance_ranges: _, display: _, tags: _, source: _, notes: _ } = race;
        let racial = racial_trait.as_ref().expect("every v1 race has a racial");
        assert!(db.by_id(racial).is_some(), "{racial:?}");
    }
    for (_, talent) in db.table::<kind::Talent>().iter() {
        #[rustfmt::skip]
        let TalentDef { grant, id: _, spec: _, tier: _, name: _, icon: _, description: _,
            tags: _, source: _, notes: _ } = talent;
        match grant {
            TalentGrant::Aura(aura) => resolve(aura),
            // An extra kit ability, whose effects are the same `Effect`s.
            TalentGrant::Ability(ability) => assert!(db.by_id(ability).is_some()),
        }
    }
    let mut consumables = 0;
    for (_, item) in db.table::<kind::Item>().iter() {
        // `raw` is the item's own stats, which spec 05 §1 leaves to spec 08.
        #[rustfmt::skip]
        let ItemDef { on_equip_aura, on_use_aura, raw: _, id: _, name: _, icon: _, display_id: _, quality: _,
            slot_kind: _, armor_type: _, weapon_type: _, required_level: _, item_level: _,
            class_mask: _, sell_price_copper: _, buy_price_copper: _, max_stack: _, tags: _,
            ability_book: _, source: _, notes: _ } = item;
        consumables += u32::from(on_use_aura.is_some());
        on_equip_aura.iter().chain(on_use_aura).for_each(resolve);
    }
    assert!(consumables > 0, "the base pack has consumables");
    let mut phases = 0;
    for (_, pack) in db.table::<kind::Pack>().iter() {
        #[rustfmt::skip]
        let PackDef { opening_auras, id: _, name: _, units: _, xp_mult_bp: _, loot_mult_bp: _,
            features: _, tags: _, source: _, notes: _ } = pack;
        phases += opening_auras.len();
        opening_auras.iter().for_each(resolve);
    }
    assert!(
        phases > 0,
        "the base pack has boss scripts on opening auras"
    );
}

// [ABIL-032] Creature abilities live in `abilities/creatures/` and go by
// `ability:creature.*`; nothing else does. They load as the one `ability` kind.
#[test]
fn creature_abilities_live_in_their_directory_under_their_prefix() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base/abilities");
    let ids_in = |dir: &Path| -> Vec<String> {
        let mut ids = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "json") {
                let file: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                assert_eq!(file["kind"], "ability", "{path:?}");
                for item in file["items"].as_array().unwrap() {
                    ids.push(item["id"].as_str().unwrap().to_owned());
                }
            }
        }
        ids
    };
    let creature = ids_in(&root.join("creatures"));
    assert!(!creature.is_empty());
    let db = base();
    for id in &creature {
        assert!(id.starts_with("ability:creature."), "{id}");
        assert!(db.table::<kind::Ability>().contains(id), "{id}");
    }
    for id in ids_in(&root) {
        assert!(!id.starts_with("ability:creature."), "{id}");
    }
    // Each file is a dungeon's, or the shared `common` and `events`. A dungeon's creatures are
    // exported before its def exists (spec 14 §3.3), so a slug in the exporter's dungeon set
    // counts too.
    let exported: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/vmangos-export/dungeons.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let exported: Vec<&str> = exported["dungeons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["slug"].as_str().unwrap())
        .collect();
    for entry in std::fs::read_dir(root.join("creatures")).unwrap() {
        let path = entry.unwrap().path();
        let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let dungeon = format!("dungeon:{stem}");
        assert!(
            ["common", "events"].contains(&stem.as_str())
                || exported.contains(&stem.as_str())
                || db.table::<kind::Dungeon>().contains(&dungeon),
            "{path:?}"
        );
    }
}

// [PROG-020] The item enums are closed: exactly these snake_case values and no
// others ([DOM-032]). The exporter half of the tag is Phase 2.
#[test]
fn item_enums_are_closed() {
    use idle_content::progression::WeaponType;
    use serde::de::DeserializeOwned;

    fn closed<T: DeserializeOwned + std::fmt::Debug>(values: &[&str]) {
        for value in values {
            serde_json::from_value::<T>(serde_json::json!(value)).unwrap();
        }
        for bad in ["bogus", "Head", "HEAD", ""] {
            assert!(
                serde_json::from_value::<T>(serde_json::json!(bad)).is_err(),
                "{bad}"
            );
        }
    }
    closed::<Slot>(&[
        "head",
        "shoulder",
        "chest",
        "wrist",
        "hands",
        "waist",
        "legs",
        "feet",
        "neck",
        "back",
        "finger1",
        "finger2",
        "trinket1",
        "trinket2",
        "main_hand",
        "off_hand",
        "ranged",
    ]);
    closed::<SlotKind>(&[
        "head",
        "shoulder",
        "chest",
        "wrist",
        "hands",
        "waist",
        "legs",
        "feet",
        "neck",
        "back",
        "finger",
        "trinket",
        "one_hand",
        "main_hand_only",
        "two_hand",
        "off_hand",
        "ranged",
    ]);
    closed::<ArmorType>(&["none", "cloth", "leather", "mail", "plate", "shield"]);
    closed::<WeaponType>(&[
        "axe", "axe_2h", "bow", "gun", "mace", "mace_2h", "polearm", "sword", "sword_2h", "staff",
        "fist", "dagger", "thrown", "crossbow", "wand", "misc",
    ]);
    closed::<Quality>(&["poor", "common", "uncommon", "rare"]);
    // No variant is outside those lists: these fail to compile if one is added.
    let _ = |s: Slot| match s {
        Slot::Head
        | Slot::Shoulder
        | Slot::Chest
        | Slot::Wrist
        | Slot::Hands
        | Slot::Waist
        | Slot::Legs
        | Slot::Feet
        | Slot::Neck
        | Slot::Back
        | Slot::Finger1
        | Slot::Finger2
        | Slot::Trinket1
        | Slot::Trinket2
        | Slot::MainHand
        | Slot::OffHand
        | Slot::Ranged => (),
    };
    let _ = |a: ArmorType| match a {
        ArmorType::None
        | ArmorType::Cloth
        | ArmorType::Leather
        | ArmorType::Mail
        | ArmorType::Plate
        | ArmorType::Shield => (),
    };
}

// [PROG-062] Spec 14 §3 (issue #50): every shipped dungeon names a `boss_loot_floor`, and it is
// the one-pick pool its clear chest references (the validator checks the pool's shape).
#[test]
fn every_dungeon_names_a_boss_loot_floor() {
    let db = base();
    for (_, d) in db.table::<kind::Dungeon>().iter() {
        let id = d.id.as_str();
        let floor = d
            .boss_loot_floor
            .as_ref()
            .unwrap_or_else(|| panic!("{id}: no boss_loot_floor"));
        let chest = db.by_id(&d.clear_loot).expect("chest resolves");
        let pools: BTreeSet<&str> = chest
            .entries
            .iter()
            .filter_map(|e| e.reference.as_ref().map(|r| r.as_str()))
            .collect();
        assert_eq!(
            pools,
            BTreeSet::from([floor.as_str()]),
            "{id}: the floor is the chest's pool"
        );
        let table = db.by_id(floor).expect("floor resolves");
        assert!(
            table.entries.iter().all(|e| e
                .item
                .as_ref()
                .and_then(|i| db.by_id(i))
                .is_some_and(|i| i.is_uncommon_plus_equipment())),
            "{id}: {floor} holds only Uncommon+ equipment"
        );
    }
}

/// Every item a loot table reaches, directly or through `reference` entries.
/// With `picks_only`, only items in a group N > 0 entry (at any depth).
fn reached_items(
    db: &ContentDb,
    loot: &idle_content::id::LootId,
    picks_only: bool,
    out: &mut BTreeSet<String>,
) {
    let table = db.by_id(loot).unwrap();
    for e in &table.entries {
        if let Some(item) = &e.item
            && (!picks_only || e.group > 0)
        {
            out.insert(item.as_str().to_owned());
        }
        if let Some(r) = &e.reference {
            reached_items(db, r, picks_only, out);
        }
    }
}

// [DGN-066] [CONTENT-002] Issue #51: a boss's wave adds must not reach the
// boss's one-pick items. vmangos gives each Noxxion's Spawn Noxxion's own
// Rares, so a fight paid ~6 items until `overrides/loot/maraudon.json`
// replaced the Spawn's table with coin only.
#[test]
fn wave_adds_never_carry_their_boss_picks() {
    use idle_content::run::Classification;
    let db = base();
    let mut adds_checked = 0;
    for (_, pack) in db.table::<kind::Pack>().iter() {
        let mut picks = BTreeSet::new();
        for u in &pack.units {
            let c = db.by_id(&u.creature).unwrap();
            if c.classification == Classification::Boss
                && let Some(loot) = &c.loot
            {
                reached_items(&db, loot, true, &mut picks);
            }
        }
        if picks.is_empty() {
            continue;
        }
        for u in pack.units.iter().filter(|u| u.inactive_at_start) {
            let c = db.by_id(&u.creature).unwrap();
            if c.classification == Classification::Boss {
                continue;
            }
            adds_checked += 1;
            let mut reached = BTreeSet::new();
            if let Some(loot) = &c.loot {
                reached_items(&db, loot, false, &mut reached);
            }
            let shared: Vec<&String> = reached.intersection(&picks).collect();
            assert!(
                shared.is_empty(),
                "{}: wave add {} carries its boss's picks {shared:?}",
                pack.id,
                c.id
            );
        }
    }
    assert!(adds_checked > 0, "no wave adds found");
}

// [DGN-072] Spec 14 §3.2 "A map split into several dungeons": dungeons that
// share one interior (the same map and WMO) share its art. Parts of one
// instance with one portal start their walks at the same point (issue #53
// D4 (b)), within a yard, as each walk snaps it to its own nav grid, and
// share the hall view: Blackrock Depths' and Blackrock Spire's parts.
// Dire Maul's wings share the interior with a portal each (issue #55 D7),
// so their walks start apart and each frames its own exit. The Scarlet
// Monastery's wings share a map but not a WMO.
#[test]
fn two_dungeons_may_share_an_interior() {
    let db = base();
    let mut groups: BTreeMap<(u32, &str), Vec<&idle_content::run::DungeonDef>> = BTreeMap::new();
    for (_, d) in db.table::<kind::Dungeon>().iter() {
        groups
            .entry((d.interior.map_id, d.interior.wmo.as_str()))
            .or_default()
            .push(d);
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base/dungeons");
    // A coordinate in hundredths of a yard, read from the number's text
    // (path.json writes two decimals; no floats here, [ARCH-060]).
    let centi = |v: &serde_json::Value| -> i64 {
        let text = v.to_string();
        let (neg, text) = match text.strip_prefix('-') {
            Some(t) => (true, t.to_owned()),
            None => (false, text),
        };
        let (whole, frac) = text.split_once('.').unwrap_or((text.as_str(), ""));
        let frac = format!("{frac:0<2}");
        let n = whole.parse::<i64>().unwrap() * 100 + frac[..2].parse::<i64>().unwrap();
        if neg { -n } else { n }
    };
    let start = |d: &idle_content::run::DungeonDef| -> Vec<i64> {
        let slug = d.id.as_str().trim_start_matches("dungeon:");
        let text = std::fs::read_to_string(dir.join(slug).join("path.json")).expect("path.json");
        let path: serde_json::Value = serde_json::from_str(&text).expect("path.json parses");
        path["items"][0]["waypoints"][0]["pos"]
            .as_array()
            .expect("a first waypoint")
            .iter()
            .map(centi)
            .collect()
    };
    let mut shared: Vec<Vec<&str>> = Vec::new();
    let mut apart: Vec<&str> = Vec::new();
    for parts in groups.values().filter(|g| g.len() > 1) {
        let first = parts[0];
        for d in &parts[1..] {
            let id = d.id.as_str();
            assert_eq!(d.art, first.art, "{id}: art");
            // Each walk snaps a shared portal to its own nav grid (0.5-yard columns).
            let (a, b) = (start(d), start(first));
            let sq: i64 = a.iter().zip(&b).map(|(x, y)| (x - y) * (x - y)).sum();
            if sq < 100 * 100 {
                assert_eq!(
                    format!("{:?}", d.hall_view),
                    format!("{:?}", first.hall_view),
                    "{id}: one portal, so one hall view"
                );
            } else {
                // A portal each: more than 10 yards apart, not a snap's drift.
                assert!(
                    sq > 1000 * 1000,
                    "{id}: the walk starts at {a:?}, between 1 and 10 yards from {}'s {b:?} (hundredths of a yard)",
                    first.id.as_str()
                );
                apart.push(id);
            }
        }
        shared.push(parts.iter().map(|d| d.id.as_str()).collect());
    }
    assert!(
        shared.contains(&vec![
            "dungeon:blackrock_depths_detention_block",
            "dungeon:blackrock_depths_upper_city"
        ]),
        "{shared:?}"
    );
    assert!(apart.contains(&"dungeon:dire_maul_west"), "{apart:?}");
    assert!(apart.contains(&"dungeon:dire_maul_north"), "{apart:?}");
}

// [PROG-031] issue #58: vmangos rolls the Winter Veil hats (21524, 21525) and the Love is in
// the Air bouquet (22206) only during their event, and the game has none, so no loot table
// names them and they are not in the pack.
#[test]
fn no_loot_table_reaches_a_winter_veil_hat() {
    let db = base();
    let seasonal = [21524, 21525, 22206];
    let ids = [
        "item:red_winter_hat",
        "item:green_winter_hat",
        "item:bouquet_of_red_roses",
    ];
    let items: Vec<&str> = db
        .table::<kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .filter(|i| {
            ids.contains(&i.id.as_str())
                || i.source
                    .as_ref()
                    .and_then(|s| s.vmangos_entry)
                    .is_some_and(|e| seasonal.contains(&e))
        })
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(items, Vec::<&str>::new());
    let named: Vec<String> = db
        .table::<kind::Loot>()
        .iter()
        .flat_map(|(_, t)| {
            t.entries
                .iter()
                .filter_map(|e| e.item.as_ref())
                .filter(|i| ids.contains(&i.as_str()))
                .map(move |i| format!("{}: {}", t.id.as_str(), i.as_str()))
        })
        .collect();
    assert_eq!(named, Vec::<String>::new());
}

// [CONTENT-035] [GUILD-048] Issue #61's starter catalogue: ten missions, and
// the alchemy table they roll, load from content/base.
#[test]
fn missions_load_from_base_pack() {
    use idle_content::missions::MissionCategory;
    let db = base();
    let missions = db.table::<kind::Mission>();
    assert_eq!(
        missions.ids().collect::<Vec<_>>(),
        [
            "mission:alchemy",
            "mission:blacksmithing",
            "mission:bounty_board",
            "mission:escort_caravan",
            "mission:leatherworking",
            "mission:quest_chain",
            "mission:recruitment_drive",
            "mission:skin_and_sell",
            "mission:tailoring",
            "mission:treasure_hunt",
        ]
    );
    let start = db.tuning().guild.starting_level;
    for (k, m) in missions.iter() {
        let id = missions.id_of(k);
        assert!(
            (6000..=18000).contains(&m.duration_ticks),
            "{id}: 10-30 min"
        );
        if m.category == MissionCategory::Recruit {
            assert!(m.rewards.recruit, "{id}");
        }
    }
    assert!(missions.iter().any(|(_, m)| m.min_level <= start));
    let alchemy = missions
        .by_id(&idle_content::id::MissionDefId::new("mission:alchemy").unwrap())
        .unwrap();
    assert_eq!(
        alchemy.rewards.loot.as_ref().map(|l| l.as_str()),
        Some("loot:mission.alchemy")
    );
    let m = &db.tuning().guild.missions;
    assert_eq!((m.board_size, m.board_refresh_ticks), (5, 18000));
}
