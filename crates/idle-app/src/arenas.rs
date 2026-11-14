//! `--arenas DUNGEON --shot DIR` (task 4.7.2): no game, a tour of one dungeon's arenas instead. The interior
//! loads; at each arena of its `path.json` eleven models stand on §3.6's places at their baked floor heights,
//! as a fight stands them ([`idle_render::arena::arena_places`]); the camera takes the fight's wide shot,
//! and the window is saved as `DIR/<dungeon>-NN-<segment>.png`. It exits when the last is saved, with an
//! error if any asset failed. `DUNGEON` is a folder under `dungeons/`, such as `deadmines`.
//!
//! The models are two of the dungeon's own creatures, one for the party's side and one for the enemy's:
//! what is being judged is where they stand, whether the room shows them, and their feet on the floor.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use idle_content::ContentDb;
use idle_content::id::kind;
use idle_render::{
    AnimationId, ArenaOverride, CharacterVisual, DisplayId, DungeonPath, HeldVisuals, InteriorRef,
    ModelHandle, RenderEvent, Renderer, WmoRef,
};

use crate::render::ActiveRenderer;
use idle_render::arena::arena_places;

/// From posing the models to the shot: long enough for models to load and settle into their stand.
const SETTLE_SECS: f32 = 4.0;
/// From the shot to the next arena, so the file reaches the disk first.
const SAVE_SECS: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Start,
    Loading,
    Settling,
    Saving,
    Done,
}

/// The tour, from `--arenas` and the content pack.
#[derive(Resource)]
pub struct Tour {
    dungeon: String,
    interior: InteriorRef,
    arenas: Vec<(ArenaOverride, String)>,
    party: CharacterVisual,
    enemy: CharacterVisual,
    dir: PathBuf,
    step: Step,
    at: usize,
    clock: f32,
    models: Vec<ModelHandle>,
    failed: u32,
}

