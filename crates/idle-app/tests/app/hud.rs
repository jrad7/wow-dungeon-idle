//! The run's HUD in the real app on the stub (spec 10 §3.6, `[PRES-040]`, `[RUN-019]`): the frames on
//! screen are the sim's at every presented tick, held to a separate game fed the same commands at the same
//! ticks, the walk's party frames too (D10 of Phase 5), each aura icon's tooltip is `aura_tooltip` of
//! its aura (`[PRES-063]`), the bar's speed and Abandon buttons do what they say, and the HUD fits the
//! screen in its own style (`[PRES-047]`, issue #6). With a client (the stand-in skin) and the Native
//! theme, the party frames, the enemy frames' cast bars and aura icons are the client's (a Native
//! party frame has no cast bar, round 3), and a theme switch remakes them live (`[PRES-128]`, issue #36).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use bevy::window::{ExitCondition, WindowResolution};
use idle_app::hud::hotbar::HotbarButton;
use idle_app::hud::model::{AuraFrame, UnitFrame, fraction, hp_text, xp_fraction};
use idle_app::hud::native::{
    CastSparkNode, NativeEdge, NativeLevel, NativePortrait, NativeSpecIcon,
};
use idle_app::hud::{
    AuraIcon, AuraSweep, FrameBar, Hud, HudColumn, PARTY_BUFFS_LABEL, PartyAuraRow, PartyBuffFrame,
    UnitFrameNode,
};
use idle_app::player::controls::{AbandonButton, AbandonConfirm, RunControls, SpeedButton};
use idle_app::player::ticker::{PanelLook, TickerPanel};
use idle_app::saves::prefs::Prefs;
use idle_app::screens::{CommandFailures, Intent};
use idle_app::session::Content;
use idle_app::tooltips::aura_tooltip;
use idle_app::ui::{
    ActiveTheme, Bar, Dressed, ModalAnswer, Part, Portrait, PortraitSource, Skin, Theme, Tooltip,
    UiButton, theme,
};
use idle_app::{AppConfig, AppState, GamePlugin, RunState, Session};
use idle_content::abilities::AuraKind;
use idle_content::run::Classification;
use idle_render_stub::{StubRenderer, headless_plugins};
use idle_sim::snapshot::{AuraView, CombatView, MemberVitalsView, UnitStatus, aura_lines};
use idle_sim::state::{Speed, Team, Tick};
use idle_sim::{Command, Game};

const LIMIT: u32 = 40_000;
const SEED: u64 = 1;

fn app() -> App {
    let content = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content),
        seed: Some(SEED),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app
}

fn session(app: &App) -> &Session {
    app.world().resource::<Session>()
}

fn app_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn run_state(app: &App) -> Option<RunState> {
    app.world()
        .get_resource::<State<RunState>>()
        .map(|state| *state.get())
}

fn until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never: {what}");
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// Every command the app was given, with the sim's tick when it went in, for the replay.
#[derive(Default)]
struct Issued(Vec<(u64, Command)>);

impl Issued {
    fn issue(&mut self, app: &mut App, command: Command) {
        self.0.push((session(app).now().0, command.clone()));
        app.world_mut().write_message(Intent::Issue(command));
        app.update();
        app.update();
    }
}

