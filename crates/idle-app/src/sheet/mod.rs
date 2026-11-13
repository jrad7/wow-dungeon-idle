//! The hero sheet, the hub's Heroes tab (spec 10 §3.7, spec 08 §3.3, §3.4, issue #26, `[PRES-125]`):
//! three windows in a row. "Heroes" lists the roster in the Guild Hall's rows, the shown hero's picked;
//! a press shows that hero. The hero's window, titled with their name, has the client's Character and
//! Talents tabs hanging under it ([`SheetPage`], no hotkeys, so `1–6` stay the hub's). Character is the
//! client's character frame: the paper doll's item slots round a space for the model
//! ([`SheetModelHole`], the world showing through, where [`stage`] stands the hero's model in their
//! gear), sized from the room, and beside it the name, the
//! `StatBlock` table, traits and lifetime stats. A press on a slot picks it ([`SheetSlot`]); the bank
//! window's header then names it and what is worn there, with Unequip. Talents holds the tiers with a
//! pick for each waiting one, then the spec's abilities. "From the bank" is the client's bank: a grid of
//! item icons, seven to a row, of what the bank holds that the hero can wear, upgrades first with the
//! upgrade arrow, narrowed to the picked slot by the sim's slot rule; a press on an icon equips it where
//! the sim puts it. Everything has a tooltip (`[PRES-063]`), a bank icon's with what is worn beside it.
//!
//! Built from the snapshot alone (`[PRES-050]`), and rebuilt when it is or a pick moves, as the hall is.
//! The commands are `Equip`, `Unequip` and `PickTalent`; a refusal is a toast (`[PRES-111]`).

pub mod model;
pub mod stage;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::classes::ClassDef;
use idle_content::id::{TalentId, kind};
use idle_content::progression::Slot;
use idle_sim::Command;
use idle_sim::snapshot::{HeroView, ItemView, Snapshot};
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::choice_ui::name_of;
use crate::hall::{hero_line, hero_row};
use crate::hub::{HubBody, HubTab, SheetHero};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::tooltips::{
    ability_tooltip, item_icon, item_tooltip, talent_tooltip, trait_tooltip, worn_tooltip,
};
use crate::ui::{
    Disabled, GoldEdge, ItemSlotSide, PortraitSource, SeeThrough, Tabs, TipCompare, TipIcon,
    TipLine, TipTone, Tooltip, UiButton, UiEvent, UiFonts, bank_frame, bank_slot, bottom_tabs,
    button, gold_dot, gold_edge, item_slot, opaque_window, scroll_body, theme, wrap_row,
};
use model::{
    BOTTOM, LEFT, RIGHT, Roster, TierRow, bank_fill, bank_side, class_of, doll_side, empty_part,
    fitting_slots, lifetime_rows, options, slot_label, stat_rows, tier_rows, upgrade_mark,
    upgrade_slots, wearable,
};

/// What a button on the sheet does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum SheetButton {
    Hero(HeroId),
    /// A paper-doll slot: picks it, or unpicks it if it is the picked one.
    Slot(Slot),
    Unequip(Slot),
    Equip(ItemInstanceId),
    Talent(String),
}

/// The hero window's page, picked by the tabs under it (issue #26, D3): kept when the shown hero
/// changes, back to Character when the hub is left.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetPage {
    #[default]
    Character,
    Talents,
}

impl SheetPage {
    /// In the tab row's order.
    pub const ALL: [Self; 2] = [Self::Character, Self::Talents];

    pub fn label(self) -> &'static str {
        match self {
            Self::Character => "Character",
            Self::Talents => "Talents",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }
}

/// The paper-doll slot picked on the Character page (issue #26), which the bank window reads: cleared
/// when the shown hero changes or the hub is left, kept through an unequip.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SheetSlot(pub Option<Slot>);

/// The paper doll's space for the hero's model, between the slot columns: it cuts a hole in the
/// windows' fill ([`SeeThrough`]) so the world shows there.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetModelHole;