impl Tour {
    /// The tour of `dungeon` (a folder under `dungeons/`) in the pack at `content`, saved under `dir`.
    pub fn new(content: &std::path::Path, dungeon: &str, dir: PathBuf) -> Result<Self, String> {
        let db: ContentDb = idle_content::load_dir(content)
            .map_err(|errors| format!("{}: {errors:?}", content.display()))?;
        let id = format!("dungeon:{dungeon}");
        let def = db
            .table::<kind::Dungeon>()
            .iter()
            .map(|(_, d)| d)
            .find(|d| d.id.as_str() == id)
            .ok_or_else(|| format!("--arenas: content has no {id}"))?;
        let file = content.join(format!("dungeons/{dungeon}/path.json"));
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let path = DungeonPath::parse(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        let arenas = path
            .arena_overrides
            .iter()
            .map(|a| {
                let name = def
                    .segments
                    .get(a.segment as usize)
                    .map_or_else(|| a.segment.to_string(), |s| s.id.clone());
                (a.clone(), name)
            })
            .collect::<Vec<_>>();
        if arenas.is_empty() {
            return Err(format!("{}: no arenas", file.display()));
        }
        // The first and the last of the dungeon's packs: one creature for each side.
        let look = |pack: Option<&idle_content::run::PackTableEntry>| {
            pack.and_then(|p| db.by_id(&p.pack))
                .and_then(|p| p.units.first())
                .and_then(|u| db.by_id(&u.creature))
                .map(|c| CharacterVisual::Creature {
                    display: DisplayId(c.display.display_id),
                    held: HeldVisuals {
                        main_hand: c.display.held.main_hand,
                        off_hand: c.display.held.off_hand,
                        ranged: c.display.held.ranged,
                    },
                })
                .ok_or_else(|| format!("{id}: a pack with no creature"))
        };
        Ok(Self {
            dungeon: dungeon.to_owned(),
            interior: InteriorRef {
                map_id: def.interior.map_id,
                wmo: WmoRef(def.interior.wmo.clone()),
            },
            party: look(def.pack_table.first())?,
            enemy: look(def.pack_table.last())?,
            arenas,
            dir,
            step: Step::Start,
            at: 0,
            clock: 0.0,
            models: Vec::new(),
            failed: 0,
        })
    }

    fn pose(&mut self, renderer: &mut dyn Renderer) {
        for model in self.models.drain(..) {
            renderer.despawn(model);
        }
        let (arena, name) = &self.arenas[self.at];
        let (poses, wide) = arena_places(arena);
        for (i, pose) in poses.into_iter().enumerate() {
            let look = if i < 5 { &self.party } else { &self.enemy };
            let model = renderer.spawn(look, "", pose);
            renderer.play_animation(model, AnimationId::STAND, true);
            self.models.push(model);
        }
        renderer.set_camera(wide, 0.0);
        println!(
            "arenas: {} {}/{} {name} origin {:?}",
            self.dungeon,
            self.at + 1,
            self.arenas.len(),
            arena.origin
        );
    }
}

/// Adds the tour in the game's place.
pub fn plugin(app: &mut App, renderer: Box<dyn Renderer>, tour: Tour) {
    if let Err(error) = std::fs::create_dir_all(&tour.dir) {
        warn!("--arenas: cannot make {}: {error}", tour.dir.display());
    }
    app.insert_resource(ActiveRenderer(renderer))
        .insert_resource(tour)
        .add_systems(Update, run_tour);
}

fn run_tour(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut renderer: ResMut<ActiveRenderer>,
    mut tour: ResMut<Tour>,
    mut exit: MessageWriter<AppExit>,
) {
    for event in renderer.0.poll_events() {
        match event {
            RenderEvent::InteriorReady(_) if tour.step == Step::Loading => {
                tour.pose(renderer.0.as_mut());
                tour.step = Step::Settling;
                tour.clock = 0.0;
            }
            RenderEvent::AssetFailed { path } => {
                warn!("asset failed: {path}");
                tour.failed += 1;
            }
            _ => {}
        }
    }
    tour.clock += time.delta_secs();
    match tour.step {
        Step::Start => {
            let interior = tour.interior.clone();
            renderer.0.load_interior(&interior);
            tour.step = Step::Loading;
        }
        Step::Loading | Step::Done => {}
        Step::Settling if tour.clock >= SETTLE_SECS => {
            let (_, name) = &tour.arenas[tour.at];
            let file = tour
                .dir
                .join(format!("{}-{:02}-{name}.png", tour.dungeon, tour.at + 1));
            println!("arenas: shot {}", file.display());
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(file));
            tour.step = Step::Saving;
            tour.clock = 0.0;
        }
        Step::Saving if tour.clock >= SAVE_SECS => {
            tour.at += 1;
            if tour.at == tour.arenas.len() {
                println!(
                    "arenas: {} done, {} shots, {} assets failed {}",
                    tour.dungeon,
                    tour.arenas.len(),
                    tour.failed,
                    if tour.failed == 0 { "ok" } else { "FAILED" }
                );
                tour.step = Step::Done;
                exit.write(if tour.failed == 0 {
                    AppExit::Success
                } else {
                    AppExit::error()
                });
            } else {
                tour.pose(renderer.0.as_mut());
                tour.step = Step::Settling;
                tour.clock = 0.0;
            }
        }
        Step::Settling | Step::Saving => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content() -> PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
    }

    // [PRES-043] Every arena of every dungeon in content makes a tour stop, each named by its segment.
    #[test]
    fn a_tour_has_a_stop_per_arena() {
        let mut dungeons: Vec<String> = std::fs::read_dir(content().join("dungeons"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        dungeons.sort();
        assert!(!dungeons.is_empty());
        for dungeon in &dungeons {
            let tour = Tour::new(&content(), dungeon, PathBuf::from("unused")).expect("a tour");
            assert!(tour.arenas.len() > 10, "{dungeon}: {}", tour.arenas.len());
            assert!(tour.arenas.iter().all(|(_, name)| !name.is_empty()));
        }
        assert!(Tour::new(&content(), "nowhere", PathBuf::from("unused")).is_err());
    }
}
