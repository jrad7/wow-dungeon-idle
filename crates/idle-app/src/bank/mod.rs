//! The guild bank, a hub tab (spec 10 §3.7, spec 08 §3.6, §3.8, issue #29, `[PRES-126]`): the client's
//! bank, in the Heroes tab's three opaque windows. "Heroes" is an "Everyone" row and the roster in the
//! Guild Hall's rows, the picked one in the gold border: whose upgrades are arrowed and sorted first.
//! "Guild bank" is a strip of filter icons (a stock gear icon per slot group the bank holds something
//! for, issue #30, then a class crest per class; a press narrows, a second clears), the crowded warning over
//! `bank_warn_count`, the grid of item icons in bank sockets (as many columns as fit at the client's
//! size, never fewer than seven, the last row and at least four rows filled with empty sockets), and
//! the money in coins with the item count at the foot. A press on a cell picks the item (a second
//! unpicks it); "Item" then shows it with its tooltip's lines, *Equip on* as the portrait of each hero
//! the sim says can wear it, and Sell and Destroy as the loot window's gold coin and red cross.
//! Selling and destroying ask first, and so does *Sell all* by quality at the Item window's foot,
//! which sends one `SellItem` per item, upgrades included unless *Keep upgrades* holds them back.
//!
//! Built from the snapshot alone (`[PRES-050]`) and rebuilt when it is, a filter or pick moves, or the
//! grid's column count does. A refusal is a toast (`[PRES-111]`).

pub mod model;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::progression::Quality;
use idle_render::IconRef;
use idle_sim::Command;
use idle_sim::snapshot::{InventoryView, ItemView, Snapshot};
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::hall::hero_row;
use crate::hall::model::race_portrait;
use crate::hub::{HubBody, HubTab};
use crate::player::describe::{money, money_coins};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::sheet::model::{Roster, class_of};
use crate::sheet::{bank_cell, column};
use crate::states::AppState;
use crate::tooltips::{item_icon, item_tooltip};
use crate::ui::{
    Disabled, GoldEdge, IconLabel, ItemSlotSide, KeepScroll, ModalSpec, PortraitSource, RollFace,
    ScrollKey, TipIcon, TipLine, TipTone, Tooltip, UiButton, UiEvent, UiFonts, bank_frame,
    bank_slot, button, check_box, coins, gold_edge, item_slot, modal, roll_button_captioned,
    scroll_body, selectable_row_frame, spawn_tip_line, theme, tinted_item_slot, tip_text, wrap_row,
};
use model::{
    Filters, SALE_QUALITIES, SlotGroup, bank_columns, bank_rows, best_gain, bulk_kept, bulk_sale,
    bulk_upgrades, bulk_value, classes, crowded, equippers, in_bank, item_name, shown, slot_groups,
};

/// What a button in the bank does. A press on the picked filter, hero or item clears it.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum BankButton {
    /// A slot group's filter icon.
    Slot(Option<SlotGroup>),
    /// A class's crest, by content id.
    Class(Option<String>),
    /// Whose upgrades are marked; `None` is the "Everyone" row.
    Hero(Option<HeroId>),
    /// A cell of the grid: picks the item for the Item window (issue #29 D2 (a)).
    Item(ItemInstanceId),
    /// Equip the picked item on this hero; the sim picks the slot.
    EquipOn {
        hero: HeroId,
        item: ItemInstanceId,
    },
    Sell(ItemInstanceId),
    Destroy(ItemInstanceId),
    /// Every item of this quality, whatever the filters show; upgrades too unless *Keep upgrades*.
    SellAll(Quality),
    /// The *Keep upgrades* box: on, *Sell all* holds back upgrades for a hero.
    KeepUpgrades,
    /// The strip's Reset button: clears the slot and class filters (issue #29 rev 2).
    ResetFilters,
}

/// The filters, kept between visits to the tab and forgotten with the game.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct BankFilters(pub Filters);

/// The bank's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct BankRoot;

/// What a confirm modal asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    Sell(ItemInstanceId),
    Destroy(ItemInstanceId),
    SellAll(Vec<ItemInstanceId>),
}

#[derive(Resource, Debug, Default)]
struct BankState {
    asked: Option<(Entity, Ask)>,
    built_from: Option<(u64, Filters, usize, usize)>,
}