/// From the menu to a Ragefire Chasm run with a priest, auto-pick on, at 4×.
fn into_a_run(app: &mut App, issued: &mut Issued) {
    until(app, "the main menu", |app| {
        app_state(app) == AppState::MainMenu
    });
    app.world_mut().write_message(Intent::NewGame);
    app.update();
    app.update();
    until(app, "hero creation", |app| {
        app_state(app) == AppState::HeroCreation
    });
    issued.issue(
        app,
        command(
            r#"{ "CreateHero": {
                "name": "Framer", "race": "race:undead", "class": "class:priest",
                "spec": "spec:priest.holy",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        ),
    );
    issued.issue(app, Command::SetAutoPick { enabled: true });
    let choice = session(app).pending_choice().expect("the starter trait");
    let id = choice.id;
    issued.issue(
        app,
        Command::ResolveChoice {
            choice: id,
            option: 0,
            payload: None,
        },
    );
    until(app, "the hub", |app| app_state(app) == AppState::Hub);
    issued.issue(app, Command::SetSpeed { speed: Speed::X4 });
    issued.issue(
        app,
        command(
            r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
        ),
    );
    until(app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
}

/// What the sim says of one tick: the fight, and the party between fights.
type Views = (Option<CombatView>, Option<Vec<MemberVitalsView>>);

/// The same game, fed the same commands at the same ticks, with nothing on screen: `snapshot().combat`
/// and `snapshot().run.vitals` as of each tick.
fn replay(content: Arc<idle_content::ContentDb>, issued: &Issued, to: u64) -> BTreeMap<u64, Views> {
    let mut game = Game::new(content, SEED);
    let mut views = BTreeMap::new();
    let mut next = issued.0.iter().peekable();
    loop {
        let now = game.now().0;
        while let Some((_, command)) = next.next_if(|(at, _)| *at == now) {
            game.apply(command.clone())
                .expect("it took it the first time");
        }
        let _ = game.drain_events();
        views.insert(now, (game.combat_view(), game.party_vitals()));
        if now >= to {
            return views;
        }
        game.tick();
    }
}

/// What the party buff row drawn at `tick` must hold (issue #13, `[PRES-047]`): only untimed buffs that
/// every party unit of the view not down carries with the same stacks.
fn check_party_row(row: &[AuraFrame], view: &CombatView, tick: u64) {
    let living: Vec<_> = view
        .units
        .iter()
        .filter(|unit| {
            unit.spawn.team == Team::Party
                && !matches!(
                    unit.status,
                    UnitStatus::Dead | UnitStatus::Fled | UnitStatus::Inactive
                )
        })
        .collect();
    for aura in row {
        assert!(
            aura.until.is_none() && aura.kind == AuraKind::Buff,
            "tick {tick}: {} is an untimed buff",
            aura.aura
        );
        for unit in &living {
            assert!(
                unit.auras.iter().any(|held| held.aura == aura.aura
                    && held.stacks == aura.stacks
                    && held.until.is_none()),
                "tick {tick}: {} carries {}",
                unit.spawn.name,
                aura.aura
            );
        }
    }
}

/// What a frame drawn at `tick` must say, from the sim's view of that tick; a party frame leaves out the
/// auras shown once in the party buff row (`row`, issue #13).
fn check_frame(frame: &UnitFrame, view: &CombatView, row: &[AuraFrame], tick: u64) {
    let unit = view
        .units
        .iter()
        .find(|unit| unit.spawn.unit == frame.unit)
        .unwrap_or_else(|| panic!("tick {tick}: no unit {:?}", frame.unit));
    let spawn = &unit.spawn;
    let at = format!("tick {tick}, {}", spawn.name);
    assert_ne!(unit.status, UnitStatus::Inactive, "{at}");
    assert_eq!((frame.hp, frame.hp_max), (spawn.hp, spawn.hp_max), "{at}");
    assert_eq!(
        (frame.resource, frame.resource_now, frame.resource_max),
        (spawn.resource, spawn.resource_now, spawn.resource_max),
        "{at}"
    );
    assert_eq!(
        (frame.name.as_str(), frame.level),
        (spawn.name.as_str(), spawn.level)
    );
    assert_eq!(frame.status, unit.status, "{at}");
    // [PRES-040] issue #3: a party frame's XP bar is the view's XP, none at the cap; an enemy has none.
    match spawn.team {
        Team::Party => {
            let xp = unit
                .xp
                .unwrap_or_else(|| panic!("{at}: a party unit has XP"));
            assert_eq!(frame.xp, xp_fraction(xp), "{at}");
        }
        Team::Enemy => assert_eq!((frame.xp, unit.xp), (None, None), "{at}"),
    }
    assert_eq!(
        frame
            .cast
            .as_ref()
            .map(|cast| (cast.ability.as_str(), cast.ends_at)),
        unit.cast
            .as_ref()
            .map(|cast| (cast.ability.as_str(), cast.ends_at.0)),
        "{at}"
    );
    let shown: Vec<_> = frame
        .auras
        .iter()
        .map(|aura| (aura.aura.as_str(), aura.stacks, aura.until))
        .collect();
    let want: Vec<_> = unit
        .auras
        .iter()
        .filter(|aura| aura.kind != AuraKind::Hidden)
        .filter(|aura| {
            spawn.team == Team::Enemy || !row.iter().any(|shared| shared.aura == aura.aura)
        })
        .map(|aura| {
            (
                aura.aura.as_str(),
                aura.stacks,
                aura.until.map(|until| until.0),
            )
        })
        .collect();
    assert_eq!(shown, want, "{at}");
}

/// A walk frame drawn at `tick` says what the vitals view of that tick says.
fn check_walk_frame(frame: &UnitFrame, vitals: &[MemberVitalsView], tick: u64) {
    let member = vitals
        .iter()
        .find(|member| u32::from(member.slot) == frame.unit.0)
        .unwrap_or_else(|| panic!("tick {tick}: no member {:?}", frame.unit));
    let at = format!("tick {tick}, {}", member.name);
    assert_eq!(
        (frame.name.as_str(), frame.level),
        (member.name.as_str(), member.level),
        "{at}"
    );
    assert_eq!((frame.hp, frame.hp_max), (member.hp, member.hp_max), "{at}");
    assert_eq!(
        (frame.resource, frame.resource_now, frame.resource_max),
        (member.resource, member.resource_now, member.resource_max),
        "{at}"
    );
    assert_eq!(frame.status == UnitStatus::Dead, member.dead, "{at}");
    assert!(frame.cast.is_none() && frame.auras.is_empty(), "{at}");
    assert_eq!(frame.xp, xp_fraction(member.xp), "{at}: the walk's XP bar");
}

/// [PRES-063] Every aura icon on screen carries `aura_tooltip` of its aura as the frame has it, with
/// content's lines, as of the tick on screen (or, while its holder is down, the tick it went down).
/// Hands back how many it checked.
fn check_aura_tips(app: &mut App) -> usize {
    let content = app.world().resource::<Content>().0.clone();
    let world = app.world_mut();
    let Some(shown) = world.resource::<Hud>().shown().cloned() else {
        return 0;
    };
    let mut icons = world.query::<(&AuraIcon, &Tooltip)>();
    let mut checked = 0;
    for (icon, tip) in icons.iter(world) {
        // An icon of the party buff row (issue #13) is the row's aura, held by the living.
        let (aura, holder, down) = match icon.unit {
            Some(unit) => {
                let frame = shown
                    .all()
                    .find(|frame| frame.unit == unit)
                    .expect("an icon's frame is on screen");
                let aura = frame
                    .auras
                    .iter()
                    .find(|aura| aura.aura == icon.aura)
                    .expect("an icon's aura is on its frame");
                let down = matches!(frame.status, UnitStatus::Dead | UnitStatus::Fled);
                (aura, frame.name.as_str(), down)
            }
            None => {
                let aura = shown
                    .party_auras
                    .iter()
                    .find(|aura| aura.aura == icon.aura)
                    .expect("a row icon's aura is in the party buff row");
                (aura, "the party buff row", false)
            }
        };
        if !down {
            assert_eq!(aura.clock, shown.tick, "{}", aura.name);
        }
        let view = AuraView {
            aura: aura.aura.clone(),
            name: aura.name.clone(),
            icon: aura.icon.clone(),
            kind: aura.kind,
            stacks: aura.stacks,
            until: aura.until.map(Tick),
        };
        let want = aura_tooltip(&view, &aura_lines(&content, &aura.aura), Tick(aura.clock));
        assert_eq!(tip.0, want, "{} on {holder}", aura.name);
        checked += 1;
    }
    checked
}

/// The nodes on screen say what the HUD says: every frame has its node, its bars' targets and its words.
fn check_drawn(app: &mut App) -> usize {
    let world = app.world_mut();
    let shown = world.resource::<Hud>().shown().cloned();
    let mut nodes = world.query::<(Entity, &UnitFrameNode)>();
    let drawn: BTreeMap<Entity, UnitFrame> = nodes
        .iter(world)
        .map(|(entity, node)| (entity, node.0.clone()))
        .collect();
    let mut columns = world.query::<(&HudColumn, &Visibility)>();
    for (_, visibility) in columns.iter(world) {
        assert_eq!(
            *visibility == Visibility::Hidden,
            shown.is_none(),
            "the columns show with a fight"
        );
    }
    let Some(shown) = shown else {
        return 0;
    };
    let mut by_unit: Vec<_> = drawn.values().map(|frame| frame.unit).collect();
    by_unit.sort();
    let mut want: Vec<_> = shown.all().map(|frame| frame.unit).collect();
    want.sort();
    assert_eq!(by_unit, want, "a node per frame");
    for frame in drawn.values() {
        let model = shown
            .all()
            .find(|other| other.unit == frame.unit)
            .expect("in the HUD");
        assert_eq!(frame, model, "the node holds what the HUD worked out");
    }

    let mut bars = world.query::<(&FrameBar, &Bar, &ChildOf, Option<&Children>)>();
    let mut parents = world.query::<&ChildOf>();
    let mut texts = world.query::<&Text>();
    let bars: Vec<_> = bars
        .iter(world)
        .map(|(kind, bar, parent, children)| {
            (
                *kind,
                *bar,
                parent.parent(),
                children.map(|c| c.to_vec()).unwrap_or_default(),
            )
        })
        .collect();
    let mut checked = 0;
    for (kind, bar, mut at, children) in bars {
        let owner = loop {
            if let Some(frame) = drawn.get(&at) {
                break frame;
            }
            at = parents
                .get(world, at)
                .expect("a bar inside a frame")
                .parent();
        };
        let want = match kind {
            FrameBar::Hp => fraction(owner.hp as f32, owner.hp_max),
            FrameBar::Resource => fraction(owner.resource_now as f32, owner.resource_max),
            FrameBar::Xp => {
                assert_eq!(
                    owner.team,
                    Team::Party,
                    "{}: only a party frame has XP",
                    owner.name
                );
                owner.xp.unwrap_or(0.0)
            }
            FrameBar::Cast => owner.cast.as_ref().map_or(0.0, |cast| cast.fraction),
        };
        assert_eq!(bar.target(), want, "{kind:?} of {}", owner.name);
        if kind == FrameBar::Hp {
            // Design A: the level, the name and the figures, on the bar (issue #6).
            let mut words = Vec::new();
            let mut under = children.clone();
            while let Some(at) = under.pop() {
                if let Ok(text) = texts.get(world, at) {
                    words.push(text.0.clone());
                }
                if let Some(more) = world.get::<Children>(at) {
                    under.extend(more.iter());
                }
            }
            words.sort();
            let mut want = vec![hp_text(owner), owner.level.to_string(), owner.name.clone()];
            want.sort();
            assert_eq!(words, want, "{}", owner.name);
        }
        checked += 1;
    }
    checked
}

// [PRES-040] [PRES-023] A whole run on the stub, as the smoke run plays it: at every presented tick the
// frames on screen are the sim's view of that tick, taken from a separate game fed the same commands, and
// what is drawn is what the HUD worked out.
#[test]
fn the_frames_are_the_sims_at_every_presented_tick() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);

    let mut seen: Vec<(u64, Vec<UnitFrame>, Vec<AuraFrame>)> = Vec::new();
    let mut walked: Vec<(u64, Vec<UnitFrame>)> = Vec::new();
    let (mut bars, mut tips, mut fights) = (0, 0, std::collections::BTreeSet::new());
    for _ in 0..LIMIT {
        app.update();
        bars += check_drawn(&mut app);
        tips += check_aura_tips(&mut app);
        if let Some(shown) = app.world().resource::<Hud>().shown() {
            if shown.walk {
                assert!(shown.enemies.is_empty());
                walked.push((shown.tick, shown.party.clone()));
            } else {
                fights.insert(shown.started);
                seen.push((
                    shown.tick,
                    shown.all().cloned().collect(),
                    shown.party_auras.clone(),
                ));
            }
        }
        if run_state(&app) == Some(RunState::Summary) {
            break;
        }
    }
    assert_eq!(run_state(&app), Some(RunState::Summary), "the run ends");
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");

    let content = app.world().resource::<Content>().0.clone();
    let last = seen
        .iter()
        .map(|(tick, ..)| *tick)
        .chain(walked.iter().map(|(tick, _)| *tick))
        .max()
        .expect("a fight was shown");
    let views = replay(content, &issued, last + 1);
    let (mut casts, mut auras, mut down, mut xp_bars) = (0, 0, 0, 0);
    let mut row_auras = 0;
    for (tick, frames, row) in &seen {
        let view = views[tick]
            .0
            .as_ref()
            .unwrap_or_else(|| panic!("no fight at tick {tick}"));
        let active = view
            .units
            .iter()
            .filter(|unit| unit.status != UnitStatus::Inactive)
            .count();
        assert_eq!(
            frames.len(),
            active,
            "tick {tick}: a frame per unit in the fight"
        );
        check_party_row(row, view, *tick);
        row_auras += row.len();
        for frame in frames {
            check_frame(frame, view, row, *tick);
            casts += usize::from(frame.cast.is_some());
            auras += frame.auras.len();
            down += usize::from(frame.status == UnitStatus::Dead);
            xp_bars += usize::from(frame.xp.is_some_and(|xp| xp > 0.0));
        }
    }
    // D10 of Phase 5: between fights the party's frames are the vitals view of the tick on screen.
    let mut hurt = 0;
    for (tick, frames) in &walked {
        let (fight, vitals) = &views[tick];
        assert!(fight.is_none(), "tick {tick}: walk frames during a fight");
        let vitals = vitals
            .as_ref()
            .unwrap_or_else(|| panic!("tick {tick}: no run"));
        assert_eq!(
            frames.len(),
            vitals.len(),
            "tick {tick}: a frame per member"
        );
        for frame in frames {
            check_walk_frame(frame, vitals, *tick);
            hurt += usize::from(frame.hp < frame.hp_max);
        }
    }
    eprintln!(
        "{} frames with a fight over {} fights, {} on the walk ({hurt} hurt); {bars} bars and {tips} aura tooltips checked; {casts} casts, {auras} aura icons, {down} down, {xp_bars} part-filled XP bars",
        seen.len(),
        fights.len(),
        walked.len()
    );
    assert!(seen.len() > 1000, "{} frames", seen.len());
    assert!(walked.len() > 1000, "{} walk frames", walked.len());
    assert!(hurt > 0 && tips > 0, "{hurt} hurt, {tips} tooltips");
    assert!(fights.len() >= 3);
    assert!(casts > 0 && auras > 0 && down > 0);
    // Issue #13: the seeded party (a priest's Power Word: Fortitude) fills the party buff row.
    assert!(row_auras > 0, "the party buff row was never filled");
    assert!(xp_bars > 0, "the party's XP shows after its first fight");
}

