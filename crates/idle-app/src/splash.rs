//! The splash at launch (spec 10 §3.7, `[PRES-132]`, issue #59): an overlay over `Boot` and the first
//! moment of the main menu, with one dungeon's loading screen, the game's name, the version and a
//! status line.
//!
//! It is not an `AppState`: the states, their trace and every script's `wait_for main_menu` stay as
//! they were. It goes on a click, any key, or by itself [`SPLASH_LINGER_SECS`] after `MainMenu` is
//! entered, and the press that closes it reaches nothing under it. It is never spawned for a script,
//! `--check`, `--shot` or a headless run ([`SplashWanted`]), as nothing there would close it.
//!
//! The picture is [`MenuArt`]: one of content's `DungeonDef.art`, picked once per launch by the clock
//! (the front end's pick, never the sim's RNG, `[ARCH-022]`), drawn through `ArtImages`, so it is
//! there only where a renderer reads the client and flat on the stub (`[ARCH-031]`). [`CoverArt`]
//! fits it to cover its node, aspect kept and cropped; the main menu wears it too (`[PRES-133]`).
//!
//! Tags: PRES-132, PRES-133, ARCH-022, ARCH-031.

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use idle_content::ContentDb;
use idle_content::id::kind;

use crate::AppConfig;
use crate::session::Content;
use crate::states::AppState;
use crate::ui::{ArtImages, UiFonts, theme};

/// How long the splash stays once the menu is under it, untouched.
pub const SPLASH_LINGER_SECS: f32 = 3.0;

/// The status line while content loads, and once it has.
pub const SPLASH_LOADING: &str = "Loading…";
pub const SPLASH_READY: &str = "Click to continue";

/// The game's name, as the splash and the menu title it.
pub const GAME_NAME: &str = "WoW Dungeon Idle";

/// Whether this run shows the splash: an interactive one. Set from [`AppConfig`] as the app is
/// built; a test may put its own in before the first update.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplashWanted(pub bool);

impl SplashWanted {
    /// No splash where nothing would close it: a script, the fault gate, shots, or no window.
    pub fn from_config(config: &AppConfig) -> Self {
        Self(
            config.script.is_none()
                && config.check.is_none()
                && config.shot.is_none()
                && !config.headless,
        )
    }
}

/// The loading screen this launch shows, picked once content is in. `None` with no dungeon art.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuArt(pub Option<String>);

/// The splash's root, over everything but toasts and the diagnostics.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplashRoot;

/// The splash's status line.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplashStatus;

/// An image node that shows [`MenuArt`] once it is in, cropped to cover the node. `true` once it has
/// the picture.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoverArt(pub bool);

/// When the menu came up under the splash, in the app's seconds.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
struct MenuSince(Option<f32>);

pub(crate) fn plugin(app: &mut App) {
    let wanted = app
        .world()
        .get_resource::<AppConfig>()
        .map_or(SplashWanted(false), SplashWanted::from_config);
    app.insert_resource(wanted)
        .init_resource::<MenuSince>()
        .add_systems(OnEnter(AppState::Boot), spawn_splash)
        .add_systems(OnEnter(AppState::MainMenu), menu_under)
        .add_systems(OnEnter(AppState::FatalError), despawn_splash)
        .add_systems(OnExit(AppState::MainMenu), despawn_splash)
        // After the input is read and before the UI looks at the pointer, so the closing press is
        // gone before any button sees it.
        .add_systems(
            PreUpdate,
            close_splash
                .after(InputSystems)
                .before(bevy::ui::UiSystems::Focus),
        )
        .add_systems(
            Update,
            (pick_menu_art, (fill_cover_art, fit_cover_art).chain()),
        )
        .add_systems(Update, splash_status.run_if(in_state(AppState::MainMenu)));
}