/// The grid's scrolling body, measured for its columns and cell side.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct BankGridArea;

/// A cell of the grid, an item's or an empty socket, sized with the window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BankGridCell;

/// The grid's columns, rows and cell side as last measured (issue #29 D5 (a), rev 2): a change of
/// columns or rows rebuilds, a change of side resizes the cells in place.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
struct BankGrid {
    columns: usize,
    rows: usize,
    side: f32,
}

impl Default for BankGrid {
    fn default() -> Self {
        Self {
            columns: theme::BANK_COLUMNS,
            rows: theme::BANK_MIN_ROWS,
            side: theme::ITEM_SLOT,
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<BankFilters>()
        .init_resource::<BankState>()
        .init_resource::<BankGrid>()
        .add_systems(OnEnter(AppState::HeroCreation), forget_filters)
        .add_systems(OnExit(AppState::Hub), forget_asked)
        .add_systems(
            Update,
            (read_bank, build_bank, size_grid)
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
}

fn forget_filters(mut filters: ResMut<BankFilters>) {
    filters.0 = Filters::default();
}

fn forget_asked(mut state: ResMut<BankState>) {
    *state = BankState::default();
}

/// The grid takes as many columns as fit its window at the client's cell size, never fewer than
/// seven, widened to the window's width, and as many whole rows as reach its foot (`[PRES-061]`,
/// issue #29 D5 (a), rev 2): measured from the laid-out body, so it follows the window and the UI
/// scale. The body grows with the window and not with the grid, so the rows cannot feed back. The side
/// is set on the cells in place; a new column or row count rebuilds the tab.
fn size_grid(
    areas: Query<&ComputedNode, With<BankGridArea>>,
    mut grid: ResMut<BankGrid>,
    mut cells: Query<&mut ItemSlotSide, With<BankGridCell>>,
) {
    let Some(area) = areas.iter().next() else {
        return;
    };
    let scale = area.inverse_scale_factor;
    let width = (area.size().x - area.scrollbar_size.x) * scale - 2.0 * theme::SPACE_M;
    if width <= 0.0 {
        return;
    }
    let (columns, side) = bank_columns(width);
    let height = (area.size().y - area.scrollbar_size.y) * scale - 2.0 * theme::SPACE_M;
    let rows = bank_rows(height, side);
    let measured = BankGrid {
        columns,
        rows,
        side,
    };
    if *grid != measured {
        *grid = measured;
    }
    for mut cell in &mut cells {
        cell.set_if_neq(ItemSlotSide(side));
    }
}

/// Presses move the filters or ask first; a modal's yes sends what it asked.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_bank(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&BankButton, Without<Disabled>>,
    mut session: ResMut<Session>,
    mut filters: ResMut<BankFilters>,
    mut state: ResMut<BankState>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) => {
                let Ok(pressed) = buttons.get(entity) else {
                    continue;
                };
                match pressed {
                    BankButton::Slot(slot) => {
                        filters.0.slot = if filters.0.slot == *slot { None } else { *slot };
                    }
                    BankButton::Class(class) => {
                        filters.0.class = if filters.0.class == *class {
                            None
                        } else {
                            class.clone()
                        };
                    }
                    BankButton::Hero(hero) => {
                        filters.0.hero = if filters.0.hero == *hero { None } else { *hero };
                    }
                    BankButton::Item(item) => {
                        filters.0.picked = if filters.0.picked == Some(*item) {
                            None
                        } else {
                            Some(*item)
                        };
                    }
                    BankButton::KeepUpgrades => {
                        filters.0.keep_upgrades = !filters.0.keep_upgrades;
                    }
                    BankButton::ResetFilters => filters.0.reset(),
                    BankButton::EquipOn { hero, item } => {
                        intents.write(Intent::Issue(Command::Equip {
                            hero: *hero,
                            item: *item,
                        }));
                    }
                    BankButton::Sell(item) => {
                        let view = session.view();
                        let spec =
                            sell_one_ask(view.inventory.items.iter().find(|i| i.id == *item));
                        let id = ask(&mut commands, &fonts, spec);
                        state.asked = Some((id, Ask::Sell(*item)));
                    }
                    BankButton::Destroy(item) => {
                        let name = session
                            .view()
                            .inventory
                            .items
                            .iter()
                            .find(|i| i.id == *item)
                            .map_or_else(|| "this item".to_owned(), item_name);
                        let id = ask(
                            &mut commands,
                            &fonts,
                            ModalSpec {
                                title: format!("Destroy {name}?"),
                                body: "It is gone for good, and nothing is paid for it.".to_owned(),
                                confirm: "Destroy it".to_owned(),
                                cancel: Some("Keep".to_owned()),
                            },
                        );
                        state.asked = Some((id, Ask::Destroy(*item)));
                    }
                    BankButton::SellAll(quality) => {
                        let view = session.view();
                        let keep = filters.0.keep_upgrades;
                        let bank = in_bank(&view.inventory);
                        let items = bulk_sale(&bank, *quality, keep);
                        let kept = if keep { bulk_kept(&bank, *quality) } else { 0 };
                        let spec = sell_all_ask(
                            &bank,
                            &items,
                            theme::quality_label(*quality),
                            kept,
                            " It sells from the whole bank, whatever the filters show.",
                        );
                        let id = ask(&mut commands, &fonts, spec);
                        state.asked = Some((id, Ask::SellAll(items)));
                    }
                }
            }
            UiEvent::Answered { modal, confirmed } => {
                let Some((asked, what)) = state.asked.take() else {
                    continue;
                };
                if asked != modal {
                    state.asked = Some((asked, what));
                    continue;
                }
                if !confirmed {
                    continue;
                }
                match what {
                    Ask::Sell(item) => {
                        intents.write(Intent::Issue(Command::SellItem { item }));
                    }
                    Ask::Destroy(item) => {
                        intents.write(Intent::Issue(Command::DestroyItem { item }));
                    }
                    // spec 08 §3.8: one `SellItem` per item; the sim stays simple.
                    Ask::SellAll(items) => {
                        for item in items {
                            intents.write(Intent::Issue(Command::SellItem { item }));
                        }
                    }
                }
            }
            UiEvent::TabChosen { .. } | UiEvent::Closed(_) | UiEvent::Edited(_) => {}
        }
    }
}

