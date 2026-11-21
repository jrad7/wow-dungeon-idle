//! The shipped `creature_kits.json` against the shipped pack, with no dump needed. Spec
//! 13 §2, [V1-003], [V1-010]. The dump side, that each entry spawns on its dungeon's map
//! or is summoned, is the creature stage's check, run by `just export-check`.
//!
//! A creature's own gambit list is unique, so it pairs a kit with the def generated from
//! it. A kit's abilities and gambits never drift from what the packs and mechanics were
//! written against. Its `entry` decides a generated def's id, so a wrong entry shows as a
//! list named for another creature, or a pack unit that no longer resolves.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use idle_content::id::kind;
use idle_content::tuning::CreatureConversion;
use idle_content::{ContentDb, load_dirs};
use vmangos_export::inputs::{CreatureKit, Inputs};
use vmangos_export::output::DungeonSlug;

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

// [V1-010] every kit keeps what its def was written with
#[test]
fn every_kit_matches_its_creature_def() {
    let db = pack();
    let kits = kits();
    // Spec 13's 53 kits, spec 14's 26 for Shadowfang Keep (issue #31, I31.8), 27 for
    // Blackfathom Deeps (issue #32, I32.3), 32 for Razorfen Kraul (issue #40, I40.4) and 9 for
    // the Scarlet Monastery Library (issue #43, I43.5), 8 for the Armory (issue #44, I44.3), 8 for
    // the Cathedral (issue #45, I45.4), 16 for Razorfen Downs' trash (issue #46, I46.2) and
    // 6 for its bosses and the Frost Spectre (I46.3), 18 for Uldaman's trash (issue #47, I47.4),
    // 11 for its bosses and statues (I47.5), 14 for Zul'Farrak's trash (issue #48, I48.2),
    // 16 for its bosses and adds (I48.3), 15 for Maraudon's outer trash (issue #49, I49.4),
    // 7 for its inner trash (I49.5), 10 for its bosses and adds (I49.6), 9 for the Temple of
    // Atal'Hakkar's ring trash (issue #52, I52.2), 9 for its inner trash (I52.3), 9 for its
    // first bosses (I52.4), 9 for its other bosses and the flames event's creatures (I52.5),
    // 16 for the Blackrock Depths Detention Block's trash (issue #53, I53.5), 11 for its Upper
    // City's trash (I53.6), 10 for the Detention Block's first bosses (I53.7), 6 for its other
    // bosses and Bael'Gar's Spawn (I53.8), 9 for the Upper City's first bosses and their
    // Cronies (I53.10), 10 for its other bosses (I53.11), 9 for Lower Blackrock Spire's
    // Scarshield halls, Spirestone ogres and Omokk (issue #54, I54.2), 10 for its Smolderthorn
    // trolls, Vosh'gajin and Voone (I54.3), 8 for its Firebrands, spiders, Scorpid and
    // Smolderweb (I54.4), 11 for its Bloodaxe side, Zigris, Halycon, Gizrul and Wyrmthalak
    // (I54.5), 11 for Upper Blackrock Spire's trash (I54.7), 7 for its Incarcerators, Emberseer,
    // Rookery, Solakar and Goraluk (I54.8), 8 for the Stadium waves, Gyth, Rend, The Beast,
    // Drakkisath and his guards (I54.9), 11 for Dire Maul: East's Warpwood, Pusillin and Alzzin
    // (issue #55, I55.2), 11 for its Wildspawn, Zevrim, Hydrospawn, Lethtendris and Pimgib
    // (I55.3), 9 for Dire Maul: West's gardens, prison elementals and Tendris Warpwood (I55.5),
    // 9 for its Highborne court (I55.6), 6 for its bosses, Ferra and the Eyes of Immol'thar (I55.7),
    // 9 for Dire Maul: North's Gordok, Guard Mol'dar and Stomper Kreeg (I55.9), 5 for its
    // Fengus, Slip'kik, Kromcrush, Cho'Rush and King Gordok (I55.10), 9 for Scholomance's upper
    // halls (issue #56, I56.2), 9 for its lower halls (I56.3), 7 for its first bosses, Jandice's
    // Illusion, Kirtonos, Rattlegore, Marduk, Vectus and Ras (I56.4), 8 for the Ossuary's six,
    // Darkmaster Gandling and his Risen Guardian (I56.5), 10 for Stratholme: Main Gate's streets,
    // Hearthsinger, The Unforgiven and Timmy (issue #57, I57.2), 9 for its Scarlet Bastion trash,
    // Malor and Galford (I57.3), 4 for Willey, his Crimson Rifleman, Dathrohan and Balnazzar
    // (I57.4), 9 for Stratholme: Service Entrance's Gauntlet and Barthilas (I57.6), 6 for its
    // Thuzadin, Anastari, Nerub'enkan and Maleki (I57.7), 6 for its Slaughterhouse, Ramstein,
    // the Black Guard, Rivendare and his skeletons (I57.8).
    assert_eq!(
        kits.len(),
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
    let entries: BTreeSet<i64> = kits.iter().map(|kit| kit.entry).collect();
    assert_eq!(
        entries.len(),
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
            + 6,
        "an entry is listed twice"
    );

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

// [V1-003] a kit's entry gives a generated def its id and its gambits the list it runs, and
// the creature stage only checks the entry's map. So two kits with swapped entries in one
// dungeon export cleanly; this is what stops each def running the other's list.
#[test]
fn every_kit_creature_runs_the_gambit_list_named_for_it() {
    let db = pack();
    let kit_lists: BTreeSet<String> = kits()
        .iter()
        .map(|kit| kit.gambits.as_str().to_owned())
        .collect();
    let mut checked = 0;
    for (_, def) in db.table::<kind::Creature>().iter() {
        if kit_lists.contains(def.gambits.as_str()) {
            let short = def.id.as_str().trim_start_matches("creature:");
            assert_eq!(
                def.gambits.as_str(),
                format!("gambit:creature.{short}.default")
            );
            checked += 1;
        }
    }
    // + 16 for Razorfen Downs' trash (issue #46, I46.2), + 6 for its bosses (I46.3).
    // + 18 for Uldaman's trash (issue #47, I47.4), + 11 for its bosses and statues (I47.5).
    // + 14 for Zul'Farrak's trash (issue #48, I48.2), + 16 for its bosses and adds (I48.3).
    // + 15 for Maraudon's outer trash (issue #49, I49.4), + 7 for its inner trash (I49.5),
    // + 10 for its bosses and adds (I49.6).
    // + 9 for the Temple of Atal'Hakkar's ring trash (issue #52, I52.2), + 9 for its inner
    // trash (I52.3), + 9 for its first bosses (I52.4),
    // + 9 for its other bosses and the flames event's creatures (I52.5).
    // + 16 for the Blackrock Depths Detention Block's trash (issue #53, I53.5), + 11 for its
    // Upper City's trash (I53.6), + 10 for the Detention Block's first bosses (I53.7), + 6 for
    // its other bosses and Bael'Gar's Spawn (I53.8), + 9 for the Upper City's first bosses and
    // their Cronies (I53.10), + 10 for its other bosses (I53.11).
    // + 9 for Lower Blackrock Spire's Scarshield halls, Spirestone ogres and Omokk (issue #54,
    // I54.2), + 10 for its Smolderthorn trolls, Vosh'gajin and Voone (I54.3), + 8 for its
    // Firebrands, spiders, Scorpid and Smolderweb (I54.4), + 11 for its Bloodaxe side, Zigris,
    // Halycon, Gizrul and Wyrmthalak (I54.5), + 11 for Upper Blackrock Spire's trash (I54.7),
    // + 7 for its Incarcerators, Emberseer, Rookery, Solakar and Goraluk (I54.8), + 8 for its
    // Stadium waves, Gyth, Rend, The Beast, Drakkisath and his guards (I54.9), + 11 for Dire
    // Maul: East's Warpwood, Pusillin and Alzzin (issue #55, I55.2), + 11 for its Wildspawn,
    // Zevrim, Hydrospawn, Lethtendris and Pimgib (I55.3), + 9 for Dire Maul: West's gardens,
    // prison elementals and Tendris Warpwood (I55.5), + 9 for its Highborne court (I55.6), + 6 for its bosses, Ferra and
    // the Eyes of Immol'thar (I55.7), + 9 for Dire Maul: North's Gordok, Guard Mol'dar and Stomper Kreeg (I55.9),
    // + 5 for its Fengus, Slip'kik, Kromcrush, Cho'Rush and King Gordok (I55.10), + 9 for
    // Scholomance's upper halls (issue #56, I56.2), + 9 for its lower halls (I56.3), + 7 for its
    // first bosses (I56.4), + 8 for the Ossuary's six, Gandling and his Risen Guardian (I56.5),
    // + 10 for Stratholme: Main Gate's streets, Hearthsinger, The Unforgiven and Timmy (issue #57,
    // I57.2), + 9 for its Scarlet Bastion trash, Malor and Galford (I57.3), + 4 for Willey, his
    // Crimson Rifleman, Dathrohan and Balnazzar (I57.4), + 9 for Stratholme: Service Entrance's
    // Gauntlet and Barthilas (I57.6), + 6 for its Thuzadin, Anastari, Nerub'enkan and Maleki
    // (I57.7), + 6 for its Slaughterhouse, Ramstein, the Black Guard, Rivendare and his
    // skeletons (I57.8).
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

// [V1-003] every creature with a kit is in its own dungeon's packs (other dungeons may reuse
// it, spec 14 §3.2), and only the invented Event creatures have none.
#[test]
fn every_dungeon_creature_has_a_kit_and_only_events_have_none() {
    let db = pack();
    let kits = kits();
    let referrers = db.referrers::<kind::Creature>();
    let pack_referrers = db.referrers::<kind::Pack>();
    let event_referrers = db.referrers::<kind::Event>();
    let dungeon_of: BTreeMap<&str, &DungeonSlug> = kits
        .iter()
        .map(|kit| (kit.gambits.as_str(), &kit.dungeon))
        .collect();

    let mut without_kit = BTreeSet::new();
    for (_, def) in db.table::<kind::Creature>().iter() {
        let id = def.id.as_str();
        // A dungeon's creatures are exported before its def and packs land (spec 14 §3.3:
        // Shadowfang Keep's in I31.8, its packs in I31.9); they wait for the def.
        if dungeon_of.get(def.gambits.as_str()).is_some_and(|d| {
            !db.table::<kind::Dungeon>()
                .contains(&format!("dungeon:{d}"))
        }) {
            continue;
        }
        let packs: Vec<&String> = referrers
            .get(id)
            .into_iter()
            .flatten()
            .filter(|referrer| referrer.starts_with("pack:"))
            .collect();
        assert!(!packs.is_empty(), "{id} is in no pack");
        match dungeon_of.get(def.gambits.as_str()) {
            // Its own dungeon uses it; another dungeon's packs may reuse it as it is
            // (spec 14 §3.2 "Reused creatures", issue #45 D4: the Cathedral's Myrmidons,
            // Defenders, Monks and Chaplains keep the Armory's and the Library's kits).
            Some(dungeon) => {
                let owner = format!("dungeon:{dungeon}");
                // A pack fought only in a dungeon's fixed event node is the dungeon's
                // through that event (the temple's flames waves, spec 14 §14.3).
                let owned = |by: &String| {
                    *by == owner
                        || (by.starts_with("event:")
                            && event_referrers
                                .get(by.as_str())
                                .is_some_and(|d| d.contains(&owner)))
                };
                assert!(
                    packs.iter().any(|pack| pack_referrers
                        .get(pack.as_str())
                        .is_some_and(|by| by.iter().any(owned))),
                    "{id} is in none of {owner}'s packs: {packs:?}"
                );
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

// [V1-003] D5, D6, D7, D8: the replaced creatures, their gambit lists and their packs are
// gone, under any id or name.
#[test]
fn the_replaced_creatures_stay_gone() {
    let db = pack();
    for (_, def) in db.table::<kind::Creature>().iter() {
        for gone in ["Oaf", "Mine Spider", "Deviate Stinglash", "Deviate Slayer"] {
            assert_ne!(def.name, gone);
        }
    }
    let creatures: BTreeSet<&str> = db.table::<kind::Creature>().ids().collect();
    let lists: BTreeSet<&str> = db.table::<kind::GambitList>().ids().collect();
    for gone in ["oaf", "mine_spider", "deviate_stinglash", "deviate_slayer"] {
        let creature = format!("creature:{gone}");
        assert!(!creatures.contains(creature.as_str()), "{creature}");
        let list = format!("gambit:creature.{gone}.default");
        assert!(!lists.contains(list.as_str()), "{list}");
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