/// One dungeon's loading screen, by `seed`, from the distinct pictures dungeons name, in content order.
pub fn pick_art(db: &ContentDb, seed: u64) -> Option<String> {
    // A dungeon's parts share one picture, which counts once.
    let mut art: Vec<&String> = Vec::new();
    for (_, dungeon) in db.table::<kind::Dungeon>().iter() {
        if let Some(path) = dungeon.art.as_ref()
            && !art.contains(&path)
        {
            art.push(path);
        }
    }
    let count = u64::try_from(art.len()).ok().filter(|n| *n > 0)?;
    let at = usize::try_from(seed % count).ok()?;
    art.get(at).map(|path| (*path).clone())
}

/// The part of an image of `image` size that covers a frame of `frame` size: the middle, with the
/// frame's aspect. `None` while either has no size yet.
pub fn cover_rect(image: Vec2, frame: Vec2) -> Option<Rect> {
    if image.min_element() <= 0.0 || frame.min_element() <= 0.0 {
        return None;
    }
    let scale = (frame.x / image.x).max(frame.y / image.y);
    let shown = frame / scale;
    let min = (image - shown) / 2.0;
    Some(Rect::from_corners(min, min + shown))
}

/// The clock's pick, once content is in (`[ARCH-022]`: the front end's, never a rule's).
fn pick_menu_art(mut commands: Commands, content: Option<Res<Content>>, art: Option<Res<MenuArt>>) {
    if art.is_some() {
        return;
    }
    let Some(content) = content else {
        return;
    };
    let seed = u64::try_from(crate::saves::now_unix()).unwrap_or(0);
    commands.insert_resource(MenuArt(pick_art(&content.0, seed)));
}

fn spawn_splash(mut commands: Commands, wanted: Res<SplashWanted>, fonts: Res<UiFonts>) {
    if !wanted.0 {
        return;
    }
    commands
        .spawn((
            SplashRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::End,
                padding: UiRect::bottom(px(theme::SPACE_XL * 3.0)),
                row_gap: px(theme::SPACE_M),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme::SPLASH_GROUND),
            // Nothing under it is hovered or pressed while it is up.
            FocusPolicy::Block,
            GlobalZIndex(theme::Z_SPLASH),
        ))
        .with_children(|root| {
            root.spawn((
                CoverArt::default(),
                ImageNode::solid_color(theme::TRANSPARENT),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ));
            root.spawn((
                theme::text(
                    &fonts,
                    GAME_NAME,
                    theme::FONT_TITLE * 2.0,
                    theme::TEXT_TITLE,
                ),
                theme::text_shadow(),
            ));
            root.spawn((
                theme::text(
                    &fonts,
                    format!("Version {}", env!("CARGO_PKG_VERSION")),
                    theme::FONT_BODY,
                    theme::TEXT_DIM,
                ),
                theme::text_shadow(),
            ));
            root.spawn((
                SplashStatus,
                theme::text(&fonts, SPLASH_LOADING, theme::FONT_HEADING, theme::TEXT),
                theme::text_shadow(),
            ));
        });
}

fn menu_under(mut since: ResMut<MenuSince>, time: Res<Time>) {
    since.0 = Some(time.elapsed_secs());
}

fn splash_status(
    mut commands: Commands,
    mut status: Query<&mut Text, With<SplashStatus>>,
    roots: Query<Entity, With<SplashRoot>>,
    since: Res<MenuSince>,
    time: Res<Time>,
) {
    for mut text in &mut status {
        if text.0 != SPLASH_READY {
            SPLASH_READY.clone_into(&mut text.0);
        }
    }
    if since
        .0
        .is_some_and(|at| time.elapsed_secs() - at >= SPLASH_LINGER_SECS)
    {
        for root in &roots {
            commands.entity(root).despawn();
        }
    }
}

