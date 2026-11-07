//! Reads the real client: every test here is owner-only (`[TEST-081]`), as `just path-author` is.
//! Spec 09 §7, ADR-0047 D4.

use std::path::{Path, PathBuf};

use benilla_formats::{Chain, load_map_catalog};
use path_author::{Config, dungeon, generate, plan, read_spawns};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn data() -> PathBuf {
    PathBuf::from(std::env::var("IDLE_DATA").unwrap_or_else(|_| "/mnt/h/WOW-IDLE/Data".to_owned()))
}

// [TEST-081] Each dungeon generates twice to the same bytes, its walk reads with one span per segment,
// and its report and the game's `path.json` are the ones committed.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn every_dungeon_reproduces_its_committed_report() {
    let root = repo();
    let config = Config::read(&root.join("tools/path-author/dungeons.json")).unwrap();
    let db = idle_content::load_dir(root.join("content/base")).unwrap();
    let mut chain = Chain::open(&data()).unwrap();
    let maps = load_map_catalog(&mut chain).unwrap();
    for entry in &config.dungeons {
        let def = dungeon(&db, &entry.dungeon).unwrap();
        let spawns = read_spawns(&root.join(format!(
            "content/base/generated/spawns/{}.json",
            entry.dungeon
        )))
        .unwrap();
        let plan = plan(&db, def, entry, &spawns).unwrap();
        let dir = maps.directory(def.interior.map_id).unwrap().to_owned();
        let speed = config.run_speed_yards_per_second;
        let a = generate(&mut chain, &dir, &def.name, &plan, &spawns, speed).unwrap();
        let b = generate(&mut chain, &dir, &def.name, &plan, &spawns, speed).unwrap();
        assert_eq!(a.path_json, b.path_json, "{}", entry.dungeon);
        let path = idle_render::DungeonPath::parse(&a.path_json).unwrap();
        assert_eq!(path.segments.len(), def.segments.len(), "{}", entry.dungeon);
        let committed = std::fs::read_to_string(
            root.join(format!("tools/path-author/reports/{}.md", entry.dungeon)),
        )
        .unwrap();
        assert_eq!(
            a.report, committed,
            "{}: run `just path-author`",
            entry.dungeon
        );
        let game = std::fs::read_to_string(
            root.join(format!("content/base/dungeons/{}/path.json", entry.dungeon)),
        )
        .unwrap();
        assert_eq!(
            a.path_json, game,
            "{}: run `just path-author`",
            entry.dungeon
        );
    }
}
