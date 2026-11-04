//! Reads the real client: every test here is owner-only (`[TEST-081]`).
//!
//! `IDLE_DATA=/mnt/h/WOW-IDLE/Data cargo test -p idle-render-wenilla --test client_tables -- --ignored`

use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::PathBuf;

use benilla_formats::{Chain, WdtFile, WdtReader, WowVersion};
use idle_render::AnimationId;

fn client() -> Chain {
    let data = PathBuf::from(std::env::var_os("IDLE_DATA").expect("IDLE_DATA"));
    benilla_formats::open_chain(&data).expect("the client's archives")
}

// Spec 10 §3.3: the port's ids are the client's.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn the_animation_table_matches_the_clients_animation_data() {
    let mut chain = client();
    let catalog = benilla_formats::load_anim_data_catalog(&mut chain).expect("AnimationData.dbc");
    let wrong: Vec<_> = AnimationId::TABLE
        .iter()
        .filter(|(id, name)| catalog.name(id.0) != Some(*name))
        .map(|(id, name)| (id.0, *name, catalog.name(id.0).map(str::to_owned)))
        .collect();
    assert_eq!(wrong, [], "(id, our name, the client's name)");
}

/// A client path as the MPQ hash compares it, so paths can be compared as text.
fn normal(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn read_wdt(chain: &mut Chain, dir: &str) -> WdtFile {
    let bytes = chain
        .read_file(&format!("World\\Maps\\{dir}\\{dir}.wdt"))
        .expect("the map's WDT");
    WdtReader::new(Cursor::new(bytes), WowVersion::Classic)
        .read()
        .expect("a WDT that parses")
}

/// Every WMO a tiled map's ADTs place.
fn placed_wmos(chain: &mut Chain, dir: &str, wdt: &WdtFile) -> BTreeSet<String> {
    let mut placed = BTreeSet::new();
    for x in 0..64 {
        for y in 0..64 {
            if wdt.get_tile(x, y).is_some_and(|tile| tile.has_adt) {
                let tile = benilla_formats::load_tile_mesh(chain, dir, x as u32, y as u32)
                    .expect("an ADT the WDT lists");
                placed.extend(tile.wmos.iter().map(|wmo| normal(&wmo.model)));
            }
        }
    }
    placed
}

// [V1-008] Spec 13 §4 to §6: each `dungeon.json`'s map id is the client's map for that dungeon, and
// its `wmo` is the map's main building. A WMO-only map's WDT names it; a tiled map's ADTs place it
// among others, so there the test can only say that it is one of them. Spec 13 §6 says why `_b`.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn every_dungeons_interior_is_in_the_client() {
    const DUNGEONS: [(&str, &str); 3] = [
        (
            include_str!("../../../content/base/dungeons/ragefire_chasm/dungeon.json"),
            "OrgrimmarInstance",
        ),
        (
            include_str!("../../../content/base/dungeons/wailing_caverns/dungeon.json"),
            "WailingCaverns",
        ),
        (
            include_str!("../../../content/base/dungeons/deadmines/dungeon.json"),
            "DeadminesInstance",
        ),
    ];
    let mut chain = client();
    let maps = benilla_formats::load_map_catalog(&mut chain).expect("Map.dbc");
    for (json, directory) in DUNGEONS {
        let file: serde_json::Value = serde_json::from_str(json).expect("dungeon.json");
        let interior = &file["items"][0]["interior"];
        let map_id = u32::try_from(interior["map_id"].as_u64().expect("map_id")).expect("u32");
        let wmo = interior["wmo"].as_str().expect("wmo");

        assert_eq!(maps.directory(map_id), Some(directory), "map {map_id}");
        assert_eq!(wmo, normal(wmo), "content writes the MPQ's spelling");
        chain
            .read_file(wmo)
            .expect("content's WMO is in the client");

        let wdt = read_wdt(&mut chain, directory);
        match wdt.global_wmo() {
            Some(global) => assert_eq!(normal(&global.model), wmo, "map {map_id}"),
            None => {
                let placed = placed_wmos(&mut chain, directory, &wdt);
                assert!(placed.contains(wmo), "map {map_id} places {placed:?}");
            }
        }
    }
}