/// The gold dot on a paper-doll slot the bank holds an upgrade for (issue #27, D5 (a)).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotUpgradeDot;

/// The paper doll's area, the slots and the model's space, measured for the slots' side.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct DollArea;

/// A paper-doll item slot, sized with the room.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct DollSlot;

/// The paper-doll slots' side last measured, so a rebuild starts at it.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
struct DollSide(f32);

impl Default for DollSide {
    fn default() -> Self {
        Self(theme::ITEM_SLOT)
    }
}

/// The bank window's scrolling body, measured for the grid's cell side.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct BankArea;

/// A cell of the bank grid, sized with the window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct BankCell;

/// The bank grid's cell side last measured, so a rebuild starts at it.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
struct BankSide(f32);

impl Default for BankSide {
    fn default() -> Self {
        Self(theme::ITEM_SLOT)
    }
}

/// The Character / Talents tab row under the hero window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetTabs;

/// The sheet's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct SheetRoot;

#[derive(Resource, Debug, Default)]
struct SheetState {
    built_from: Option<(u64, Option<HeroId>, SheetPage, Option<Slot>)>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SheetState>()
        .init_resource::<SheetPage>()
        .init_resource::<SheetSlot>()
        .init_resource::<DollSide>()
        .init_resource::<BankSide>()
        .add_systems(OnExit(AppState::Hub), forget_page)
        .add_systems(
            Update,
            (
                read_sheet,
                build_sheet,
                follow_page,
                size_doll,
                size_bank,
                stage::stand_model.after(crate::hall::stage::stand_party),
            )
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
    stage::plugin(app);
}

fn forget_page(mut page: ResMut<SheetPage>, mut slot: ResMut<SheetSlot>) {
    *page = SheetPage::default();
    *slot = SheetSlot::default();
}

/// The paper doll's slots take the side the room allows (`[PRES-061]`): measured from the laid-out
/// area, so they follow the window and the UI scale, in place.
fn size_doll(
    areas: Query<&ComputedNode, With<DollArea>>,
    mut side: ResMut<DollSide>,
    mut slots: Query<&mut ItemSlotSide, With<DollSlot>>,
) {
    let Some(area) = areas.iter().next() else {
        return;
    };
    let room = area.size() * area.inverse_scale_factor;
    if room.x <= 0.0 || room.y <= 0.0 {
        return;
    }
    let fits = doll_side(room.x, room.y);
    if side.0 != fits {
        side.0 = fits;
    }
    for mut slot in &mut slots {
        slot.set_if_neq(ItemSlotSide(fits));
    }
}

/// The bank grid's cells take the side its window allows, seven to a row (`[PRES-061]`), in place.
fn size_bank(
    areas: Query<&ComputedNode, With<BankArea>>,
    mut side: ResMut<BankSide>,
    mut cells: Query<&mut ItemSlotSide, With<BankCell>>,
) {
    let Some(area) = areas.iter().next() else {
        return;
    };
    let width = area.size().x * area.inverse_scale_factor;
    if width <= 0.0 {
        return;
    }
    let fits = bank_side(width);
    if side.0 != fits {
        side.0 = fits;
    }
    for mut cell in &mut cells {
        cell.set_if_neq(ItemSlotSide(fits));
    }
}

/// The tab row shows the page, once it is built (it is spawned on its first tab).
fn follow_page(page: Res<SheetPage>, mut rows: Query<&mut Tabs, With<SheetTabs>>) {
    for mut row in &mut rows {
        if row.selected != page.index() {
            row.selected = page.index();
        }
    }
}

fn read_sheet(
    mut events: MessageReader<UiEvent>,
    buttons: Query<&SheetButton, Without<Disabled>>,
    rows: Query<(), With<SheetTabs>>,
    mut hero: ResMut<SheetHero>,
    mut page: ResMut<SheetPage>,
    mut slot: ResMut<SheetSlot>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        if let UiEvent::TabChosen { tabs, index } = *event
            && rows.contains(tabs)
            && let Some(chosen) = SheetPage::ALL.get(index)
            && *page != *chosen
        {
            *page = *chosen;
            continue;
        }
        let UiEvent::Pressed(entity) = *event else {
            continue;
        };
        let Ok(pressed) = buttons.get(entity) else {
            continue;
        };
        if let SheetButton::Hero(id) = pressed {
            if hero.0 != Some(*id) {
                hero.0 = Some(*id);
                slot.0 = None;
            }
            continue;
        }
        if let SheetButton::Slot(at) = pressed {
            slot.0 = if slot.0 == Some(*at) { None } else { Some(*at) };
            continue;
        }
        let Some(shown) = hero.0 else {
            continue;
        };
        match pressed {
            SheetButton::Hero(_) | SheetButton::Slot(_) => {}
            SheetButton::Unequip(slot) => {
                intents.write(Intent::Issue(Command::Unequip {
                    hero: shown,
                    slot: *slot,
                }));
            }
            SheetButton::Equip(item) => {
                intents.write(Intent::Issue(Command::Equip {
                    hero: shown,
                    item: *item,
                }));
            }
            SheetButton::Talent(talent) => {
                if let Ok(talent) = TalentId::new(talent) {
                    intents.write(Intent::Issue(Command::PickTalent {
                        hero: shown,
                        talent,
                    }));
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_sheet(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    tab: Res<HubTab>,
    page: Res<SheetPage>,
    side: Res<DollSide>,
    bank_side: Res<BankSide>,
    mut hero: ResMut<SheetHero>,
    mut slot: ResMut<SheetSlot>,
    mut state: ResMut<SheetState>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<SheetRoot>>,
    buttons: Query<&SheetButton>,
    bodies: Query<Entity, With<HubBody>>,
) {
    if *tab != HubTab::Heroes {
        for root in &roots {
            commands.entity(root).despawn();
        }
        state.built_from = None;
        return;
    }
    let Some(body) = bodies.iter().next() else {
        return;
    };
    session.view();
    let builds = session.view_builds();
    // The hero shown must still be on the roster; else the first.
    let roster = &session.view().roster;
    if hero.0.is_none_or(|id| !roster.iter().any(|h| h.id == id)) {
        hero.0 = roster.first().map(|h| h.id);
        slot.0 = None;
    }
    let key = (builds, hero.0, *page, slot.0);
    if state.built_from == Some(key) {
        return;
    }
    state.built_from = Some(key);
    let snapshot = session.view().clone();
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    for root in &roots {
        commands.entity(root).despawn();
    }
    let built = spawn_sheet(
        &mut commands,
        body,
        &fonts,
        &content.0,
        &snapshot,
        hero.0,
        *page,
        slot.0,
        Sides {
            doll: side.0,
            bank: bank_side.0,
        },
    );
    focus.0 = kept.and_then(|k| built.iter().find(|(b, _)| *b == k).map(|(_, e)| *e));
}

type Built = Vec<(SheetButton, Entity)>;

fn small(fonts: &UiFonts, text: impl Into<String>, colour: Color) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_SMALL, colour)
}

fn body_text(fonts: &UiFonts, text: impl Into<String>, colour: Color) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_BODY, colour)
}

fn heading(fonts: &UiFonts, text: &str) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_HEADING, theme::TEXT_DIM)
}

