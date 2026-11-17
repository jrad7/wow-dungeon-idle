//! The run's 3D, and what goes with it on screen (spec 10 §3.5, §3.6): the systems around [`walk`], which
//! holds the scene itself with no Bevy.
//!
//! A scene is scoped to `AppState::Run`, not to `RunState::Walk`, or `Run::Choice`'s overlay would end it
//! (`[PRES-002]`). [`combat`] holds the fight, which borrows the walk's party.

pub mod combat;
pub mod walk;

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use bevy::prelude::*;
use combat::FightScene;
use idle_content::ContentDb;
use idle_content::id::{DungeonId, PackId, kind};
use idle_content::run::{BossNode, Node as PathNode};
use idle_render::{
    Appearance, CharacterVisual, ChrRaceId, ClassRef, DisplayId, DungeonPath, EquipmentVisuals,
    HeldVisuals,
};
use idle_sim::EventKind;
use idle_sim::events::{CharacterLook, UnitVisual};
use idle_sim::state::Speed;
use walk::{WalkPath, WalkScene, segment_spans};

use crate::player::pacing::factor;
use crate::player::{Dispatch, Player};
use crate::render::{ActiveRenderer, AssetFailures};
use crate::session::{Content, Session};
use crate::states::{AppState, RunState};
use crate::tables::anim::Weapons;
use crate::tables::fx::Visuals;
use crate::ui::{UiFonts, theme};

/// Each dungeon's `path.json`, read at boot. Presentation data, so not in `ContentDb`
/// (`[CONTENT-011]`).
#[derive(Resource, Debug, Default)]
pub struct DungeonPaths(pub BTreeMap<String, DungeonPath>);

/// Reads `dungeons/<d>/path.json` for every dungeon in the pack. One that is missing or wrong costs that
/// walk, not the game (`[PRES-013]`), so it is reported, and the party stands at the origin.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_paths(
    root: &Path,
    content: &ContentDb,
    failures: &mut AssetFailures,
) -> DungeonPaths {
    paths_from(content, failures, |file| {
        let file = root.join(file);
        let text = std::fs::read_to_string(&file).map_err(|error| error.to_string());
        (file.display().to_string(), text)
    })
}

/// [`read_paths`] for a pack in memory, such as a page fetched (`crate::boot`): `read` takes a file's
/// name in the pack and gives the name to report it by, and its text.
pub(crate) fn paths_from(
    content: &ContentDb,
    failures: &mut AssetFailures,
    read: impl Fn(&str) -> (String, Result<String, String>),
) -> DungeonPaths {
    let mut paths = BTreeMap::new();
    for (_, dungeon) in content.table::<kind::Dungeon>().iter() {
        let id = dungeon.id.as_str();
        let stem = id.strip_prefix("dungeon:").unwrap_or(id);
        let (shown, text) = read(&format!("dungeons/{stem}/path.json"));
        let read =
            text.and_then(|text| DungeonPath::parse(&text).map_err(|error| error.to_string()));
        match read {
            Ok(path) => {
                paths.insert(id.to_owned(), path);
            }
            Err(error) => {
                warn!("{shown}: {error}");
                failures.note(shown);
            }
        }
    }
    DungeonPaths(paths)
}

/// The walk of the run in progress, from the end of `Run::Loading` to the end of the run.
#[derive(Resource, Debug, Default)]
pub struct CurrentWalk(pub Option<WalkScene>);

/// The fight on screen and the swirl, for the same stretch of time as [`CurrentWalk`].
#[derive(Resource, Debug, Default)]
pub struct CurrentFight(pub FightScene);

/// `UnitSpawn`'s look, in the port's types (`[PRES-031]`, ADR-0047). `scale_bp` has no place there (spec
/// 10's change log, 4.0.4).
pub(crate) fn unit_visual(visual: &UnitVisual) -> CharacterVisual {
    match visual {
        UnitVisual::Creature { display_id, held } => CharacterVisual::Creature {
            display: DisplayId(*display_id),
            held: HeldVisuals {
                main_hand: held.main_hand,
                off_hand: held.off_hand,
                ranged: held.ranged,
            },
        },
        UnitVisual::Character(look) => character_visual(look),
    }
}