fn key(app: &mut App, code: KeyCode) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
}

/// Focuses `entity` and presses `Enter` on it, as a click would.
fn press(app: &mut App, entity: Entity) {
    app.world_mut().resource_mut::<InputFocus>().0 = Some(entity);
    key(app, KeyCode::Enter);
}

fn find<C: Component>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<C>>()
        .iter(world)
        .collect()
}

// Spec 10 §3.7: the bar's speed buttons set the speed through the sim's command, and the speed in force
// is picked out.
#[test]
fn the_speed_buttons_set_the_speed() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);
    let buttons: Vec<(Entity, Speed)> = {
        let world = app.world_mut();
        world
            .query::<(Entity, &SpeedButton)>()
            .iter(world)
            .map(|(entity, speed)| (entity, speed.0))
            .collect()
    };
    assert_eq!(buttons.len(), 3);
    for (entity, speed) in buttons.iter().rev().chain(&buttons) {
        press(&mut app, *entity);
        app.update();
        assert_eq!(session(&app).speed(), *speed);
        let world = app.world_mut();
        let selected: Vec<Speed> = world
            .query::<(&SpeedButton, &UiButton)>()
            .iter(world)
            .filter(|(_, button)| button.selected)
            .map(|(speed, _)| speed.0)
            .collect();
        assert_eq!(selected, [*speed]);
    }
}

// [RUN-019] Abandon asks first: `Esc` keeps the run going, and a yes ends the fight on screen as a wipe
// and the run with it.
#[test]
fn abandon_asks_and_then_ends_the_run() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);
    // A pack fight, past the run's preparation (`[PRES-118]`).
    until(&mut app, "a fight", |app| {
        run_state(app) == Some(RunState::Combat)
            && app
                .world()
                .resource::<Hud>()
                .shown()
                .is_some_and(|shown| !shown.walk && !shown.enemies.is_empty())
    });
    let abandon = find::<AbandonButton>(&mut app)[0];
    press(&mut app, abandon);
    app.update();
    assert_eq!(find::<AbandonConfirm>(&mut app).len(), 1, "it asks");
    key(&mut app, KeyCode::Escape);
    app.update();
    assert!(find::<AbandonConfirm>(&mut app).is_empty());
    assert_eq!(
        session(&app).phase(),
        idle_sim::Phase::InCombat,
        "and the fight goes on"
    );

    press(&mut app, abandon);
    app.update();
    let yes = {
        let world = app.world_mut();
        world
            .query::<(Entity, &ModalAnswer)>()
            .iter(world)
            .find(|(_, answer)| answer.0)
            .map(|(entity, _)| entity)
            .expect("the confirm button")
    };
    press(&mut app, yes);
    until(&mut app, "the summary", |app| {
        run_state(app) == Some(RunState::Summary)
    });
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
    let guild = session(&app).snapshot().guild.expect("a guild");
    let record = &guild.history.last().expect("a record of the run").record;
    assert_eq!(record.outcome, idle_sim::state::RunOutcome::Abandoned);
}

/// The app on a window nothing draws in, `width` × `height` at `scale`, so the HUD lays out.
fn on_a_window(width: u32, height: u32, scale: f32) -> App {
    let content = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    on_a_window_with(width, height, scale, content)
}

