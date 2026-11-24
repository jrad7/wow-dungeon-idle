//! The toolkit gallery with no GPU: a window that nothing draws in still lays out, takes a cursor and
//! takes keys, so this measures and clicks what `examples/toolkit_gallery.rs` shows.
//!
//! Tags: PRES-060, PRES-061, PRES-062, PRES-125.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::TextLayoutInfo;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use bevy::window::{ExitCondition, PrimaryWindow, WindowResolution};
use idle_app::render::ActiveRenderer;
use idle_app::ui::gallery::GalleryPlugin;
use idle_app::ui::{
    ActiveTheme, ArtImages, BankSocket, Bar, BarFill, BarKind, ClientFont, Disabled, Dressed,
    EditButton, EditLabel, ItemSlot, ItemSlotEmpty, ItemSlotHover, ItemSlotPick, ItemSlotPicture,
    KeepScroll, Modal, ModalAnswer, ModalSpec, ModalStack, NativeClear, Outset, OwnFace,
    PanelClose, Part, Portrait, PortraitSource, PressFlash, ScrollArea, ScrollKey, ScrollMemory,
    ShowToast, Skin, TabButton, Tabs, Theme, TipCompare, TipIcon, Toast, Tooltip, TooltipColumn,
    TooltipPanel, UiButton, UiEvent, UiFonts, UpgradeArrow, UpgradeArrowImage, WindowTitle, bar,
    modal, panel, portrait, scroll_body, text_field, theme,
};
use idle_render_stub::{StubRenderer, headless_plugins};

use super::skin::{set_theme, skin, themed, until_settled};

const FONT: &[u8] = include_bytes!("../../../../assets/fonts/Alegreya-Variable.ttf");

/// Time for fonts, layout and the stub's images to settle.
const SETTLE_FRAMES: u32 = 8;
/// Half a pixel of rounding either way.
const EPSILON: f32 = 1.0;

fn gallery(width: u32, height: u32, scale: f32, open_modal: bool) -> App {
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins((
        headless_plugins().set(WindowPlugin {
            primary_window: Some(Window {
                resolution: WindowResolution::new(width, height).with_scale_factor_override(1.0),
                ..default()
            }),
            exit_condition: ExitCondition::DontExit,
            ..default()
        }),
        plugin,
    ));
    app.insert_resource(ActiveRenderer(Box::new(renderer)))
        .insert_resource(UiScale(scale))
        .init_resource::<Said>()
        .add_systems(PostUpdate, listen)
        .add_plugins(GalleryPlugin { modal: open_modal });
    app.finish();
    app.cleanup();
    settle(&mut app);
    app
}

fn settle(app: &mut App) {
    for _ in 0..SETTLE_FRAMES {
        app.update();
    }
}

/// `(min, max)` of a node, in physical pixels.
fn bounds(node: &ComputedNode, at: &UiGlobalTransform) -> (Vec2, Vec2) {
    let half = node.size() / 2.0;
    (at.translation - half, at.translation + half)
}

/// Each way a node breaks the layout. The contents of a scroll area may pass its edge, which is the
/// point of one, and so may a node's past a parent that clips it that way (a party plate's text,
/// issue #21); everything else stays in its parent and on the screen.
pub(crate) fn overflows(app: &mut App, width: u32, height: u32) -> Vec<String> {
    let screen = Vec2::new(width as f32, height as f32);
    let world = app.world_mut();
    let mut nodes = world.query::<(
        Entity,
        &ComputedNode,
        &UiGlobalTransform,
        Option<&ChildOf>,
        Option<&TextLayoutInfo>,
        Option<&Text>,
    )>();
    let scrolls: Vec<Entity> = world
        .query_filtered::<Entity, With<ScrollArea>>()
        .iter(world)
        .collect();
    // Layers drawn past their parent on purpose (issue #20's big button glow).
    let outsets: Vec<Entity> = world
        .query_filtered::<Entity, With<Outset>>()
        .iter(world)
        .collect();
    let mut problems = Vec::new();
    let mut seen = 0;
    for (entity, node, at, parent, layout, text) in nodes.iter(world) {
        let (min, max) = bounds(node, at);
        let name = text.map_or_else(|| format!("{entity}"), |t| format!("{:?}", t.0));
        // The chain up from here, for whether this is inside a scroll area.
        let mut scrolled = false;
        let mut up = parent.map(|p| p.parent());
        let mut parent_bounds = None;
        while let Some(ancestor) = up {
            if parent_bounds.is_none() {
                parent_bounds = world
                    .get::<ComputedNode>(ancestor)
                    .zip(world.get::<UiGlobalTransform>(ancestor))
                    .map(|(n, a)| bounds(n, a));
            }
            scrolled |= scrolls.contains(&ancestor);
            up = world.get::<ChildOf>(ancestor).map(|p| p.parent());
        }
        // A node out of the layout is never drawn: a cancel box's label (issue #20).
        let out_of_layout = world
            .get::<Node>(entity)
            .is_some_and(|found| found.display == Display::None);
        if scrolled || out_of_layout || outsets.contains(&entity) {
            continue;
        }
        seen += 1;
        if min.x < -EPSILON
            || min.y < -EPSILON
            || max.x > screen.x + EPSILON
            || max.y > screen.y + EPSILON
        {
            problems.push(format!("{name} is off the screen: {min} to {max}"));
        }
        // The parent cuts what passes its edge off, on either axis.
        let clips =
            parent
                .and_then(|p| world.get::<Node>(p.parent()))
                .map_or((false, false), |n| {
                    (
                        n.overflow.x != OverflowAxis::Visible,
                        n.overflow.y != OverflowAxis::Visible,
                    )
                });
        if let Some((parent_min, parent_max)) = parent_bounds
            && ((!clips.0 && (min.x < parent_min.x - EPSILON || max.x > parent_max.x + EPSILON))
                || (!clips.1 && (min.y < parent_min.y - EPSILON || max.y > parent_max.y + EPSILON)))
        {
            problems.push(format!(
                "{name} leaves its parent: {min} to {max} in {parent_min} to {parent_max}"
            ));
        }
        // A text's size is logical, and the node's physical.
        if let Some(layout) = layout {
            let drawn = layout.size / node.inverse_scale_factor;
            if drawn.x > node.size().x + EPSILON || drawn.y > node.size().y + EPSILON {
                problems.push(format!(
                    "{name}'s text is {drawn} in a node of {}",
                    node.size()
                ));
            }
        }
    }
    assert!(
        seen > 50,
        "only {seen} nodes laid out: the test saw nothing"
    );
    problems
}

