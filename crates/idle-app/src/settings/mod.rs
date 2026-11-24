//! Settings (spec 10 §3.7): a hub tab, and a panel over the main menu. The game's own settings (auto-pick
//! and its policy editor, speed, skip combat, the offline cap and plan) are the sim's `Settings`, read
//! from the snapshot and changed by command (`SetAutoPick`, `SetPolicy`, `SetSpeed`, `SetSkipCombat`,
//! `SetRepeatRuns`, `SetOfflineCap`, `SetOfflinePlan`); auto-equip has no row since issue #33 (the
//! setting stays in the save, off; headless `autoequip` still sets it). The main menu shows them only for
//! a game in memory. The display's (UI scale, the renderer for the next start, unit names on or off,
//! the theme, the diagnostics panel) are the app's.
//!
//! The policy editor (`[PRES-052]`) lists a kind's rules, the player's or content's, each in words from
//! `model`'s display table; a rule moves up or down, goes, or takes another preference, and the kind
//! can have a rule added or go back to content's default. Each edit sends the whole `Policy` as data.
//!
//! UI scale is a stepped slider over `[PRES-061]`'s 0.75x–1.5x. It, the renderer pick, unit names
//! (`[PRES-127]`) and the theme (`[PRES-128]`, Native or Flat) are the app's,
//! not the game's, so a save does not carry them: each press writes them to the preference record beside
//! the slots (`crate::saves::prefs`, task 5.4.2), which the next start reads. The game autosaves (`crate::saves`); the Saves rows save the game to a manual slot, export
//! the game or any slot, delete a slot, and import (`crate::transfer`), from the hub and the menu alike.

pub mod model;

use bevy::ecs::system::SystemParam;
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::common::ChoiceKind;
use idle_content::tuning::OFFLINE_CAP_HOURS;
use idle_sim::Command;
use idle_sim::state::{OfflinePlan, Settings, Speed};

use crate::config::RendererChoice;
use crate::diagnostics::{Diagnostics, ToggleDiagnostics};
use crate::hub::{HubBody, HubTab};
use crate::render::ActiveRenderer;
use crate::saves::prefs::{self, Prefs, PrefsStore};
use crate::saves::{SaveSlot, Saves, SlotInfo, now_unix};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::transfer::{SaveButton, Transfer, slot_line};
use crate::ui::{
    Disabled, KeepScroll, ModalStack, ScrollKey, ShowToast, Theme, UiButton, UiEvent, UiFonts,
    UiSkin, button, panel, scroll_body, theme, wrap_row,
};
use model::{Edit, KINDS, kind_label, preference_choices, preference_label, rule_label, rules};

/// What a button in Settings does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum SettingsButton {
    /// Flips `Settings.auto_pick`.
    AutoPick,
    /// Flips `Settings.skip_combat`.
    SkipCombat,
    /// Flips "Repeat the last run" (`Settings::repeats`, ADR-0048 D7).
    RepeatRuns,
    Speed(Speed),
    /// The offline cap to set, in hours.
    OfflineCap(u16),
    /// The offline cap an hour less, or more.
    CapDown,
    CapUp,
    OfflinePlan(OfflinePlan),
    /// The policy editor shows this kind's rules.
    Kind(ChoiceKind),
    /// Opens, or closes, the preferences a rule may take.
    Change(usize),
    /// An edit to the shown kind's rules.
    Edit(Edit),
    /// The UI scale to set, in percent.
    Scale(u16),
    /// The UI scale a step smaller, or larger.
    ScaleDown,
    ScaleUp,
    /// The renderer for the next start.
    Renderer(RendererChoice),
    /// Unit names on or off (`Prefs::unit_names`, `[PRES-127]`).
    UnitNames(bool),
    /// Camera shake on or off (`Prefs::camera_shake`, `[PRES-131]`).
    CameraShake(bool),
    /// The theme the run's HUD is drawn in (`Prefs::theme`, `[PRES-128]`).
    Theme(Theme),
    /// Opens or closes the diagnostics panel (`F3` does too).
    Diagnostics,
    /// A Saves row's, which `crate::transfer` reads through the entity's `SaveButton`.
    Saves(SaveButton),
}

/// The policy editor's place: which kind it shows, and which rule's preferences are open.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct PolicyEditor {
    pub kind: ChoiceKind,
    pub open: Option<usize>,
}