/// The sim's look, in the port's own types, which name nothing of the sim's (`[PRES-031]`, spec 02 §8).
/// `gear` is sparse by `Slot`, and `EquipmentVisuals` is in `Slot`'s order.
pub fn character_visual(look: &CharacterLook) -> CharacterVisual {
    let mut visuals = EquipmentVisuals::default();
    for (slot, display) in &look.gear {
        if let Some(item) = visuals.items.get_mut(*slot as usize) {
            *item = Some(*display);
        }
    }
    let looks = &look.appearance;
    CharacterVisual::Character {
        race: ChrRaceId(look.race_id),
        class: ClassRef(look.class.clone()),
        appearance: Appearance {
            gender: looks.gender,
            skin: looks.skin,
            face: looks.face,
            hair_style: looks.hair_style,
            hair_color: looks.hair_color,
            facial_feature: looks.facial_feature,
        },
        visuals,
    }
}

/// The walk a run will start: its path, the path's span for each segment, and the `(segment, bp)` to
/// stand at, as the sim's own `WalkProgress` works it out (`(0, 0)` for a new run, the saved spot for a
/// resumed one). Shared by [`aim_at_start`] and [`start_walk`], so the two cannot drift apart.
fn planned_walk(
    run: &idle_sim::snapshot::RunView,
    content: &ContentDb,
    paths: &DungeonPaths,
) -> (WalkPath, Vec<(f32, f32)>, (u16, u16)) {
    let dungeon = DungeonId::new(&run.dungeon)
        .ok()
        .and_then(|id| content.by_id(&id));
    let lengths: Vec<u32> = dungeon.map_or_else(Vec::new, |dungeon| {
        dungeon.segments.iter().map(|s| s.length_ticks).collect()
    });
    let file = paths.0.get(&run.dungeon);
    let path = WalkPath::new(file.map_or_else(Vec::new, |file| file.waypoints.clone()));
    let spans = segment_spans(
        &path,
        file.map_or(&[], |file| file.segments.as_slice()),
        lengths.len(),
    );
    let length = lengths
        .get(usize::from(run.segment_index))
        .copied()
        .unwrap_or(1)
        .max(1);
    let bp = u64::from(run.progress_ticks) * 10_000 / u64::from(length);
    let start = (run.segment_index, u16::try_from(bp).unwrap_or(10_000));
    (path, spans, start)
}

/// `Run::Loading` starts: point the camera where the walk will start, before
/// [`crate::render::load_interior`] asks for the interior. The engine streams the world, and judges a
/// load complete, around the camera; the Guild Hall leaves it at a dungeon's portal on another map, so a
/// tiled interior such as Deadmines' never came ready and the run never started (issue #22,
/// `[PRES-003]`). The same call and offset the walk's first frame makes (`WalkScene::start`). With no
/// run or no path, nothing: the stub floor stays as it is (`[PRES-013]`).
pub(crate) fn aim_at_start(
    session: Res<Session>,
    content: Res<Content>,
    paths: Res<DungeonPaths>,
    mut renderer: ResMut<ActiveRenderer>,
) {
    let snapshot = session.snapshot();
    let Some(run) = snapshot.run.as_ref() else {
        return;
    };
    let (path, spans, start) = planned_walk(run, &content.0, &paths);
    if path.points().is_empty() {
        return;
    }
    let (_, bp) = walk::start_at(&path, &spans, start);
    renderer
        .0
        .camera_follow_path(path.points(), bp, walk::CHASE);
}

/// The interior has come or failed: the party stands in it. Here, not at `RunStarted`, so that a model's
/// failure cannot be taken for the interior's, and on leaving `Run::Loading` rather than entering
/// `Run::Walk`, as a fight or a choice comes back to the walk and a save may load into either.
pub(crate) fn start_walk(
    session: Res<Session>,
    content: Res<Content>,
    paths: Res<DungeonPaths>,
    config: Res<crate::AppConfig>,
    mut renderer: ResMut<ActiveRenderer>,
    mut current: ResMut<CurrentWalk>,
    mut fight: ResMut<CurrentFight>,
) {
    let snapshot = session.snapshot();
    let Some(run) = snapshot.run.as_ref() else {
        return;
    };
    let (path, spans, start) = planned_walk(run, &content.0, &paths);
    let file = paths.0.get(&run.dungeon);
    let renderer = renderer.0.as_mut();
    let mut walk = WalkScene::start(path, spans, &run.party, start, renderer);
    let arenas = file.map_or_else(Vec::new, |file| file.arena_overrides.clone());
    fight.0 = FightScene::new(Weapons::of(&content.0), Visuals::of(&content.0), arenas);
    fight.0.set_extra_models(config.extra_models);
    // A save that loads into a fight gets no `CombatStarted` (spec 10 §3.6).
    if let Some(view) = &snapshot.combat {
        fight.0.load(view, &mut walk, &content.0, renderer);
    }
    current.0 = Some(walk);
}