/// A click or a key: in the menu it closes the splash; either way, while it is up, nothing under it
/// hears the press.
fn close_splash(
    mut commands: Commands,
    roots: Query<Entity, With<SplashRoot>>,
    state: Res<State<AppState>>,
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mouse: Option<ResMut<ButtonInput<MouseButton>>>,
) {
    if roots.is_empty() {
        return;
    }
    let mut pressed = false;
    if let Some(mut keys) = keys {
        pressed |= keys.get_just_pressed().len() > 0;
        keys.clear();
    }
    if let Some(mut mouse) = mouse {
        pressed |= mouse.get_just_pressed().len() > 0;
        mouse.clear();
    }
    if pressed && *state.get() == AppState::MainMenu {
        for root in &roots {
            commands.entity(root).despawn();
        }
    }
}

fn despawn_splash(mut commands: Commands, roots: Query<Entity, With<SplashRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

/// The picture, once `ArtImages` has it; with none (the stub) the node stays clear.
fn fill_cover_art(
    mut nodes: Query<(&mut ImageNode, &mut CoverArt)>,
    menu_art: Option<Res<MenuArt>>,
    mut art: Option<ResMut<ArtImages>>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
) {
    let Some(path) = menu_art.as_ref().and_then(|art| art.0.as_deref()) else {
        return;
    };
    let Some(art) = art.as_deref_mut() else {
        return;
    };
    for (mut node, mut cover) in &mut nodes {
        if cover.0 {
            continue;
        }
        if let Some(image) = art.image(path, &server, &images) {
            node.image = image;
            node.color = theme::IMAGE_UNTINTED;
            cover.0 = true;
        }
    }
}

/// Crops the picture to its node's aspect, as the node's size changes.
fn fit_cover_art(
    mut nodes: Query<(&mut ImageNode, &ComputedNode, &CoverArt)>,
    images: Res<Assets<Image>>,
) {
    for (mut node, computed, cover) in &mut nodes {
        if !cover.0 {
            continue;
        }
        let Some(image) = images.get(&node.image) else {
            continue;
        };
        let rect = cover_rect(image.size_f32(), computed.size());
        if node.rect != rect {
            node.rect = rect;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> ContentDb {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        idle_content::load_dir(dir).expect("the base pack")
    }

    // [PRES-132] The splash shows one of content's loading screens, whatever the clock says.
    #[test]
    fn the_art_is_one_of_contents_loading_screens() {
        let db = db();
        let all: std::collections::BTreeSet<String> = db
            .table::<kind::Dungeon>()
            .iter()
            .filter_map(|(_, d)| d.art.clone())
            .collect();
        assert!(!all.is_empty());
        for seed in [0, 1, 7, 1_763_840_000, u64::MAX] {
            let art = pick_art(&db, seed).expect("a pick");
            assert!(all.contains(&art), "{art}");
        }
        // Every picture can come up, each once in as many seeds as there are pictures.
        let seen: std::collections::BTreeSet<_> = (0..all.len() as u64)
            .filter_map(|seed| pick_art(&db, seed))
            .collect();
        assert_eq!(seen.len(), all.len());
    }

    // [PRES-132] Cover: the frame's aspect, from the middle, inside the image.
    #[test]
    fn the_cover_crop_keeps_the_aspect_and_the_middle() {
        // A 4:3 loading screen in a 16:9 window: full width, a band of the height.
        let rect = cover_rect(Vec2::new(1024.0, 768.0), Vec2::new(1600.0, 900.0)).expect("sizes");
        assert!((rect.width() - 1024.0).abs() < 1e-3);
        assert!((rect.height() - 576.0).abs() < 1e-3);
        assert!((rect.min.y - 96.0).abs() < 1e-3);
        // A tall window: full height, a band of the width.
        let rect = cover_rect(Vec2::new(1024.0, 768.0), Vec2::new(500.0, 1000.0)).expect("sizes");
        assert!((rect.height() - 768.0).abs() < 1e-3);
        assert!((rect.width() - 384.0).abs() < 1e-3);
        assert_eq!(cover_rect(Vec2::new(1024.0, 768.0), Vec2::ZERO), None);
    }
}