/// A column holding a window titled `title`, `share` of the width or else the rest, as the hall's
/// columns. Returns the column and the window.
pub(crate) fn column(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    title: &str,
    share: Option<f32>,
) -> (Entity, Entity) {
    let holder = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: share.map_or(Val::Auto, percent),
                flex_grow: if share.is_some() { 0.0 } else { 1.0 },
                flex_shrink: if share.is_some() { 0.0 } else { 1.0 },
                min_width: px(0),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(holder), opaque_window(fonts, title, None)))
        .id();
    (holder, frame)
}

/// A scrolling body in `parent`, taking the room left.
fn scrolling(commands: &mut Commands, parent: Entity) -> Entity {
    commands.spawn((ChildOf(parent), scroll_body())).id()
}

/// A row of a table: a label a fixed width, then what follows it.
fn row(commands: &mut Commands, parent: Entity, tip: Option<Vec<TipLine>>) -> Entity {
    let mut entity = commands.spawn((
        ChildOf(parent),
        Node {
            column_gap: px(theme::SPACE_M),
            align_items: AlignItems::Center,
            min_height: px(theme::LIST_ROW),
            ..default()
        },
    ));
    if let Some(tip) = tip {
        entity.insert(Tooltip(tip));
    }
    entity.id()
}

/// Gives an item's tooltip anchor the item's icon, for the panel's top-left corner (issue #9).
fn tip_icon(commands: &mut Commands, at: Entity, item: &ItemView) {
    if let Some(icon) = item_icon(item) {
        commands.entity(at).insert(TipIcon(icon));
    }
}