/// [`on_a_window`] reading the content pack at `content`.
fn on_a_window_with(width: u32, height: u32, scale: f32, content: std::path::PathBuf) -> App {
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins(headless_plugins().set(WindowPlugin {
        primary_window: Some(Window {
            resolution: WindowResolution::new(width, height).with_scale_factor_override(1.0),
            ..default()
        }),
        exit_condition: ExitCondition::DontExit,
        ..default()
    }));
    app.add_plugins(plugin);
    app.insert_resource(UiScale(scale)).add_plugins(GamePlugin {
        config: AppConfig {
            headless: true,
            content: Some(content),
            seed: Some(SEED),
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
    app
}

/// `(min, max)` of a node on the screen, in physical pixels; `None` for one laid out to nothing.
fn bounds_of(world: &World, entity: Entity) -> Option<(Vec2, Vec2)> {
    let node = world.get::<ComputedNode>(entity)?;
    let at = world.get::<UiGlobalTransform>(entity)?;
    let half = node.size() / 2.0;
    (node.size().x > 0.0 && node.size().y > 0.0)
        .then(|| (at.translation - half, at.translation + half))
}

/// Half a pixel of rounding either way.
const EPSILON: f32 = 1.0;

/// Each way the HUD breaks `[PRES-047]`'s layout rule now: a part off the screen, or two parts on each
/// other. Hands back the problems and how many frames it measured.
/// `allowed` lists pairs of named parts that may overlap; each still has to start above the other's
/// top, as the party buff row reaching down into the ticker panel's top edge does (issue #13).
fn hud_layout_problems(
    app: &mut App,
    width: u32,
    height: u32,
    allowed: &[(&str, &str)],
) -> (Vec<String>, usize) {
    let screen = Vec2::new(width as f32, height as f32);
    let world = app.world_mut();
    let named = |world: &mut World| -> Vec<(String, Entity)> {
        let mut out = Vec::new();
        let mut frames = world.query::<(Entity, &UnitFrameNode)>();
        for (entity, frame) in frames.iter(world) {
            out.push((format!("{}'s frame", frame.0.name), entity));
        }
        let mut panels = world.query_filtered::<Entity, With<TickerPanel>>();
        out.extend(
            panels
                .iter(world)
                .map(|e| ("the ticker panel".to_owned(), e)),
        );
        let mut controls = world.query_filtered::<Entity, With<RunControls>>();
        out.extend(
            controls
                .iter(world)
                .map(|e| ("the run controls".to_owned(), e)),
        );
        // The party buff row with its "Party Buffs" heading, while the row holds icons (issue #13);
        // laid out to nothing when empty.
        let mut rows = world.query_filtered::<(&ChildOf, Option<&Children>), With<PartyAuraRow>>();
        let filled: Vec<Entity> = rows
            .iter(world)
            .filter(|(_, children)| children.is_some_and(|c| !c.is_empty()))
            .map(|(parent, _)| parent.parent())
            .collect();
        let mut buff_frames = world.query_filtered::<Entity, With<PartyBuffFrame>>();
        out.extend(
            buff_frames
                .iter(world)
                .filter(|e| filled.contains(e))
                .map(|e| ("the party buff row".to_owned(), e)),
        );
        out
    };
    let parts = named(world);
    let mut icons = world.query::<(Entity, &AuraIcon)>();
    let icons: Vec<(String, Entity)> = icons
        .iter(world)
        .map(|(entity, icon)| (format!("{} on {:?}", icon.aura, icon.unit), entity))
        .collect();
    let mut problems = Vec::new();
    let mut placed = Vec::new();
    let mut frames = 0;
    for (name, entity) in parts.iter().chain(&icons) {
        let Some((min, max)) = bounds_of(world, *entity) else {
            continue;
        };
        if min.x < -EPSILON
            || min.y < -EPSILON
            || max.x > screen.x + EPSILON
            || max.y > screen.y + EPSILON
        {
            problems.push(format!("{name} is off the screen: {min} to {max}"));
        }
        if parts.iter().any(|(_, part)| part == entity) {
            frames += usize::from(name.ends_with("frame"));
            placed.push((name.clone(), min, max));
        }
    }
    for (at, (a, a_min, a_max)) in placed.iter().enumerate() {
        for (b, b_min, b_max) in &placed[at + 1..] {
            let apart = a_max.x <= b_min.x + EPSILON
                || b_max.x <= a_min.x + EPSILON
                || a_max.y <= b_min.y + EPSILON
                || b_max.y <= a_min.y + EPSILON;
            let pair = |x: &str, y: &str| a == x && b == y || a == y && b == x;
            let over_the_top = |upper: &str| {
                let (top, under) = if a == upper {
                    (a_min.y, b_min.y)
                } else {
                    (b_min.y, a_min.y)
                };
                top < under
            };
            let excused = allowed
                .iter()
                .any(|(upper, lower)| pair(upper, lower) && over_the_top(upper));
            if !apart && !excused {
                problems.push(format!(
                    "{a} ({a_min} to {a_max}) and {b} ({b_min} to {b_max}) overlap"
                ));
            }
        }
    }
    (problems, frames)
}

// [PRES-047] [PRES-061] [PRES-117] Into the first fight of the seeded Ragefire Chasm run, at the small
// window and the largest UI scale and at the large window and the smallest, every frame, aura icon, the
// ticker panel and the run controls are on the screen, and no two of the frames, the party buff row, the
// panel and the controls overlap, except the row over the panel's top edge at the small window. Measured through the fight's first seconds, as auras come and go.
#[test]
fn the_hud_fits_and_nothing_overlaps() {
    hud_fits(Theme::Flat);
}

// [PRES-128] [PRES-047] [PRES-061] issue #36: the same in the Native theme, the party frames fitted to
// the party column and the enemy frames to the enemy column: at the small window the party frames
// shrink (and a big pack would), at the large one they are the client's size. The same one overlap
// allowed.
#[test]
fn the_native_hud_fits_and_nothing_overlaps() {
    hud_fits(Theme::Native);
}

/// The app on a window, in `look`: Native with the stand-in client skin, Flat without one.
fn themed_on_a_window(width: u32, height: u32, scale: f32, look: Theme) -> App {
    let mut app = on_a_window(width, height, scale);
    if look == Theme::Native {
        let skin = super::skin::skin(&mut app);
        app.insert_resource(skin);
    }
    app
}

/// [`the_hud_fits_and_nothing_overlaps`]'s body in `look`.
fn hud_fits(look: Theme) {
    // At the small window and the largest scale the party buff row reaches into the ticker panel's top
    // edge and is drawn over it; the owner allowed that one overlap (answer C on issue #13). The row
    // must still start above the panel.
    let row_over_panel: &[(&str, &str)] = &[("the party buff row", "the ticker panel")];
    for (width, height, scale, allowed) in [
        (1280, 720, theme::UI_SCALE_MAX, row_over_panel),
        (2560, 1440, theme::UI_SCALE_MIN, &[]),
    ] {
        let mut app = themed_on_a_window(width, height, scale, look);
        let (measured, icons) = fight_fits(&mut app, (width, height, scale), allowed, look);
        eprintln!(
            "{look:?} {width}x{height} at {scale}: {measured} measures, {icons} aura icons seen"
        );
    }
}

/// Into the seeded run's first fight on `app`'s window (`width` × `height` at `scale`) in `look`, and
/// through its first seconds: every measure finds the HUD on the screen and nothing overlapping but
/// `allowed`. Hands back how many measures and aura icons it saw.
fn fight_fits(
    app: &mut App,
    (width, height, scale): (u32, u32, f32),
    allowed: &[(&str, &str)],
    look: Theme,
) -> (usize, usize) {
    let mut issued = Issued::default();
    into_a_run(app, &mut issued);
    assert_eq!(app.world().resource::<ActiveTheme>().0, look);
    // The panel measured is the one drawn in `look`: in Native the chat frame (issue #37).
    {
        let world = app.world_mut();
        let built = world
            .query_filtered::<&PanelLook, With<TickerPanel>>()
            .single(world)
            .expect("one ticker panel")
            .0;
        assert_eq!(built, look, "the ticker panel's look");
    }
    until(app, "a fight's frames", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk && !shown.enemies.is_empty())
    });
    let (mut measured, mut icons, mut hotbar) = (0, 0, 0);
    for step in 0..400 {
        app.update();
        if step % 10 != 0 {
            continue;
        }
        let fight = app
            .world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk);
        if !fight {
            break;
        }
        let (problems, frames) = hud_layout_problems(app, width, height, allowed);
        assert!(
            problems.is_empty(),
            "{width}x{height} at {scale}:\n{}",
            problems.join("\n")
        );
        assert!(frames >= 2, "{width}x{height}: {frames} frames laid out");
        icons += find::<AuraIcon>(app).len();
        // [PRES-140] Each party frame's hotbar is drawn, every button on the screen.
        let buttons = find::<HotbarButton>(app);
        for button in &buttons {
            let (min, max) = bounds_of(app.world_mut(), *button).expect("a laid-out button");
            assert!(
                min.x >= -EPSILON
                    && min.y >= -EPSILON
                    && max.x <= width as f32 + EPSILON
                    && max.y <= height as f32 + EPSILON,
                "a hotbar button is off the screen: {min} to {max}"
            );
        }
        hotbar = hotbar.max(buttons.len());
        measured += 1;
    }
    assert!(measured >= 5, "{width}x{height}: {measured} measures");
    assert!(
        hotbar >= 2 * 5,
        "{look:?} {width}x{height}: {hotbar} hotbar buttons"
    );
    // [PRES-140] issue #69: on the walk after the fight the hotbar stands too, as many buttons, every
    // one on the screen and nothing overlapping.
    until(app, "the walk after the fight", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| shown.walk && !shown.party.is_empty())
    });
    for _ in 0..3 {
        app.update();
    }
    let (problems, _) = hud_layout_problems(app, width, height, allowed);
    assert!(
        problems.is_empty(),
        "on the walk, {width}x{height} at {scale}:\n{}",
        problems.join("\n")
    );
    let buttons = find::<HotbarButton>(app);
    assert!(
        buttons.len() >= 2 * 5,
        "{look:?} {width}x{height}: {} hotbar buttons on the walk",
        buttons.len()
    );
    for button in &buttons {
        let (min, max) = bounds_of(app.world_mut(), *button).expect("a laid-out button");
        assert!(
            min.x >= -EPSILON
                && min.y >= -EPSILON
                && max.x <= width as f32 + EPSILON
                && max.y <= height as f32 + EPSILON,
            "a walk hotbar button is off the screen: {min} to {max}"
        );
    }
    (measured, icons)
}

/// Each hotbar button's (entity, scale, angle) as drawn now.
fn button_pops(app: &mut App) -> Vec<(Entity, f32, f32)> {
    let world = app.world_mut();
    world
        .query_filtered::<(Entity, &UiTransform), With<HotbarButton>>()
        .iter(world)
        .map(|(entity, transform)| (entity, transform.scale.x, transform.rotation.as_radians()))
        .collect()
}

// [PRES-141] issue #70 In the seeded Ragefire Chasm run's first fight, a hero's use of an ability on
// its hotbar pops that button: its transform grows (never past HOTBAR_POP_SCALE) and wobbles about its
// centre, and with real time it settles back to the identity transform.
#[test]
fn a_used_ability_pops_its_hotbar_button() {
    let mut app = app();
    into_a_fight(&mut app);
    assert!(
        !find::<HotbarButton>(&mut app).is_empty(),
        "the fight shows hotbar buttons"
    );
    let mut popped = None;
    for _ in 0..4_000 {
        app.update();
        let pops = button_pops(&mut app);
        for &(_, scale, angle) in &pops {
            assert!(
                (1.0 - 1e-4..=theme::HOTBAR_POP_SCALE + 1e-4).contains(&scale),
                "a button's scale {scale} is outside [1, HOTBAR_POP_SCALE]"
            );
            assert!(
                angle.abs() <= theme::HOTBAR_SHAKE_DEG.to_radians() + 1e-4,
                "a button wobbles {angle} rad, past HOTBAR_SHAKE_DEG"
            );
        }
        if let Some(&(entity, ..)) = pops.iter().find(|(_, scale, _)| *scale > 1.0 + 1e-3) {
            popped = Some(entity);
            break;
        }
    }
    let button = popped.expect("no hotbar button popped in the fight");
    let z = |app: &App| app.world().get::<ZIndex>(button).copied();
    assert_eq!(
        z(&app),
        Some(ZIndex(1)),
        "a popped button draws over its neighbours"
    );
    // Back at rest within the pop's real time, unless the hero used it again: a restarted pop is fine,
    // so wait (boundedly) for a frame where it is at rest.
    let mut rested = false;
    for _ in 0..400 {
        app.update();
        let Some(transform) = app.world().get::<UiTransform>(button) else {
            // The fight ended and its row went with it; nothing left popping.
            rested = true;
            break;
        };
        if *transform == UiTransform::IDENTITY {
            assert_eq!(
                z(&app),
                Some(ZIndex(0)),
                "a button at rest is back on its layer"
            );
            rested = true;
            break;
        }
    }
    assert!(rested, "the popped button never came back to rest");
}