// [PRES-061] Both sizes at both ends of the slider, with and without a modal up, and nothing runs off.
#[test]
fn nothing_overflows_at_either_size_or_scale() {
    let mut failures = Vec::new();
    for (width, height) in [(1280, 720), (2560, 1440)] {
        for scale in [theme::UI_SCALE_MIN, theme::UI_SCALE_MAX] {
            for open_modal in [false, true] {
                let mut app = gallery(width, height, scale, open_modal);
                for problem in overflows(&mut app, width, height) {
                    failures.push(format!(
                        "{width}x{height} at {scale}, modal {open_modal}: {problem}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

// The check above can fail: text wider than its screen is caught.
#[test]
fn the_overflow_check_catches_an_overflow() {
    let mut app = gallery(1280, 720, 1.0, false);
    app.world_mut().spawn((Node {
        position_type: PositionType::Absolute,
        left: percent(90),
        width: percent(50),
        height: percent(10),
        ..default()
    },));
    settle(&mut app);
    let problems = overflows(&mut app, 1280, 720);
    assert!(
        problems.iter().any(|p| p.contains("off the screen")),
        "{problems:?}"
    );
}

/// Where to put the cursor to hit a node.
fn centre_of(app: &mut App, entity: Entity) -> Vec2 {
    app.world()
        .get::<UiGlobalTransform>(entity)
        .expect("a node")
        .translation
}

fn window(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("a window")
}

fn point_at(app: &mut App, at: Vec2) {
    let entity = window(app);
    let mut found = app.world_mut().get_mut::<Window>(entity).expect("a window");
    found.set_physical_cursor_position(Some(at.as_dvec2()));
}

fn mouse(app: &mut App, state: ButtonState) {
    let window = window(app);
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state,
        window,
    });
    app.update();
}

/// Moves there, presses, lets go, and lets the frame after it see the result.
fn click(app: &mut App, entity: Entity) {
    let at = centre_of(app, entity);
    point_at(app, at);
    app.update();
    mouse(app, ButtonState::Pressed);
    mouse(app, ButtonState::Released);
    app.update();
}

fn key(app: &mut App, code: KeyCode) {
    let window = window(app);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }
    app.update();
}

/// Everything the widgets have said. Bevy keeps a message for only a frame or two, so a test cannot
/// read them back afterwards.
#[derive(Resource, Default)]
struct Said(Vec<UiEvent>);

fn listen(mut heard: MessageReader<UiEvent>, mut said: ResMut<Said>) {
    said.0.extend(heard.read().copied());
}

fn events(app: &App) -> Vec<UiEvent> {
    app.world().resource::<Said>().0.clone()
}

fn entity_where<F: bevy::ecs::query::QueryFilter>(app: &mut App, pick: usize) -> Entity {
    let world = app.world_mut();
    let mut all: Vec<Entity> = world.query_filtered::<Entity, F>().iter(world).collect();
    all.sort();
    all[pick]
}

fn plain_buttons(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    let mut found: Vec<Entity> = world
        .query_filtered::<Entity, (
            With<UiButton>,
            Without<TabButton>,
            Without<PanelClose>,
            Without<Disabled>,
            Without<ModalAnswer>,
            Without<Toast>,
            // The window's pieces draw their own faces; the big one sits under the toasts.
            Without<OwnFace>,
        )>()
        .iter(world)
        .collect();
    found.sort();
    found
}

// Spec 10 §3.8: a real click on each kind of widget comes out as a Bevy event, and there is no sim in
// this app for one to have gone to.
#[test]
fn widgets_say_what_happened_and_nothing_else() {
    let mut app = gallery(1280, 720, 1.0, false);
    assert!(
        app.world().get_resource::<idle_app::Session>().is_none(),
        "the toolkit must run with no sim"
    );

    let start = plain_buttons(&mut app)[0];
    click(&mut app, start);
    assert!(events(&app).contains(&UiEvent::Pressed(start)));

    let close = entity_where::<With<PanelClose>>(&mut app, 0);
    click(&mut app, close);
    assert!(
        events(&app)
            .iter()
            .any(|event| matches!(event, UiEvent::Closed(_)))
    );

    let world = app.world_mut();
    let tab = world
        .query::<(Entity, &TabButton)>()
        .iter(world)
        .find(|(_, tab)| tab.0 == 2)
        .map(|(entity, _)| entity)
        .expect("a third tab");
    click(&mut app, tab);
    assert!(
        events(&app)
            .iter()
            .any(|event| matches!(event, UiEvent::TabChosen { index: 2, .. }))
    );
    let world = app.world_mut();
    let selected = world
        .query::<&Tabs>()
        .single(world)
        .expect("a row")
        .selected;
    assert_eq!(selected, 2);
}

// Spec 10 §3.8: a disabled button says nothing, by mouse or by key.
#[test]
fn a_disabled_button_is_silent() {
    let mut app = gallery(1280, 720, 1.0, false);
    let disabled = entity_where::<With<Disabled>>(&mut app, 0);
    click(&mut app, disabled);
    assert!(events(&app).is_empty(), "{:?}", events(&app));
    app.world_mut().resource_mut::<InputFocus>().0 = Some(disabled);
    key(&mut app, KeyCode::Enter);
    assert!(events(&app).is_empty(), "{:?}", events(&app));
}

// [PRES-062] The arrows move the focus, it skips what is disabled, and `Enter` presses.
#[test]
fn the_keyboard_reaches_a_button() {
    let mut app = gallery(1280, 720, 1.0, false);
    let disabled = entity_where::<With<Disabled>>(&mut app, 0);
    let mut seen = Vec::new();
    for _ in 0..40 {
        key(&mut app, KeyCode::ArrowDown);
        seen.push(app.world().resource::<InputFocus>().0.expect("a focus"));
    }
    assert!(!seen.contains(&disabled));
    let start = plain_buttons(&mut app)[0];
    assert!(seen.contains(&start));

    let at = seen.iter().position(|e| *e == start).expect("seen");
    // Forty presses from nothing: go round to it again rather than count.
    let mut guard = 0;
    while app.world().resource::<InputFocus>().0 != Some(seen[at]) && guard < 80 {
        key(&mut app, KeyCode::ArrowDown);
        guard += 1;
    }
    key(&mut app, KeyCode::Enter);
    assert!(events(&app).contains(&UiEvent::Pressed(start)));
}

// [PRES-062] `1–7` and `Tab` pick the hub's tab, from anywhere.
#[test]
fn the_hotkeys_pick_a_tab() {
    let mut app = gallery(1280, 720, 1.0, false);
    key(&mut app, KeyCode::Digit4);
    assert!(
        events(&app)
            .iter()
            .any(|event| matches!(event, UiEvent::TabChosen { index: 3, .. }))
    );
    key(&mut app, KeyCode::Tab);
    assert!(
        events(&app)
            .iter()
            .any(|event| matches!(event, UiEvent::TabChosen { index: 4, .. }))
    );
}

fn stack_top(app: &App) -> Option<Entity> {
    app.world().resource::<ModalStack>().top()
}

// Spec 10 §3.8: a modal traps focus, `Tab` moves inside it and not the hub's tabs, and what is under it
// cannot be clicked.
#[test]
fn a_modal_traps_focus_and_takes_the_clicks() {
    let mut app = gallery(1280, 720, 1.0, true);
    let dialog = stack_top(&app).expect("a modal");

    let world = app.world_mut();
    let answers: Vec<Entity> = world
        .query_filtered::<Entity, With<ModalAnswer>>()
        .iter(world)
        .collect();
    assert_eq!(answers.len(), 2);

    let focused = app.world().resource::<InputFocus>().0.expect("a focus");
    assert!(answers.contains(&focused), "opening takes the focus");
    for pressing in [
        KeyCode::Tab,
        KeyCode::ArrowDown,
        KeyCode::Tab,
        KeyCode::ArrowUp,
    ] {
        key(&mut app, pressing);
        let focused = app.world().resource::<InputFocus>().0.expect("a focus");
        assert!(answers.contains(&focused), "{pressing:?} left the modal");
    }
    let start = plain_buttons(&mut app)[0];
    click(&mut app, start);
    assert!(
        !events(&app).contains(&UiEvent::Pressed(start)),
        "a click went through the backdrop"
    );
    assert_eq!(stack_top(&app), Some(dialog));
    assert!(events(&app).is_empty(), "{:?}", events(&app));
}

// [PRES-062] `Esc` closes the topmost modal only, answers it `false`, and gives the focus back.
#[test]
fn escape_closes_the_topmost_modal() {
    let mut app = gallery(1280, 720, 1.0, true);
    let lower = stack_top(&app).expect("a modal");

    let fonts = app.world().resource::<UiFonts>().clone();
    let upper = app
        .world_mut()
        .spawn(modal(
            &fonts,
            ModalSpec {
                title: "Really?".to_owned(),
                confirm: "Yes".to_owned(),
                ..ModalSpec::default()
            },
        ))
        .id();
    settle(&mut app);
    assert_eq!(stack_top(&app), Some(upper));
    let lower_focus = app.world().resource::<InputFocus>().0;

    key(&mut app, KeyCode::Escape);
    assert!(events(&app).contains(&UiEvent::Answered {
        modal: upper,
        confirmed: false
    }));
    assert!(app.world().get::<Modal>(upper).is_none(), "it has closed");
    assert_eq!(stack_top(&app), Some(lower));
    assert_ne!(app.world().resource::<InputFocus>().0, lower_focus);

    key(&mut app, KeyCode::Escape);
    assert_eq!(stack_top(&app), None);
}

// Spec 10 §3.8: the answer a button gives is the one that comes out.
#[test]
fn a_modal_says_which_answer() {
    let mut app = gallery(1280, 720, 1.0, true);
    let dialog = stack_top(&app).expect("a modal");
    let world = app.world_mut();
    let confirm = world
        .query::<(Entity, &ModalAnswer)>()
        .iter(world)
        .find(|(_, answer)| answer.0)
        .map(|(entity, _)| entity)
        .expect("a confirm button");
    click(&mut app, confirm);
    assert!(events(&app).contains(&UiEvent::Answered {
        modal: dialog,
        confirmed: true
    }));
    assert_eq!(stack_top(&app), None);
}

fn toasts(app: &mut App) -> Vec<Toast> {
    let world = app.world_mut();
    world.query::<&Toast>().iter(world).copied().collect()
}

// [PRES-071] Stands until clicked; `TOAST_MAX` holds in a burst; a passing one goes by itself.
#[test]
fn toasts_come_stack_and_go() {
    let mut app = gallery(1280, 720, 1.0, false);
    // The gallery's two: a passing one and a persistent warning.
    assert_eq!(toasts(&mut app).len(), 2);

    for index in 0..20 {
        app.world_mut()
            .write_message(ShowToast::info(format!("Burst {index}")));
    }
    app.update();
    app.update();
    let standing = toasts(&mut app);
    assert_eq!(standing.len(), theme::TOAST_MAX);

    // Let the time run out on all that would.
    let world = app.world_mut();
    for mut toast in world.query::<&mut Toast>().iter_mut(world) {
        if toast.left.is_some() {
            toast.left = Some(0.0);
        }
    }
    settle(&mut app);
    let standing = toasts(&mut app);
    assert!(standing.iter().all(|toast| toast.left.is_none()));
}

// [PRES-071] A persistent toast leaves when clicked, and says nothing to a screen.
#[test]
fn a_click_dismisses_a_toast() {
    let mut app = gallery(1280, 720, 1.0, false);
    let world = app.world_mut();
    let warning = world
        .query::<(Entity, &Toast)>()
        .iter(world)
        .find(|(_, toast)| toast.left.is_none())
        .map(|(entity, _)| entity)
        .expect("the gallery's warning");
    click(&mut app, warning);
    assert!(app.world().get::<Toast>(warning).is_none());
    assert!(events(&app).is_empty(), "{:?}", events(&app));
}

// Spec 10 §3.8: the wheel scrolls the list under the cursor, and no other.
#[test]
fn the_wheel_scrolls_what_it_is_over() {
    let mut app = gallery(1280, 720, 1.0, false);
    let world = app.world_mut();
    let mut areas: Vec<Entity> = world
        .query_filtered::<Entity, With<ScrollArea>>()
        .iter(world)
        .collect();
    areas.sort();
    let (over, other) = (areas[0], areas[1]);
    let at = centre_of(&mut app, over);
    point_at(&mut app, at);
    app.update();
    let window = window(&mut app);
    app.world_mut().write_message(MouseWheel {
        unit: MouseScrollUnit::Line,
        x: 0.0,
        y: -3.0,
        window,
    });
    settle(&mut app);
    let scrolled = |app: &App, entity| app.world().get::<ScrollPosition>(entity).expect("one").y;
    assert_eq!(scrolled(&app, over), 3.0 * theme::SCROLL_LINE);
    assert_eq!(scrolled(&app, other), 0.0);
}

/// A 200 px tall window on a kept scroll body of thirty 40 px rows: 1000 px or so to scroll.
fn spawn_kept_list(app: &mut App, key: ScrollKey) -> (Entity, Entity) {
    let world = app.world_mut();
    let body = world
        .spawn((scroll_body(), KeepScroll(key)))
        .with_children(|rows| {
            for _ in 0..30 {
                rows.spawn(Node {
                    height: px(40),
                    flex_shrink: 0.0,
                    ..default()
                });
            }
        })
        .id();
    let root = world
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: px(300),
            height: px(200),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .add_child(body)
        .id();
    (root, body)
}

/// Where layout put the body's content: the clamped offset, in physical pixels (scale 1 here).
fn laid_out_scroll(app: &App, body: Entity) -> f32 {
    app.world()
        .get::<ComputedNode>(body)
        .expect("laid out")
        .scroll_position
        .y
}

// [PRES-100] Issue #67: a screen that rebuilds its tree keeps a kept list where it was, after a
// real layout pass, and a list with another key, or after `forget`, starts at the top.
#[test]
fn a_kept_scroll_survives_a_respawn() {
    let mut app = gallery(1280, 720, 1.0, false);
    let heroes = ScrollKey::one("test.heroes");
    let (root, body) = spawn_kept_list(&mut app, heroes);
    settle(&mut app);
    app.world_mut()
        .get_mut::<ScrollPosition>(body)
        .expect("a scroll body")
        .y = 300.0;
    settle(&mut app);
    assert_eq!(laid_out_scroll(&app, body), 300.0, "inside the overflow");

    app.world_mut().entity_mut(root).despawn();
    assert_eq!(
        app.world().resource::<ScrollMemory>().get(heroes),
        Some(Vec2::new(0.0, 300.0))
    );
    let (root, body) = spawn_kept_list(&mut app, heroes);
    // The rows are new this frame and not measured yet: the position must still come through.
    app.update();
    settle(&mut app);
    assert_eq!(
        app.world().get::<ScrollPosition>(body).expect("one").y,
        300.0
    );
    assert_eq!(
        laid_out_scroll(&app, body),
        300.0,
        "layout did not clamp it"
    );

    app.world_mut().entity_mut(root).despawn();
    let (other_root, other) = spawn_kept_list(
        &mut app,
        ScrollKey {
            list: "test.heroes",
            of: 7,
        },
    );
    settle(&mut app);
    assert_eq!(
        laid_out_scroll(&app, other),
        0.0,
        "another key starts at the top"
    );

    app.world_mut().entity_mut(other_root).despawn();
    app.world_mut().resource_mut::<ScrollMemory>().forget();
    let (_, body) = spawn_kept_list(&mut app, heroes);
    settle(&mut app);
    assert_eq!(laid_out_scroll(&app, body), 0.0, "forgotten");
}

fn bar_and_fill(app: &mut App) -> (Entity, Entity) {
    let world = app.world_mut();
    let (bar, children) = world
        .query::<(Entity, &Bar, &Children)>()
        .iter(world)
        .map(|(entity, _, children)| (entity, children.to_vec()))
        .next()
        .expect("a bar");
    let fill = children
        .into_iter()
        .find(|child| world.get::<BarFill>(*child).is_some())
        .expect("its fill");
    (bar, fill)
}

// Spec 10 §3.8: a bar slides to where it is told, the fill follows, and a snap goes straight there.
#[test]
fn bars_follow() {
    let mut app = gallery(1280, 720, 1.0, false);
    // A clock the test owns.
    let step = theme::BAR_TWEEN_SECS / 10.0;
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f32(step),
    ));
    let (bar, fill) = bar_and_fill(&mut app);
    let width = |app: &App| app.world().get::<Node>(fill).expect("a fill").width;

    app.world_mut()
        .get_mut::<Bar>(bar)
        .expect("a bar")
        .snap(0.25);
    assert_eq!(app.world().get::<Bar>(bar).expect("a bar").shown(), 0.25);
    app.update();
    assert_eq!(width(&app), percent(25));

    app.world_mut()
        .get_mut::<Bar>(bar)
        .expect("a bar")
        .set(0.75);
    app.update();
    app.update();
    let shown = app.world().get::<Bar>(bar).expect("a bar").shown();
    assert!(shown > 0.25 && shown < 0.75, "{shown} is not on its way");
    for _ in 0..20 {
        app.update();
    }
    assert_eq!(app.world().get::<Bar>(bar).expect("a bar").shown(), 0.75);
    assert_eq!(width(&app), percent(75));
}

// Spec 10 §3.8: the client's font takes over when it lands, on text already on screen and on the next.
#[test]
fn the_clients_font_takes_over_when_it_lands() {
    let mut app = gallery(1280, 720, 1.0, false);
    let client = app
        .world_mut()
        .resource_mut::<Assets<Font>>()
        .add(Font::try_from_bytes(FONT.to_vec()).expect("a font"));
    app.insert_resource(ClientFont(client.clone()));
    settle(&mut app);

    assert_eq!(app.world().resource::<UiFonts>().body, client);
    assert!(app.world().get_resource::<ClientFont>().is_none());
    let world = app.world_mut();
    let others = world
        .query::<(&TextFont, &Text)>()
        .iter(world)
        .filter(|(font, _)| font.font != client)
        .count();
    assert_eq!(others, 0);
}

// A client's font that never loads leaves the bundled one in place, and the app running.
#[test]
fn a_font_that_fails_changes_nothing() {
    let mut app = gallery(1280, 720, 1.0, false);
    let before = app.world().resource::<UiFonts>().body.clone();
    let missing = app
        .world()
        .resource::<AssetServer>()
        .load::<Font>("no/such/font.ttf");
    app.insert_resource(ClientFont(missing));
    for _ in 0..200 {
        app.update();
        if app.world().get_resource::<ClientFont>().is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.world().get_resource::<ClientFont>().is_none());
    assert_eq!(app.world().resource::<UiFonts>().body, before);
}

// Every portrait on the page reaches its image through the seam, with no client: the stub's tiles.
#[test]
fn the_stubs_images_reach_the_portraits() {
    let mut app = gallery(1280, 720, 1.0, false);
    let untouched = {
        let world = app.world_mut();
        world
            .query::<(&Portrait, &ImageNode)>()
            .iter(world)
            .filter(|(_, node)| node.color != theme::IMAGE_UNTINTED)
            .count()
    };
    assert_eq!(untouched, 0, "portraits left as empty slots");
}

// Spec 10 §7 Q5: the page is in the bundled font, not Bevy's default.
#[test]
fn text_is_in_the_bundled_font() {
    let mut app = gallery(1280, 720, 1.0, false);
    let body = app.world().resource::<UiFonts>().body.clone();
    assert_ne!(body, Handle::default());
    let world = app.world_mut();
    let elsewhere = world
        .query::<(&TextFont, &Text)>()
        .iter(world)
        .filter(|(font, _)| font.font != body)
        .count();
    assert_eq!(elsewhere, 0);
}

/// The tooltip panel on screen: its anchor, its words, and its bounds.
fn tooltip_panel(app: &mut App) -> Option<(Entity, Vec<String>, (Vec2, Vec2))> {
    let world = app.world_mut();
    let mut panels = world.query::<(Entity, &TooltipPanel, &ComputedNode, &UiGlobalTransform)>();
    let (entity, panel, node, at) = panels.iter(world).find(|(_, panel, ..)| !panel.compare)?;
    let (anchor, edges) = (panel.anchor, bounds(node, at));
    let mut words = Vec::new();
    for below in under(world, entity) {
        if let Some(text) = world.get::<Text>(below) {
            words.push(text.0.clone());
        }
    }
    Some((anchor, words, edges))
}

/// The anchor's own panel, of the one tooltip on screen.
fn main_panel(world: &mut World) -> Entity {
    let mains: Vec<Entity> = world
        .query::<(Entity, &TooltipPanel)>()
        .iter(world)
        .filter(|(_, panel)| !panel.compare)
        .map(|(entity, _)| entity)
        .collect();
    assert_eq!(mains.len(), 1, "one main panel");
    mains[0]
}

/// Every node below `entity`, depth first, so a panel's lines read in order however they nest.
fn under(world: &World, entity: Entity) -> Vec<Entity> {
    let mut found = Vec::new();
    if let Some(children) = world.get::<Children>(entity) {
        for child in children.iter() {
            found.push(child);
            found.extend(under(world, child));
        }
    }
    found
}

// [PRES-060] [PRES-061] issue #9: an anchor with a `TipIcon` shows the icon in the panel's top-left
// corner, the lines in a column to its right; without one the panel has no picture. Inside the window
// at both sizes.
#[test]
fn a_tooltip_with_an_icon_shows_it_top_left() {
    for (width, height, scale) in [(1280, 720, 1.0), (2560, 1440, 1.5)] {
        let mut app = gallery(width, height, scale, false);
        let world = app.world_mut();
        let anchor = world
            .query_filtered::<Entity, With<Tooltip>>()
            .single(world)
            .expect("the gallery's tooltip");
        let icon = world
            .get::<TipIcon>(anchor)
            .expect("the gallery's icon")
            .0
            .clone();
        let at = centre_of(&mut app, anchor);
        point_at(&mut app, at);
        settle(&mut app);
        let (whose, words, (low, high)) = tooltip_panel(&mut app).expect("a tooltip");
        assert_eq!(whose, anchor);
        let screen = Vec2::new(width as f32, height as f32);
        assert!(low.x >= -EPSILON && low.y >= -EPSILON, "{low}");
        assert!(
            high.x <= screen.x + EPSILON && high.y <= screen.y + EPSILON,
            "{high}"
        );

        let world = app.world_mut();
        let panel = main_panel(world);
        let below = under(world, panel);
        let pictures: Vec<Entity> = below
            .iter()
            .copied()
            .filter(|e| world.get::<Portrait>(*e).is_some())
            .collect();
        assert_eq!(pictures.len(), 1, "one picture");
        let picture = pictures[0];
        assert_eq!(
            world.get::<Portrait>(picture).expect("a portrait").source,
            PortraitSource::Icon(icon)
        );
        let place = |e: Entity| {
            bounds(
                world.get::<ComputedNode>(e).expect("a node"),
                world.get::<UiGlobalTransform>(e).expect("a node"),
            )
        };
        let (icon_low, icon_high) = place(picture);
        let inset = (theme::SPACE_M + theme::BORDER_WIDTH) * scale + EPSILON;
        assert!(icon_low.x - low.x <= inset, "left: {icon_low} in {low}");
        assert!(icon_low.y - low.y <= inset, "top: {icon_low} in {low}");
        let title = below
            .iter()
            .copied()
            .find(|e| world.get::<Text>(*e).is_some_and(|t| t.0 == words[0]))
            .expect("the title");
        let (title_low, _) = place(title);
        assert!(
            title_low.x >= icon_high.x - EPSILON,
            "the title right of the icon"
        );

        // Without an icon, no picture.
        app.world_mut().entity_mut(anchor).remove::<TipIcon>();
        point_at(&mut app, Vec2::new(screen.x - 2.0, screen.y - 2.0));
        settle(&mut app);
        point_at(&mut app, at);
        settle(&mut app);
        assert!(tooltip_panel(&mut app).is_some(), "shown again");
        let world = app.world_mut();
        let panel = main_panel(world);
        assert!(
            under(world, panel)
                .iter()
                .all(|e| world.get::<Portrait>(*e).is_none()),
            "no picture without a TipIcon"
        );
    }
}

// [PRES-063] Spec 10 §3.8: a tooltip shows beside what the cursor is over, inside the window and clear
// of its anchor, and goes when the cursor leaves.
#[test]
fn a_tooltip_follows_the_hover() {
    for (width, height, scale) in [(1280, 720, 1.0), (2560, 1440, 1.5)] {
        let mut app = gallery(width, height, scale, false);
        let world = app.world_mut();
        let anchor = world
            .query_filtered::<Entity, With<Tooltip>>()
            .single(world)
            .expect("the gallery's tooltip");
        assert!(tooltip_panel(&mut app).is_none());
        let at = centre_of(&mut app, anchor);
        point_at(&mut app, at);
        settle(&mut app);
        let (whose, words, (low, high)) = tooltip_panel(&mut app).expect("a tooltip");
        assert_eq!(whose, anchor);
        assert_eq!(words[0], "Gallery Blade");
        assert_eq!(words.len(), 6, "{words:?}");
        let screen = Vec2::new(width as f32, height as f32);
        assert!(low.x >= -EPSILON && low.y >= -EPSILON, "{low}");
        assert!(
            high.x <= screen.x + EPSILON && high.y <= screen.y + EPSILON,
            "{high}"
        );
        let world = app.world();
        let (node, place) = (
            world.get::<ComputedNode>(anchor).expect("a node"),
            world.get::<UiGlobalTransform>(anchor).expect("a node"),
        );
        let (anchor_low, anchor_high) = bounds(node, place);
        assert!(
            low.x >= anchor_high.x - EPSILON || high.x <= anchor_low.x + EPSILON,
            "beside, not over: {low}..{high} against {anchor_low}..{anchor_high}"
        );
        point_at(&mut app, Vec2::new(screen.x - 2.0, screen.y - 2.0));
        settle(&mut app);
        assert!(tooltip_panel(&mut app).is_none(), "gone with the hover");
    }
}

// [PRES-062] issue #20: a click focuses its button but does not keep its tooltip up: once the
// pointer leaves, the panel goes. Moving the focus back to it with the arrow keys shows it again.
#[test]
fn a_clicked_buttons_tooltip_goes_with_the_pointer() {
    let mut app = gallery(1280, 720, 1.0, false);
    let world = app.world_mut();
    let anchor = world
        .query_filtered::<Entity, With<Tooltip>>()
        .single(world)
        .expect("the gallery's tooltip");
    settle(&mut app);
    click(&mut app, anchor);
    assert_eq!(app.world().resource::<InputFocus>().0, Some(anchor));
    assert!(tooltip_panel(&mut app).is_some(), "shown while hovered");
    point_at(&mut app, Vec2::new(1278.0, 718.0));
    settle(&mut app);
    assert_eq!(
        app.world().resource::<InputFocus>().0,
        Some(anchor),
        "still focused"
    );
    assert!(tooltip_panel(&mut app).is_none(), "gone with the pointer");
    key(&mut app, KeyCode::ArrowRight);
    assert_ne!(app.world().resource::<InputFocus>().0, Some(anchor));
    key(&mut app, KeyCode::ArrowLeft);
    assert_eq!(app.world().resource::<InputFocus>().0, Some(anchor));
    settle(&mut app);
    let (whose, ..) = tooltip_panel(&mut app).expect("the keyboard's tooltip");
    assert_eq!(whose, anchor);
}

// [PRES-060] [PRES-115] issue #11: a tooltip with comparisons shows them beside it, in their own
// panels with their own icons, inside the window, and they go with it. Without a `TipCompare` the
// tooltip is one panel.
#[test]
fn a_tooltip_with_comparisons_shows_them_beside_it() {
    for (width, height, scale) in [(1280, 720, 1.0), (2560, 1440, 1.5)] {
        let mut app = gallery(width, height, scale, false);
        let world = app.world_mut();
        let anchor = world
            .query_filtered::<Entity, With<Tooltip>>()
            .single(world)
            .expect("the gallery's tooltip");
        let compare = world
            .get::<TipCompare>(anchor)
            .expect("the gallery's comparisons")
            .clone();
        assert_eq!(compare.0.len(), 2);
        let at = centre_of(&mut app, anchor);
        point_at(&mut app, at);
        settle(&mut app);

        let screen = Vec2::new(width as f32, height as f32);
        let world = app.world_mut();
        let mut found: Vec<(Entity, bool, (Vec2, Vec2))> = world
            .query::<(Entity, &TooltipPanel, &ComputedNode, &UiGlobalTransform)>()
            .iter(world)
            .map(|(entity, panel, node, at)| {
                assert_eq!(panel.anchor, anchor);
                (entity, panel.compare, bounds(node, at))
            })
            .collect();
        assert_eq!(found.len(), 3, "the tooltip and two comparisons");
        found.sort_by(|a, b| a.1.cmp(&b.1).then((a.2).0.y.total_cmp(&(b.2).0.y)));
        let (_, _, main) = found[0];
        for (_, _, (low, high)) in &found {
            assert!(low.x >= -EPSILON && low.y >= -EPSILON, "{low}");
            assert!(
                high.x <= screen.x + EPSILON && high.y <= screen.y + EPSILON,
                "{high}"
            );
        }
        for (i, (panel, is_compare, (low, high))) in found[1..].iter().enumerate() {
            assert!(is_compare);
            assert!(
                low.x >= main.1.x - EPSILON || high.x <= main.0.x + EPSILON,
                "beside the main panel, not over it"
            );
            let words: Vec<String> = under(world, *panel)
                .iter()
                .filter_map(|e| world.get::<Text>(*e).map(|t| t.0.clone()))
                .collect();
            let want: Vec<String> = compare.0[i].lines.iter().map(|l| l.text.clone()).collect();
            assert_eq!(words, want, "panel {i} in order");
            let pictures: Vec<PortraitSource> = under(world, *panel)
                .iter()
                .filter_map(|e| world.get::<Portrait>(*e).map(|p| p.source.clone()))
                .collect();
            assert_eq!(
                pictures,
                vec![PortraitSource::Icon(
                    compare.0[i].icon.clone().expect("an icon")
                )]
            );
        }

        point_at(&mut app, Vec2::new(screen.x - 2.0, screen.y - 2.0));
        settle(&mut app);
        let world = app.world_mut();
        assert_eq!(
            world.query::<&TooltipPanel>().iter(world).count(),
            0,
            "all gone with the hover"
        );
        assert_eq!(world.query::<&TooltipColumn>().iter(world).count(), 0);

        // Without comparisons, one panel.
        app.world_mut().entity_mut(anchor).remove::<TipCompare>();
        point_at(&mut app, at);
        settle(&mut app);
        let world = app.world_mut();
        assert_eq!(world.query::<&TooltipPanel>().iter(world).count(), 1);
    }
}

// [PRES-115] issue #11: comparisons that find no room are counted at the end of the main panel.
#[test]
fn comparisons_with_no_room_are_counted() {
    let mut app = gallery(1280, 720, 1.0, false);
    let world = app.world_mut();
    let anchor = world
        .query_filtered::<Entity, With<Tooltip>>()
        .single(world)
        .expect("the gallery's tooltip");
    let mut compare = world
        .get::<TipCompare>(anchor)
        .expect("comparisons")
        .clone();
    let more = compare.0.clone();
    for _ in 0..20 {
        compare.0.extend(more.iter().cloned());
    }
    let count = compare.0.len();
    world.entity_mut(anchor).insert(compare);
    let at = centre_of(&mut app, anchor);
    point_at(&mut app, at);
    settle(&mut app);
    let (_, words, _) = tooltip_panel(&mut app).expect("a tooltip");
    let world = app.world_mut();
    let shown = world
        .query::<&TooltipPanel>()
        .iter(world)
        .filter(|panel| panel.compare)
        .count();
    assert!(shown > 0 && shown < count);
    assert_eq!(
        words.last().map(String::as_str),
        Some(format!("+{} more not shown", count - shown).as_str())
    );
}

// [PRES-062] A `3` typed into a text field is a letter of it, not a tab.
#[test]
fn digits_typed_into_a_field_pick_no_tab() {
    let mut app = gallery(1280, 720, 1.0, false);
    let fonts = app.world().resource::<UiFonts>().clone();
    let field = app.world_mut().spawn(text_field(&fonts, "", 10)).id();
    settle(&mut app);
    app.world_mut().resource_mut::<InputFocus>().0 = Some(field);
    key(&mut app, KeyCode::Digit3);
    assert!(
        !events(&app)
            .iter()
            .any(|event| matches!(event, UiEvent::TabChosen { .. })),
        "{:?}",
        events(&app)
    );
    app.world_mut().resource_mut::<InputFocus>().0 = None;
    key(&mut app, KeyCode::Digit3);
    assert!(
        events(&app)
            .iter()
            .any(|event| matches!(event, UiEvent::TabChosen { index: 2, .. }))
    );
}

/// The button whose label reads `label`.
fn labelled(app: &mut App, label: &str) -> Entity {
    let world = app.world_mut();
    let buttons: Vec<(Entity, Vec<Entity>)> = world
        .query_filtered::<(Entity, &Children), With<UiButton>>()
        .iter(world)
        .map(|(entity, children)| (entity, children.to_vec()))
        .collect();
    buttons
        .into_iter()
        .find(|(_, children)| {
            children.iter().any(|child| {
                world
                    .get::<Text>(*child)
                    .is_some_and(|text| text.0 == label)
            })
        })
        .map(|(entity, _)| entity)
        .expect("a button with that label")
}

/// A button's label's offset, as its node has it.
fn label_offset(app: &App, button: Entity) -> (Val, Val) {
    let world = app.world();
    let label = world
        .get::<Children>(button)
        .expect("children")
        .iter()
        .find(|child| world.get::<Text>(*child).is_some())
        .expect("a label");
    let node = world.get::<Node>(label).expect("a node");
    (node.left, node.top)
}

fn flashes(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<PressFlash>>()
        .iter(world)
        .collect()
}

// [PRES-120] issue #19: a press shows the frame it lands: the label is pushed right and down while
// the button is held, and back after the release.
#[test]
fn a_held_button_pushes_its_text_down() {
    let mut app = gallery(1280, 720, 1.0, false);
    let start = labelled(&mut app, "Start");
    assert_eq!(label_offset(&app, start), (Val::Auto, Val::Auto));
    let at = centre_of(&mut app, start);
    point_at(&mut app, at);
    app.update();
    mouse(&mut app, ButtonState::Pressed);
    let pushed = px(theme::PRESS_OFFSET);
    assert_eq!(
        label_offset(&app, start),
        (pushed, pushed),
        "the frame it lands"
    );
    mouse(&mut app, ButtonState::Released);
    assert_eq!(label_offset(&app, start), (Val::Auto, Val::Auto));

    // A window's overlays (its edge, banner and crest) are never in the pointer's way: a row in one
    // is pressed through them.
    let row = labelled(&mut app, "The Deadmines");
    click(&mut app, row);
    assert!(events(&app).contains(&UiEvent::Pressed(row)));

    // `Enter` held on the focused button holds it down too.
    app.world_mut().resource_mut::<InputFocus>().0 = Some(start);
    let window = window(&mut app);
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Enter,
        logical_key: Key::Enter,
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window,
    });
    app.update();
    assert_eq!(label_offset(&app, start), (pushed, pushed), "held by Enter");
}