impl Default for PolicyEditor {
    fn default() -> Self {
        Self {
            kind: KINDS[0],
            open: None,
        }
    }
}

/// The renderer picked for the next start; `None` is the one running. The preference record keeps the
/// pick itself (`Prefs::renderer`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NextRenderer(pub Option<RendererChoice>);

/// Whether the main menu's Settings panel is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuSettings(pub bool);

/// The screen's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsRoot;

/// The main menu's Settings panel, closed by its own button or `Esc`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsPanel;

/// The UI scale steps, in percent: `[PRES-061]`'s range.
pub const SCALE_STEPS: [u16; 7] = [75, 90, 100, 110, 125, 140, 150];

/// The offline cap's presets, in hours, inside `OFFLINE_CAP_HOURS`.
pub const CAP_PRESETS: [u16; 6] = [4, 8, 12, 24, 72, 168];

/// What the screen was built from.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    view: Option<u64>,
    editor: PolicyEditor,
    scale: u16,
    next: NextRenderer,
    unit_names: bool,
    camera_shake: bool,
    theme: Theme,
    /// Whether the renderer reads the client, which Native needs (`[PRES-128]`).
    client: bool,
    diagnostics: bool,
    in_menu: bool,
    /// `Saves::slots_changed`, so the Saves rows follow a write or delete.
    slots: u64,
}

#[derive(Resource, Debug, Default)]
struct SettingsState {
    built_from: Option<Key>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<PolicyEditor>()
        .init_resource::<NextRenderer>()
        .init_resource::<MenuSettings>()
        .init_resource::<SettingsState>()
        .add_systems(OnEnter(AppState::HeroCreation), forget_editor)
        .add_systems(OnExit(AppState::MainMenu), close_menu_panel)
        .add_systems(
            Update,
            (read_settings, build_settings)
                .chain()
                .run_if(in_state(AppState::Hub).or(in_state(AppState::MainMenu))),
        );
}

fn forget_editor(mut editor: ResMut<PolicyEditor>) {
    *editor = PolicyEditor::default();
}

fn close_menu_panel(mut open: ResMut<MenuSettings>) {
    open.0 = false;
}

/// The UI scale in whole percent.
pub fn scale_percent(scale: &UiScale) -> u16 {
    // In range by `clamp_ui_scale`, so the cast cannot wrap.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0.75–1.5 times 100"
    )]
    let pct = (theme::clamp_ui_scale(scale.0) * 100.0).round() as u16;
    pct
}

/// The next step down and up from `pct`, inside the range.
pub fn scale_neighbours(pct: u16) -> (u16, u16) {
    let down = SCALE_STEPS
        .iter()
        .rev()
        .find(|s| **s < pct)
        .copied()
        .unwrap_or(SCALE_STEPS[0]);
    let up = SCALE_STEPS
        .iter()
        .find(|s| **s > pct)
        .copied()
        .unwrap_or(SCALE_STEPS[SCALE_STEPS.len() - 1]);
    (down, up)
}

fn hours(h: u16) -> String {
    format!("{h} h")
}

fn renderer_label(choice: RendererChoice) -> &'static str {
    match choice {
        RendererChoice::Stub => "Stub",
        RendererChoice::Wenilla => "Wenilla",
    }
}

/// The renderers this build can start.
fn built_renderers() -> Vec<RendererChoice> {
    let mut out = vec![RendererChoice::Stub];
    if cfg!(feature = "renderer-wenilla") {
        out.push(RendererChoice::Wenilla);
    }
    out
}

