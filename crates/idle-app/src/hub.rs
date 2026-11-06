//! The hub's frame (spec 10 §3.7): a row of tabs over the body the selected tab's screen fills. The
//! Guild Hall (`hall/`), the hero sheet (`sheet/`), the guild bank (`bank/`), Candidates
//! (`candidates.rs`), History (`history.rs`) and Settings (`settings/`). `1–6` and `Tab` pick a tab
//! (`[PRES-062]`).

use bevy::prelude::*;
use idle_sim::state::HeroId;

use crate::states::AppState;
use crate::ui::{Tabs, UiEvent, UiFonts, tabs, theme};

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

/// The tab row.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubTabs;

/// Where a tab's screen goes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubBody;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<HubTab>()
        .init_resource::<SheetHero>()
        .add_systems(OnEnter(AppState::Hub), open_hub)
        .add_systems(OnEnter(AppState::HeroCreation), forget_tab)
        .add_systems(
            Update,
            (read_tabs, follow_tab)
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
}

fn forget_tab(mut tab: ResMut<HubTab>, mut hero: ResMut<SheetHero>) {
    *tab = HubTab::default();
    hero.0 = None;
}

fn open_hub(mut commands: Commands, fonts: Res<UiFonts>) {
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
                row_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();
    // The row is spawned on its first tab; `follow_tab` moves it to the resource's.
    let holder = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .id();
    commands.spawn((ChildOf(holder), HubTabs, tabs(&fonts, &labels, true)));
    commands.spawn((
        ChildOf(root),
        HubBody,
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            flex_direction: FlexDirection::Column,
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