// [PRES-120] issue #19: activation flashes once, and the flash is gone after its time.
#[test]
fn activation_flashes_once_and_fades() {
    let mut app = gallery(1280, 720, 1.0, false);
    let step = theme::PRESS_FLASH_SECS / 6.0;
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f32(step),
    ));
    let start = labelled(&mut app, "Start");
    let at = centre_of(&mut app, start);
    point_at(&mut app, at);
    app.update();
    mouse(&mut app, ButtonState::Pressed);
    assert!(flashes(&mut app).is_empty(), "no flash before the release");
    mouse(&mut app, ButtonState::Released);
    let found = flashes(&mut app);
    assert_eq!(found.len(), 1, "one flash");
    assert_eq!(
        app.world().get::<ChildOf>(found[0]).map(ChildOf::parent),
        Some(start),
        "over the button"
    );
    for _ in 0..8 {
        app.update();
    }
    assert!(flashes(&mut app).is_empty(), "gone after PRESS_FLASH_SECS");
}

// [PRES-120] issue #19: a disabled button neither moves its text nor flashes.
#[test]
fn a_disabled_button_neither_moves_nor_flashes() {
    let mut app = gallery(1280, 720, 1.0, false);
    let disabled = labelled(&mut app, "Disabled");
    let at = centre_of(&mut app, disabled);
    point_at(&mut app, at);
    app.update();
    mouse(&mut app, ButtonState::Pressed);
    assert_eq!(label_offset(&app, disabled), (Val::Auto, Val::Auto));
    mouse(&mut app, ButtonState::Released);
    app.update();
    assert!(flashes(&mut app).is_empty());
}