/// What dispatch let out this frame, then the frame's time. Before the ticker, which takes the events.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn play_scene(
    time: Res<Time<Real>>,
    session: Res<Session>,
    content: Res<Content>,
    dispatch: Res<Dispatch>,
    player: Res<Player>,
    fonts: Res<UiFonts>,
    banners: Query<Entity, With<BossBanner>>,
    mut commands: Commands,
    mut renderer: ResMut<ActiveRenderer>,
    mut current: ResMut<CurrentWalk>,
    mut fight: ResMut<CurrentFight>,
) {
    let Some(scene) = current.0.as_mut() else {
        return;
    };
    let renderer = renderer.0.as_mut();
    let cut = dispatch.cut_animations;
    // §3.6: no cut-ins above 2×, nor while catch-up is squeezing the beats.
    fight
        .0
        .allow_cutins(session.speed() != Speed::X4 && !player.0.catchup().engaged());
    fight.0.set_pace(factor(session.speed()) as f32);
    for event in dispatch.released() {
        scene.on_event(&event.kind, renderer);
        fight
            .0
            .on_event(&event.kind, cut, scene, &content.0, renderer);
        if let EventKind::NodeReached {
            node: PathNode::Boss(boss),
            ..
        } = &event.kind
        {
            for banner in &banners {
                commands.entity(banner).try_despawn();
            }
            spawn_banner(&mut commands, &fonts, boss_name(boss, &content.0));
        }
    }
    let game_secs = time.delta_secs() * factor(session.speed()) as f32;
    scene.advance(game_secs, renderer);
    fight.0.advance(game_secs, scene, renderer);
}

/// `AppState::Run` ended: the models go, and then the interior can.
pub(crate) fn end_walk(
    mut renderer: ResMut<ActiveRenderer>,
    mut current: ResMut<CurrentWalk>,
    mut fight: ResMut<CurrentFight>,
) {
    fight.0.end(renderer.0.as_mut());
    if let Some(scene) = current.0.take() {
        scene.end(renderer.0.as_mut());
    }
}

/// §3.5's swirl and §3.6's fade: what covers the scene while it moves. Under the banner and any overlay.
#[derive(Component, Debug)]
pub struct Swirl;

pub(crate) fn spawn_swirl(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::Run),
        Swirl,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(theme::swirl(0.0)),
        GlobalZIndex(theme::Z_OVERLAY - 2),
        Pickable::IGNORE,
    ));
}

pub(crate) fn show_swirl(
    fight: Res<CurrentFight>,
    mut swirls: Query<&mut BackgroundColor, With<Swirl>>,
) {
    for mut colour in &mut swirls {
        colour.0 = theme::swirl(fight.0.cover_alpha());
    }
}

/// A boss's name: its pack's, or else the first creature's in it, as a pack's name is optional. A pack
/// content does not know cannot come from the sim, and leaves a plain word.
fn boss_name(boss: &BossNode, content: &ContentDb) -> String {
    let pack = match boss {
        BossNode::Single(pack) => Some(pack),
        BossNode::Sequence(packs) => packs.first(),
    };
    pack.and_then(|pack: &PackId| content.by_id(pack))
        .and_then(|pack| {
            pack.name.clone().or_else(|| {
                let unit = pack.units.first()?;
                Some(content.by_id(&unit.creature)?.name.clone())
            })
        })
        .unwrap_or_else(|| "Boss".to_owned())
}

/// §3.5's name banner at a boss's node. It outlasts the walk, as the fight starts on the same tick.
#[derive(Component, Debug)]
pub struct BossBanner {
    left_secs: f32,
}

/// The banner's words.
#[derive(Component, Debug)]
pub struct BossBannerText;