// [PRES-117] [PRES-047] issue #13 In the seeded Ragefire Chasm run's first fight, the party's shared
// untimed buffs (the priest's Power Word: Fortitude) show once, in the party buff row under the party
// frames, headed Party Buffs: one row icon per row aura, none of them on a party frame, the heading
// over the row, heading and row under the last party frame and drawn over the ticker panel.
#[test]
fn party_buffs_show_once_under_the_party_frames() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);
    until(&mut app, "the party buff row filled in a fight", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk && !shown.party_auras.is_empty())
    });
    // A frame for the icons to be made and laid out.
    app.update();
    app.update();
    let world = app.world_mut();
    let shown = world.resource::<Hud>().shown().cloned().expect("a fight");
    assert!(!shown.walk, "still in the fight");
    let row: Vec<String> = shown
        .party_auras
        .iter()
        .map(|aura| aura.aura.clone())
        .collect();
    assert!(
        row.len() < theme::HUD_PARTY_AURAS_PER_ROW * theme::HUD_AURA_ROWS,
        "no fold in the seeded run: {row:?}"
    );

    let mut icons = world.query::<&AuraIcon>();
    let mut in_row: Vec<String> = icons
        .iter(world)
        .filter(|icon| icon.unit.is_none())
        .map(|icon| icon.aura.clone())
        .collect();
    in_row.sort();
    let mut want = row.clone();
    want.sort();
    assert_eq!(in_row, want, "one row icon per party buff");
    let party: Vec<_> = shown.party.iter().map(|frame| frame.unit).collect();
    for icon in icons.iter(world) {
        if let Some(unit) = icon.unit
            && party.contains(&unit)
        {
            assert!(
                !row.contains(&icon.aura),
                "{} also beside {unit:?}'s frame",
                icon.aura
            );
        }
    }
    let mut frames = world.query::<&UnitFrameNode>();
    for frame in frames.iter(world) {
        if frame.0.team == Team::Party {
            assert!(
                frame.0.auras.iter().all(|aura| !row.contains(&aura.aura)),
                "{} still holds a row aura",
                frame.0.name
            );
        }
    }

    let mut rows = world.query_filtered::<(Entity, &ChildOf, &Children), With<PartyAuraRow>>();
    let (row_node, row_parent, row_children) = rows.single(world).expect("one party buff row");
    let row_parent = row_parent.parent();
    let row_children: Vec<Entity> = row_children.iter().collect();
    let mut buff_frames = world.query_filtered::<(Entity, &Children), With<PartyBuffFrame>>();
    let (frame_node, frame_children) = buff_frames.single(world).expect("one party buff frame");
    let frame_children: Vec<Entity> = frame_children.iter().collect();
    assert_eq!(
        row_parent, frame_node,
        "the row sits in the party buff frame"
    );
    // The row holds the icons.
    let mut row_icons = world.query::<(Entity, &AuraIcon)>();
    let row_icons: Vec<Entity> = row_icons
        .iter(world)
        .filter(|(_, icon)| icon.unit.is_none())
        .map(|(entity, _)| entity)
        .collect();
    assert!(
        row_icons.iter().all(|icon| row_children.contains(icon)),
        "the row icons are the row's children"
    );
    // The heading reads "Party Buffs" and is laid out above the row.
    let heading = frame_children
        .iter()
        .copied()
        .find(|&child| {
            world
                .get::<Text>(child)
                .is_some_and(|text| text.0 == PARTY_BUFFS_LABEL)
        })
        .expect("the party buff frame holds its heading");
    let (_, heading_max) = bounds_of(world, heading).expect("the heading is laid out");
    let (row_top, _) = bounds_of(world, row_node).expect("the row is laid out");
    assert!(
        heading_max.y <= row_top.y + EPSILON,
        "the heading's bottom {} is above the row's top {}",
        heading_max.y,
        row_top.y
    );
    let (row_min, _) = bounds_of(world, frame_node).expect("the party buff frame is laid out");
    let mut party_frames = world.query::<(Entity, &UnitFrameNode)>();
    let bottom = party_frames
        .iter(world)
        .filter(|(_, frame)| frame.0.team == Team::Party)
        .filter_map(|(entity, _)| bounds_of(world, entity))
        .map(|(_, max)| max.y)
        .fold(f32::MIN, f32::max);
    assert!(bottom > f32::MIN, "party frames laid out");
    assert!(
        row_min.y >= bottom - EPSILON,
        "the row's top {} is under the last party frame's bottom {bottom}",
        row_min.y
    );
    // Drawn over the ticker panel, where a small window brings the two together (answer C on #13).
    let stack = |world: &mut World, entity: Entity| {
        world
            .get::<ComputedNode>(entity)
            .expect("laid out")
            .stack_index()
    };
    let mut panels = world.query_filtered::<Entity, With<TickerPanel>>();
    let panel = panels.single(world).expect("one ticker panel");
    let (row_stack, panel_stack) = (stack(world, frame_node), stack(world, panel));
    assert!(
        row_stack > panel_stack,
        "the row ({row_stack}) is drawn over the ticker panel ({panel_stack})"
    );
    eprintln!("party buff row: {row:?}, top {} under {bottom}", row_min.y);
}

// [PRES-047] The HUD wears none of the client's frame textures: no node under a column has a `Skin`.
#[test]
fn no_hud_node_wears_a_skin() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);
    until(&mut app, "a fight's frames", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk && !shown.enemies.is_empty())
    });
    for _ in 0..40 {
        app.update();
    }
    let world = app.world_mut();
    let columns: Vec<Entity> = world
        .query_filtered::<Entity, With<HudColumn>>()
        .iter(world)
        .collect();
    let mut skinned = world.query::<(Entity, &Skin)>();
    let mut under = 0;
    for (entity, skin) in skinned.iter(world) {
        let mut up = Some(entity);
        while let Some(at) = up {
            assert!(
                !columns.contains(&at),
                "{entity} under a HUD column wears {skin:?}"
            );
            up = world.get::<ChildOf>(at).map(ChildOf::parent);
        }
        under += 1;
    }
    let mut frames = world.query::<&UnitFrameNode>();
    assert!(frames.iter(world).count() >= 2, "frames to look under");
    eprintln!("{under} skinned nodes elsewhere");
}

/// Every node under `root`, `root` too.
fn under(world: &World, root: Entity) -> Vec<Entity> {
    let mut out = vec![root];
    let mut at = 0;
    while at < out.len() {
        if let Some(children) = world.get::<Children>(out[at]) {
            out.extend(children.iter());
        }
        at += 1;
    }
    out
}

/// The app with a client to read (the stand-in skin) and the preference at its default, Native.
fn native_app() -> App {
    let mut app = app();
    let skin = super::skin::skin(&mut app);
    app.insert_resource(skin);
    assert_eq!(app.world().resource::<Prefs>().theme, Theme::Native);
    app
}

/// Into the seeded run's first fight, a few frames on so the frames are made and dressed.
fn into_a_fight(app: &mut App) {
    let mut issued = Issued::default();
    into_a_run(app, &mut issued);
    until(app, "a fight's frames", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk && !shown.enemies.is_empty())
    });
    for _ in 0..6 {
        app.update();
    }
}

/// How the party frames stand: for each, whether it wears the party frame art (and is dressed in it),
/// has a Native portrait, and has an XP strip.
fn party_frames(app: &mut App) -> Vec<(String, bool, bool, bool)> {
    let world = app.world_mut();
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let party: Vec<(Entity, String)> = frames
        .iter(world)
        .filter(|(_, frame)| frame.0.team == Team::Party)
        .map(|(entity, frame)| (entity, frame.0.name.clone()))
        .collect();
    party
        .into_iter()
        .map(|(root, name)| {
            let nodes = under(world, root);
            let art = nodes.iter().any(|&node| {
                world.get::<Skin>(node) == Some(&Skin::Art(Part::PartyFrame))
                    && world.get::<Dressed>(node).is_some()
            });
            let face = nodes
                .iter()
                .any(|&node| world.get::<NativePortrait>(node).is_some());
            let xp = nodes
                .iter()
                .any(|&node| world.get::<FrameBar>(node) == Some(&FrameBar::Xp));
            (name, art, face, xp)
        })
        .collect()
}

