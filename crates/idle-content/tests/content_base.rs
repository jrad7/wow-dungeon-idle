//! The shipped pack, `content/base` (spec 09 §3): it must pass
//! `validate --strict` (zero errors, zero warnings) and hold the Phase 1
//! minimal set (task 1.1.3).

use std::path::Path;

use std::collections::BTreeSet;

use idle_content::abilities::{Side, Targeting, Who};
use idle_content::combat::{AbilityRef, EnemyWho};
use idle_content::id::{DungeonId, GambitListId, kind};
use idle_content::{Condition, ContentDb, Effect, load_dir};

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

// [V1-001] One spec per role to start (task 1.1.3); task 1.10.1 adds the
// rest.
#[test]
fn base_pack_has_one_spec_per_role() {
    let db = base();
    let specs: Vec<&str> = db.table::<kind::Spec>().ids().collect();
    assert_eq!(
        specs,
        [
            "spec:mage.fire",
            "spec:priest.holy",
            "spec:warrior.protection"
        ]
    );
}

// [SIM-041] every ChoiceKind ships a default policy; spec 13: RFC is the root
// dungeon; spec 07 §5.1: both faction rosters can be generated.
#[test]
fn base_pack_covers_policies_dungeon_and_races() {
    let db = base();
    assert_eq!(db.table::<kind::Policy>().len(), 7);
    let dungeons: Vec<&str> = db.table::<kind::Dungeon>().ids().collect();
    assert_eq!(dungeons, ["dungeon:ragefire_chasm"]);
    let rfc = db
        .by_id(&DungeonId::new("dungeon:ragefire_chasm").unwrap())
        .unwrap();
    assert!(
        rfc.unlock_requires.is_empty(),
        "RFC must be the root dungeon"
    );
    assert_eq!(db.table::<kind::Race>().len(), 8);
    assert_eq!(db.tuning().progression.level_cap, 25);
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
                }
            );
            if enemy_side && !matches!(on, Who::AllEnemies | Who::Target | Who::Attacker) {
                bad.push(format!("{} -> {} on {on:?}", aura.id, ability));
            }
        }
    }
    assert_eq!(bad, Vec::<String>::new());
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

// [COMBAT-074] Every gambit list is used by a spec or a creature.
#[test]
fn every_gambit_list_is_referenced() {
    let db = base();
    let used: BTreeSet<&str> = db
        .table::<kind::Spec>()
        .iter()
        .map(|(_, s)| s.gambits.as_str())
        .chain(
            db.table::<kind::Creature>()
                .iter()
                .map(|(_, c)| c.gambits.as_str()),
        )
        .collect();
    let unused: Vec<&str> = db
        .table::<kind::GambitList>()
        .ids()
        .filter(|id| !used.contains(id))
        .collect();
    assert_eq!(unused, Vec::<&str>::new());
}
