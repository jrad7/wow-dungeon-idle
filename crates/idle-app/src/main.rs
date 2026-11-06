//! `idle-app`: the game, natively and in a page (spec 10 §3.11, `[ARCH-071]`). Flags are
//! `idle_app::config`'s.

use bevy::prelude::AppExit;

fn main() -> AppExit {
    match idle_app::AppConfig::from_platform() {
        Ok(config) => idle_app::build(config).run(),
        Err(error) => {
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("idle-app: {error}\n{}", idle_app::config::USAGE);
            // In a page there is no app yet to show it, so the boot page does.
            #[cfg(target_arch = "wasm32")]
            idle_app::page::tell_page(idle_app::page::FATAL, Some(&error.to_string()));
            AppExit::error()
        }
    }
}