/// Presses become commands or move the editor; the menu's panel closes by its button or `Esc`.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_settings(
    mut events: MessageReader<UiEvent>,
    keys: Res<ButtonInput<KeyCode>>,
    modals: Res<ModalStack>,
    buttons: Query<&SettingsButton, Without<Disabled>>,
    panels: Query<(), With<SettingsPanel>>,
    content: Res<Content>,
    mut session: Option<ResMut<Session>>,
    mut editor: ResMut<PolicyEditor>,
    mut display: Display,
    mut menu: ResMut<MenuSettings>,
    mut toggles: MessageWriter<ToggleDiagnostics>,
    mut intents: MessageWriter<Intent>,
    renderer: Option<Res<ActiveRenderer>>,
    transfer: Res<Transfer>,
) {
    // `Esc` closes export or import's panel first.
    if menu.0 && keys.just_pressed(KeyCode::Escape) && !modals.any() && !transfer.is_open() {
        menu.0 = false;
    }
    for event in events.read() {
        let pressed = match *event {
            UiEvent::Closed(panel) if panels.contains(panel) => {
                menu.0 = false;
                continue;
            }
            UiEvent::Pressed(entity) => match buttons.get(entity) {
                Ok(pressed) => pressed.clone(),
                Err(_) => continue,
            },
            _ => continue,
        };
        let settings: Option<Settings> = session.as_mut().map(|s| s.view().settings.clone());
        let issue = |command: Command, intents: &mut MessageWriter<Intent>| {
            intents.write(Intent::Issue(command));
        };
        match pressed.clone() {
            SettingsButton::Saves(_) => {}
            SettingsButton::Scale(pct) => display.set_scale(pct),
            SettingsButton::ScaleDown | SettingsButton::ScaleUp => {
                let (down, up) = scale_neighbours(scale_percent(&display.scale));
                let pct = if pressed == SettingsButton::ScaleUp {
                    up
                } else {
                    down
                };
                display.set_scale(pct);
            }
            SettingsButton::Renderer(choice) => {
                let running = renderer.as_ref().map(|r| r.0.name());
                display.next.0 = (running != Some(choice_name(choice))).then_some(choice);
                // Kept even when it is the one running, so a restart starts it again rather than
                // the default (task 5.4.2).
                display.prefs.renderer = Some(choice);
                display.write();
            }
            SettingsButton::UnitNames(on) => {
                display.prefs.unit_names = on;
                display.write();
            }
            SettingsButton::CameraShake(on) => {
                display.prefs.camera_shake = on;
                display.write();
            }
            SettingsButton::Theme(picked) => {
                display.prefs.theme = picked;
                display.write();
            }
            SettingsButton::Diagnostics => {
                toggles.write(ToggleDiagnostics);
            }
            SettingsButton::Kind(kind) => {
                *editor = PolicyEditor { kind, open: None };
            }
            SettingsButton::Change(at) => {
                editor.open = if editor.open == Some(at) {
                    None
                } else {
                    Some(at)
                };
            }
            game => {
                let Some(settings) = settings else { continue };
                match game.clone() {
                    SettingsButton::AutoPick => issue(
                        Command::SetAutoPick {
                            enabled: !settings.auto_pick,
                        },
                        &mut intents,
                    ),
                    SettingsButton::SkipCombat => issue(
                        Command::SetSkipCombat {
                            enabled: !settings.skip_combat,
                        },
                        &mut intents,
                    ),
                    SettingsButton::RepeatRuns => issue(
                        Command::SetRepeatRuns {
                            enabled: !settings.repeats(),
                        },
                        &mut intents,
                    ),
                    SettingsButton::Speed(speed) => {
                        issue(Command::SetSpeed { speed }, &mut intents)
                    }
                    SettingsButton::OfflineCap(hours) => {
                        issue(Command::SetOfflineCap { hours }, &mut intents);
                    }
                    SettingsButton::CapDown | SettingsButton::CapUp => {
                        let cap = settings.offline_cap_hours;
                        let hours = if game == SettingsButton::CapUp {
                            cap.saturating_add(1).min(*OFFLINE_CAP_HOURS.end())
                        } else {
                            cap.saturating_sub(1).max(*OFFLINE_CAP_HOURS.start())
                        };
                        issue(Command::SetOfflineCap { hours }, &mut intents);
                    }
                    SettingsButton::OfflinePlan(plan) => {
                        issue(Command::SetOfflinePlan { plan }, &mut intents);
                    }
                    SettingsButton::Edit(edit) => {
                        if let Some(policy) =
                            model::edited(&content.0, &settings.policy, editor.kind, &edit)
                        {
                            issue(Command::SetPolicy { policy }, &mut intents);
                        }
                        // The open list follows its rule, and closes once a preference is taken.
                        editor.open = match (&edit, editor.open) {
                            (Edit::Up(at), Some(open)) if open == *at => Some(at - 1),
                            (Edit::Up(at), Some(open)) if open + 1 == *at => Some(open + 1),
                            (Edit::Down(at), Some(open)) if open == *at => Some(at + 1),
                            (Edit::Down(at), Some(open)) if open == at + 1 => Some(*at),
                            (Edit::Remove(at), Some(open)) if open == *at => None,
                            (Edit::Remove(at), Some(open)) if open > *at => Some(open - 1),
                            (Edit::Prefer(..) | Edit::Reset, _) => None,
                            (_, open) => open,
                        };
                    }
                    _ => {}
                }
            }
        }
    }
}

