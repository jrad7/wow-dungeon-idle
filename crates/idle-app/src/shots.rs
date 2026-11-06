//! `--shot DIR --shot-every SECS`: the app's own window saved as `DIR/shot-NNN.png` every `SECS` of
//! real time, 30 by default, for a look at a scripted run afterwards (task 4.4.1). Bevy's screenshot
//! reads the window's own surface, so nothing else on the screen is captured. Not with `--headless`,
//! which has no window.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;

/// How often, when `--shot-every` does not say.
const DEFAULT_EVERY: u32 = 30;

#[derive(Resource, Debug)]
struct Shots {
    dir: PathBuf,
    every: f32,
    next_at: f32,
    taken: u32,
}

/// Adds the screenshots.
pub struct ShotsPlugin {
    pub dir: PathBuf,
    pub every: Option<u32>,
}

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        if let Err(error) = std::fs::create_dir_all(&self.dir) {
            warn!("--shot: cannot make {}: {error}", self.dir.display());
        }
        #[expect(clippy::cast_precision_loss, reason = "seconds, small")]
        let every = self.every.unwrap_or(DEFAULT_EVERY).max(1) as f32;
        app.insert_resource(Shots {
            dir: self.dir.clone(),
            every,
            next_at: every,
            taken: 0,
        })
        .add_systems(Last, take_shot);
    }
}

fn take_shot(mut commands: Commands, time: Res<Time<Real>>, mut shots: ResMut<Shots>) {
    let now = time.elapsed_secs();
    if now < shots.next_at {
        return;
    }
    shots.next_at = now + shots.every;
    shots.taken += 1;
    let file = shots.dir.join(format!("shot-{:03}.png", shots.taken));
    println!("shot: {:6.1}s {}", now, file.display());
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(file));
}
