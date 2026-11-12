//! The hub's frame (spec 10 §3.7, issue #19): one WoW window, its tabs along its bottom.
//!
//! - The window's banner holds the guild's name and its corner the guild's faction crest; the header
//!   under it reads "Level N · <coins> · Roster x of y", with Rename and Main menu on its right. It
//!   is refreshed from the snapshot when [`Session::view_builds`] moves, not with the body, and shows
//!   on every tab (`[PRES-119]`).
//! - The body is the selected tab's screen: the Guild Hall (`hall/`), the hero sheet (`sheet/`), the
//!   guild bank (`bank/`), Candidates (`candidates.rs`), History (`history.rs`) and Settings
//!   (`settings/`).
//! - The tabs hang from the window's bottom edge, the client's character-frame tabs. `1–6` and `Tab`
//!   pick a tab (`[PRES-062]`).
//!
//! Renaming the guild asks first, as the hall's dismiss does.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use idle_content::common::Faction;
use idle_sim::Command;
use idle_sim::state::HeroId;

use crate::player::describe::money_coins;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    ModalSpec, Part, Tabs, TextValue, UiEvent, UiFonts, WindowTitle, bottom_tabs, button, coins,
    modal, text_field, theme, window,
};

/// The hub's tabs, in the row's order.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HubTab {
    #[default]
    Hall,
    /// The hero sheet, of [`SheetHero`]'s hero.
    Heroes,
    Bank,
    /// The recruit queue (spec 07 §3.7, ADR-0024 (1)).
    Candidates,
    History,
    /// Also over the main menu (`settings/`).
    Settings,
}

impl HubTab {
    pub const ALL: [HubTab; 6] = [
        HubTab::Hall,
        HubTab::Heroes,
        HubTab::Bank,
        HubTab::Candidates,
        HubTab::History,
        HubTab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HubTab::Hall => "Guild Hall",
            HubTab::Heroes => "Heroes",
            HubTab::Bank => "Guild bank",
            HubTab::Candidates => "Candidates",
            HubTab::History => "History",
            HubTab::Settings => "Settings",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// Whose sheet the Heroes tab shows; `None` is the roster's first.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SheetHero(pub Option<HeroId>);

/// The tab row, along the window's bottom.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubTabs;

/// Where a tab's screen goes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubBody;

/// The hub's window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubWindow;

/// The window's header row: the guild's level, gold and roster, then Rename and Main menu.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubHeader;

/// What a button in the header does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubButton {
    Rename,
    SaveName,
    CancelName,
    Menu,
}

/// The guild name's field, while renaming.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuildNameField;

/// The header's state: what it was built from, and the rename under way.
#[derive(Resource, Debug, Default)]
struct HeaderState {
    renaming: bool,
    /// The rename's confirm modal, and the name it asks about.
    asked: Option<(Entity, String)>,
    built_from: Option<u64>,
    stale: bool,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<HubTab>()
        .init_resource::<SheetHero>()
        .init_resource::<HeaderState>()
        .add_systems(OnEnter(AppState::Hub), open_hub)
        .add_systems(OnEnter(AppState::HeroCreation), forget_tab)
        .add_systems(
            Update,
            (read_tabs, follow_tab, read_header, build_header)
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
}

fn forget_tab(mut tab: ResMut<HubTab>, mut hero: ResMut<SheetHero>) {
    *tab = HubTab::default();
    hero.0 = None;
}

fn open_hub(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut session: ResMut<Session>,
    mut header: ResMut<HeaderState>,
) {
    *header = HeaderState {
        stale: true,
        ..HeaderState::default()
    };
    let guild = session.view().guild.clone();
    let title = guild.as_ref().map_or_else(String::new, |g| g.name.clone());
    let crest = guild.map(|g| match g.faction {
        Faction::Horde => Part::CrestHorde,
        Faction::Alliance => Part::CrestAlliance,
    });
    let labels: Vec<&str> = HubTab::ALL.iter().map(|t| t.label()).collect();
    let root = commands
        .spawn((
            DespawnOnExit(AppState::Hub),
            Node {
                position_type: PositionType::Absolute,
                left: px(theme::SPACE_XL),
                right: px(theme::SPACE_XL),
                top: px(theme::SPACE_XL),
                bottom: px(theme::SPACE_XL),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(root), HubWindow, window(&fonts, title, crest)))
        .id();
    commands.spawn((
        ChildOf(frame),
        HubHeader,
        Node {
            flex_shrink: 0.0,
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(theme::SPACE_L),
            row_gap: px(theme::SPACE_S),
            // Padding, not a margin: a margin wider than a headless (zero) screen goes negative.
            padding: UiRect::left(px(theme::HUB_HEADER_INDENT)),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(frame),
        HubBody,
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            ..default()
        },
    ));
    // The row is spawned on its first tab; `follow_tab` moves it to the resource's.
    commands.spawn((ChildOf(root), HubTabs, bottom_tabs(&fonts, &labels, true)));
}

/// A tab pressed, or picked by key.
fn read_tabs(
    mut events: MessageReader<UiEvent>,
    rows: Query<(), With<HubTabs>>,
    mut tab: ResMut<HubTab>,
) {
    for event in events.read() {
        if let UiEvent::TabChosen { tabs, index } = *event
            && rows.contains(tabs)
            && let Some(chosen) = HubTab::ALL.get(index)
            && *tab != *chosen
        {
            *tab = *chosen;
        }
    }
}

/// The row shows the resource's tab, which a screen may set too (the hall's *Sheet*).
fn follow_tab(tab: Res<HubTab>, mut rows: Query<&mut Tabs, With<HubTabs>>) {
    for mut row in &mut rows {
        if row.selected != tab.index() {
            row.selected = tab.index();
        }
    }
}

/// Rename and Main menu; a modal's yes renames.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_header(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&HubButton>,
    fields: Query<&TextValue, With<GuildNameField>>,
    mut state: ResMut<HeaderState>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) => {
                let Ok(pressed) = buttons.get(entity) else {
                    continue;
                };
                match pressed {
                    HubButton::Rename => state.renaming = true,
                    HubButton::CancelName => state.renaming = false,
                    HubButton::SaveName => {
                        let name = fields
                            .iter()
                            .next()
                            .map(|v| v.0.clone())
                            .unwrap_or_default();
                        let id = commands
                            .spawn((
                                DespawnOnExit(AppState::Hub),
                                modal(
                                    &fonts,
                                    ModalSpec {
                                        title: "Rename the guild?".to_owned(),
                                        body: format!("The guild will be called {name}."),
                                        confirm: "Rename".to_owned(),
                                        cancel: Some("Cancel".to_owned()),
                                    },
                                ),
                            ))
                            .id();
                        state.asked = Some((id, name));
                    }
                    HubButton::Menu => {
                        intents.write(Intent::QuitToMenu);
                    }
                }
                state.stale = true;
            }
            UiEvent::Answered { modal, confirmed } => {
                let Some((asked, name)) = state.asked.take() else {
                    continue;
                };
                if asked != modal {
                    state.asked = Some((asked, name));
                    continue;
                }
                if confirmed {
                    state.renaming = false;
                    intents.write(Intent::Issue(Command::RenameGuild { name }));
                }
                state.stale = true;
            }
            UiEvent::TabChosen { .. } | UiEvent::Closed(_) | UiEvent::Edited(_) => {}
        }
    }
}

