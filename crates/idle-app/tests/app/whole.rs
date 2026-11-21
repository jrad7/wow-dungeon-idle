//! The `whole` script on the stub, headless and fast-forwarded (task 4.9.3, spec 10 §8): a hero made on
//! screen, a few runs of each dungeon to farm levels as a player does (issue #42), each dungeon cleared
//! at least once, a save to a slot and that slot loaded, an export imported into another slot and
//! played, and 8 h away into the offline report. `just smoke` runs the same; on wenilla it is a
//! `--check` in real time (`crates/idle-app/README.md`).
//!
//! Tags: PRES-110, PRES-004, SAVE-030, SAVE-031.

use std::path::PathBuf;

use bevy::prelude::*;
use idle_app::script::{Script, ScriptRunner, WHOLE};
use idle_app::{AppConfig, Stage, StateTrace};

fn content() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

// [PRES-110] [PRES-004] [SAVE-030] [SAVE-031]
#[test]
fn the_whole_game_clears_every_dungeon_saves_imports_and_comes_back() {
    let ticker = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("whole-ticker.txt");
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        script: Some("whole".to_owned()),
        ticks_per_frame: Some(50),
        ticker: Some(ticker.clone()),
        ..AppConfig::default()
    });
    app.finish();
    app.cleanup();
    let exit = (0..400_000)
        .find_map(|_| {
            app.update();
            app.should_exit()
        })
        .expect("the app exits");
    let world = app.world();
    let runner = world.resource::<ScriptRunner>();
    assert_eq!(exit, AppExit::Success, "{:?}", runner.failure);
    assert!(runner.finished());
    assert!(Script::named("whole").is_ok_and(|s| s.ticks_per_frame.is_none()));

    let trace = &world.resource::<StateTrace>().0;
    let count = |stage: Stage| trace.iter().filter(|s| **s == stage).count();
    let script: serde_json::Value = serde_json::from_str(WHOLE).expect("the built-in parses");
    let starts: Vec<&str> = script["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .filter_map(|step| step["command"]["StartRun"]["dungeon"].as_str())
        .collect();
    let runs = starts.len();
    assert_eq!(count(Stage::RunSummary), runs, "{trace:?}");
    // Back to the menu twice: once to load the slot, once to import.
    assert_eq!(count(Stage::MainMenu), 3, "{trace:?}");
    assert_eq!(count(Stage::OfflineReport), 1, "{trace:?}");

    // Each dungeon cleared at least once: each needs the one before it cleared, so a refused start
    // would have failed the script. The runs between farm levels, as a player does (issue #42), and
    // may wipe; the seed is one where every dungeon's runs hold a clear.
    let mut dungeons = starts.clone();
    dungeons.sort_unstable();
    dungeons.dedup();
    let text = std::fs::read_to_string(&ticker).expect("the ticker file");
    let mut cleared: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("Run over: "))
        .filter_map(|line| line.split_once(" cleared, ").map(|(name, _)| name))
        .collect();
    cleared.sort_unstable();
    cleared.dedup();
    // Issue #46 I46.6: Razorfen Downs, the script's last dungeon, gets eleven runs; seed 43 clears
    // the eleventh. Issue #47 I47.7: Uldaman follows with three runs,
    // five since I47.8's tune; seed 43 clears the fifth. Issue #48 I48.5: Zul'Farrak follows with
    // three runs; seed 43 clears the first. Issue #49 I49.8: Maraudon follows with three runs; seed
    // 43 clears the second (the first since issue #52). Issue #52 I52.7: the Temple of Atal'Hakkar
    // follows with three runs; seed 43 clears the first. Issue #53 I53.13: Blackrock Depths'
    // Detention Block and Upper City follow with three runs each; seed 43 clears the Detention
    // Block on the first and the Upper City on the second.
    // Issue #54 I54.11: Lower and Upper Blackrock Spire follow with four and five runs; seed 43
    // clears the fourth and the fifth. Issue #55 I55.12: Dire Maul's East, West and North follow
    // with twelve, three and three runs; seed 43 clears East on the twelfth and West and North on
    // the first. Issue #56 I56.7: Scholomance follows with three runs; seed 43 clears the first.
    // Issue #57 I57.10: Stratholme's Main Gate and Service Entrance follow with three runs each;
    // seed 43 clears the Main Gate on the second and the Service Entrance on the first.
    assert_eq!(cleared.len(), dungeons.len(), "{cleared:?} of {dungeons:?}");
}