fn label(commands: &mut Commands, parent: Entity, fonts: &UiFonts, text: &str) {
    commands.spawn((
        ChildOf(parent),
        Node {
            width: px(theme::SHEET_LABEL_WIDTH),
            flex_shrink: 0.0,
            ..default()
        },
        children![body_text(fonts, text, theme::TEXT_DIM)],
    ));
}

#[allow(
    clippy::too_many_arguments,
    reason = "a button's label, meaning, look and tooltip"
)]
fn sheet_button(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    text: impl Into<String>,
    pressed: SheetButton,
    picked: bool,
    tip: Option<Vec<TipLine>>,
    built: &mut Built,
) -> Entity {
    let mut entity = commands.spawn((ChildOf(parent), button(fonts, text), pressed.clone()));
    if picked {
        entity.insert(UiButton::picked());
    }
    if let Some(tip) = tip {
        entity.insert(Tooltip(tip));
    }
    let id = entity.id();
    built.push((pressed, id));
    id
}

/// The tab: the Heroes window, the hero's window with its tabs under it, and "From the bank"
/// (`[PRES-125]`).
#[allow(
    clippy::too_many_arguments,
    reason = "what the tab is built from, and where"
)]
fn spawn_sheet(
    commands: &mut Commands,
    body: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    shown: Option<HeroId>,
    page: SheetPage,
    picked: Option<Slot>,
    sides: Sides,
) -> Built {
    let mut built = Built::new();
    let root = commands
        .spawn((
            SheetRoot,
            ChildOf(body),
            DespawnOnExit(AppState::Hub),
            TabGroup::default(),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::SPACE_L),
                ..default()
            },
        ))
        .id();

    // The roster, in the Guild Hall's rows (D1 (a)); the shown hero's row in the Guild Hall's gold
    // border (issue #27), not the list's picked highlight.
    let (_, heroes) = column(
        commands,
        root,
        fonts,
        "Heroes",
        Some(theme::SHEET_ROSTER_SHARE),
    );
    let rows = scrolling(commands, heroes);
    for hero in &snapshot.roster {
        let (row, _) = hero_row(commands, rows, fonts, db, hero);
        let meaning = SheetButton::Hero(hero.id);
        commands.entity(row).insert(meaning.clone());
        commands
            .spawn((ChildOf(row), gold_edge()))
            .insert(GoldEdge(Some(hero.id) == shown));
        built.push((meaning, row));
    }

    let hero = shown.and_then(|id| snapshot.roster.iter().find(|h| h.id == id));
    let title = hero.map_or("Hero", |h| h.name.as_str());
    let (holder, frame) = column(commands, root, fonts, title, Some(theme::SHEET_HERO_SHARE));
    // The hero window's tabs, hanging under it as the client's character frame's (D3 (a)).
    let labels = SheetPage::ALL.map(SheetPage::label);
    commands.spawn((
        ChildOf(holder),
        SheetTabs,
        bottom_tabs(fonts, &labels, false),
    ));
    let (_, bank) = column(commands, root, fonts, "From the bank", None);
    let Some(hero) = hero else {
        return built;
    };
    let names = Roster {
        heroes: &snapshot.roster,
    };
    match page {
        SheetPage::Character => {
            let upgrades = class_of(db, hero)
                .map(|class| upgrade_slots(&snapshot.inventory, hero.id, class))
                .unwrap_or_default();
            let doll = Doll {
                picked,
                side: sides.doll,
                upgrades: &upgrades,
            };
            character_page(commands, frame, fonts, db, hero, &names, doll, &mut built);
        }
        SheetPage::Talents => talents_page(commands, frame, fonts, db, hero, &mut built),
    }
    bank_header(commands, bank, fonts, hero, &names, picked, &mut built);
    let shelf = Shelf {
        picked,
        side: sides.bank,
    };
    bank_grid(
        commands, bank, fonts, db, snapshot, hero, &names, shelf, &mut built,
    );
    built
}