/// Every frame node holds what the HUD worked out from the sim's view, and its health and resource bars
/// are going where the frame says (`[PRES-040]`), in either theme.
fn frames_follow_the_view(app: &mut App) -> usize {
    let world = app.world_mut();
    let shown = world.resource::<Hud>().shown().cloned().expect("a fight");
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let frames: Vec<(Entity, UnitFrame)> = frames
        .iter(world)
        .map(|(entity, node)| (entity, node.0.clone()))
        .collect();
    let mut bars = 0;
    for (root, frame) in &frames {
        let model = shown
            .all()
            .find(|other| other.unit == frame.unit)
            .expect("in the HUD");
        assert_eq!(frame, model, "the node holds what the HUD worked out");
        for node in under(world, *root) {
            let (Some(kind), Some(bar)) = (world.get::<FrameBar>(node), world.get::<Bar>(node))
            else {
                continue;
            };
            let want = match kind {
                FrameBar::Hp => fraction(frame.hp as f32, frame.hp_max),
                FrameBar::Resource => fraction(frame.resource_now as f32, frame.resource_max),
                FrameBar::Xp => frame.xp.unwrap_or(0.0),
                FrameBar::Cast => frame.cast.as_ref().map_or(0.0, |cast| cast.fraction),
            };
            assert_eq!(bar.target(), want, "{kind:?} of {}", frame.name);
            bars += 1;
        }
    }
    bars
}

// [PRES-128] issue #36: with a client and the Native theme, every party frame wears the client's party
// frame (dressed in it), has a portrait and no XP strip; every enemy frame's cast bar has the client's
// spark (a party frame has none, round 3), and no aura icon has a sweep.
#[test]
fn native_party_frames_wear_the_party_frame() {
    let mut app = native_app();
    into_a_fight(&mut app);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Native);
    let party = party_frames(&mut app);
    assert_eq!(party.len(), 5, "{party:?}");
    for (name, art, face, xp) in &party {
        assert!(*art, "{name}'s frame wears UI-PartyFrame");
        assert!(*face, "{name}'s frame has a portrait");
        assert!(!*xp, "{name}'s frame has no XP strip");
    }
    let world = app.world_mut();
    let enemies = world
        .query::<&UnitFrameNode>()
        .iter(world)
        .filter(|frame| frame.0.team == Team::Enemy)
        .count();
    let sparks = world
        .query_filtered::<Entity, With<CastSparkNode>>()
        .iter(world)
        .count();
    // Issue #36 round 3: a Native party frame has no cast bar.
    assert_eq!(sparks, enemies, "a client cast bar under every enemy frame");
    let sweeps = world
        .query_filtered::<Entity, With<AuraSweep>>()
        .iter(world)
        .count();
    assert_eq!(sweeps, 0, "a Native aura icon has no sweep");
    let mut nodes = world.query::<&UnitFrameNode>();
    assert!(
        nodes.iter(world).any(|frame| frame.0.team == Team::Enemy),
        "enemy frames stand"
    );
    let bars = frames_follow_the_view(&mut app);
    assert!(bars >= 10, "{bars} bars checked");
}

/// Every party frame on screen holds one [`NativeSpecIcon`] showing its frame's spec icon, laid out
/// wholly left of its portrait and level with it, with the spec's line on hover (issue #41). Hands back
/// how many frames it checked.
fn spec_icons_sit_left_of_the_portraits(app: &mut App) -> usize {
    let world = app.world_mut();
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let party: Vec<(Entity, UnitFrame)> = frames
        .iter(world)
        .filter(|(_, frame)| frame.0.team == Team::Party)
        .map(|(entity, frame)| (entity, frame.0.clone()))
        .collect();
    for (root, frame) in &party {
        let name = &frame.name;
        let spec = frame
            .spec
            .clone()
            .unwrap_or_else(|| panic!("{name}: a spec"));
        let path = spec
            .icon
            .clone()
            .unwrap_or_else(|| panic!("{name}: a spec icon"));
        let nodes = under(world, *root);
        let icons: Vec<Entity> = nodes
            .iter()
            .copied()
            .filter(|&node| world.get::<NativeSpecIcon>(node).is_some())
            .collect();
        assert_eq!(icons.len(), 1, "{name}: one spec icon");
        let icon = icons[0];
        let shown = &world.get::<Portrait>(icon).expect("a picture").source;
        assert!(
            matches!(shown, PortraitSource::Icon(at) if at.0 == path),
            "{name}: {shown:?} against {path}"
        );
        let tip = world
            .get::<ChildOf>(icon)
            .and_then(|parent| world.get::<Tooltip>(parent.parent()))
            .unwrap_or_else(|| panic!("{name}: a hover"));
        assert_eq!(tip.text(), vec![spec.line.clone()], "{name}");
        let face = nodes
            .iter()
            .copied()
            .find(|&node| world.get::<NativePortrait>(node).is_some())
            .unwrap_or_else(|| panic!("{name}: a portrait"));
        let (icon_min, icon_max) = bounds_of(world, icon).expect("the icon laid out");
        let (face_min, face_max) = bounds_of(world, face).expect("the portrait laid out");
        assert!(
            icon_max.x <= face_min.x + EPSILON,
            "{name}: icon {icon_min}..{icon_max} left of portrait {face_min}..{face_max}"
        );
        let icon_mid = (icon_min.y + icon_max.y) / 2.0;
        let face_mid = (face_min.y + face_max.y) / 2.0;
        assert!(
            (icon_mid - face_mid).abs() <= EPSILON,
            "{name}: icon centre {icon_mid} level with portrait centre {face_mid}"
        );
    }
    party.len()
}

// [PRES-128] issue #41: in Native, each party frame shows its hero's spec icon left of the portrait,
// level with it, the spec and class on hover: on the walk's frames and on a fight's.
#[test]
fn a_native_party_frame_shows_the_spec_icon_left_of_the_portrait() {
    let mut app = native_app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);
    until(&mut app, "the walk's frames", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| shown.walk && !shown.party.is_empty())
    });
    for _ in 0..6 {
        app.update();
    }
    assert_eq!(
        spec_icons_sit_left_of_the_portraits(&mut app),
        5,
        "on the walk"
    );
    until(&mut app, "a fight's frames", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk && !shown.enemies.is_empty())
    });
    for _ in 0..6 {
        app.update();
    }
    assert_eq!(
        spec_icons_sit_left_of_the_portraits(&mut app),
        5,
        "in a fight"
    );
}

/// Each frame root's team, and how many cast bars and client cast sparks stand under it.
fn cast_bars_by_frame(app: &mut App) -> Vec<(Team, String, usize, usize)> {
    let world = app.world_mut();
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let roots: Vec<(Entity, Team, String)> = frames
        .iter(world)
        .map(|(entity, node)| (entity, node.0.team, node.0.name.clone()))
        .collect();
    roots
        .into_iter()
        .map(|(root, team, name)| {
            let nodes = under(world, root);
            let bars = nodes
                .iter()
                .filter(|&&node| world.get::<FrameBar>(node) == Some(&FrameBar::Cast))
                .count();
            let sparks = nodes
                .iter()
                .filter(|&&node| world.get::<CastSparkNode>(node).is_some())
                .count();
            (team, name, bars, sparks)
        })
        .collect()
}

// [PRES-128] issue #36 round 3: with a client and the Native theme, a party frame has no cast bar,
// even while its hero casts, and every enemy frame keeps the client's; back in Flat every party frame
// has its cast bar again.
#[test]
fn native_party_frames_have_no_cast_bar() {
    let mut app = native_app();
    into_a_fight(&mut app);
    let mut casting = None;
    for _ in 0..2000 {
        let world = app.world_mut();
        let mut frames = world.query::<&UnitFrameNode>();
        casting = frames
            .iter(world)
            .find(|node| node.0.team == Team::Party && node.0.cast.is_some())
            .map(|node| node.0.name.clone());
        if casting.is_some() {
            break;
        }
        app.update();
    }
    let casting = casting.expect("a party member casts within 2000 updates");
    let frames = cast_bars_by_frame(&mut app);
    assert!(
        frames.iter().any(|(team, ..)| *team == Team::Enemy),
        "enemy frames stand while {casting} casts: {frames:?}"
    );
    for (team, name, bars, sparks) in &frames {
        match team {
            Team::Party => assert_eq!(
                (*bars, *sparks),
                (0, 0),
                "{name}'s Native party frame has no cast bar ({casting} casting)"
            ),
            Team::Enemy => assert_eq!(
                (*bars, *sparks),
                (1, 1),
                "{name}'s Native enemy frame keeps the client's cast bar"
            ),
        }
    }

    app.world_mut().resource_mut::<Prefs>().theme = Theme::Flat;
    app.update();
    app.update();
    let frames = cast_bars_by_frame(&mut app);
    let party: Vec<_> = frames
        .iter()
        .filter(|(team, ..)| *team == Team::Party)
        .collect();
    assert_eq!(party.len(), 5, "{frames:?}");
    for (_, name, bars, sparks) in party {
        assert_eq!(
            (*bars, *sparks),
            (1, 0),
            "{name}'s Flat frame has its cast bar"
        );
    }
}

