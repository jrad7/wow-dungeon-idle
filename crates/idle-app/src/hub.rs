//! The hub's frame (spec 10 §3.7, issue #19): one WoW window, its tabs along its bottom.
//!
//! - The window's banner holds the guild's name, with an edit icon beside it that renames; its corner
//!   holds the guild's faction crest, with the guild's level as a round badge on it; its gold sits at
//!   the right end of the tab row (issue #21, D2). Log out is an icon in the window's top-right corner
//!   (issue #23); the header row under the banner holds the rename field while renaming, and takes no
//!   room otherwise. The roster's size is on the Guild Hall's Roster window. All of it is refreshed from the snapshot when [`Session::view_builds`] moves, not
//!   with the body, and shows on every tab (`[PRES-119]`).
//! - The body is the selected tab's screen: the Guild Hall (`hall/`), the hero sheet (`sheet/`), the
//!   guild bank (`bank/`), Recruits (`candidates.rs`), Missions (`missions.rs`), History
//!   (`history.rs`) and Settings (`settings/`).
//! - The tabs hang from the window's bottom edge, the client's character-frame tabs. `1–7` and `Tab`
//!   pick a tab (`[PRES-062]`).
//!
//! Renaming the guild asks first, as the hall's dismiss does.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use idle_content::common::Faction;
use idle_render::IconRef;
use idle_sim::Command;
use idle_sim::state::HeroId;

use crate::player::describe::money_coins;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    ModalSpec, NativeSkin, OpaqueFill, Part, ScrollMemory, Skin, Tabs, TextValue, TipLine, TipTone,
    Tooltip, UiEvent, UiFonts, UiWindow, WindowCrest, WindowTitle, WindowTitleTail, bottom_tabs,
    button, coins, edit_button, icon_button_sized, modal, text_field, theme, window,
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
    /// Guild missions (spec 07 §3.10, issue #61, `[PRES-134]`).
    Missions,
    History,
    /// Also over the main menu (`settings/`).
    Settings,
}