/// The header, and the window's title, from the snapshot: again when it moves or a press does, the
/// focus kept on the same button, and a name being typed kept.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_header(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut state: ResMut<HeaderState>,
    mut focus: ResMut<InputFocus>,
    headers: Query<(Entity, Option<&Children>), With<HubHeader>>,
    windows: Query<Entity, With<HubWindow>>,
    children: Query<&Children>,
    mut titles: Query<&mut Text, With<WindowTitle>>,
    buttons: Query<&HubButton>,
    names: Query<&TextValue, With<GuildNameField>>,
) {
    let Some((header, old)) = headers.iter().next() else {
        return;
    };
    session.view();
    let builds = session.view_builds();
    if !state.stale && state.built_from == Some(builds) {
        return;
    }
    // The rename's modal keeps what it was opened over, and the focus it took.
    if state.asked.is_some() && state.built_from.is_some() {
        return;
    }
    let Some(guild) = session.view().guild.clone() else {
        return;
    };
    let roster = session.view().roster.len();
    state.stale = false;
    state.built_from = Some(builds);
    // The banner's title, found under the window.
    for frame in &windows {
        for below in children.iter_descendants(frame) {
            if let Ok(mut title) = titles.get_mut(below)
                && title.0 != guild.name
            {
                title.0.clone_from(&guild.name);
            }
        }
    }
    let kept = focus.0.and_then(|at| buttons.get(at).ok().copied());
    let field_focused = focus.0.is_some_and(|at| names.contains(at));
    let typed = names.iter().next().map(|v| v.0.clone());
    for child in old.into_iter().flatten() {
        commands.entity(*child).despawn();
    }

    let row = || Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(theme::SPACE_S),
        row_gap: px(theme::SPACE_XS),
        ..default()
    };
    let info = commands.spawn((ChildOf(header), row())).id();
    let line = |text: String| theme::text(&fonts, text, theme::FONT_BODY, theme::TEXT);
    commands.spawn((ChildOf(info), line(format!("Level {} ·", guild.level))));
    commands.spawn((
        ChildOf(info),
        coins(&fonts, &money_coins(guild.gold_copper), theme::FONT_BODY),
    ));
    commands.spawn((
        ChildOf(info),
        line(format!("· Roster {roster} of {}", guild.roster_cap)),
    ));

    let controls = commands.spawn((ChildOf(header), row())).id();
    let mut built: Vec<(HubButton, Entity)> = Vec::new();
    let mut add = |commands: &mut Commands, label: &str, meaning: HubButton| {
        let id = commands
            .spawn((ChildOf(controls), button(&fonts, label), meaning))
            .id();
        built.push((meaning, id));
    };
    let mut field = None;
    if state.renaming {
        let max = usize::from(content.0.tuning().guild.guild_name_rules.max);
        field = Some(
            commands
                .spawn((
                    ChildOf(controls),
                    text_field(&fonts, typed.unwrap_or_else(|| guild.name.clone()), max),
                    GuildNameField,
                ))
                .id(),
        );
        add(&mut commands, "Save name", HubButton::SaveName);
        add(&mut commands, "Cancel", HubButton::CancelName);
    } else {
        add(&mut commands, "Rename", HubButton::Rename);
    }
    add(&mut commands, "Main menu", HubButton::Menu);
    // Rename puts the caret in the field; anything else keeps its button.
    if let (true, Some(field)) = (kept == Some(HubButton::Rename) || field_focused, field) {
        focus.0 = Some(field);
    } else if let Some(kept) = kept {
        focus.0 = built.iter().find(|(b, _)| *b == kept).map(|(_, e)| *e);
    }
}