fn spawn_banner(commands: &mut Commands, fonts: &UiFonts, name: String) {
    commands
        .spawn((
            DespawnOnExit(AppState::Run),
            BossBanner {
                left_secs: theme::BANNER_SECS,
            },
            Node {
                position_type: PositionType::Absolute,
                top: percent(12),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(theme::Z_OVERLAY - 1),
            Pickable::IGNORE,
        ))
        .with_children(|banner| {
            banner.spawn((
                BossBannerText,
                theme::text(fonts, name, theme::FONT_TITLE, theme::TEXT_TITLE),
            ));
        });
}

pub(crate) fn fade_banner(
    time: Res<Time<Real>>,
    mut commands: Commands,
    mut banners: Query<(Entity, &mut BossBanner)>,
) {
    for (entity, mut banner) in &mut banners {
        banner.left_secs -= time.delta_secs();
        if banner.left_secs <= 0.0 {
            commands.entity(entity).try_despawn();
        }
    }
}

/// What `Run::Loading` shows over a scene that is not there yet (`[PRES-003]`).
#[derive(Component, Debug)]
pub struct Loader;

pub(crate) fn spawn_loader(session: Res<Session>, fonts: Res<UiFonts>, mut commands: Commands) {
    let name = session
        .snapshot()
        .run
        .map_or_else(|| "the dungeon".to_owned(), |run| run.dungeon_name);
    commands
        .spawn((
            DespawnOnExit(RunState::Loading),
            Loader,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::SLOT),
            GlobalZIndex(theme::Z_OVERLAY - 1),
        ))
        .with_children(|loader| {
            loader.spawn(theme::text(
                &fonts,
                format!("Entering {name}"),
                theme::FONT_TITLE,
                theme::TEXT_TITLE,
            ));
        });
}

#[cfg(test)]
mod tests {
    use idle_content::progression::Slot;
    use idle_render::N_SLOTS;
    use idle_sim::state::Appearance as SimAppearance;

    use super::*;

    fn db() -> ContentDb {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        idle_content::load_dir(path).expect("the base pack")
    }

    // [PRES-031] Spec 02 §8: each field goes across, and each slot lands where `EquipmentVisuals` says it
    // goes, which is `Slot`'s order. A slot the sim left out is empty.
    #[test]
    fn a_look_is_copied_to_the_ports_types() {
        let look = CharacterLook {
            race_id: 2,
            class: "class:priest".to_owned(),
            appearance: SimAppearance {
                gender: 1,
                skin: 2,
                face: 3,
                hair_style: 4,
                hair_color: 5,
                facial_feature: 6,
            },
            gear: [(Slot::Head, 11), (Slot::MainHand, 22), (Slot::Ranged, 33)]
                .into_iter()
                .collect(),
        };
        let CharacterVisual::Character {
            race,
            class,
            appearance,
            visuals,
        } = character_visual(&look)
        else {
            panic!("a character");
        };
        assert_eq!(race, ChrRaceId(2));
        assert_eq!(class, ClassRef("class:priest".to_owned()));
        assert_eq!(
            appearance,
            Appearance {
                gender: 1,
                skin: 2,
                face: 3,
                hair_style: 4,
                hair_color: 5,
                facial_feature: 6,
            }
        );
        assert_eq!(visuals.items[0], Some(11));
        assert_eq!(visuals.items[14], Some(22));
        assert_eq!(visuals.items[N_SLOTS - 1], Some(33));
        assert_eq!(visuals.items.iter().flatten().count(), 3);
        assert_eq!(Slot::Ranged as usize, N_SLOTS - 1, "the port's size");
    }

    // [PRES-030] Every dungeon's file read from the pack, and a missing or wrong one is reported
    // rather than fatal ([PRES-013]); the count is content's (`[DGN-006]`).
    #[test]
    fn the_paths_are_read_and_a_bad_one_is_reported() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let content = db();
        let dungeons = content.table::<kind::Dungeon>().iter().count();
        let mut failures = AssetFailures::default();
        let paths = read_paths(&root, &content, &mut failures);
        assert_eq!(paths.0.len(), dungeons);
        assert!(paths.0.contains_key("dungeon:deadmines"));
        assert!(failures.recent.is_empty());

        let paths = read_paths(Path::new("no/such/pack"), &content, &mut failures);
        assert!(paths.0.is_empty());
        // The panel keeps the last few failures: nine dungeons (issue #45) pass its eight.
        let kept = dungeons.min(crate::render::FAILED_PATHS_KEPT);
        assert_eq!(failures.recent.len(), kept, "{:?}", failures.recent);
    }

    // Spec 10 §3.5: the banner names the boss, a sequence by its first, and every boss in the pack has one.
    #[test]
    fn a_boss_has_a_name_for_its_banner() {
        let content = db();
        let mut seen = 0;
        for (_, dungeon) in content.table::<kind::Dungeon>().iter() {
            for segment in &dungeon.segments {
                if let Some(PathNode::Boss(boss)) = &segment.node {
                    let name = boss_name(boss, &content);
                    assert!(!name.is_empty() && name != "Boss", "{boss:?}");
                    seen += 1;
                }
            }
        }
        assert!(seen > 3, "{seen}");
        assert_eq!(
            boss_name(&BossNode::Sequence(Vec::new()), &content),
            "Boss",
            "an empty sequence cannot happen and still has a word"
        );
    }
}
