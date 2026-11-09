//! The real app on the stub, walking or fighting, in one screenshot. `just walk-shot` and `just combat-shot`
//! save it, which is the stub screenshot spec 10 §8's owner checklist asks of a change to a scene.
//!
//! Flags: `--width W --height H`, `--dungeon ID`, `--shot PATH` (one screenshot, then exits), `--shot-at
//! SECS` (of the walk or the fight, on the clock), `--fight` (the first fight rather than the walk), `--choice`
//! (the first choice's overlay) or `--summary` (the run summary, its run-end choice waiting, at 4x with fights
//! skipped), `--menu`, `--creation` (hero creation's pickers and preview) or `--slate` (its starter trait),
//! `--hall` (the Guild Hall, fresh) or `--hall-cleared` (after one run of `--dungeon`), `--sheet` (the hero
//! sheet after that run, a bank item's tooltip showing), `--bank`, `--history` (those tabs after that run)
//! or `--candidates` (that tab after an offline hour more, its queue full), `--settings` (that tab after the
//! run, the first boon rule's preferences open), `--scale S` (the UI scale, 0.75 to 1.5), `--seed N`. It draws
//! to an image with no window at all, which needs an adapter but no compositor; on WSL that is llvmpipe.

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use idle_app::choice_ui::{ChoiceScreen, screen_of};
use idle_app::hub::HubTab;
use idle_app::hud::AuraIcon;
use idle_app::render::ActiveRenderer;
use idle_app::screens::Intent;
use idle_app::settings::PolicyEditor;
use idle_app::sheet::SheetButton;
use idle_app::ui::Tooltip;
use idle_app::{AppConfig, AppState, GamePlugin, RunState, Session};
use idle_render_stub::StubRenderer;
use idle_sim::Command;
use idle_sim::state::Speed;

/// Frames between asking for the screenshot and exiting, so it reaches the disk.
const FRAMES_TO_SAVE: u32 = 10;

#[derive(Resource, Clone)]
struct Options {
    width: u32,
    height: u32,
    dungeon: String,
    shot: PathBuf,
    shot_at: f32,
    stage: Target,
    seed: u64,
    /// A hub tab rather than the hall.
    tab: Option<HubTab>,
    /// An offline hour after the run, for a queue of candidates.
    offline: bool,
    /// `UiScale`, when not 1.
    scale: Option<f32>,
}

/// What the shot is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// The main menu, with no game yet.
    Menu,
    /// Hero creation's pickers and the preview, before Create.
    Creation,
    /// The starter trait's slate, once the hero exists.
    Slate,
    /// The Guild Hall, fresh or after one run of `--dungeon`, its invite's first card taken.
    Hall {
        cleared: bool,
    },
    Run(RunState),
}

#[derive(Resource)]
struct Offscreen(Handle<Image>);

#[derive(Resource, Default)]
struct Progress {
    frame: u32,
    walked_secs: f32,
    asked: Option<u32>,
    /// A run has started, for `--hall-cleared`.
    ran: bool,
    /// The offline hour has been played.
    away: bool,
}

fn options() -> Options {
    let mut options = Options {
        width: 1280,
        height: 720,
        dungeon: "dungeon:ragefire_chasm".to_owned(),
        shot: "target/gallery/walk.png".into(),
        shot_at: 4.0,
        stage: Target::Run(RunState::Walk),
        seed: 1,
        tab: None,
        offline: false,
        scale: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let stage = match flag.as_str() {
            "--fight" => Some(Target::Run(RunState::Combat)),
            "--choice" => Some(Target::Run(RunState::Choice)),
            "--summary" => Some(Target::Run(RunState::Summary)),
            "--menu" => Some(Target::Menu),
            "--creation" => Some(Target::Creation),
            "--slate" => Some(Target::Slate),
            "--hall" => Some(Target::Hall { cleared: false }),
            "--hall-cleared" => Some(Target::Hall { cleared: true }),
            "--sheet" | "--bank" | "--history" | "--candidates" | "--settings" => {
                options.tab = Some(match flag.as_str() {
                    "--sheet" => HubTab::Heroes,
                    "--bank" => HubTab::Bank,
                    "--history" => HubTab::History,
                    "--settings" => HubTab::Settings,
                    _ => HubTab::Candidates,
                });
                options.offline = flag == "--candidates";
                Some(Target::Hall { cleared: true })
            }
            _ => None,
        };
        if let Some(stage) = stage {
            options.stage = stage;
            continue;
        }
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--width" => options.width = value.parse().unwrap_or(options.width),
            "--height" => options.height = value.parse().unwrap_or(options.height),
            "--dungeon" => options.dungeon = value,
            "--shot" => options.shot = value.into(),
            "--shot-at" => options.shot_at = value.parse().unwrap_or(options.shot_at),
            "--seed" => options.seed = value.parse().unwrap_or(options.seed),
            "--scale" => options.scale = value.parse().ok(),
            other => println!("walk_shot: ignoring {other}"),
        }
    }
    options
}