// [PRES-061] issue #20: a window's banner grows with its title, from the art's own width, and keeps
// the title inside it; renamed short, it goes back to that width.
#[test]
fn a_windows_banner_fits_its_title() {
    let mut app = gallery(1280, 720, 1.0, false);
    let fonts = app.world().resource::<UiFonts>().clone();
    let long = "A".repeat(30) + &" b".repeat(15);
    assert_eq!(long.chars().count(), 60);
    app.world_mut()
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: px(1000),
            height: px(200),
            ..default()
        })
        .with_children(|root| {
            root.spawn(idle_app::ui::window(&fonts, long.clone(), None));
        });
    settle(&mut app);
    let world = app.world_mut();
    let title = world
        .query::<(Entity, &Text, &WindowTitle)>()
        .iter(world)
        .find(|(_, text, _)| text.0 == long)
        .map(|(entity, ..)| entity)
        .expect("the long title");
    let banner = world.get::<ChildOf>(title).expect("in its banner").parent();
    let width = |world: &World, entity: Entity| {
        world
            .get::<ComputedNode>(entity)
            .expect("laid out")
            .size()
            .x
    };
    let (wide, text) = (width(world, banner), width(world, title));
    assert!(wide > theme::WINDOW_HEADER_WIDTH, "{wide}");
    assert!(
        text + 2.0 * theme::WINDOW_HEADER_PAD <= wide + EPSILON,
        "{text} in {wide}"
    );
    // The banner follows a title changed in place, as the hub's is.
    world.get_mut::<Text>(title).expect("text").0 = "Bank".into();
    settle(&mut app);
    let short = width(app.world(), banner);
    assert!(
        (short - theme::WINDOW_HEADER_WIDTH).abs() <= EPSILON,
        "{short}"
    );
}