// [PRES-128] [PRES-040] issue #36: mid-fight, setting the theme to Flat remakes the party frames Flat
// (no client art, an XP strip back) on the next frames, and Native again remakes them in the client's
// art; the fight goes on, and the frames still say what the sim's view says.
#[test]
fn the_theme_switches_the_hud_live() {
    let mut app = native_app();
    into_a_fight(&mut app);
    let native = |party: &[(String, bool, bool, bool)]| {
        !party.is_empty() && party.iter().all(|(_, art, face, xp)| *art && *face && !*xp)
    };
    assert!(native(&party_frames(&mut app)));
    let tick = session(&app).now().0;

    app.world_mut().resource_mut::<Prefs>().theme = Theme::Flat;
    app.update();
    app.update();
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Flat);
    let party = party_frames(&mut app);
    assert_eq!(party.len(), 5, "{party:?}");
    for (name, art, face, xp) in &party {
        assert!(!*art && !*face, "{name}'s frame is Flat");
        assert!(*xp, "{name}'s frame has its XP strip back");
    }
    assert!(frames_follow_the_view(&mut app) >= 10);
    {
        let world = app.world_mut();
        assert_eq!(
            world
                .query_filtered::<Entity, With<CastSparkNode>>()
                .iter(world)
                .count(),
            0,
            "no client cast bar in Flat"
        );
    }

    app.world_mut().resource_mut::<Prefs>().theme = Theme::Native;
    for _ in 0..4 {
        app.update();
    }
    assert!(native(&party_frames(&mut app)), "Native again");
    assert!(frames_follow_the_view(&mut app) >= 10);
    let fight = app
        .world()
        .resource::<Hud>()
        .shown()
        .is_some_and(|shown| !shown.walk);
    assert!(fight, "the fight goes on");
    assert!(session(&app).now().0 > tick, "the sim went on");
}

// [PRES-128] [ARCH-031] issue #36: on the stub, which reads no client, the preference Native still
// draws the Flat HUD: no client art, the XP strips, the sweeps' Flat icons.
#[test]
fn without_a_client_native_draws_flat() {
    let mut app = app();
    into_a_fight(&mut app);
    assert_eq!(app.world().resource::<Prefs>().theme, Theme::Native);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Flat);
    let party = party_frames(&mut app);
    assert_eq!(party.len(), 5);
    assert!(
        party
            .iter()
            .all(|(_, art, face, xp)| !*art && !*face && *xp),
        "{party:?}"
    );
}

/// The size a Native party frame's art is laid out to, for each party frame.
fn party_art_sizes(app: &mut App) -> Vec<Vec2> {
    let world = app.world_mut();
    let mut arts = world.query::<(&Skin, &ComputedNode)>();
    arts.iter(world)
        .filter(|(skin, _)| **skin == Skin::Art(Part::PartyFrame))
        .map(|(_, node)| node.size())
        .collect()
}

// [PRES-128] issue #36 rev 2: Native at 2560x1440 x 0.75, then the window shrinks to 1280x720 at UI
// scale 1.5 mid-fight: the party frames are made again smaller, fitted to the new party column, and
// still say what the sim's view says.
#[test]
fn the_native_party_frames_follow_a_window_resize() {
    let mut app = themed_on_a_window(2560, 1440, theme::UI_SCALE_MIN, Theme::Native);
    into_a_fight(&mut app);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Native);
    let before = party_art_sizes(&mut app);
    assert_eq!(before.len(), 5, "{before:?}");
    {
        let world = app.world_mut();
        let mut windows = world.query::<&mut Window>();
        let mut window = windows.single_mut(world).expect("the window");
        window.resolution.set(1280.0, 720.0);
    }
    app.insert_resource(UiScale(theme::UI_SCALE_MAX));
    app.update();
    app.update();
    let after = party_art_sizes(&mut app);
    assert_eq!(after.len(), 5, "{after:?}");
    // Physical pixels: the art is the client's 128 wide times the UI scale before, less than its
    // 128 times the new UI scale after.
    for size in &before {
        let full = theme::NATIVE_PARTY_ART.x * theme::UI_SCALE_MIN;
        assert!((size.x - full).abs() < 1.0, "full size before: {size}");
    }
    for size in &after {
        let full = theme::NATIVE_PARTY_ART.x * theme::UI_SCALE_MAX;
        assert!(size.x < full - 1.0, "fitted after: {size} against {full}");
        assert!(size.x >= full * theme::PARTY_SCALE_MIN - 1.0, "{size}");
    }
    assert!(frames_follow_the_view(&mut app) >= 10);
}

/// How the enemy frames stand: for each, its name, whether any client target frame art is under it,
/// whether it has a portrait, and its words.
fn enemy_frames(app: &mut App) -> Vec<(String, bool, bool, Vec<String>)> {
    let world = app.world_mut();
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let enemies: Vec<(Entity, String)> = frames
        .iter(world)
        .filter(|(_, frame)| frame.0.team == Team::Enemy)
        .map(|(entity, frame)| (entity, frame.0.name.clone()))
        .collect();
    enemies
        .into_iter()
        .map(|(root, name)| {
            let nodes = under(world, root);
            let art = nodes.iter().any(|&node| {
                matches!(
                    world.get::<Skin>(node),
                    Some(Skin::Art(Part::TargetFrame | Part::TargetFrameElite))
                )
            });
            let face = nodes
                .iter()
                .any(|&node| world.get::<NativePortrait>(node).is_some());
            let words = nodes
                .iter()
                .filter_map(|&node| world.get::<Text>(node).map(|text| text.0.clone()))
                .collect();
            (name, art, face, words)
        })
        .collect()
}

// [PRES-128] issue #36 round 4: in Native, no enemy of the seeded Ragefire Chasm run's first fight
// (elites all) wears the client's target frame art or a portrait, each has its level in its words, and
// the frames still say what the sim's view says. The party frames keep their portraits.
#[test]
fn native_enemy_frames_wear_no_art_or_portrait() {
    let mut app = native_app();
    into_a_fight(&mut app);
    let shown = app
        .world()
        .resource::<Hud>()
        .shown()
        .cloned()
        .expect("a fight");
    let enemies = enemy_frames(&mut app);
    assert!(!enemies.is_empty());
    assert_eq!(enemies.len(), shown.enemies.len());
    for (name, art, face, words) in &enemies {
        let frame = shown
            .enemies
            .iter()
            .find(|frame| &frame.name == name)
            .expect("in the HUD");
        assert!(
            matches!(
                frame.classification,
                Some(Classification::Elite | Classification::Boss)
            ),
            "{name}: {frame:?}"
        );
        assert!(!art, "{name}'s frame wears no target art");
        assert!(!face, "{name}'s frame has no portrait");
        assert!(
            words.contains(&frame.level.to_string()),
            "{name}: {words:?}"
        );
    }
    assert!(frames_follow_the_view(&mut app) >= 10);
    let world = app.world_mut();
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let party: Vec<Entity> = frames
        .iter(world)
        .filter(|(_, frame)| frame.0.team == Team::Party)
        .map(|(entity, _)| entity)
        .collect();
    assert!(!party.is_empty());
    for root in party {
        let face = under(world, root)
            .iter()
            .any(|&node| world.get::<NativePortrait>(node).is_some());
        assert!(face, "a party frame keeps its portrait");
    }
}

// [PRES-128] issue #36 round 4: each Native enemy frame's level sits in a box joined to its name band's
// right end, as tall as the band and level with it, the level's words inside the box.
#[test]
fn the_enemy_level_is_joined_to_the_name_band() {
    let mut app = native_app();
    into_a_fight(&mut app);
    let world = app.world_mut();
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let enemies: Vec<(Entity, UnitFrame)> = frames
        .iter(world)
        .filter(|(_, frame)| frame.0.team == Team::Enemy)
        .map(|(entity, frame)| (entity, frame.0.clone()))
        .collect();
    assert!(!enemies.is_empty());
    for (root, frame) in enemies {
        let nodes = under(world, root);
        let level_box = nodes
            .iter()
            .copied()
            .find(|&node| world.get::<NativeLevel>(node).is_some())
            .unwrap_or_else(|| panic!("{}: a level box", frame.name));
        let band = nodes
            .iter()
            .copied()
            .find(|&node| world.get::<Skin>(node) == Some(&Skin::Art(Part::TargetNameBackground)))
            .unwrap_or_else(|| panic!("{}: a name band", frame.name));
        let (box_min, box_max) = bounds_of(world, level_box).expect("the level box is laid out");
        let (band_min, band_max) = bounds_of(world, band).expect("the band is laid out");
        let name = &frame.name;
        assert!(
            (box_min.x - band_max.x).abs() <= EPSILON,
            "{name}: box left {box_min} against band right {band_max}"
        );
        assert!(
            (box_min.y - band_min.y).abs() <= EPSILON,
            "{name}: tops {box_min} and {band_min}"
        );
        assert!(
            ((box_max.y - box_min.y) - (band_max.y - band_min.y)).abs() <= EPSILON,
            "{name}: the box as tall as the band"
        );
        let words: Vec<String> = under(world, level_box)
            .iter()
            .filter_map(|&node| world.get::<Text>(node).map(|text| text.0.clone()))
            .collect();
        assert_eq!(words, vec![frame.level.to_string()], "{name}");
    }
}

