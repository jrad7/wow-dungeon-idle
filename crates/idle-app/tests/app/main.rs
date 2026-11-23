//! idle-app's integration tests, as one test binary (`--test app`). Each file here was its own
//! binary until 2026-11-10, and each linked Bevy and the engine, about 0.8 to 1 GB apiece and twice
//! over in `just ci` (stub, then `check-wenilla`); one binary is one link. nextest still runs every
//! test in its own process. A new test file is a `mod` line here.

mod check;
mod combat_scene;
mod creation;
mod describe;
mod diagnostics;
mod hall;
mod hub;
mod hud;
mod loot_rolls;
mod meter;
mod missions;
mod models_freed;
mod offline;
mod pacing;
mod prefs;
mod repeat;
mod run_controls;
mod saves;
mod settings;
mod sheet;
mod sim_fence;
mod skin;
mod smoke;
mod splash;
mod summary;
mod tabs;
mod toolkit;
mod transfer;
mod ui_fence;
mod walk_scene;
mod web_saves;
mod whole;