const ART: &str = "Interface/CharacterFrame/TemporaryPortrait-Male-Orc.blp";

// [ARCH-031] issue #19: on the stub a portrait of client art stays a flat slot and asks nothing.
#[test]
fn client_art_on_the_stub_stays_flat_and_asks_nothing() {
    let mut app = gallery(1280, 720, 1.0, false);
    let art = app
        .world_mut()
        .spawn(portrait(
            PortraitSource::Art(ART.to_owned()),
            theme::PORTRAIT,
        ))
        .id();
    settle(&mut app);
    assert!(app.world().get_resource::<ArtImages>().is_none());
    let world = app.world();
    assert!(!world.get::<Portrait>(art).expect("a portrait").ready());
    assert_eq!(
        world.get::<ImageNode>(art).expect("an image").color,
        theme::SLOT
    );
}

// [PRES-060] issue #19: where the client is read, each path is asked for once, however many pictures
// want it, and each shows it when it is in; a path the client lacks stays flat.
#[test]
fn client_art_is_asked_for_once_a_path() {
    let mut app = gallery(1280, 720, 1.0, false);
    let image = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::default());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = asked.clone();
    app.insert_resource(ArtImages::new(move |path| {
        log.lock().expect("a log").push(path.to_owned());
        (path == ART).then(|| image.clone())
    }));
    let pictures: Vec<Entity> = (0..2)
        .map(|_| {
            app.world_mut()
                .spawn(portrait(
                    PortraitSource::Art(ART.to_owned()),
                    theme::PORTRAIT,
                ))
                .id()
        })
        .collect();
    let missing = app
        .world_mut()
        .spawn(portrait(
            PortraitSource::Art("Interface/No/Such.blp".to_owned()),
            theme::PORTRAIT,
        ))
        .id();
    settle(&mut app);
    for picture in pictures {
        let world = app.world();
        assert!(world.get::<Portrait>(picture).expect("a portrait").ready());
        assert_eq!(
            world.get::<ImageNode>(picture).expect("an image").color,
            theme::IMAGE_UNTINTED
        );
    }
    assert!(
        !app.world()
            .get::<Portrait>(missing)
            .expect("a portrait")
            .ready()
    );
    let asked = asked.lock().expect("a log").clone();
    assert_eq!(
        asked,
        vec![ART.to_owned(), "Interface/No/Such.blp".to_owned()]
    );
    assert_eq!(app.world().resource::<ArtImages>().asked(), 2);
}