/// The Display rows' state: the scale, the renderer for the next start, and the preference record
/// that keeps them and unit names across a restart (`crate::saves::prefs`, task 5.4.2).
#[derive(SystemParam)]
struct Display<'w> {
    next: ResMut<'w, NextRenderer>,
    scale: ResMut<'w, UiScale>,
    prefs: ResMut<'w, Prefs>,
    store: Res<'w, PrefsStore>,
    toasts: MessageWriter<'w, ShowToast>,
}

impl Display<'_> {
    fn set_scale(&mut self, pct: u16) {
        self.scale.0 = theme::clamp_ui_scale(f32::from(pct) / 100.0);
        self.prefs.ui_scale_percent = scale_percent(&self.scale);
        self.write();
    }

    fn write(&mut self) {
        prefs::write(&self.store, &self.prefs, &mut self.toasts);
    }
}

fn choice_name(choice: RendererChoice) -> &'static str {
    match choice {
        RendererChoice::Stub => "stub",
        RendererChoice::Wenilla => "wenilla",
    }
}

/// What the screen reads besides the session.
#[derive(SystemParam)]
struct Shown<'w> {
    state: Res<'w, State<AppState>>,
    tab: Res<'w, HubTab>,
    menu: Res<'w, MenuSettings>,
    editor: Res<'w, PolicyEditor>,
    next: Res<'w, NextRenderer>,
    scale: Res<'w, UiScale>,
    prefs: Res<'w, Prefs>,
    diagnostics: Res<'w, Diagnostics>,
    renderer: Option<Res<'w, ActiveRenderer>>,
    skin: Option<Res<'w, UiSkin>>,
    saves: Res<'w, Saves>,
}