/// The confirm before one item is sold (spec 08 §3.8; the Heroes tab's right-click too, issue #33
/// D5 (a)): its name and what it brings in, nothing for a quarantined item.
pub(crate) fn sell_one_ask(item: Option<&ItemView>) -> ModalSpec {
    let (name, price) = item.map_or(("this item".to_owned(), 0), |i| {
        (
            item_name(i),
            u64::from(i.sell_price_copper) * u64::from(i.count),
        )
    });
    let body = if price == 0 {
        "It sells for nothing.".to_owned()
    } else {
        format!("The guild gets {}.", money(price))
    };
    ModalSpec {
        title: format!("Sell {name}?"),
        body,
        confirm: "Sell it".to_owned(),
        cancel: Some("Keep".to_owned()),
    }
}

/// The confirm before a *Sell all* (issue #29 D7 (a); the Heroes tab's too, issue #33): the count of
/// `items` and their `what` (a quality's name, or nothing), the value, how many are upgrades, how many
/// upgrades *Keep upgrades* holds back (`kept`), then `whence` says where they are sold from.
pub(crate) fn sell_all_ask(
    inventory: &InventoryView,
    items: &[ItemInstanceId],
    what: &str,
    kept: usize,
    whence: &str,
) -> ModalSpec {
    let value = bulk_value(inventory, items);
    let upgrades = match bulk_upgrades(inventory, items) {
        0 => String::new(),
        1 => " 1 of them is an upgrade for a hero.".to_owned(),
        k => format!(" {k} of them are upgrades for a hero."),
    };
    let kept = match kept {
        0 => String::new(),
        1 => " 1 upgrade is kept.".to_owned(),
        k => format!(" {k} upgrades are kept."),
    };
    let what = if what.is_empty() {
        String::new()
    } else {
        format!(" {what}")
    };
    ModalSpec {
        title: format!(
            "Sell {}{what} {}?",
            items.len(),
            if items.len() == 1 { "item" } else { "items" }
        ),
        body: format!("The guild gets {}.{upgrades}{kept}{whence}", money(value)),
        confirm: "Sell them".to_owned(),
        cancel: Some("Keep".to_owned()),
    }
}