impl HubTab {
    pub const ALL: [HubTab; 7] = [
        HubTab::Hall,
        HubTab::Heroes,
        HubTab::Bank,
        HubTab::Candidates,
        HubTab::Missions,
        HubTab::History,
        HubTab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HubTab::Hall => "Guild Hall",
            HubTab::Heroes => "Heroes",
            HubTab::Bank => "Guild bank",
            HubTab::Candidates => "Recruits",
            HubTab::Missions => "Missions",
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

/// The window's header row: the rename field while renaming, nothing (and no height) otherwise.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubHeader;

/// The guild's level: a round badge on the window's crest, "Guild level N" on hover (issue #21).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubLevelBadge;

/// The level badge's number.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubLevelText;

/// The guild's gold, at the right end of the tab row (issue #21): the sum its coins show.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HubGold(pub Option<u64>);

/// What a button in the header (or the banner's edit icon, `Rename`) does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubButton {
    Rename,
    SaveName,
    CancelName,
    /// Back to the main menu: the icon in the window's top-right corner (issue #23).
    LogOut,
}

/// The Log out button's icon, a Hearthstone-like rune (issue #23, `[PRES-119]`); its file is on the
/// derived asset list (`tools/asset-manifest/src/derive.rs`).
pub const LOG_OUT_ICON: &str = "INV_Misc_Rune_01";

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
        .add_systems(OnEnter(AppState::Hub), (forget_scroll, open_hub).chain())
        .add_systems(OnEnter(AppState::HeroCreation), forget_tab)
        .add_systems(
            Update,
            (
                read_tabs,
                follow_tab,
                read_header,
                build_header,
                build_marks,
            )
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
}

/// Scroll positions are kept while the player stays in the hub, across tab switches, and forgotten
/// when they come back to it (`[PRES-138]`, issue #67 D2 (a)). Forgetting on entry, not on exit:
/// the hub's lists are despawned on leaving, and saving their places then would refill the memory.
fn forget_scroll(mut memory: ResMut<ScrollMemory>) {
    memory.forget();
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
    // Log out sits in the window's top-right corner, as the client's close button does, short enough
    // to end above the body. Spawned once and never rebuilt.
    commands
        .spawn((
            ChildOf(frame),
            Node {
                position_type: PositionType::Absolute,
                top: px(theme::LOG_OUT_INSET),
                right: px(theme::LOG_OUT_INSET),
                ..default()
            },
            ZIndex(3),
        ))
        .with_child((
            icon_button_sized(
                &fonts,
                IconRef(LOG_OUT_ICON.to_owned()),
                "Log out",
                theme::LOG_OUT,
            ),
            HubButton::LogOut,
            Tooltip(vec![
                TipLine::new("Log out", TipTone::Title(theme::WINDOW_TITLE)),
                TipLine::new("Back to the main menu", TipTone::Body),
            ]),
        ));
    commands.spawn((
        ChildOf(frame),
        HubHeader,
        Node {
            // No rename under way, no room: the body starts under the banner.
            display: Display::None,
            flex_shrink: 0.0,
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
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
    // The row is spawned on its first tab; `follow_tab` moves it to the resource's. The gold goes at
    // its right end, after the tabs, like the money at the foot of the client's bags.
    let tabs = commands
        .spawn((ChildOf(root), HubTabs, bottom_tabs(&fonts, &labels, true)))
        .id();
    commands.spawn((
        ChildOf(tabs),
        HubGold::default(),
        Node {
            margin: UiRect::left(Val::Auto),
            align_self: AlignSelf::Center,
            flex_shrink: 0.0,
            ..default()
        },
    ));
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

/// Rename and Log out; a modal's yes renames.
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
                    HubButton::LogOut => {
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
    mut headers: Query<(Entity, Option<&Children>, &mut Node), With<HubHeader>>,
    windows: Query<Entity, With<HubWindow>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    inner: Query<(), With<UiWindow>>,
    mut titles: Query<&mut Text, With<WindowTitle>>,
    buttons: Query<&HubButton>,
    names: Query<&TextValue, With<GuildNameField>>,
) {
    let Some((header, old, mut shown)) = headers.iter_mut().next() else {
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
    state.stale = false;
    state.built_from = Some(builds);
    // The banner's title, found under the window: its own, not the hall's windows'.
    for frame in &windows {
        for below in children.iter_descendants(frame) {
            if let Ok(mut title) = titles.get_mut(below)
                && in_own_window(&parents, &inner, below, frame)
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
    // The rename, while it is under way; with none, the header takes no room.
    let display = if state.renaming {
        Display::Flex
    } else {
        Display::None
    };
    if shown.display != display {
        shown.display = display;
    }
    let renaming = commands.spawn((ChildOf(header), row())).id();
    let mut built: Vec<(HubButton, Entity)> = Vec::new();
    let mut add = |commands: &mut Commands, at: Entity, label: &str, meaning: HubButton| {
        let id = commands
            .spawn((ChildOf(at), button(&fonts, label), meaning))
            .id();
        built.push((meaning, id));
    };
    let mut field = None;
    if state.renaming {
        let max = usize::from(content.0.tuning().guild.guild_name_rules.max);
        field = Some(
            commands
                .spawn((
                    ChildOf(renaming),
                    text_field(&fonts, typed.unwrap_or_else(|| guild.name.clone()), max),
                    GuildNameField,
                ))
                .id(),
        );
        add(&mut commands, renaming, "Save name", HubButton::SaveName);
        add(&mut commands, renaming, "Cancel", HubButton::CancelName);
    }
    // Rename puts the caret in the field; a button of the header keeps its focus on the new one. The
    // edit icon and Log out are not rebuilt, so a focus on either stays where it is.
    if let (true, Some(field)) = (kept == Some(HubButton::Rename) || field_focused, field) {
        focus.0 = Some(field);
    } else if let Some(kept) = kept
        && matches!(kept, HubButton::SaveName | HubButton::CancelName)
    {
        focus.0 = built.iter().find(|(b, _)| *b == kept).map(|(_, e)| *e);
    }
}

/// The window's marks, each kept in place rather than rebuilt (so a focus on the edit icon holds):
/// the edit icon in the banner, the level badge on the crest, and the gold at the tab row's end.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
fn build_marks(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut session: ResMut<Session>,
    windows: Query<Entity, With<HubWindow>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    inner: Query<(), With<UiWindow>>,
    tails: Query<Option<&Children>, With<WindowTitleTail>>,
    crests: Query<(), With<WindowCrest>>,
    mut badges: Query<(Entity, &ChildOf, &mut Tooltip), With<HubLevelBadge>>,
    mut levels: Query<&mut Text, With<HubLevelText>>,
    mut golds: Query<(Entity, &mut HubGold, Option<&Children>)>,
) {
    let Some(guild) = session.view().guild.clone() else {
        return;
    };
    for frame in &windows {
        for below in children.iter_descendants(frame) {
            // The hub window's own banner and crest, not those of the windows in its body.
            if !in_own_window(&parents, &inner, below, frame) {
                continue;
            }
            if let Ok(None) = tails.get(below) {
                commands.spawn((
                    ChildOf(below),
                    edit_button(&fonts, "Rename"),
                    HubButton::Rename,
                    Tooltip(vec![TipLine::new("Rename the guild", TipTone::Body)]),
                ));
            }
            if crests.contains(below) && !badges.iter().any(|(_, on, _)| on.parent() == below) {
                commands.spawn((ChildOf(below), level_badge(&fonts, guild.level)));
            }
        }
    }
    let tip = Tooltip(vec![TipLine::new(
        format!("Guild level {}", guild.level),
        TipTone::Body,
    )]);
    let number = guild.level.to_string();
    for (badge, _, mut shown) in &mut badges {
        if *shown != tip {
            *shown = tip.clone();
        }
        for below in children.iter_descendants(badge) {
            if let Ok(mut text) = levels.get_mut(below)
                && text.0 != number
            {
                text.0.clone_from(&number);
            }
        }
    }
    for (holder, mut gold, old) in &mut golds {
        if gold.0 == Some(guild.gold_copper) {
            continue;
        }
        gold.0 = Some(guild.gold_copper);
        for child in old.into_iter().flatten() {
            commands.entity(*child).despawn();
        }
        commands.spawn((
            ChildOf(holder),
            coins(&fonts, &money_coins(guild.gold_copper), theme::FONT_BODY),
        ));
    }
}

/// Whether `at` belongs to `frame` itself rather than to a window inside it: the nearest window
/// above it is `frame`.
fn in_own_window(
    parents: &Query<&ChildOf>,
    windows: &Query<(), With<UiWindow>>,
    at: Entity,
    frame: Entity,
) -> bool {
    parents
        .iter_ancestors(at)
        .find(|up| windows.contains(*up))
        .is_some_and(|up| up == frame)
}

/// The guild's level as a round badge at the crest's lower right. Unlike the crest, it is hovered, so
/// its tooltip shows.
fn level_badge(fonts: &UiFonts, level: impl std::fmt::Display) -> impl Bundle {
    (
        HubLevelBadge,
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            bottom: px(0),
            width: px(theme::LEVEL_BADGE),
            height: px(theme::LEVEL_BADGE),
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            border_radius: BorderRadius::MAX,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::BORDER),
        // In Native the minimap button's ring, on a solid ground so the number reads (issue #37,
        // `[PRES-129]`); `OpaqueFill` does nothing until the ring is worn.
        NativeSkin(Skin::Art(Part::TrackingRing)),
        OpaqueFill,
        Tooltip(vec![TipLine::new(
            format!("Guild level {level}"),
            TipTone::Body,
        )]),
        children![(
            HubLevelText,
            Pickable::IGNORE,
            theme::text(
                fonts,
                level.to_string(),
                theme::FONT_SMALL,
                theme::WINDOW_TITLE
            ),
        )],
    )
}
