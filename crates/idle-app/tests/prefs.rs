//! The app's preferences across a restart, natively, on the stub (task 5.4.2, spec 10 §3.7, §3.9, spec 11
//! §3.2): the `prefs` script sets the UI scale and the renderer from the main menu's Settings; a second app
//! over the same `--saves` folder starts with both (`prefs-check`); a record that cannot be read is the
//! defaults with a warning toast (`prefs-reset`), and the next change writes a good one over it. None of it
//! is in a save slot. The page's reload is the browser check in the app's README.
//!
//! Tags: PRES-061, PRES-014, PRES-111.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use idle_app::saves::prefs::{PREFS_FILE, Prefs};
use idle_app::script::ScriptRunner;
use idle_app::{AppConfig, RendererChoice};

fn content() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idle-prefs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// One start of the app over `saves`, running `script` to its end; the app, to look at after.
fn run(saves: &Path, script: &str) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        saves: Some(saves.to_owned()),
        script: Some(script.to_owned()),
        ..AppConfig::default()
    });
    app.finish();
    app.cleanup();
    let exit = (0..20_000)
        .find_map(|_| {
            app.update();
            app.should_exit()
        })
        .expect("the app exits");
    let runner = app.world().resource::<ScriptRunner>();
    assert_eq!(exit, AppExit::Success, "{script}: {:?}", runner.failure);
    app
}

fn scale(app: &App) -> f32 {
    app.world().resource::<UiScale>().0
}

// [PRES-061] [PRES-014] Both survive a restart, from a file beside the slots and not in one.
#[test]
fn the_scale_and_the_renderer_survive_a_restart() {
    let saves = folder("restart");
    let first = run(&saves, "prefs");
    assert_eq!(scale(&first), 1.25);
    drop(first);

    let text = std::fs::read_to_string(saves.join(PREFS_FILE)).expect("the record is written");
    assert_eq!(
        Prefs::parse(&text),
        Ok(Prefs {
            ui_scale_percent: 125,
            renderer: Some(RendererChoice::Stub),
            ..Prefs::default()
        })
    );
    let slots: Vec<_> = std::fs::read_dir(&saves)
        .expect("the folder")
        .map(|e| e.expect("an entry").file_name())
        .collect();
    assert_eq!(slots, [PREFS_FILE], "no save slot was written for it");

    let second = run(&saves, "prefs-check");
    assert_eq!(scale(&second), 1.25);
    assert_eq!(
        second.world().resource::<AppConfig>().preferred,
        Some(RendererChoice::Stub),
        "the record names the renderer the next start picks"
    );
    let _ = std::fs::remove_dir_all(&saves);
}

// [PRES-111] A record that cannot be read is the defaults, with a toast; a change writes a good one.
#[test]
fn a_corrupt_record_is_the_defaults_with_a_toast() {
    let saves = folder("corrupt");
    std::fs::create_dir_all(&saves).expect("the folder");
    for bad in [
        "{ not json",
        r#"{"version":1,"ui_scale_percent":500,"renderer":null}"#,
    ] {
        std::fs::write(saves.join(PREFS_FILE), bad).expect("written");
        let app = run(&saves, "prefs-reset");
        assert_eq!(scale(&app), 1.0, "{bad}");
        assert_eq!(
            std::fs::read_to_string(saves.join(PREFS_FILE)).expect("still there"),
            bad,
            "reading does not write"
        );
    }
    drop(run(&saves, "prefs"));
    drop(run(&saves, "prefs-check"));
    let _ = std::fs::remove_dir_all(&saves);
}