// [PRES-060] issue #21: an edit button's label is hidden but there, so a script presses it by
// "Rename"; a click on it says it was pressed, as any button's does.
#[test]
fn an_edit_button_is_pressed_by_its_hidden_label() {
    let mut app = gallery(1280, 720, 1.0, false);
    let edit = labelled(&mut app, "Rename");
    assert!(app.world().get::<EditButton>(edit).is_some());
    let label = app
        .world()
        .get::<Children>(edit)
        .expect("children")
        .iter()
        .find(|child| app.world().get::<EditLabel>(*child).is_some())
        .expect("its label");
    assert_eq!(
        app.world().get::<Visibility>(label),
        Some(&Visibility::Hidden),
        "the label is never shown"
    );
    let size = app
        .world()
        .get::<ComputedNode>(edit)
        .expect("a node")
        .size();
    assert!((size.x - theme::EDIT_BUTTON).abs() < 0.5, "{size}");
    click(&mut app, edit);
    assert!(events(&app).contains(&UiEvent::Pressed(edit)));
}

/// The gallery's item slots (issues #26, #27), in spawn order: an empty paper-doll slot, a worn
/// Common one, an Uncommon one picked, a Rare bank icon with the upgrade arrow, an Epic one, an
/// empty bank cell.
fn item_slots(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    // Not a bank cell (issue #27): those stand in the gallery's bank grid, not the row.
    let any = world
        .query_filtered::<(Entity, &Children), With<ItemSlot>>()
        .iter(world)
        .find(|(_, children)| {
            children
                .iter()
                .all(|child| world.get::<BankSocket>(child).is_none())
        })
        .map(|(slot, _)| slot)
        .expect("an item slot");
    // In the order they stand in their row, which entity ids do not keep.
    let row = world.get::<ChildOf>(any).expect("a row").parent();
    let found: Vec<Entity> = world
        .get::<Children>(row)
        .expect("the row's children")
        .iter()
        .filter(|child| world.get::<ItemSlot>(*child).is_some())
        .collect();
    assert_eq!(found.len(), 6, "the gallery's six item slots");
    found
}