fn ask(commands: &mut Commands, fonts: &UiFonts, spec: ModalSpec) -> Entity {
    commands
        .spawn((DespawnOnExit(AppState::Hub), modal(fonts, spec)))
        .id()
}

/// The bank, built anew when the snapshot or a filter has moved, the focus kept on the same button.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_bank(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    tab: Res<HubTab>,
    mut filters: ResMut<BankFilters>,
    grid: Res<BankGrid>,
    mut state: ResMut<BankState>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<BankRoot>>,
    buttons: Query<&BankButton>,
    bodies: Query<Entity, With<HubBody>>,
) {
    if *tab != HubTab::Bank {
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
    // The hero picked must still be on the roster.
    let roster = &session.view().roster;
    if filters
        .0
        .hero
        .is_some_and(|id| !roster.iter().any(|h| h.id == id))
    {
        filters.0.hero = None;
    }
    // So must the item picked be in the bank (sold, destroyed or equipped, it is gone).
    let bank = &in_bank(&session.view().inventory);
    if filters
        .0
        .picked
        .is_some_and(|id| !bank.items.iter().any(|i| i.id == id))
    {
        filters.0.picked = None;
    }
    let key = (builds, filters.0.clone(), grid.columns, grid.rows);
    if state.built_from.as_ref() == Some(&key) {
        return;
    }
    state.built_from = Some(key);
    let snapshot = session.view().clone();
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    for root in &roots {
        commands.entity(root).despawn();
    }
    let built = spawn_bank(
        &mut commands,
        body,
        &fonts,
        &content.0,
        &snapshot,
        &filters.0,
        *grid,
    );
    focus.0 = kept.and_then(|k| built.iter().find(|(b, _)| *b == k).map(|(_, e)| *e));
}

type Built = Vec<(BankButton, Entity)>;

fn small(fonts: &UiFonts, text: impl Into<String>, colour: Color) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_SMALL, colour)
}

fn body_text(fonts: &UiFonts, text: impl Into<String>, colour: Color) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_BODY, colour)
}

/// A hidden label a script presses an icon by (as [`crate::ui::icon_button_sized`]'s).
fn icon_label(fonts: &UiFonts, text: impl Into<String>) -> impl Bundle {
    (
        IconLabel,
        theme::text(fonts, text, theme::FONT_BODY, theme::TEXT),
        Node {
            display: Display::None,
            ..default()
        },
        Visibility::Hidden,
    )
}

/// A filter icon (issue #29 D4 (a)): picked while it narrows the grid, named on hover and for scripts.
#[allow(
    clippy::too_many_arguments,
    reason = "an icon's picture, meaning, name and whether it is picked"
)]
fn filter_icon(
    commands: &mut Commands,
    strip: Entity,
    fonts: &UiFonts,
    source: PortraitSource,
    name: &str,
    pressed: BankButton,
    picked: bool,
    built: &mut Built,
) {
    let tip = vec![
        TipLine::new(name, TipTone::Title(theme::TEXT)),
        TipLine::new(
            if picked {
                "Showing only these; press again for all"
            } else {
                "Show only these"
            },
            TipTone::Dim,
        ),
    ];
    let at = commands
        .spawn((
            ChildOf(strip),
            item_slot(Some(source), None, None, theme::BANK_FILTER, false),
            pressed.clone(),
            Tooltip(tip),
        ))
        .id();
    commands.spawn((ChildOf(at), icon_label(fonts, name)));
    if picked {
        commands.entity(at).insert(UiButton::picked());
    }
    built.push((pressed, at));
}

