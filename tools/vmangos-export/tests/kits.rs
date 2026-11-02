//! The shipped `creature_kits.json` against the shipped pack, with no dump needed. Spec
//! 13 §2, [V1-003], [V1-010]. The dump side, that each entry spawns on its dungeon's map
//! or is summoned, is the creature stage's check, run by `just export-check`.
//!
//! A creature's own gambit list is unique, so it pairs a kit with a def whether that def
//! is still a placeholder or already generated from the kit. These hold through every
//! cutover: a kit never drifts from what the packs and mechanics were written against.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use idle_content::id::kind;
use idle_content::tuning::CreatureConversion;
use idle_content::{ContentDb, load_dirs};
use vmangos_export::inputs::{CreatureKit, Inputs};
use vmangos_export::output::Dungeon;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn kits() -> Vec<CreatureKit> {
    let conversion = CreatureConversion {
        dps_to_ap: 300,
        ap_to_sp: 100,
        health_scale_bp: 10000,
        damage_scale_bp: 10000,
        armor_scale_bp: 10000,
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    Inputs::read(dir, conversion).unwrap().kits
}

fn pack() -> ContentDb {
    let base = repo().join("content/base");
    load_dirs(&[base.as_path()]).unwrap()
}

/// The prefix of the packs that belong to a dungeon.
fn pack_prefix(dungeon: Dungeon) -> &'static str {
    match dungeon {
        Dungeon::RagefireChasm => "pack:rfc.",
        Dungeon::WailingCaverns => "pack:wc.",
        Dungeon::Deadmines => "pack:dm.",
    }
}

// [V1-010] every kit keeps what its def was written with
#[test]
fn every_kit_matches_its_creature_def() {
    let db = pack();
    let kits = kits();
    assert_eq!(kits.len(), 53);
    let entries: BTreeSet<i64> = kits.iter().map(|kit| kit.entry).collect();
    assert_eq!(entries.len(), 53, "an entry is listed twice");

    let by_gambits: BTreeMap<&str, _> = db
        .table::<kind::Creature>()
        .iter()
        .map(|(_, def)| (def.gambits.as_str(), def))
        .collect();
    for kit in &kits {
        let def = by_gambits
            .get(kit.gambits.as_str())
            .unwrap_or_else(|| panic!("{} has no creature def", kit.gambits.as_str()));
        assert_eq!(def.classification, kit.classification, "{:?}", def.id);
        assert_eq!(def.abilities, kit.abilities, "{:?}", def.id);
        if let Some(id) = &kit.id {
            assert_eq!(&def.id, id);
        }
    }
}

// [V1-003] every creature of a dungeon's packs has a kit in that dungeon, and only the
// invented Event creatures have none.
#[test]
fn every_dungeon_creature_has_a_kit_and_only_events_have_none() {
    let db = pack();
    let kits = kits();
    let referrers = db.referrers::<kind::Creature>();
    let dungeon_of: BTreeMap<&str, Dungeon> = kits
        .iter()
        .map(|kit| (kit.gambits.as_str(), kit.dungeon))
        .collect();

    let mut without_kit = BTreeSet::new();
    for (_, def) in db.table::<kind::Creature>().iter() {
        let id = def.id.as_str();
        let packs: Vec<&String> = referrers
            .get(id)
            .into_iter()
            .flatten()
            .filter(|referrer| referrer.starts_with("pack:"))
            .collect();
        assert!(!packs.is_empty(), "{id} is in no pack");
        match dungeon_of.get(def.gambits.as_str()) {
            Some(&dungeon) => {
                for pack in packs {
                    assert!(pack.starts_with(pack_prefix(dungeon)), "{id} in {pack}");
                }
            }
            None => {
                without_kit.insert(id);
            }
        }
    }
    assert_eq!(
        without_kit,
        BTreeSet::from([
            "creature:lurking_ambusher",
            "creature:mimic",
            "creature:wandering_brute"
        ])
    );
}

// D5, D6, D7, D8: the replaced creatures and their packs are gone, under any id or name.
#[test]
fn the_replaced_creatures_stay_gone() {
    let db = pack();
    for (_, def) in db.table::<kind::Creature>().iter() {
        for gone in ["Oaf", "Mine Spider", "Deviate Stinglash", "Deviate Slayer"] {
            assert_ne!(def.name, gone);
        }
    }
    let ids: BTreeSet<&str> = db.table::<kind::Pack>().ids().collect();
    for gone in [
        "pack:dm.oaf_pair",
        "pack:dm.spiders",
        "pack:wc.stinglash_guard",
        "pack:wc.slayer_pack",
        "pack:wc.ravager_slayer",
    ] {
        assert!(!ids.contains(gone), "{gone}");
    }
    for kept in [
        "pack:dm.shipbuilders",
        "pack:wc.python_guard",
        "pack:wc.lasher_pack",
        "pack:wc.ravager_lasher",
    ] {
        assert!(ids.contains(kept), "{kept}");
    }
}