fn child_of<C: Component>(app: &App, parent: Entity) -> Entity {
    app.world()
        .get::<Children>(parent)
        .expect("children")
        .iter()
        .find(|child| app.world().get::<C>(*child).is_some())
        .expect("the child")
}

fn is_shown(app: &App, entity: Entity) -> bool {
    app.world().get::<Visibility>(entity) != Some(&Visibility::Hidden)
}

// [PRES-125] [PRES-061] issue #26: an item slot shows the item's icon inside its frame, or with no
// item the slot's empty picture (the paper doll's, else the bank's); either sits inside the slot.
#[test]
fn item_slot_shows_its_icon_or_the_empty_picture() {
    let mut app = gallery(1280, 720, 1.0, false);
    let slots = item_slots(&mut app);
    let pictures: Vec<Entity> = slots
        .iter()
        .map(|slot| child_of::<ItemSlotPicture>(&app, *slot))
        .collect();
    let empty_art = |picture: Entity| {
        app.world()
            .get::<ItemSlotEmpty>(picture)
            .map(|_| *app.world().get::<Skin>(picture).expect("its art"))
    };
    assert_eq!(empty_art(pictures[0]), Some(Skin::Art(Part::DollSlotHead)));
    assert_eq!(empty_art(pictures[5]), Some(Skin::Art(Part::EmptySlot)));
    for picture in &pictures[1..5] {
        assert!(empty_art(*picture).is_none());
        let source = &app
            .world()
            .get::<Portrait>(*picture)
            .expect("an icon")
            .source;
        assert_eq!(
            *source,
            PortraitSource::Icon(idle_render::IconRef("INV_Sword_04".to_owned()))
        );
    }
    for (slot, picture) in slots.iter().zip(&pictures) {
        let outer = app
            .world()
            .get::<ComputedNode>(*slot)
            .expect("a node")
            .size();
        let inner = app
            .world()
            .get::<ComputedNode>(*picture)
            .expect("a node")
            .size();
        assert!(inner.x < outer.x && inner.x > 0.0, "{inner} in {outer}");
    }
}

