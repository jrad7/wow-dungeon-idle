//! Worked examples for vmangos items, from the row to our stats. The exporter's reviewed
//! snapshot holds the real rows of three items, and `stats::convert_item` converts them
//! with the base pack's table. Spec 04 [COMBAT-011], spec 08 §3.4. It reads the snapshot
//! rather than running the exporter, so `idle-sim` gains no dependency on a tool.

use idle_content::file::ContentFile;
use idle_content::progression::ItemDef;
use idle_sim::stats::{StatAdds, convert_item};

fn exported(id: &str) -> ItemDef {
    let text = include_str!(
        "../../../tools/vmangos-export/fixtures/expected/generated/items/ragefire_chasm.json"
    );
    let file: ContentFile<ItemDef> = serde_json::from_str(text).unwrap();
    file.items
        .into_iter()
        .find(|item| item.id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} is not in the snapshot"))
}

fn melee_str(id: &str) -> StatAdds {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
    let content = idle_content::load_dir(dir).expect("content/base loads");
    let table = &content.tuning().stat_conversion;
    convert_item(&exported(id), &table.groups["melee_str"], table, false)
}

// [COMBAT-011] a weapon. (55 + 83) / 2 / 3.5 s = 19.71 DPS, so `dps_x100` 1971. Attack
// power is 11 Str × 2 + 1971 × 1400 / 10000 = 22 + 275. Crit is 4 Agi × 25 / 100.
#[test]
fn smites_mighty_hammer() {
    let def = exported("item:smites_mighty_hammer");
    assert_eq!((def.raw.str, def.raw.agi, def.raw.dps_x100), (11, 4, 1971));
    assert_eq!(
        melee_str("item:smites_mighty_hammer"),
        StatAdds {
            attack_power: 297,
            crit_bp: 1,
            ..StatAdds::default()
        }
    );
}

// [COMBAT-011] an armor piece: 1 Str, 2 Sta and 71 armor.
#[test]
fn cavedweller_bracers() {
    assert_eq!(
        melee_str("item:cavedweller_bracers"),
        StatAdds {
            health: 20,
            attack_power: 2,
            armor: 71,
            ..StatAdds::default()
        }
    );
}

// [COMBAT-011] a shield: its armor counts, and its block of 6 has no stat (reported).
#[test]
fn worn_turtle_shell_shield() {
    assert_eq!(
        melee_str("item:worn_turtle_shell_shield"),
        StatAdds {
            armor: 412,
            ..StatAdds::default()
        }
    );
}
