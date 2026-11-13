//! The hub's window on the stub (spec 10 §3.7, issue #19): one window, the guild in its header, its
//! tabs along its bottom, laid out on a window nothing draws in.
//!
//! Tags: PRES-119, PRES-061, PRES-062, PRES-122.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use bevy::window::{ExitCondition, PrimaryWindow, WindowResolution};
use idle_app::hall::{PartyStage, StarOpening, StarPlace};
use idle_app::hub::{
    GuildNameField, HubBody, HubButton, HubGold, HubHeader, HubLevelBadge, HubLevelText, HubTab,
    HubTabs, HubWindow,
};
use idle_app::screens::Intent;
use idle_app::ui::{
    BottomTab, CoinIcon, EditButton, EditLabel, IconLabel, SlotFrame, Tooltip, UiWindow,
    WindowCrest, WindowFill, WindowTitle, WindowTitleTail, theme,
};
use idle_app::{AppConfig, AppState, Session};
use idle_sim::{Command, Game};

const LIMIT: u32 = 20_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// A guild of one on seed 6, its starter trait taken.
fn founded() -> Game {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let mut game = Game::new(db, 6);
    game.apply(
        serde_json::from_str::<Command>(
            r#"{ "CreateHero": {
                "name": "Hallkeep", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("the command parses"),
    )
    .expect("hero");
    let slate = game.pending_choice().expect("the trait slate").id;
    game.apply(Command::ResolveChoice {
        choice: slate,
        option: 0,
        payload: None,
    })
    .expect("a trait");
    game
}

/// The app in the hub over a new guild, on a `width` by `height` window at UI scale `scale`.
fn hub(width: u32, height: u32, scale: f32) -> App {
    hub_named(width, height, scale, None)
}

/// [`hub`], the guild renamed `name` first.
fn hub_named(width: u32, height: u32, scale: f32, name: Option<&str>) -> App {
    let renderer = idle_render_stub::StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins(idle_render_stub::headless_plugins().set(WindowPlugin {
        primary_window: Some(Window {
            resolution: WindowResolution::new(width, height).with_scale_factor_override(1.0),
            ..default()
        }),
        exit_condition: ExitCondition::DontExit,
        ..default()
    }));
    app.add_plugins(plugin);
    app.add_plugins(idle_app::GamePlugin {
        config: AppConfig {
            headless: true,
            content: Some(content()),
            ..AppConfig::default()
        },
        renderer: std::sync::Mutex::new(Some(Box::new(renderer))),
        script: None,
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    let mut game = founded();
    if let Some(name) = name {
        game.apply(Command::RenameGuild {
            name: name.to_owned(),
        })
        .expect("the name");
    }
    game.drain_events();
    app.insert_resource(Session::resume(game));
    app.insert_resource(UiScale(scale));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    for _ in 0..8 {
        app.update();
    }
    app
}

fn state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn until(app: &mut App, what: &str, done: impl Fn(&mut App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never: {what}");
}

/// `(top, bottom)` of the one node with `T`, in physical pixels.
fn span<T: Component>(app: &mut App) -> (f32, f32) {
    let world = app.world_mut();
    let mut nodes = world.query_filtered::<(&ComputedNode, &UiGlobalTransform), With<T>>();
    let found: Vec<(f32, f32)> = nodes
        .iter(world)
        .map(|(node, at)| {
            let half = node.size().y / 2.0;
            (at.translation.y - half, at.translation.y + half)
        })
        .collect();
    assert_eq!(found.len(), 1, "one {}", std::any::type_name::<T>());
    found[0]
}

/// Every text below the one entity with `T`.
fn texts_under<T: Component>(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<T>>()
        .single(world)
        .expect("one");
    let mut found = Vec::new();
    let mut stack = vec![root];
    while let Some(at) = stack.pop() {
        if let Some(text) = world.get::<Text>(at) {
            found.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(at) {
            stack.extend(children.iter());
        }
    }
    found
}

/// Every text after a banner's title: the hall's windows have empty tails, the hub's holds its edit
/// icon.
fn tail_texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let tails: Vec<Entity> = world
        .query_filtered::<Entity, With<WindowTitleTail>>()
        .iter(world)
        .collect();
    let mut found = Vec::new();
    let mut stack = tails;
    while let Some(at) = stack.pop() {
        if let Some(text) = world.get::<Text>(at) {
            found.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(at) {
            stack.extend(children.iter());
        }
    }
    found
}

fn key(app: &mut App, code: KeyCode) {
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("a window");
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }
    app.update();
}

// [PRES-119] The hub is one window: the guild's name on its banner with an edit icon beside it, its
// level on the crest, its gold at the tab row's end, the roster's size on the Roster window, an empty
// header (Log out is in the corner, issue #23), the tabs below the body (issue #21). `3` picks the guild bank (`[PRES-062]`).
#[test]
fn the_hub_is_one_window_with_its_tabs_below() {
    let mut app = hub(1280, 720, 1.0);
    let windows = {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, (With<UiWindow>, With<HubWindow>)>()
            .iter(world)
            .count()
    };
    assert_eq!(windows, 1, "one hub window");
    let (_, body_bottom) = span::<HubBody>(&mut app);
    let (tabs_top, _) = span::<HubTabs>(&mut app);
    let (header_top, header_bottom) = span::<HubHeader>(&mut app);
    assert!(
        header_bottom <= span::<HubBody>(&mut app).0 + 1.0,
        "the header is over the body: {header_top}..{header_bottom}"
    );
    // The row reaches up over the window's edge so that the selected tab joins it, and no further.
    let reach = theme::TAB_RAISE + theme::BORDER_WIDTH;
    assert!(
        tabs_top >= body_bottom - 1.0 && tabs_top > span::<HubWindow>(&mut app).1 - reach - 1.0,
        "the tabs are below the body: {tabs_top} under {body_bottom}"
    );

    let guild = app
        .world()
        .resource::<Session>()
        .snapshot()
        .guild
        .expect("a guild");
    let name = guild.name.clone();
    let mut titles: Vec<String> = {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<WindowTitle>>()
            .iter(world)
            .map(|t| t.0.clone())
            .collect()
    };
    titles.sort();
    // The hub's window, and the Guild Hall's Roster, Party and Dungeons windows inside it
    // (`[PRES-121]`, issue #20).
    let mut want = vec![
        name,
        "Dungeons".to_owned(),
        "Party".to_owned(),
        format!("Roster 1/{}", guild.roster_cap),
    ];
    want.sort();
    assert_eq!(
        titles, want,
        "the guild's name is the hub window's title, the roster's size the Roster window's"
    );
    let header = texts_under::<HubHeader>(&mut app);
    assert!(header.is_empty(), "nothing in the header: {header:?}");
    // The edit icon in the banner, after the title, labelled "Rename" (its flat mark an "E").
    let tail = tail_texts(&mut app);
    assert!(tail.contains(&"Rename".to_owned()), "{tail:?}");
    // The level badge on the crest, "Guild level N" on hover.
    {
        let world = app.world_mut();
        let (badge, on, tip) = world
            .query_filtered::<(Entity, &ChildOf, &Tooltip), With<HubLevelBadge>>()
            .single(world)
            .expect("one level badge");
        let (on, tip) = (on.parent(), tip.text());
        assert!(world.get::<WindowCrest>(on).is_some(), "on the crest");
        assert_eq!(tip, vec![format!("Guild level {}", guild.level)]);
        assert!(
            world.get::<Pickable>(badge).is_none_or(|p| p.is_hoverable),
            "hovered, for its tooltip"
        );
        let level = world
            .query_filtered::<&Text, With<HubLevelText>>()
            .single(world)
            .expect("the level")
            .0
            .clone();
        assert_eq!(level, guild.level.to_string());
    }
    // The gold at the tab row's end, in coins.
    {
        let world = app.world_mut();
        let (gold, on) = world
            .query::<(Entity, &ChildOf, &HubGold)>()
            .single(world)
            .map(|(e, c, _)| (e, c.parent()))
            .expect("one gold");
        assert!(world.get::<HubTabs>(on).is_some(), "in the tab row");
        let last = world.get::<Children>(on).and_then(|c| c.last().copied());
        assert_eq!(last, Some(gold), "after the tabs");
        let mut coins = world.query::<(&CoinIcon, &ChildOf)>();
        let mut stack = vec![gold];
        let mut found = 0;
        while let Some(at) = stack.pop() {
            found += coins.iter(world).filter(|(_, c)| c.parent() == at).count();
            if let Some(children) = world.get::<Children>(at) {
                stack.extend(children.iter());
            }
        }
        assert!(found > 0, "the gold shows coins");
    }
    for text in texts_under::<HubWindow>(&mut app) {
        assert!(
            !(text.starts_with("Level ") && text.ends_with('·')) && !text.starts_with("· Roster"),
            "the old header line: {text}"
        );
    }

    // [PRES-122] The window's fill goes around the party's stage, so the world shows through it.
    let fill = |app: &mut App| {
        let world = app.world_mut();
        let window = world
            .query_filtered::<&BackgroundColor, With<HubWindow>>()
            .single(world)
            .expect("the hub window")
            .0;
        let shown = world
            .query::<(&WindowFill, &ComputedNode, &Node)>()
            .iter(world)
            .filter(|(_, size, node)| node.display != Display::None && size.size().y > 0.0)
            .count();
        (window, shown)
    };
    let (window, pieces) = fill(&mut app);
    assert_eq!(
        window,
        theme::TRANSPARENT,
        "the hole's window draws no fill of its own"
    );
    assert!(pieces >= 3, "the fill is around the stage: {pieces} pieces");
    let stage = span::<PartyStage>(&mut app);
    assert!(stage.1 > stage.0, "the stage has room: {stage:?}");

    key(&mut app, KeyCode::Digit3);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Bank);
    app.update();
    assert_eq!(
        fill(&mut app),
        (theme::WINDOW, 0),
        "no stage, the whole fill again"
    );
    // The header and the marks stay on every tab.
    assert!(texts_under::<HubHeader>(&mut app).is_empty());
    assert_eq!(log_out(&mut app).len(), 1, "Log out stays");
    assert!(tail_texts(&mut app).contains(&"Rename".to_owned()));
}

// [PRES-062] [PRES-119] The edit icon takes the keyboard's focus, and `Enter` on it starts the rename
// with the caret in the name's field.
#[test]
fn the_edit_icon_renames_from_the_keyboard() {
    let mut app = hub(1280, 720, 1.0);
    let edit = {
        let world = app.world_mut();
        let (edit, button) = world
            .query_filtered::<(Entity, &HubButton), With<EditButton>>()
            .single(world)
            .expect("one edit icon");
        assert_eq!(*button, HubButton::Rename);
        assert!(world.get::<TabIndex>(edit).is_some(), "focusable");
        let labels: Vec<String> = world
            .query_filtered::<(&Text, &ChildOf), With<EditLabel>>()
            .iter(world)
            .filter(|(_, c)| c.parent() == edit)
            .map(|(t, _)| t.0.clone())
            .collect();
        assert_eq!(labels, vec!["Rename"], "pressed by its label");
        edit
    };
    app.world_mut().resource_mut::<InputFocus>().0 = Some(edit);
    key(&mut app, KeyCode::Enter);
    let world = app.world_mut();
    let field = world
        .query_filtered::<Entity, With<GuildNameField>>()
        .single(world)
        .expect("the name's field");
    assert_eq!(world.resource::<InputFocus>().0, Some(field), "the caret");
    assert!(
        world.get_entity(edit).is_ok(),
        "the edit icon stays while renaming"
    );
}

/// The hub's Log out buttons.
fn log_out(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    world
        .query::<(Entity, &HubButton)>()
        .iter(world)
        .filter(|(_, b)| **b == HubButton::LogOut)
        .map(|(e, _)| e)
        .collect()
}

// [PRES-119] Log out is an icon in the hub window's top-right corner (issue #23), outside the header,
// which is empty and takes no room; labelled "Log out" for scripts, with its tooltip; `Enter` on it
// goes back to the main menu.
#[test]
fn log_out_is_in_the_corner_and_goes_to_the_menu() {
    let mut app = hub(1280, 720, 1.0);
    let found = log_out(&mut app);
    assert_eq!(found.len(), 1, "one Log out");
    let button = found[0];
    {
        let world = app.world_mut();
        let header = world
            .query_filtered::<Entity, With<HubHeader>>()
            .single(world)
            .expect("the header");
        let mut up = Some(button);
        while let Some(at) = up {
            assert_ne!(at, header, "Log out is not in the header");
            up = world.get::<ChildOf>(at).map(ChildOf::parent);
        }
        assert_eq!(
            world.get::<Node>(header).map(|n| n.display),
            Some(Display::None),
            "an empty header takes no room"
        );
        let labels: Vec<String> = world
            .query_filtered::<(&Text, &ChildOf), With<IconLabel>>()
            .iter(world)
            .filter(|(_, c)| c.parent() == button)
            .map(|(t, _)| t.0.clone())
            .collect();
        assert_eq!(labels, vec!["Log out"], "pressed by its label");
        let tip = world.get::<Tooltip>(button).expect("a tooltip").text();
        assert_eq!(tip, vec!["Log out", "Back to the main menu"]);
    }
    assert!(
        !texts_under::<HubHeader>(&mut app).contains(&"Main menu".to_owned()),
        "no Main menu"
    );
    // In the window's top-right corner, above its body and clear of the banner.
    let at = rect_of(&mut app, button);
    let window = rect::<HubWindow>(&mut app);
    let body = rect::<HubBody>(&mut app);
    let edit = rect::<EditButton>(&mut app);
    assert!(
        at.max.x <= window.max.x + 0.5
            && at.min.y >= window.min.y - 0.5
            && window.max.x - at.max.x < theme::SPACE_XL
            && at.min.y - window.min.y < theme::SPACE_XL,
        "in the corner: {at:?} of {window:?}"
    );
    assert!(
        at.max.y <= body.min.y + 0.5,
        "above the body: {at:?} {body:?}"
    );
    assert!(
        at.min.x >= edit.max.x,
        "clear of the banner: {at:?} {edit:?}"
    );

    app.world_mut().resource_mut::<InputFocus>().0 = Some(button);
    key(&mut app, KeyCode::Enter);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
}

// [PRES-061] The hub at both sizes, at both ends of the UI scale: nothing leaves the screen or its
// parent, the window and its tabs included. With the longest name the rules allow, the edit icon is
// still whole on the banner, after the title, and the gold clears the last tab (issue #21). The
// party's five containers stand in a star inside the stage, none over another, each frame square
// (issue #21, round 2).
#[test]
fn the_hub_fits_at_either_size_or_scale() {
    let long = "W".repeat(24);
    let mut failures = Vec::new();
    for (width, height) in [(1280, 720), (2560, 1440)] {
        for scale in [theme::UI_SCALE_MIN, theme::UI_SCALE_MAX] {
            for name in [None, Some(long.as_str())] {
                let mut app = hub_named(width, height, scale, name);
                let at = format!("{width}x{height} at {scale}, name {name:?}");
                for problem in crate::toolkit::overflows(&mut app, width, height) {
                    failures.push(format!("{at}: {problem}"));
                }
                let edit = rect::<EditButton>(&mut app);
                let title = hub_title(&mut app);
                let window = rect::<HubWindow>(&mut app);
                if edit.min.x < title.max.x - 0.5 || edit.max.x > window.max.x + 0.5 {
                    failures.push(format!(
                        "{at}: the edit icon {edit:?} is not after the title {title:?} in {window:?}"
                    ));
                }
                // Log out in the corner, clear of the banner's edit icon (issue #23).
                let out = log_out(&mut app);
                let out = rect_of(&mut app, out[0]);
                if out.min.x < edit.max.x - 0.5 || out.max.x > window.max.x + 0.5 {
                    failures.push(format!(
                        "{at}: Log out {out:?} is not right of the edit icon {edit:?} in {window:?}"
                    ));
                }
                // The roster rows scroll, so `overflows` skips them: their three pictures must
                // still sit inside the row (issue #21).
                for (frame, row) in roster_frames(&mut app) {
                    if frame.min.x < row.min.x - 0.5 || frame.max.x > row.max.x + 0.5 {
                        failures.push(format!(
                            "{at}: a roster picture {frame:?} leaves its row {row:?}"
                        ));
                    }
                }
                failures.extend(
                    plate_problems(&mut app, scale)
                        .into_iter()
                        .map(|p| format!("{at}: {p}")),
                );
                let gold = rect::<HubGold>(&mut app);
                let last = last_tab(&mut app);
                if gold.min.x < last.max.x - 0.5
                    && gold.min.y < last.max.y
                    && gold.max.y > last.min.y
                {
                    failures.push(format!(
                        "{at}: the gold {gold:?} is over the last tab {last:?}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// What is wrong with the party's star (issue #21, round 2): not five containers, one leaving the
/// stage, two overlapping, or a frame's opening not square.
fn plate_problems(app: &mut App, _scale: f32) -> Vec<String> {
    let world = app.world_mut();
    let mut places: Vec<(usize, Rect)> = world
        .query::<(&StarPlace, &ComputedNode, &UiGlobalTransform)>()
        .iter(world)
        .map(|(p, node, at)| (p.0, Rect::from_center_size(at.translation, node.size())))
        .collect();
    places.sort_by_key(|(slot, _)| *slot);
    let openings: Vec<(usize, Vec2)> = world
        .query::<(&StarOpening, &ComputedNode)>()
        .iter(world)
        .map(|(o, node)| (o.0, node.size()))
        .collect();
    let stage = world
        .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<PartyStage>>()
        .iter(world)
        .map(|(node, at)| Rect::from_center_size(at.translation, node.size()))
        .next();
    let Some(stage) = stage else {
        return vec!["no stage".to_owned()];
    };
    if places.len() != 5 {
        return vec![format!("{} containers", places.len())];
    }
    let mut problems = Vec::new();
    for (slot, place) in &places {
        if place.width() < 10.0 {
            problems.push(format!("container {slot} has no size: {place:?}"));
        }
        if place.min.x < stage.min.x - 0.5
            || place.min.y < stage.min.y - 0.5
            || place.max.x > stage.max.x + 0.5
            || place.max.y > stage.max.y + 0.5
        {
            problems.push(format!(
                "container {slot} {place:?} leaves the stage {stage:?}"
            ));
        }
    }
    for (i, (a, first)) in places.iter().enumerate() {
        for (b, second) in places.iter().skip(i + 1) {
            let shared = first.intersect(*second);
            if shared.width() > 0.5 && shared.height() > 0.5 {
                problems.push(format!(
                    "containers {a} and {b} overlap: {first:?} {second:?}"
                ));
            }
        }
    }
    // D8 (a): the tank on top, the healer lower left, damage upper left, upper right and lower right.
    let c: Vec<Vec2> = places.iter().map(|(_, r)| r.center()).collect();
    if !(c.iter().skip(1).all(|p| p.y > c[0].y)
        && c[1].x < c[0].x
        && c[1].y > c[2].y
        && c[2].x < c[0].x
        && c[3].x > c[0].x
        && c[4].x > c[0].x
        && c[4].y > c[3].y)
    {
        problems.push(format!("the containers are not in the star's order: {c:?}"));
    }
    for (slot, size) in openings {
        if (size.x - size.y).abs() > 1.0 {
            problems.push(format!("frame {slot} is not square: {size}"));
        }
    }
    problems
}

/// Each roster picture's slot frame on screen, with its row's.
fn roster_frames(app: &mut App) -> Vec<(Rect, Rect)> {
    let world = app.world_mut();
    let frames: Vec<Entity> = world
        .query_filtered::<Entity, With<SlotFrame>>()
        .iter(world)
        .collect();
    assert!(!frames.is_empty(), "the roster's pictures");
    let on_screen = |e: Entity| {
        let node = world.get::<ComputedNode>(e).expect("laid out");
        let at = world.get::<UiGlobalTransform>(e).expect("placed");
        Rect::from_center_size(at.translation, node.size())
    };
    frames
        .into_iter()
        .map(|frame| {
            let row = world.get::<ChildOf>(frame).expect("in a row").parent();
            (on_screen(frame), on_screen(row))
        })
        .collect()
}

/// `entity`'s rectangle on screen.
fn rect_of(app: &mut App, entity: Entity) -> Rect {
    let world = app.world();
    let node = world.get::<ComputedNode>(entity).expect("laid out");
    let at = world.get::<UiGlobalTransform>(entity).expect("placed");
    Rect::from_center_size(at.translation, node.size())
}

/// The one `T`'s rectangle on screen.
fn rect<T: Component>(app: &mut App) -> Rect {
    let world = app.world_mut();
    let found: Vec<Rect> = world
        .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<T>>()
        .iter(world)
        .map(|(node, at)| Rect::from_center_size(at.translation, node.size()))
        .collect();
    assert_eq!(found.len(), 1, "one {}", std::any::type_name::<T>());
    found[0]
}

/// The hub window's title on screen: the one on the edit icon's banner.
fn hub_title(app: &mut App) -> Rect {
    let world = app.world_mut();
    let edit = world
        .query_filtered::<Entity, With<EditButton>>()
        .single(world)
        .expect("one edit icon");
    let tail = world.get::<ChildOf>(edit).expect("in the tail").parent();
    let banner = world.get::<ChildOf>(tail).expect("on the banner").parent();
    let title = world
        .get::<Children>(banner)
        .expect("the banner's children")
        .iter()
        .find(|c| world.get::<WindowTitle>(*c).is_some())
        .expect("the title");
    let node = world.get::<ComputedNode>(title).expect("laid out");
    let at = world.get::<UiGlobalTransform>(title).expect("placed");
    Rect::from_center_size(at.translation, node.size())
}

/// The tab row's last tab on screen.
fn last_tab(app: &mut App) -> Rect {
    let world = app.world_mut();
    world
        .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<BottomTab>>()
        .iter(world)
        .map(|(node, at)| Rect::from_center_size(at.translation, node.size()))
        .max_by(|a, b| a.max.x.total_cmp(&b.max.x))
        .expect("a tab")
}