// [PRES-125] [PRES-061] issue #26 D4 (a): the upgrade arrow shows only where the screen set it, in
// the slot's top-right corner, wearing the arrow the app drew; unset, it goes.
#[test]
fn item_slot_shows_the_arrow_only_on_an_upgrade() {
    let mut app = gallery(1280, 720, 1.0, false);
    let slots = item_slots(&mut app);
    let arrows: Vec<Entity> = slots
        .iter()
        .map(|slot| child_of::<UpgradeArrow>(&app, *slot))
        .collect();
    let shown: Vec<bool> = arrows.iter().map(|arrow| is_shown(&app, *arrow)).collect();
    assert_eq!(shown, [false, false, false, true, false, false]);

    let drawn = app.world().resource::<UpgradeArrowImage>().0.clone();
    assert_eq!(
        app.world().get::<ImageNode>(arrows[3]).expect("art").image,
        drawn
    );
    assert!(
        app.world()
            .resource::<Assets<Image>>()
            .get(&drawn)
            .is_some(),
        "the arrow was drawn at startup"
    );
    let at = |entity: Entity| {
        let world = app.world();
        bounds(
            world.get::<ComputedNode>(entity).expect("a node"),
            world.get::<UiGlobalTransform>(entity).expect("a place"),
        )
    };
    let (slot_min, slot_max) = at(slots[3]);
    let (arrow_min, arrow_max) = at(arrows[3]);
    assert!((arrow_max.x - slot_max.x).abs() <= EPSILON, "at the right");
    assert!((arrow_min.y - slot_min.y).abs() <= EPSILON, "at the top");
    assert!(arrow_min.x > slot_min.x, "in the corner, not across");

    app.world_mut()
        .entity_mut(arrows[3])
        .insert(UpgradeArrow(false));
    settle(&mut app);
    assert!(!is_shown(&app, arrows[3]), "unset, it goes");
}

// [PRES-125] [PRES-062] issue #26: the picked slot shows its highlight (flat on the stub, a gold
// edge) and no other does; a click on a slot says so, and the pointer over one lights it.
#[test]
fn item_slot_picked_shows_its_highlight() {
    let mut app = gallery(1280, 720, 1.0, false);
    let slots = item_slots(&mut app);
    let picks: Vec<Entity> = slots
        .iter()
        .map(|slot| child_of::<ItemSlotPick>(&app, *slot))
        .collect();
    let shown: Vec<bool> = picks.iter().map(|pick| is_shown(&app, *pick)).collect();
    assert_eq!(shown, [false, false, true, false, false, false]);
    assert_eq!(
        app.world()
            .get::<BorderColor>(picks[2])
            .expect("an edge")
            .top,
        theme::ITEM_SLOT_PICKED
    );

    click(&mut app, slots[1]);
    assert!(events(&app).contains(&UiEvent::Pressed(slots[1])));
    let hover = child_of::<ItemSlotHover>(&app, slots[1]);
    assert!(is_shown(&app, hover), "under the pointer, it lights");
    assert_eq!(
        app.world().get::<BackgroundColor>(hover).expect("a wash").0,
        theme::ITEM_SLOT_HOVER
    );
    assert!(!is_shown(&app, child_of::<ItemSlotHover>(&app, slots[0])));
}

/// What a toolkit piece looks like: its skin, whether it is dressed, and its fill.
fn look_of(app: &App, entity: Entity) -> (Option<Skin>, bool, Option<Color>) {
    let entity = app.world().entity(entity);
    (
        entity.get::<Skin>().copied(),
        entity.contains::<Dressed>(),
        entity.get::<BackgroundColor>().map(|fill| fill.0),
    )
}

/// The one entity matching `F` under `root`, itself included.
fn one_under<F: bevy::ecs::query::QueryFilter>(app: &mut App, root: Entity) -> Entity {
    let world = app.world_mut();
    let found: Vec<Entity> = world.query_filtered::<Entity, F>().iter(world).collect();
    let world = app.world();
    let inside: Vec<Entity> = found
        .into_iter()
        .filter(|entity| {
            *entity == root
                || std::iter::successors(Some(*entity), |at| {
                    world.entity(*at).get::<ChildOf>().map(ChildOf::parent)
                })
                .any(|up| up == root)
        })
        .collect();
    assert_eq!(inside.len(), 1, "one match under the root");
    inside[0]
}

// [PRES-129] Issue #37 I37.5: in Native a panel's title strip is clear and its close button wears
// `UIPanelCloseButton` with its "X" hidden, a text field wears `Common-Input-Border`, a toast the
// tooltip frame and a plain bar's track the client's bar texture; in Flat each is back to how it was
// (the close button a client button again), live both ways.
#[test]
fn native_dresses_the_toolkits_flat_pieces() {
    let mut app = themed(Theme::Native);
    let fonts = app.world().resource::<UiFonts>().clone();
    let panel = app.world_mut().spawn(panel(&fonts, "Bank", true)).id();
    let field = app.world_mut().spawn(text_field(&fonts, "Name", 12)).id();
    let bar = app
        .world_mut()
        .spawn(bar(&fonts, BarKind::Xp, 0.5, None))
        .id();
    app.world_mut()
        .write_message(ShowToast::info("Saved".to_string()));
    let skin = skin(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Native);
    let strip = one_under::<With<NativeClear>>(&mut app, panel);
    let close = one_under::<With<PanelClose>>(&mut app, panel);
    let label = one_under::<(With<Text>, Without<WindowTitle>, With<ChildOf>)>(&mut app, close);
    let toast = {
        let world = app.world_mut();
        // The gallery has toasts of its own: this one is the toast holding "Saved".
        let toasts: Vec<Entity> = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .filter(|(text, _)| text.0 == "Saved")
            .map(|(_, parent)| parent.parent())
            .collect();
        assert_eq!(toasts.len(), 1);
        assert!(app.world().entity(toasts[0]).contains::<Toast>());
        toasts[0]
    };
    let seen = |app: &App, entity: Entity| app.world().entity(entity).get::<Visibility>().copied();

    let clear = Some(theme::TRANSPARENT);
    assert_eq!(look_of(&app, strip), (None, false, clear));
    assert_eq!(look_of(&app, close), (Some(Skin::Close), true, clear));
    assert_eq!(seen(&app, label), Some(Visibility::Hidden));
    assert_eq!(
        look_of(&app, field),
        (Some(Skin::Art(Part::InputBorder)), true, clear)
    );
    assert_eq!(look_of(&app, toast), (Some(Skin::Tooltip), true, clear));
    assert_eq!(look_of(&app, bar), (Some(Skin::StatusBar), true, clear));
    let track = app
        .world()
        .entity(bar)
        .get::<ImageNode>()
        .map(|image| image.color);
    assert_eq!(
        track,
        Some(theme::BAR_TRACK),
        "the track keeps its colour as the tint"
    );

    set_theme(&mut app, Theme::Flat);
    assert_eq!(
        look_of(&app, strip),
        (None, false, Some(theme::PANEL_TITLE))
    );
    assert_eq!(look_of(&app, close).0, Some(Skin::Button));
    assert!(
        look_of(&app, close).1,
        "a client button again, as before issue #37"
    );
    assert_eq!(seen(&app, label), Some(Visibility::Inherited));
    assert_eq!(look_of(&app, field), (None, false, Some(theme::SLOT)));
    assert_eq!(look_of(&app, toast), (None, false, Some(theme::TOAST_INFO)));
    assert_eq!(look_of(&app, bar), (None, false, Some(theme::BAR_TRACK)));
    for flat in [field, toast, bar] {
        assert!(!app.world().entity(flat).contains::<ImageNode>());
    }
    for edged in [field, toast] {
        assert_eq!(
            app.world().entity(edged).get::<BorderColor>(),
            Some(&BorderColor::all(theme::BORDER))
        );
    }

    set_theme(&mut app, Theme::Native);
    assert_eq!(look_of(&app, close).0, Some(Skin::Close));
    assert!(look_of(&app, field).1, "dressed again in Native");
}