/// The tab: the Heroes window, the Guild bank window and the Item window (`[PRES-126]`).
fn spawn_bank(
    commands: &mut Commands,
    body: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    filters: &Filters,
    grid: BankGrid,
) -> Built {
    let mut built = Built::new();
    let root = commands
        .spawn((
            BankRoot,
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
    let names = Roster {
        heroes: &snapshot.roster,
    };
    heroes_window(commands, root, fonts, db, snapshot, filters, &mut built);
    bank_window(
        commands, root, fonts, db, snapshot, filters, grid, &names, &mut built,
    );
    item_window(
        commands, root, fonts, db, snapshot, filters, &names, &mut built,
    );
    built
}

/// "Heroes" (issue #29 D1 (a)): "Everyone", then the roster in the Guild Hall's rows, the picked one in
/// the gold border.
fn heroes_window(
    commands: &mut Commands,
    root: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    filters: &Filters,
    built: &mut Built,
) {
    let (_, frame) = column(
        commands,
        root,
        fonts,
        "Heroes",
        Some(theme::BANK_HEROES_SHARE),
    );
    let rows = commands
        .spawn((
            ChildOf(frame),
            scroll_body(),
            KeepScroll(ScrollKey::one("bank.heroes")),
        ))
        .id();
    let everyone = BankButton::Hero(None);
    let row = commands
        .spawn((
            ChildOf(rows),
            selectable_row_frame(theme::ROSTER_ROW),
            everyone.clone(),
            Tooltip(vec![
                TipLine::new("Everyone", TipTone::Title(theme::TEXT)),
                TipLine::new("Mark and sort first any hero's upgrades", TipTone::Dim),
            ]),
        ))
        .id();
    commands.spawn((ChildOf(row), body_text(fonts, "Everyone", theme::TEXT)));
    commands
        .spawn((ChildOf(row), gold_edge()))
        .insert(GoldEdge(filters.hero.is_none()));
    built.push((everyone, row));
    for hero in &snapshot.roster {
        let (row, _) = hero_row(commands, rows, fonts, db, hero);
        let meaning = BankButton::Hero(Some(hero.id));
        commands.entity(row).insert(meaning.clone());
        commands
            .spawn((ChildOf(row), gold_edge()))
            .insert(GoldEdge(filters.hero == Some(hero.id)));
        built.push((meaning, row));
    }
}

/// "Guild bank" (issue #29 D1, D4, D5 (a)): the filter strip, the crowded warning, the socket grid and
/// the money at the foot.
#[allow(
    clippy::too_many_arguments,
    reason = "what the window is built from, and where"
)]
fn bank_window(
    commands: &mut Commands,
    root: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    filters: &Filters,
    grid: BankGrid,
    names: &Roster,
    built: &mut Built,
) {
    let inventory = &in_bank(&snapshot.inventory);
    let (_, frame) = column(commands, root, fonts, "Guild bank", None);
    let strip = commands.spawn((ChildOf(frame), wrap_row())).id();
    commands.entity(strip).insert(Node {
        flex_shrink: 0.0,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(theme::SPACE_XS),
        row_gap: px(theme::SPACE_XS),
        ..default()
    });
    let mut groups = slot_groups(inventory);
    // A picked group the bank no longer holds stays, so it can be cleared.
    if let Some(picked) = filters.slot
        && !groups.contains(&picked)
    {
        groups.push(picked);
        groups.sort();
    }
    for group in groups {
        filter_icon(
            commands,
            strip,
            fonts,
            PortraitSource::Icon(IconRef(group.icon().to_owned())),
            group.label(),
            BankButton::Slot(Some(group)),
            filters.slot == Some(group),
            built,
        );
    }
    for (id, name) in classes(db) {
        let picked = filters.class.as_deref() == Some(id.as_str());
        // A bare crest: the renderers draw a class's crest whatever the race.
        let crest = PortraitSource::Class {
            class: id.clone(),
            race: String::new(),
        };
        filter_icon(
            commands,
            strip,
            fonts,
            crest,
            &name,
            BankButton::Class(Some(id)),
            picked,
            built,
        );
    }
    // Reset, at the strip's end: clears the slot and class filters; off while none is set.
    let reset = commands
        .spawn((
            ChildOf(strip),
            button(fonts, "Reset"),
            BankButton::ResetFilters,
            Tooltip(vec![
                TipLine::new("Reset filters", TipTone::Title(theme::TEXT)),
                TipLine::new("Show the whole bank", TipTone::Dim),
            ]),
        ))
        .id();
    // As tall as the filter icons beside it.
    commands.entity(reset).insert(Node {
        height: px(theme::BANK_FILTER),
        padding: UiRect::horizontal(px(theme::SPACE_M)),
        border: UiRect::all(px(theme::BORDER_WIDTH)),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    });
    if !filters.narrows() {
        commands.entity(reset).insert(Disabled);
    }
    built.push((BankButton::ResetFilters, reset));
    if let Some(warning) = crowded(db, inventory) {
        commands.spawn((ChildOf(frame), small(fonts, warning, theme::DOWNSIDE)));
    }
    let items = shown(db, inventory, filters);
    if items.is_empty() {
        let empty = if inventory.items.is_empty() {
            "The bank is empty. Loot from runs lands here."
        } else {
            "Nothing in the bank fits these filters."
        };
        commands.spawn((ChildOf(frame), small(fonts, empty, theme::TEXT_DIM)));
    }
    let area = commands
        .spawn((
            ChildOf(frame),
            BankGridArea,
            scroll_body(),
            KeepScroll(ScrollKey::one("bank.items")),
        ))
        .id();
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a column count that fits a window"
    )]
    let cells = commands
        .spawn((ChildOf(area), bank_frame(grid.columns as u16)))
        .id();
    // With a hero picked, each icon's tooltip has what they wear beside it (`[PRES-115]`).
    let wearer = filters
        .hero
        .and_then(|id| snapshot.roster.iter().find(|h| h.id == id))
        .and_then(|hero| class_of(db, hero).map(|class| (hero, class)));
    for item in &items {
        let meaning = BankButton::Item(item.id);
        let upgrade = best_gain(item, filters.hero).is_some();
        let at = bank_cell(
            commands, cells, fonts, item, names, grid.side, upgrade, wearer, None,
        );
        commands.entity(at).insert((BankGridCell, meaning.clone()));
        commands.spawn((ChildOf(at), icon_label(fonts, item_name(item))));
        if filters.picked == Some(item.id) {
            commands.entity(at).insert(UiButton::picked());
        }
        built.push((meaning, at));
    }
    for _ in 0..model::bank_fill(items.len(), grid.columns, grid.rows) {
        commands
            .spawn((
                ChildOf(cells),
                bank_slot(None, None, grid.side, false),
                BankGridCell,
                Disabled,
            ))
            .remove::<TabIndex>();
    }
    // The foot: the guild's money in the client's coins, and how much the bank holds.
    let foot = commands
        .spawn((
            ChildOf(frame),
            Node {
                flex_shrink: 0.0,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    let count = inventory.items.len();
    commands.spawn((
        ChildOf(foot),
        small(
            fonts,
            format!("{count} {}", if count == 1 { "item" } else { "items" }),
            theme::TEXT_DIM,
        ),
    ));
    let gold = snapshot.guild.as_ref().map_or(0, |g| g.gold_copper);
    commands.spawn((
        ChildOf(foot),
        coins(fonts, &money_coins(gold), theme::FONT_BODY),
        Tooltip(vec![TipLine::new(
            format!("{} in the guild's purse", money(gold)),
            TipTone::Body,
        )]),
    ));
}

/// The picked item (issue #29 D3 (a)): its icon in its quality's edge beside its name, the rest of its
/// tooltip's lines under them; then *Equip on*, a portrait for each hero the sim says can wear it
/// (`contributions`), arrowed where it is an upgrade for them; then Sell and Destroy as the loot
/// window's gold coin and red cross. Each asks first.
#[allow(
    clippy::too_many_arguments,
    reason = "what the block is built from, and where"
)]
fn picked_item(
    commands: &mut Commands,
    top: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    item: &ItemView,
    names: &Roster,
    built: &mut Built,
) {
    let tip = item_tooltip(item, names);
    let head = commands
        .spawn((
            ChildOf(top),
            Node {
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                column_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();
    let icon = commands
        .spawn((
            ChildOf(head),
            item_slot(
                item_icon(item).map(PortraitSource::Icon),
                None,
                item.quality,
                theme::BANK_PICKED_ITEM,
                false,
            ),
            Tooltip(tip.clone()),
        ))
        .remove::<TabIndex>()
        .id();
    if let Some(picture) = item_icon(item) {
        commands.entity(icon).insert(TipIcon(picture));
    }
    let mut lines = tip.iter();
    if let Some(title) = lines.next() {
        commands.spawn((ChildOf(head), tip_text(fonts, title)));
    }
    for line in lines {
        spawn_tip_line(commands, top, fonts, line);
    }

    // Equip on: the race portrait of each hero who can wear it, the crest where content has none.
    commands.spawn((ChildOf(top), small(fonts, "Equip on", theme::TEXT_DIM)));
    let wearers = equippers(item, &snapshot.roster);
    if wearers.is_empty() {
        commands.spawn((
            ChildOf(top),
            small(fonts, "No hero can wear it", theme::TEXT_DIM),
        ));
    }
    let portraits = commands.spawn((ChildOf(top), wrap_row())).id();
    for (id, gain) in wearers {
        let Some(hero) = snapshot.roster.iter().find(|h| h.id == id) else {
            continue;
        };
        let crest = PortraitSource::Class {
            class: hero.class.clone(),
            race: hero.race.clone(),
        };
        let face = race_portrait(db, hero).map_or(crest, PortraitSource::Art);
        let words = match gain {
            Some(delta) => format!("Equip on {} (+{delta})", hero.name),
            None => format!("Equip on {}", hero.name),
        };
        let meaning = BankButton::EquipOn {
            hero: hero.id,
            item: item.id,
        };
        let mut tip = vec![TipLine::new(
            words.clone(),
            TipTone::Title(theme::rarity_colour(hero.rarity)),
        )];
        if gain.is_some() {
            tip.push(TipLine::new("An upgrade for them", TipTone::Good));
        }
        let at = commands
            .spawn((
                ChildOf(portraits),
                item_slot(
                    Some(face),
                    None,
                    None,
                    theme::BANK_EQUIP_PORTRAIT,
                    gain.is_some_and(|d| d > 0),
                ),
                meaning.clone(),
                Tooltip(tip),
            ))
            .id();
        commands.spawn((ChildOf(at), icon_label(fonts, words)));
        built.push((meaning, at));
    }

    // Sell and Destroy: the loot window's gold coin and red cross, captioned.
    let rolls = commands.spawn((ChildOf(top), wrap_row())).id();
    let price = u64::from(item.sell_price_copper) * u64::from(item.count);
    let sells = if item.quarantined || price == 0 {
        "Sell: nothing is paid for it".to_owned()
    } else {
        format!("Sell for {}", money(price))
    };
    for (face, caption, meaning, words) in [
        (RollFace::Greed, "Sell", BankButton::Sell(item.id), sells),
        (
            RollFace::Pass,
            "Destroy",
            BankButton::Destroy(item.id),
            "Destroy: nothing is paid".to_owned(),
        ),
    ] {
        let at = commands
            .spawn((
                ChildOf(rolls),
                roll_button_captioned(fonts, face, caption),
                meaning.clone(),
                Tooltip(vec![
                    TipLine::new(words, TipTone::Body),
                    TipLine::new("Asks first", TipTone::Dim),
                ]),
            ))
            .id();
        built.push((meaning, at));
    }
}

/// "Item" (issue #29 D2 (a)): the picked item and what can be done with it, *Sell all* at the foot.
#[allow(
    clippy::too_many_arguments,
    reason = "what the window is built from, and where"
)]
fn item_window(
    commands: &mut Commands,
    root: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    filters: &Filters,
    names: &Roster,
    built: &mut Built,
) {
    let inventory = &in_bank(&snapshot.inventory);
    let (_, frame) = column(commands, root, fonts, "Item", Some(theme::BANK_ITEM_SHARE));
    // Kept per picked item: another item starts at the top (`[PRES-138]`).
    let of = filters.picked.map_or(0, |id| id.0);
    let top = commands
        .spawn((
            ChildOf(frame),
            scroll_body(),
            KeepScroll(ScrollKey {
                list: "bank.item",
                of,
            }),
        ))
        .id();
    let picked = filters
        .picked
        .and_then(|id| inventory.items.iter().find(|i| i.id == id));
    match picked {
        None => {
            commands.spawn((
                ChildOf(top),
                small(fonts, "Pick an item in the bank", theme::TEXT_DIM),
            ));
        }
        Some(item) => picked_item(commands, top, fonts, db, snapshot, item, names, built),
    }

    // *Sell all* (D7 (a)): a quality-edged gear icon per quality (issue #30), then the Keep upgrades box.
    let foot = commands
        .spawn((
            ChildOf(frame),
            Node {
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_S),
                ..default()
            },
        ))
        .id();
    commands.spawn((ChildOf(foot), body_text(fonts, "Sell all", theme::TEXT_DIM)));
    let squares = commands.spawn((ChildOf(foot), wrap_row())).id();
    let keep = filters.keep_upgrades;
    for quality in SALE_QUALITIES {
        sale_square(
            commands,
            squares,
            fonts,
            inventory,
            quality,
            keep,
            BankButton::SellAll(quality),
            built,
        );
    }
    let boxed = commands
        .spawn((
            ChildOf(foot),
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::SPACE_S),
                ..default()
            },
        ))
        .id();
    let tick = commands
        .spawn((
            ChildOf(boxed),
            check_box(keep),
            BankButton::KeepUpgrades,
            Tooltip(vec![TipLine::new(
                "Sell all leaves the items that are an upgrade for a hero, and copies of worn items",
                TipTone::Body,
            )]),
        ))
        .id();
    commands.spawn((ChildOf(tick), icon_label(fonts, "Keep upgrades")));
    built.push((BankButton::KeepUpgrades, tick));
    commands.spawn((ChildOf(boxed), small(fonts, "Keep upgrades", theme::TEXT)));
}