/// The screen, built anew when what it shows has moved.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_settings(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: Option<ResMut<Session>>,
    shown: Shown,
    mut state: ResMut<SettingsState>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<SettingsRoot>>,
    buttons: Query<&SettingsButton>,
    bodies: Query<Entity, With<HubBody>>,
) {
    let in_menu = *shown.state.get() == AppState::MainMenu;
    let showing = if in_menu {
        shown.menu.0
    } else {
        *shown.tab == HubTab::Settings
    };
    if !showing {
        for root in &roots {
            commands.entity(root).despawn();
        }
        state.built_from = None;
        return;
    }
    let body = bodies.iter().next();
    if !in_menu && body.is_none() {
        return;
    }
    let view = session.as_mut().map(|s| {
        s.view();
        s.view_builds()
    });
    let key = Key {
        view,
        editor: shown.editor.clone(),
        scale: scale_percent(&shown.scale),
        next: *shown.next,
        unit_names: shown.prefs.unit_names,
        camera_shake: shown.prefs.camera_shake,
        theme: shown.prefs.theme,
        client: shown.skin.is_some(),
        diagnostics: shown.diagnostics.open,
        in_menu,
        slots: shown.saves.slots_changed,
    };
    if state.built_from.as_ref() == Some(&key) {
        return;
    }
    state.built_from = Some(key.clone());
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    for root in &roots {
        commands.entity(root).despawn();
    }
    let settings = session.as_mut().map(|s| s.view().settings.clone());
    let running = shown.renderer.as_ref().map_or("none", |r| r.0.name());
    let parent = match body {
        Some(body) if !in_menu => commands
            .spawn((
                SettingsRoot,
                ChildOf(body),
                DespawnOnExit(AppState::Hub),
                TabGroup::default(),
                Node {
                    flex_grow: 1.0,
                    min_height: px(0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
            ))
            .id(),
        _ => {
            let root = commands
                .spawn((
                    SettingsRoot,
                    DespawnOnExit(AppState::MainMenu),
                    TabGroup::modal(),
                    GlobalZIndex(theme::Z_OVERLAY),
                    BackgroundColor(theme::BACKDROP),
                    Interaction::default(),
                    bevy::ui::FocusPolicy::Block,
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: percent(100),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .id();
            let frame = commands
                .spawn((
                    ChildOf(root),
                    Node {
                        width: percent(70),
                        height: percent(85),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                ))
                .id();
            commands
                .spawn((
                    ChildOf(frame),
                    SettingsPanel,
                    panel(&fonts, "Settings", true),
                ))
                .id()
        }
    };
    let list = commands
        .spawn((
            ChildOf(parent),
            scroll_body(),
            KeepScroll(ScrollKey::one("settings")),
        ))
        .id();
    let mut built = Built::default();
    let mut screen = Screen {
        commands: &mut commands,
        fonts: &fonts,
        list,
        built: &mut built,
    };
    match &settings {
        Some(settings) => {
            screen.game(settings);
            screen.policy(&content.0, settings, &key.editor);
        }
        None => screen.line(
            "Start or continue a game to change its settings.",
            theme::TEXT_DIM,
        ),
    }
    screen.display(&key, running);
    screen.saves(&shown.saves.list(), settings.is_some(), now_unix());
    let first = built.0.first().map(|(_, e)| *e);
    focus.0 = match kept {
        Some(kept) => built
            .0
            .iter()
            .find(|(b, _)| *b == kept)
            .map(|(_, e)| *e)
            .or(first),
        // The menu's panel takes the keyboard when it opens.
        None if in_menu => first,
        None => focus.0.filter(|at| !buttons.contains(*at)),
    };
}

#[derive(Default)]
struct Built(Vec<(SettingsButton, Entity)>);

/// Spawns the screen's rows into `list`.
struct Screen<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    fonts: &'a UiFonts,
    list: Entity,
    built: &'a mut Built,
}

impl Screen<'_, '_, '_> {
    fn heading(&mut self, text: &str) {
        self.commands.spawn((
            ChildOf(self.list),
            Node {
                padding: UiRect::top(px(theme::SPACE_M)),
                flex_shrink: 0.0,
                ..default()
            },
            children![theme::text(
                self.fonts,
                text,
                theme::FONT_HEADING,
                theme::TEXT_TITLE
            )],
        ));
    }

    fn line(&mut self, text: impl Into<String>, colour: Color) {
        self.commands.spawn((
            ChildOf(self.list),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            children![theme::text(self.fonts, text, theme::FONT_SMALL, colour)],
        ));
    }

    /// A labelled row of buttons.
    fn row(&mut self, label: &str) -> Entity {
        let row = self.commands.spawn((ChildOf(self.list), wrap_row())).id();
        self.commands.entity(row).insert(Node {
            flex_shrink: 0.0,
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            column_gap: px(theme::SPACE_S),
            row_gap: px(theme::SPACE_S),
            ..default()
        });
        self.commands.spawn((
            ChildOf(row),
            Node {
                width: px(theme::SHEET_LABEL_WIDTH),
                flex_shrink: 0.0,
                ..default()
            },
            children![theme::text(
                self.fonts,
                label,
                theme::FONT_BODY,
                theme::TEXT_DIM
            )],
        ));
        row
    }

    fn button(
        &mut self,
        parent: Entity,
        text: impl Into<String>,
        pressed: SettingsButton,
        picked: bool,
        enabled: bool,
    ) -> Entity {
        let mut entity =
            self.commands
                .spawn((ChildOf(parent), button(self.fonts, text), pressed.clone()));
        if picked {
            entity.insert(UiButton::picked());
        }
        if !enabled {
            entity.insert(Disabled);
        }
        let id = entity.id();
        self.built.0.push((pressed, id));
        id
    }

    fn text_in(&mut self, parent: Entity, text: impl Into<String>, colour: Color) {
        self.commands.spawn((
            ChildOf(parent),
            theme::text(self.fonts, text, theme::FONT_BODY, colour),
        ));
    }

    fn game(&mut self, settings: &Settings) {
        let on = |b: bool| if b { "on" } else { "off" };
        self.heading("Play");
        let row = self.row("Auto-pick");
        self.button(
            row,
            format!("Auto-pick: {}", on(settings.auto_pick)),
            SettingsButton::AutoPick,
            settings.auto_pick,
            true,
        );
        self.line(
            "While on, every choice is answered by the rules below, with no pause.",
            theme::TEXT_DIM,
        );
        let row = self.row("Repeat");
        self.button(
            row,
            format!("Repeat the last run: {}", on(settings.repeats())),
            SettingsButton::RepeatRuns,
            settings.repeats(),
            true,
        );
        self.line(
            if settings.repeat_runs.is_some() {
                "The run summary counts down 5 s and starts the same run again; a key stops it."
            } else {
                "Follows auto-pick until set. The run summary counts down 5 s and starts the same run \
                 again; a key stops it."
            },
            theme::TEXT_DIM,
        );
        let row = self.row("Speed");
        for (speed, label) in [(Speed::X1, "1x"), (Speed::X2, "2x"), (Speed::X4, "4x")] {
            self.button(
                row,
                label,
                SettingsButton::Speed(speed),
                settings.speed == speed,
                true,
            );
        }
        let row = self.row("Combat");
        self.button(
            row,
            format!("Skip combat: {}", on(settings.skip_combat)),
            SettingsButton::SkipCombat,
            settings.skip_combat,
            true,
        );

        self.heading("Offline");
        let cap = settings.offline_cap_hours;
        let row = self.row("Catch up");
        let (min, max) = (*OFFLINE_CAP_HOURS.start(), *OFFLINE_CAP_HOURS.end());
        self.button(row, "-1 h", SettingsButton::CapDown, false, cap > min);
        for preset in CAP_PRESETS {
            self.button(
                row,
                hours(preset),
                SettingsButton::OfflineCap(preset),
                cap == preset,
                true,
            );
        }
        self.button(row, "+1 h", SettingsButton::CapUp, false, cap < max);
        self.text_in(row, format!("Up to {}", hours(cap)), theme::TEXT);
        let row = self.row("While away");
        for (plan, label) in [
            (OfflinePlan::RepeatLast, "Repeat the last run"),
            (OfflinePlan::HighestCleared, "Highest cleared dungeon"),
        ] {
            self.button(
                row,
                label,
                SettingsButton::OfflinePlan(plan),
                settings.offline_plan == plan,
                true,
            );
        }
    }

    fn policy(&mut self, db: &idle_content::ContentDb, settings: &Settings, editor: &PolicyEditor) {
        self.heading("Auto-pick rules");
        let row = self.row("Rules for");
        for kind in KINDS {
            self.button(
                row,
                kind_label(kind),
                SettingsButton::Kind(kind),
                editor.kind == kind,
                true,
            );
        }
        let (list, own) = rules(db, &settings.policy, editor.kind);
        self.line(
            if own {
                "Your own rules, tried top to bottom; the first that holds decides."
            } else {
                "The game's default rules, tried top to bottom; edit one to make them yours."
            },
            theme::TEXT_DIM,
        );
        let offered = preference_choices(db, &settings.policy, editor.kind);
        let last = list.len().saturating_sub(1);
        for (at, rule) in list.iter().enumerate() {
            let row = self.commands.spawn((ChildOf(self.list), wrap_row())).id();
            self.commands.entity(row).insert(Node {
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: px(theme::SPACE_S),
                row_gap: px(theme::SPACE_S),
                ..default()
            });
            self.commands.spawn((
                ChildOf(row),
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_width: px(theme::MODAL_WIDTH),
                    ..default()
                },
                children![theme::text(
                    self.fonts,
                    format!("{}. {}", at + 1, rule_label(rule)),
                    theme::FONT_BODY,
                    theme::TEXT
                )],
            ));
            self.button(row, "Up", SettingsButton::Edit(Edit::Up(at)), false, at > 0);
            self.button(
                row,
                "Down",
                SettingsButton::Edit(Edit::Down(at)),
                false,
                at < last,
            );
            self.button(
                row,
                "Change",
                SettingsButton::Change(at),
                editor.open == Some(at),
                true,
            );
            self.button(
                row,
                "Remove",
                SettingsButton::Edit(Edit::Remove(at)),
                false,
                list.len() > 1,
            );
            if editor.open == Some(at) {
                let choices = self.row("Then");
                for prefer in &offered {
                    self.button(
                        choices,
                        capitalise(&preference_label(prefer)),
                        SettingsButton::Edit(Edit::Prefer(at, prefer.clone())),
                        rule.prefer == *prefer,
                        true,
                    );
                }
            }
        }
        let row = self.row("");
        self.button(
            row,
            "Add a rule",
            SettingsButton::Edit(Edit::Add),
            false,
            true,
        );
        self.button(
            row,
            "Reset to default",
            SettingsButton::Edit(Edit::Reset),
            false,
            own,
        );
    }

    fn display(&mut self, key: &Key, running: &str) {
        self.heading("Display");
        let row = self.row("UI scale");
        self.button(
            row,
            "Smaller",
            SettingsButton::ScaleDown,
            false,
            key.scale > SCALE_STEPS[0],
        );
        for step in SCALE_STEPS {
            self.button(
                row,
                format!("{step}%"),
                SettingsButton::Scale(step),
                key.scale == step,
                true,
            );
        }
        self.button(
            row,
            "Larger",
            SettingsButton::ScaleUp,
            false,
            key.scale < SCALE_STEPS[SCALE_STEPS.len() - 1],
        );
        let row = self.row("Renderer");
        for choice in built_renderers() {
            let picked = key
                .next
                .0
                .map_or(choice_name(choice) == running, |next| next == choice);
            self.button(
                row,
                renderer_label(choice),
                SettingsButton::Renderer(choice),
                picked,
                true,
            );
        }
        self.line(
            match key.next.0 {
                Some(next) => format!(
                    "In use: {running}. {} from the next start.",
                    renderer_label(next)
                ),
                None => format!("In use: {running}."),
            },
            theme::TEXT_DIM,
        );
        let row = self.row("Unit names");
        for (label, on) in [("On", true), ("Off", false)] {
            self.button(
                row,
                label,
                SettingsButton::UnitNames(on),
                key.unit_names == on,
                true,
            );
        }
        let row = self.row("Camera shake");
        for (label, on) in [("On", true), ("Off", false)] {
            self.button(
                row,
                label,
                SettingsButton::CameraShake(on),
                key.camera_shake == on,
                true,
            );
        }
        let row = self.row("Theme");
        for choice in Theme::ALL {
            self.button(
                row,
                choice.label(),
                SettingsButton::Theme(choice),
                key.theme == choice,
                true,
            );
        }
        if !key.client {
            self.line(
                "Native needs the client's files; this renderer draws Flat.",
                theme::TEXT_DIM,
            );
        }
        let row = self.row("Diagnostics");
        self.button(
            row,
            if key.diagnostics {
                "Diagnostics: shown"
            } else {
                "Diagnostics: hidden"
            },
            SettingsButton::Diagnostics,
            key.diagnostics,
            true,
        );
        self.line("F3 shows or hides it too.", theme::TEXT_DIM);
    }

    /// A Saves row's button: `crate::transfer` reads its `SaveButton`.
    fn save_button(&mut self, parent: Entity, text: &str, pressed: SaveButton, enabled: bool) {
        let entity = self.button(
            parent,
            text,
            SettingsButton::Saves(pressed.clone()),
            false,
            enabled,
        );
        self.commands.entity(entity).insert(pressed);
    }

    /// Spec 11 §3.3's manual saves: the game to a slot, export, delete, import. Every manual slot has a
    /// row, and the autosaves one each while they hold something. `game` is a game in memory to save.
    fn saves(&mut self, slots: &[SlotInfo], game: bool, now: i64) {
        self.heading("Saves");
        self.line(
            "The game autosaves. A slot keeps its save until it is replaced or deleted. An export is \
             a save as one line of text, to keep or to import elsewhere.",
            theme::TEXT_DIM,
        );
        let row = self.row("This game");
        self.save_button(row, "Export", SaveButton::ExportGame, game);
        for slot in SaveSlot::ALL {
            let info = slots.iter().find(|info| info.slot == slot);
            let manual = matches!(slot, SaveSlot::Manual(_));
            if info.is_none() && !manual {
                continue;
            }
            let row = self.row(&slot.label());
            if let SaveSlot::Manual(n) = slot {
                self.save_button(row, "Save here", SaveButton::SaveTo(n), game);
            }
            self.save_button(row, "Export", SaveButton::ExportSlot(slot), info.is_some());
            self.save_button(row, "Delete", SaveButton::Delete(slot), info.is_some());
            self.text_in(row, slot_line(info, now), theme::TEXT_DIM);
        }
        let row = self.row("Import");
        self.save_button(row, "Import a save", SaveButton::OpenImport, true);
    }
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_steps_stay_in_range() {
        assert_eq!(scale_neighbours(100), (90, 110));
        assert_eq!(scale_neighbours(75), (75, 90));
        assert_eq!(scale_neighbours(150), (140, 150));
        assert_eq!(scale_neighbours(105), (100, 110));
        assert_eq!(scale_percent(&UiScale(9.0)), 150);
        assert_eq!(scale_percent(&UiScale(1.0)), 100);
        for step in SCALE_STEPS {
            let scale = f32::from(step) / 100.0;
            assert_eq!(theme::clamp_ui_scale(scale), scale);
        }
        for preset in CAP_PRESETS {
            assert!(OFFLINE_CAP_HOURS.contains(&preset));
        }
    }
}