// [PRES-128] issue #36 round 5: each Native enemy frame has a thin black edge round its backing (the
// name band and both bars) and round its level box, drawn inside them and on top of them.
#[test]
fn native_enemy_frames_have_a_thin_edge() {
    let mut app = native_app();
    into_a_fight(&mut app);
    let world = app.world_mut();
    let mut frames = world.query::<(Entity, &UnitFrameNode)>();
    let enemies: Vec<(Entity, UnitFrame)> = frames
        .iter(world)
        .filter(|(_, frame)| frame.0.team == Team::Enemy)
        .map(|(entity, frame)| (entity, frame.0.clone()))
        .collect();
    assert!(!enemies.is_empty());
    let tall = theme::NATIVE_TARGET_BACKING.y / theme::NATIVE_TARGET_NAME_BAND.y;
    for (root, frame) in enemies {
        let name = &frame.name;
        let nodes = under(world, root);
        let edges: Vec<Entity> = nodes
            .iter()
            .copied()
            .filter(|&node| world.get::<NativeEdge>(node).is_some())
            .collect();
        assert_eq!(edges.len(), 2, "{name}: two edges");
        let level_box = nodes
            .iter()
            .copied()
            .find(|&node| world.get::<NativeLevel>(node).is_some())
            .unwrap_or_else(|| panic!("{name}: a level box"));
        let band = nodes
            .iter()
            .copied()
            .find(|&node| world.get::<Skin>(node) == Some(&Skin::Art(Part::TargetNameBackground)))
            .unwrap_or_else(|| panic!("{name}: a name band"));
        let (band_min, band_max) = bounds_of(world, band).expect("the band is laid out");
        let (box_min, box_max) = bounds_of(world, level_box).expect("the level box is laid out");
        let boxes: Vec<(Vec2, Vec2)> = edges
            .iter()
            .map(|&edge| bounds_of(world, edge).expect("an edge is laid out"))
            .collect();
        let near = |a: Vec2, b: Vec2| (a - b).abs().max_element() <= EPSILON;
        let backing_max = Vec2::new(band_max.x, band_min.y + (band_max.y - band_min.y) * tall);
        assert!(
            boxes
                .iter()
                .any(|&(min, max)| near(min, band_min) && near(max, backing_max)),
            "{name}: an edge round the backing {band_min}..{backing_max}, edges {boxes:?}"
        );
        assert!(
            boxes
                .iter()
                .any(|&(min, max)| near(min, box_min) && near(max, box_max)),
            "{name}: an edge round the level box {box_min}..{box_max}, edges {boxes:?}"
        );
        for &edge in &edges {
            let colour = world.get::<BorderColor>(edge).expect("an edge colour");
            assert_eq!(
                colour.top,
                theme::HUD_EDGE,
                "{name}: the Flat HUD's edge colour"
            );
            let width = world.get::<Node>(edge).expect("a node").border.left;
            assert!(
                matches!(width, Val::Px(w) if w >= 1.0),
                "{name}: an edge at least 1 px, got {width:?}"
            );
            let parent = world.get::<ChildOf>(edge).expect("a parent").parent();
            let siblings: Vec<Entity> = world
                .get::<Children>(parent)
                .expect("children")
                .iter()
                .collect();
            let at = |node: Entity| siblings.iter().position(|&e| e == node);
            let mine = at(edge).expect("the edge among its parent's children");
            for (what, other) in [("band", band), ("level box", level_box)] {
                let theirs = at(other).unwrap_or_else(|| panic!("{name}: the {what} beside it"));
                assert!(mine > theirs, "{name}: the edge drawn over the {what}");
            }
        }
    }
}

/// A copy of the base content pack in a fresh directory named for `name`, with the Ragefire Chasm
/// run's first pack four Ragefire Troggs, ranked normal: the largest pack content has, at the start of
/// the seeded test run (no normal creature is in the base content).
fn four_troggs(name: &str) -> std::path::PathBuf {
    fn copy(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).expect("a directory");
        for entry in std::fs::read_dir(from).expect("the pack") {
            let entry = entry.expect("an entry");
            let path = entry.path();
            if path.is_dir() {
                copy(&path, &to.join(entry.file_name()));
            } else {
                std::fs::copy(&path, to.join(entry.file_name())).expect("a copy");
            }
        }
    }
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let dir = std::env::temp_dir().join(format!("idle-hud-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy(&base, &dir);
    let edit = |file: &str, change: &dyn Fn(&mut serde_json::Value)| {
        let path = dir.join(file);
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("the file")).expect("json");
        change(&mut json);
        std::fs::write(&path, serde_json::to_string_pretty(&json).expect("json")).expect("written");
    };
    edit("dungeons/ragefire_chasm/packs.json", &|json| {
        let trogg = serde_json::json!({ "creature": "creature:ragefire_trogg" });
        json["items"][0]["units"] = serde_json::json!([trogg, trogg, trogg, trogg]);
    });
    edit("generated/creatures/ragefire_chasm.json", &|json| {
        for creature in json["items"].as_array_mut().expect("creatures") {
            if creature["id"] == "creature:ragefire_trogg" {
                creature["classification"] = serde_json::json!("normal");
            }
        }
    });
    dir
}

/// Into the seeded run's fight with [`four_troggs`]' four-pack, a few frames on.
fn into_four_troggs(app: &mut App) {
    let mut issued = Issued::default();
    into_a_run(app, &mut issued);
    until(app, "the four-pack's frames", |app| {
        app.world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk && shown.enemies.len() == 4)
    });
    for _ in 0..6 {
        app.update();
    }
}

// [PRES-128] [PRES-047] issue #36 D1 (a), round 4: four enemies, the most a pack in content has
// (Shadowfang Keep's), in the smallest window (1280x720 at UI scale 1.5) in Native: without the target
// art their frames fit the enemy column at full size, and the HUD is on the screen with nothing
// overlapping but the party buff row over the panel's top edge, through the fight's first seconds.
#[test]
fn four_enemies_fit_in_the_smallest_window() {
    let (width, height, scale) = (1280, 720, theme::UI_SCALE_MAX);
    let mut app = on_a_window_with(width, height, scale, four_troggs("four"));
    let skin = super::skin::skin(&mut app);
    app.insert_resource(skin);
    let row_over_panel: &[(&str, &str)] = &[("the party buff row", "the ticker panel")];
    into_four_troggs(&mut app);
    let enemies = enemy_frames(&mut app);
    assert_eq!(enemies.len(), 4, "{enemies:?}");
    // Physical pixels: each enemy name band (only enemy frames have one) the client's 119 times the
    // UI scale.
    let bands: Vec<Vec2> = {
        let world = app.world_mut();
        let mut bands = world.query::<(&Skin, &ComputedNode)>();
        bands
            .iter(world)
            .filter(|(skin, _)| **skin == Skin::Art(Part::TargetNameBackground))
            .map(|(_, node)| node.size())
            .collect()
    };
    assert_eq!(bands.len(), 4, "{bands:?}");
    let full = theme::NATIVE_TARGET_NAME_BAND.x * scale;
    for size in &bands {
        assert!(
            (size.x - full).abs() <= 1.0,
            "full size: {size} against {full}"
        );
    }
    eprintln!("four enemy frames at {} of full size", bands[0].x / full);
    let mut measured = 0;
    for step in 0..200 {
        app.update();
        if step % 10 != 0 {
            continue;
        }
        let four = app
            .world()
            .resource::<Hud>()
            .shown()
            .is_some_and(|shown| !shown.walk && shown.enemies.len() == 4);
        if !four {
            break;
        }
        let (problems, frames) = hud_layout_problems(&mut app, width, height, row_over_panel);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
        assert!(frames >= 9, "{frames} frames laid out");
        measured += 1;
    }
    assert!(measured >= 3, "{measured} measures");
}
