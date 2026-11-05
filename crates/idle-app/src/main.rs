//! `idle-app`: the game, natively and in a page (spec 10 §3.11, `[ARCH-071]`). Flags are
//! `idle_app::config`'s.

use bevy::prelude::AppExit;

fn main() -> AppExit {
    match idle_app::AppConfig::from_platform() {
        Ok(config) => idle_app::build(config).run(),
        Err(error) => {
            eprintln!("idle-app: {error}\n{}", idle_app::config::USAGE);
            AppExit::error()
        }
    }
}