/// Turns the stub's camera on to an image, since there is no window for it to find.
fn aim_camera_at_image(
    mut commands: Commands,
    options: Res<Options>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<Entity, With<Camera3d>>,
) {
    let target = images.add(Image::new_target_texture(
        options.width,
        options.height,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands.insert_resource(Offscreen(target.clone()));
    for entity in &camera {
        commands.entity(entity).insert((
            RenderTarget::Image(target.clone().into()),
            IsDefaultUiCamera,
        ));
    }
}

/// As far as a player would go with screens: a hero, the starter trait, and the run.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn play(
    options: Res<Options>,
    app_state: Res<State<AppState>>,
    session: Option<ResMut<Session>>,
    mut progress: ResMut<Progress>,
    mut intents: MessageWriter<Intent>,
    mut tab: ResMut<HubTab>,
    mut editor: ResMut<PolicyEditor>,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
    sheet_buttons: Query<(Entity, &SheetButton)>,
    run_state: Option<Res<State<RunState>>>,
    aura_icons: Query<Entity, With<AuraIcon>>,
    tipped: Query<Entity, (With<Tooltip>, Without<AuraIcon>)>,
) {
    progress.frame += 1;
    // One thing every few frames, so each has reached the sim before the next is looked at.
    if !progress.frame.is_multiple_of(4) {
        return;
    }
    // A choice the shot is of waits for it: the first in the run, or the summary's.
    let in_run = *app_state.get() == AppState::Run;
    if let Some(choice) = session
        .as_ref()
        .and_then(|session| session.pending_choice())
        .filter(|choice| match options.stage {
            Target::Run(RunState::Choice) => !in_run,
            Target::Run(RunState::Summary) => screen_of(choice.kind) != ChoiceScreen::Summary,
            Target::Slate => false,
            // `--candidates` shows the recruit question with its buttons.
            Target::Hall { .. } if options.tab == Some(HubTab::Candidates) => {
                choice.kind != idle_content::common::ChoiceKind::OfflineRecruit
            }
            _ => true,
        })
    {
        let option = choice.options.iter().position(|option| option.enabled);
        intents.write(Intent::Issue(Command::ResolveChoice {
            choice: choice.id,
            option: option.and_then(|at| u8::try_from(at).ok()).unwrap_or(0),
            payload: None,
        }));
        return;
    }
    match app_state.get() {
        AppState::MainMenu if options.stage != Target::Menu => {
            intents.write(Intent::NewGame);
        }
        AppState::HeroCreation if options.stage != Target::Creation => {
            let hero = r#"{ "CreateHero": {
                "name": "Column", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#;
            if session.is_some_and(|session| session.snapshot().roster.is_empty()) {
                intents.write(Intent::Issue(
                    serde_json::from_str(hero).expect("the command parses"),
                ));
            }
        }
        AppState::Hub if matches!(options.stage, Target::Hall { cleared } if !cleared || progress.ran) =>
        {
            if options.offline {
                let Some(mut session) = session else {
                    return;
                };
                if !progress.away {
                    progress.away = true;
                    session.simulate_offline(36_000);
                    return;
                }
                // The hour can end mid-run, which the hub cannot show until task 4.6.4: end it, so the
                // hub asks about the oldest recruit.
                match session.phase() {
                    idle_sim::Phase::Hub | idle_sim::Phase::HubChoice => {}
                    idle_sim::Phase::FinishedChoice => return,
                    idle_sim::Phase::Finished => {
                        intents.write(Intent::Issue(Command::AcknowledgeSummary));
                        return;
                    }
                    _ => {
                        intents.write(Intent::Issue(Command::AbandonRun));
                        return;
                    }
                }
            }
            if let Some(wanted) = options.tab {
                *tab = wanted;
            }
            if options.tab == Some(HubTab::Settings) && editor.open.is_none() {
                editor.open = Some(0);
            }
            if options.tab == Some(HubTab::Heroes) {
                // An Equip button's tooltip, by the keyboard's focus.
                if let Some((button, _)) = sheet_buttons
                    .iter()
                    .filter(|(_, b)| matches!(b, SheetButton::Equip(_)))
                    .min_by_key(|(e, _)| *e)
                {
                    focus.0 = Some(button);
                }
            }
        }
        AppState::Hub => {
            if matches!(options.stage, Target::Hall { .. }) {
                intents.write(Intent::Issue(Command::SetSpeed { speed: Speed::X4 }));
                intents.write(Intent::Issue(Command::SetSkipCombat { enabled: true }));
            }
            if options.stage == Target::Run(RunState::Summary) {
                intents.write(Intent::Issue(Command::SetSpeed { speed: Speed::X4 }));
                intents.write(Intent::Issue(Command::SetSkipCombat { enabled: true }));
            }
            let start = format!(
                r#"{{ "StartRun": {{ "dungeon": "{}", "guild_members": [1], "modifiers": [] }} }}"#,
                options.dungeon
            );
            intents.write(Intent::Issue(
                serde_json::from_str(&start).expect("the command parses"),
            ));
        }
        AppState::Run => {
            progress.ran = true;
            // A fight's shot shows an aura icon's tooltip, a choice's a boon card's, by the keyboard's focus.
            let run = run_state.map(|state| *state.get());
            let held = |entity: Option<Entity>| entity.is_some_and(|e| aura_icons.contains(e));
            match (options.stage, run) {
                (Target::Run(RunState::Combat), Some(RunState::Combat)) if !held(focus.0) => {
                    focus.0 = aura_icons.iter().min();
                }
                (Target::Run(RunState::Choice), Some(RunState::Choice)) => {
                    if let Some(card) = tipped.iter().min()
                        && focus.0 != Some(card)
                    {
                        focus.0 = Some(card);
                    }
                }
                _ => {}
            }
            // `--hall-cleared` goes back to the hall once the run is over.
            if options.stage == (Target::Hall { cleared: true })
                && session.is_some_and(|s| s.phase() == idle_sim::Phase::Finished)
            {
                intents.write(Intent::Issue(Command::AcknowledgeSummary));
            }
        }
        AppState::MainMenu
        | AppState::HeroCreation
        | AppState::Boot
        | AppState::OfflineReport
        | AppState::FatalError => {}
    }
}

/// Whether the app is where the shot is of.
fn arrived(
    target: Target,
    app: AppState,
    run: Option<RunState>,
    session: Option<&Session>,
    ran: bool,
) -> bool {
    let slate = session
        .and_then(Session::pending_choice)
        .is_some_and(|c| screen_of(c.kind) == ChoiceScreen::HeroCreation);
    match target {
        Target::Menu => app == AppState::MainMenu,
        Target::Creation => app == AppState::HeroCreation && !slate,
        Target::Slate => app == AppState::HeroCreation && slate,
        Target::Hall { cleared } => app == AppState::Hub && ran == cleared,
        Target::Run(stage) => run == Some(stage),
    }
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn finish(
    mut commands: Commands,
    time: Res<Time<Real>>,
    options: Res<Options>,
    app_state: Res<State<AppState>>,
    run_state: Option<Res<State<RunState>>>,
    session: Option<Res<Session>>,
    offscreen: Option<Res<Offscreen>>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    if arrived(
        options.stage,
        *app_state.get(),
        run_state.map(|state| *state.get()),
        session.as_deref(),
        progress.ran,
    ) {
        progress.walked_secs += time.delta_secs();
        if progress.asked.is_none()
            && progress.walked_secs >= options.shot_at
            && let Some(image) = offscreen
        {
            commands
                .spawn(Screenshot::image(image.0.clone()))
                .observe(save_to_disk(options.shot.clone()));
            progress.asked = Some(progress.frame);
        }
    }
    if progress
        .asked
        .is_some_and(|asked| progress.frame >= asked + FRAMES_TO_SAVE)
    {
        exit.write(AppExit::Success);
    }
}

fn main() -> AppExit {
    let options = options();
    let seed = options.seed;
    let scale = options.scale;
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .build()
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .disable::<WinitPlugin>(),
        ScheduleRunnerPlugin::run_loop(Duration::from_millis(16)),
        plugin,
    ));
    app.insert_resource(ActiveRenderer(Box::new(renderer)))
        .insert_resource(options)
        .init_resource::<Progress>()
        .add_systems(PostStartup, aim_camera_at_image)
        .add_systems(Update, (play, finish));
    app.add_plugins(GamePlugin {
        config: AppConfig {
            headless: true,
            content: Some("content/base".into()),
            seed: Some(seed),
            ..AppConfig::default()
        },
        renderer: std::sync::Mutex::new(None),
        script: None,
    });
    if let Some(scale) = scale {
        app.insert_resource(UiScale(idle_app::ui::theme::clamp_ui_scale(scale)));
    }
    app.run()
}