/// The count in a *Sell all* square's corner: how many items it would sell.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaleCount(pub usize);

/// The stock gear icon in every *Sell all* square (issue #30 D2 (a)): a fixed display picture; the
/// square's edge says the quality. In `tools/asset-manifest`'s fixed interface list.
pub const SALE_ICON: &str = "INV_Chest_Chain";

/// One *Sell all* square (issue #29 D7 (a)): [`SALE_ICON`] in an item slot edged in `quality`'s colour
/// (Poor and Common too, which an item's slot leaves unedged), the count it would sell in its corner,
/// off with the icon and edge dimmed when that is none (issue #30 D2 (a)), its tooltip the count, the
/// upgrades it keeps or sells, and the value.
#[allow(
    clippy::too_many_arguments,
    reason = "a square's quality, what it sells, and where"
)]
pub(crate) fn sale_square<M: Component + Clone>(
    commands: &mut Commands,
    row: Entity,
    fonts: &UiFonts,
    inventory: &InventoryView,
    quality: Quality,
    keep: bool,
    meaning: M,
    built: &mut Vec<(M, Entity)>,
) {
    let sale = bulk_sale(inventory, quality, keep);
    let kept = if keep {
        bulk_kept(inventory, quality)
    } else {
        0
    };
    let upgrades = bulk_upgrades(inventory, &sale);
    let name = theme::quality_label(quality);
    let n = sale.len();
    let mut words = format!(
        "Sell all {n} {name} {} for {}",
        if n == 1 { "item" } else { "items" },
        money(bulk_value(inventory, &sale))
    );
    match (kept, upgrades) {
        (0, 0) => {}
        (0, 1) => words.push_str(", 1 is an upgrade"),
        (0, k) => words.push_str(&format!(", {k} are upgrades")),
        (k, _) => words.push_str(&format!(", {k} upgrades kept")),
    }
    let side = theme::ITEM_SLOT;
    let (colour, count_colour) = if n == 0 {
        (
            theme::quality_colour(quality).with_alpha(theme::BANK_SALE_OFF_ALPHA),
            theme::TEXT_DIM,
        )
    } else {
        (theme::quality_colour(quality), theme::TEXT)
    };
    let at = commands
        .spawn((
            ChildOf(row),
            tinted_item_slot(
                PortraitSource::Icon(IconRef(SALE_ICON.to_owned())),
                (n == 0).then_some(theme::BANK_SALE_OFF_TINT),
                side,
            ),
            meaning.clone(),
            Tooltip(vec![
                TipLine::new(name, TipTone::Title(theme::quality_colour(quality))),
                TipLine::new(words, TipTone::Body),
                TipLine::new("Asks first", TipTone::Dim),
            ]),
        ))
        .id();
    commands.spawn((ChildOf(at), icon_label(fonts, name)));
    if n == 0 {
        commands.entity(at).insert(Disabled);
    }
    commands.spawn((
        ChildOf(at),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            right: px(0),
            bottom: px(0),
            border: UiRect::all(px((side * theme::ITEM_SLOT_QUALITY_EDGE).round().max(1.0))),
            ..default()
        },
        BorderColor::all(colour),
        ZIndex(1),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(at),
        SaleCount(n),
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::SPACE_XS),
            bottom: px(0),
            ..default()
        },
        ZIndex(3),
        Pickable::IGNORE,
        small(fonts, n.to_string(), count_colour),
    ));
    built.push((meaning, at));
}