/// The paper doll's and the bank grid's cell sides, as last measured.
#[derive(Clone, Copy, Debug)]
struct Sides {
    doll: f32,
    bank: f32,
}

/// The bank grid's picked slot (which narrows it) and its cells' side.
#[derive(Clone, Copy, Debug)]
struct Shelf {
    picked: Option<Slot>,
    side: f32,
}

/// The paper doll's picked slot and its slots' side.
#[derive(Clone, Copy, Debug)]
struct Doll<'a> {
    picked: Option<Slot>,
    side: f32,
    /// The slots the bank holds an upgrade for.
    upgrades: &'a [Slot],
}

/// A flex box laying its children out `direction`, `gap` apart.
fn flex(direction: FlexDirection, gap: f32) -> Node {
    Node {
        flex_direction: direction,
        row_gap: px(gap),
        column_gap: px(gap),
        align_items: AlignItems::Center,
        ..default()
    }
}

/// The Character page (D2 (a)): the paper doll, its slot columns round the model's space over the
/// weapon row, and the stats column beside it.
#[allow(
    clippy::too_many_arguments,
    reason = "what the page is built from, and where"
)]
fn character_page(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    hero: &HeroView,
    names: &Roster,
    doll: Doll,
    built: &mut Built,
) {
    let page = commands
        .spawn((
            ChildOf(frame),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();
    let gap = theme::PAPER_SLOT_GAP;
    let area = commands
        .spawn((
            ChildOf(page),
            DollArea,
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                min_height: px(0),
                ..flex(FlexDirection::Column, gap)
            },
        ))
        .id();
    let top = commands
        .spawn((
            ChildOf(area),
            Node {
                width: percent(100),
                flex_grow: 1.0,
                min_height: px(0),
                align_items: AlignItems::Start,
                ..flex(FlexDirection::Row, gap)
            },
        ))
        .id();
    let left = commands
        .spawn((ChildOf(top), flex(FlexDirection::Column, gap)))
        .id();
    commands.spawn((
        ChildOf(top),
        SheetModelHole,
        SeeThrough,
        Node {
            flex_grow: 1.0,
            align_self: AlignSelf::Stretch,
            min_width: px(0),
            ..default()
        },
        Pickable::IGNORE,
    ));
    let right = commands
        .spawn((ChildOf(top), flex(FlexDirection::Column, gap)))
        .id();
    let bottom = commands
        .spawn((ChildOf(area), flex(FlexDirection::Row, gap)))
        .id();
    for (column, slots) in [
        (left, &LEFT[..]),
        (right, &RIGHT[..]),
        (bottom, &BOTTOM[..]),
    ] {
        for slot in slots {
            doll_slot(commands, column, hero, names, *slot, doll, built);
        }
    }

    // Who they are, their stats, traits and lifetime, beside the doll.
    let holder = commands
        .spawn((
            ChildOf(page),
            Node {
                width: percent(theme::SHEET_STATS_SHARE),
                flex_shrink: 0.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let about = scrolling(commands, holder);
    commands.spawn((
        ChildOf(about),
        theme::text(
            fonts,
            hero.name.clone(),
            theme::FONT_TITLE,
            theme::rarity_colour(hero.rarity),
        ),
    ));
    commands.spawn((
        ChildOf(about),
        small(fonts, hero_line(db, hero), theme::TEXT),
    ));
    commands.spawn((
        ChildOf(about),
        small(fonts, format!("{} XP", hero.xp), theme::TEXT_DIM),
    ));
    commands.spawn((ChildOf(about), heading(fonts, "Stats")));
    for (name, value) in stat_rows(db, hero) {
        let at = row(commands, about, None);
        label(commands, at, fonts, &name);
        commands.spawn((ChildOf(at), body_text(fonts, value, theme::TEXT)));
    }
    commands.spawn((ChildOf(about), heading(fonts, "Traits")));
    for id in &hero.traits {
        let at = row(commands, about, Some(trait_tooltip(db, id)));
        commands.spawn((
            ChildOf(at),
            body_text(
                fonts,
                name_of::<kind::Trait>(db, id, |d| d.name.clone()),
                theme::TEXT,
            ),
        ));
    }
    commands.spawn((ChildOf(about), heading(fonts, "Lifetime")));
    for (name, value) in lifetime_rows(hero) {
        let at = row(commands, about, None);
        label(commands, at, fonts, &name);
        commands.spawn((ChildOf(at), body_text(fonts, value, theme::TEXT)));
    }
}

/// One paper-doll slot: the worn item's icon and tooltip, or the slot's empty picture and name; a
/// press picks it (`[PRES-062]`).
fn doll_slot(
    commands: &mut Commands,
    parent: Entity,
    hero: &HeroView,
    names: &Roster,
    slot: Slot,
    doll: Doll,
    built: &mut Built,
) {
    let worn = hero.equipment.iter().find(|e| e.slot == slot);
    let icon = worn
        .and_then(|e| item_icon(&e.item))
        .map(PortraitSource::Icon);
    let meaning = SheetButton::Slot(slot);
    let tip = match worn {
        Some(worn) => item_tooltip(&worn.item, names),
        None => vec![
            TipLine::new(slot_label(slot), TipTone::Title(theme::TEXT)),
            TipLine::new("Empty", TipTone::Dim),
        ],
    };
    let at = commands
        .spawn((
            ChildOf(parent),
            item_slot(
                icon,
                Some(empty_part(slot)),
                worn.and_then(|e| e.item.quality),
                doll.side,
                false,
            ),
            DollSlot,
            meaning.clone(),
            Tooltip(tip),
        ))
        .id();
    if let Some(worn) = worn {
        tip_icon(commands, at, &worn.item);
    }
    if doll.upgrades.contains(&slot) {
        // Over the slot's own layers (rim, quality edge, hover, pick, arrow).
        commands.spawn((ChildOf(at), SlotUpgradeDot, gold_dot(4)));
    }
    if doll.picked == Some(slot) {
        commands.entity(at).insert(UiButton::picked());
    }
    built.push((meaning, at));
}

/// The bank window's header while a slot is picked: the slot and what is worn there in its quality's
/// colour, with Unequip (`[PRES-111]`); an empty slot says so.
fn bank_header(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    hero: &HeroView,
    names: &Roster,
    picked: Option<Slot>,
    built: &mut Built,
) {
    let Some(slot) = picked else {
        return;
    };
    let worn = hero.equipment.iter().find(|e| e.slot == slot);
    let at = row(commands, frame, worn.map(|e| item_tooltip(&e.item, names)));
    let (words, colour) = match worn {
        Some(worn) => (
            format!(
                "{}: {}",
                slot_label(slot),
                worn.item
                    .name
                    .clone()
                    .unwrap_or_else(|| "Unknown item".to_owned())
            ),
            theme::quality_colour(
                worn.item
                    .quality
                    .unwrap_or(idle_content::progression::Quality::Common),
            ),
        ),
        None => (format!("{}: Empty", slot_label(slot)), theme::TEXT_DISABLED),
    };
    commands.spawn((
        ChildOf(at),
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            ..default()
        },
        children![body_text(fonts, words, colour)],
    ));
    if let Some(worn) = worn {
        tip_icon(commands, at, &worn.item);
        let off = sheet_button(
            commands,
            at,
            fonts,
            "Unequip",
            SheetButton::Unequip(slot),
            false,
            Some(item_tooltip(&worn.item, names)),
            built,
        );
        tip_icon(commands, off, &worn.item);
    }
}

/// "From the bank" as the client's bank (issue #26, `[PRES-125]`): a grid of item icons, seven to a
/// row, of what the bank holds that they can wear, upgrades first and arrowed; narrowed to the picked
/// slot by the sim's slot rule (D6, D7). Each icon has the item's tooltip and, beside it, what they wear
/// in the slots it goes into (`[PRES-115]`); a press equips it where the sim puts it (D5). The last row
/// is filled to seven with the bank's empty slot.
#[allow(
    clippy::too_many_arguments,
    reason = "what the grid is built from, and where"
)]
fn bank_grid(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    hero: &HeroView,
    names: &Roster,
    shelf: Shelf,
    built: &mut Built,
) {
    let class = class_of(db, hero);
    let filter = shelf.picked.zip(class);
    let items = wearable(&snapshot.inventory, hero.id, class, shelf.picked);
    if items.is_empty() {
        let words = match filter {
            Some((slot, _)) => {
                format!("Nothing in the bank they can wear for {}", slot_label(slot))
            }
            None => "Nothing in the bank they can wear".to_owned(),
        };
        commands.spawn((ChildOf(frame), small(fonts, words, theme::TEXT_DIM)));
        return;
    }
    let area = commands
        .spawn((ChildOf(frame), BankArea, scroll_body()))
        .id();
    let grid = commands
        .spawn((ChildOf(area), bank_frame(theme::BANK_COLUMNS as u16)))
        .id();
    for item in &items {
        let upgrade = upgrade_mark(item, hero.id);
        let meaning = SheetButton::Equip(item.id);
        let wearer = class.map(|class| (hero, class));
        let at = bank_cell(
            commands,
            grid,
            fonts,
            item,
            names,
            shelf.side,
            upgrade.is_some(),
            wearer,
        );
        commands.entity(at).insert((BankCell, meaning.clone()));
        built.push((meaning, at));
    }
    for _ in 0..bank_fill(items.len()) {
        commands
            .spawn((
                ChildOf(grid),
                bank_slot(None, None, shelf.side, false),
                BankCell,
                Disabled,
            ))
            .remove::<TabIndex>();
    }
}

/// One bank cell holding `item` (issue #27 D4 (a), shared with the Guild bank tab, issue #29): its
/// icon on the bag's socket `side` square, its quality edge, the upgrade arrow if `upgrade`, its stack
/// count, and its tooltip (`[PRES-063]`); with a `wearer`, beside the tooltip what they wear in the
/// slots it goes into (`[PRES-115]`). The screen adds the cell's meaning and its sizing marker.
#[allow(clippy::too_many_arguments, reason = "what the cell shows, and where")]
pub(crate) fn bank_cell(
    commands: &mut Commands,
    grid: Entity,
    fonts: &UiFonts,
    item: &ItemView,
    names: &Roster,
    side: f32,
    upgrade: bool,
    wearer: Option<(&HeroView, &ClassDef)>,
) -> Entity {
    let at = commands
        .spawn((
            ChildOf(grid),
            bank_slot(
                item_icon(item).map(PortraitSource::Icon),
                item.quality,
                side,
                upgrade,
            ),
            Tooltip(item_tooltip(item, names)),
        ))
        .id();
    tip_icon(commands, at, item);
    if let Some((hero, class)) = wearer {
        let delta = item
            .upgrades
            .iter()
            .find(|u| u.hero == hero.id)
            .map(|u| u.delta);
        let panels: Vec<_> = fitting_slots(item, class)
            .into_iter()
            .enumerate()
            .map(|(i, slot)| {
                let worn = hero.equipment.iter().find(|e| e.slot == slot);
                worn_tooltip(
                    &hero.name,
                    slot,
                    worn.map(|e| &e.item),
                    delta,
                    i == 0,
                    names,
                )
            })
            .collect();
        if !panels.is_empty() {
            commands.entity(at).insert(TipCompare(panels));
        }
    }
    if item.count > 1 {
        commands.spawn((
            ChildOf(at),
            Node {
                position_type: PositionType::Absolute,
                right: px(theme::SPACE_XS),
                bottom: px(0),
                ..default()
            },
            ZIndex(3),
            Pickable::IGNORE,
            small(fonts, item.count.to_string(), theme::TEXT),
        ));
    }
    at
}

/// The Talents page (D8 (a)): the tiers, a pick for each waiting one, then the spec's abilities, as
/// the old Talents column had them (the talents redesign is a later issue).
fn talents_page(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    hero: &HeroView,
    built: &mut Built,
) {
    let talents = scrolling(commands, frame);
    commands.spawn((ChildOf(talents), heading(fonts, "Talents")));
    for tier in tier_rows(db, hero) {
        match tier {
            TierRow::Picked { tier, talent } => {
                let def = idle_content::id::TalentId::new(&talent)
                    .ok()
                    .and_then(|id| db.by_id(&id));
                let at = row(commands, talents, def.map(|d| talent_tooltip(db, d)));
                label(commands, at, fonts, &format!("Level {tier}"));
                commands.spawn((
                    ChildOf(at),
                    body_text(
                        fonts,
                        def.map_or(talent.clone(), |d| d.name.clone()),
                        theme::TEXT,
                    ),
                ));
            }
            TierRow::Pending { tier, .. } => {
                commands.spawn((
                    ChildOf(talents),
                    body_text(fonts, format!("Level {tier}: pick one"), theme::TEXT_TITLE),
                ));
                let picks = commands.spawn((ChildOf(talents), wrap_row())).id();
                for option in options(db, &hero.spec, tier) {
                    sheet_button(
                        commands,
                        picks,
                        fonts,
                        option.name.clone(),
                        SheetButton::Talent(option.id.as_str().to_owned()),
                        false,
                        Some(talent_tooltip(db, option)),
                        built,
                    );
                }
            }
            TierRow::Ahead { tier } => {
                let at = row(commands, talents, None);
                label(commands, at, fonts, &format!("Level {tier}"));
                commands.spawn((
                    ChildOf(at),
                    body_text(fonts, "Not reached yet", theme::TEXT_DISABLED),
                ));
            }
        }
    }
    commands.spawn((ChildOf(talents), heading(fonts, "Abilities")));
    let kit = db
        .table::<kind::Spec>()
        .key_str(&hero.spec)
        .map(|k| db.get(k).kit.clone())
        .unwrap_or_default();
    for id in kit {
        let Some(def) = db.by_id(&id) else {
            continue;
        };
        let ready = def.unlock_level <= hero.level;
        let at = row(commands, talents, Some(ability_tooltip(db, def)));
        commands.spawn((
            ChildOf(at),
            body_text(
                fonts,
                if ready {
                    def.name.clone()
                } else {
                    format!("{} (level {})", def.name, def.unlock_level)
                },
                if ready {
                    theme::TEXT
                } else {
                    theme::TEXT_DISABLED
                },
            ),
        ));
    }
}
