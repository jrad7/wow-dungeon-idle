//! The hero sheet, the hub's Heroes tab (spec 10 §3.7, spec 08 §3.3, §3.4, issue #26, `[PRES-125]`):
//! three windows in a row. "Heroes" lists the roster in the Guild Hall's rows, the shown hero's picked;
//! a press shows that hero. The hero's window, titled with their name, has the client's Character,
//! Talents and Spellbook tabs hanging under it ([`SheetPage`], no hotkeys, so `1–7` stay the hub's). Character is the
//! client's character frame: the paper doll's item slots round a space for the model
//! ([`SheetModelHole`], the world showing through, where [`stage`] stands the hero's model in their
//! gear), sized from the room, and beside it the name, the
//! `StatBlock` table, traits and lifetime stats. A press on a slot picks it ([`SheetSlot`]); the
//! Inventory window's header then names it and what is worn there, with Unequip; for a worn item its
//! rank bar, and *Merge N copies* when the hero's bags hold copies of it (issue #71, `[PRES-143]`), the
//! slot wearing a purple dot meanwhile. A merge that crosses a rank is celebrated on the doll
//! ([`rank_up`]). Talents holds the
//! tiers with a pick for each waiting one. Spellbook (issue #68, `[PRES-139]`) holds the hero's ability
//! slots in learn order, each learned one as its icon edged in its quality's colour, a locked one with
//! its learn level, then the guild bank's ability books and an *Apply book* button per ability below
//! Epic, which asks first. "Inventory" (issue #33, was "From
//! the bank") is the client's bank: a grid of item icons, seven to a row, of every item the hero holds,
//! what they can wear first, upgrades first with the upgrade arrow, what they cannot wear yet dimmed
//! after, narrowed to the picked slot by the sim's slot rule; a press on an icon equips it where the sim
//! puts it, a right-click sells it after asking. At its foot the purse, the count, *Sell all* per
//! quality for the hero, *Keep upgrades* and *Sell all on all heroes*. Everything has a tooltip
//! (`[PRES-063]`), an inventory icon's with what is worn beside it.
//!
//! Built from the snapshot alone (`[PRES-050]`), and rebuilt when it is or a pick moves, as the hall is.
//! The commands are `Equip`, `Unequip`, `MergeItem`, `SellItem`, `PickTalent` and `ApplyBook`; a refusal is a toast
//! (`[PRES-111]`).

pub mod model;
pub mod rank_up;
pub mod stage;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::classes::ClassDef;
use idle_content::id::{AbilityId, TalentId, kind};
use idle_content::progression::{Quality, Slot};
use idle_sim::commands::valid_phases;
use idle_sim::snapshot::{HeroView, InventoryView, ItemView, Snapshot};
use idle_sim::state::{HeroId, ItemInstanceId};
use idle_sim::{Command, CommandKind};

use crate::bank::model::{SALE_QUALITIES, bulk_kept, bulk_sale, bulk_value};
use crate::bank::{sale_square, sell_all_ask, sell_one_ask};
use crate::choice_ui::name_of;
use crate::hall::{hero_line, hero_row};
use crate::hub::{HubBody, HubTab, SheetHero};
use crate::missions::BusyText;
use crate::player::describe::{money, money_coins};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::tooltips::{
    ability_tooltip, item_icon, item_tooltip, talent_tooltip, trait_tooltip, worn_tooltip,
};
use crate::ui::{
    Disabled, GoldEdge, ItemSlotSide, KeepScroll, ModalSpec, PortraitSource, ScrollKey,
    SecondaryPressed, SeeThrough, Tabs, TipCompare, TipIcon, TipLine, TipTone, Tooltip, UiButton,
    UiEvent, UiFonts, ability_slot, bank_frame, bank_slot, bottom_tabs, button, check_box, coins,
    gold_dot, gold_edge, item_slot, modal, opaque_window, scroll_body, theme, tinted_bank_slot,
    wrap_row,
};
use idle_render::IconRef;
use model::{
    BOTTOM, LEFT, RIGHT, Roster, SpellSlot, TierRow, bank_books, bank_fill, bank_side, book_count,
    class_of, doll_side, empty_part, fitting_slots, held, held_by, held_by_anyone, lifetime_rows,
    next_quality, options, sale_on_all_heroes, slot_label, spell_slots, stat_rows, tier_rows,
    upgrade_mark, upgrade_slots, wearable_now,
};

/// What a button on the sheet does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum SheetButton {
    Hero(HeroId),
    /// A paper-doll slot: picks it, or unpicks it if it is the picked one.
    Slot(Slot),
    Unequip(Slot),
    /// *Merge N copies* in the header (issue #71, `[PRES-143]`): sends `MergeItem` for the slot, no
    /// confirm.
    Merge(Slot),
    /// An inventory item the hero can wear now: a press equips it, a right-click sells it.
    Equip(ItemInstanceId),
    /// An inventory item the hero cannot wear yet (issue #33): a press does nothing, a right-click
    /// sells it.
    Held(ItemInstanceId),
    /// *Sell all* of one quality on the shown hero's inventory (issue #33).
    SellAll(Quality),
    /// *Sell all on all heroes* (issue #33 D4 (a)): every quality, every hero.
    SellAllHeroes,
    /// The *Keep upgrades* box: on, the sales hold back upgrades for their holder.
    KeepUpgrades,
    Talent(String),
    /// A learned ability's *Apply book* on the Spellbook (issue #68, `[PRES-139]`): asks, then sends
    /// `ApplyBook` with the bank's first book.
    ApplyBook(String),
    /// A learned ability's icon on the Spellbook: shows its tooltip, does nothing pressed.
    Ability(String),
}

/// What the confirm on screen does on yes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    /// One `SellItem` each.
    Sell(Vec<ItemInstanceId>),
    /// One `ApplyBook` (issue #68).
    Book {
        hero: HeroId,
        ability: AbilityId,
        item: ItemInstanceId,
    },
}

/// The Inventory window's *Keep upgrades* box (issue #33): kept between visits and heroes, forgotten
/// when the hub is left.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SheetKeepUpgrades(pub bool);

/// The hero window's page, picked by the tabs under it (issue #26, D3): kept when the shown hero
/// changes, back to Character when the hub is left.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetPage {
    #[default]
    Character,
    Talents,
    /// Issue #68, `[PRES-139]`.
    Spellbook,
}

impl SheetPage {
    /// In the tab row's order.
    pub const ALL: [Self; 3] = [Self::Character, Self::Talents, Self::Spellbook];

    pub fn label(self) -> &'static str {
        match self {
            Self::Character => "Character",
            Self::Talents => "Talents",
            Self::Spellbook => "Spellbook",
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

/// The gold dot on a paper-doll slot the hero's inventory holds an upgrade for (issue #27, D5 (a);
/// issue #33).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotUpgradeDot;

/// The purple dot on a paper-doll slot whose worn item has copies in the hero's bags ready to merge
/// (issue #71, `[PRES-143]`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotMergeDot;

/// An inventory cell whose item the hero cannot wear yet (issue #33): drawn dimmed, and a press does
/// not equip it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CannotWearYet;

/// The paper doll's area, the slots and the model's space, measured for the slots' side.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DollArea;

/// A paper-doll item slot, sized with the room.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DollSlot;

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

/// The Character / Talents / Spellbook tab row under the hero window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetTabs;

/// The sheet's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct SheetRoot;

/// What the sheet was last built from: the snapshot's build, the shown hero, the page, the picked slot
/// and *Keep upgrades*.
type BuiltFrom = (u64, Option<HeroId>, SheetPage, Option<Slot>, bool);

#[derive(Resource, Debug, Default)]
struct SheetState {
    built_from: Option<BuiltFrom>,
    /// The confirm on screen and what its yes does.
    asked: Option<(Entity, Asked)>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SheetState>()
        .init_resource::<SheetPage>()
        .init_resource::<SheetSlot>()
        .init_resource::<SheetKeepUpgrades>()
        .init_resource::<DollSide>()
        .init_resource::<BankSide>()
        .init_resource::<rank_up::Celebration>()
        .init_resource::<rank_up::LastFill>()
        .add_systems(OnExit(AppState::Hub), forget_page)
        .add_systems(
            Update,
            (
                read_sheet,
                build_sheet,
                follow_page,
                size_doll,
                size_bank,
                rank_up::fill_merge_bar,
                rank_up::draw_rank_up,
                stage::stand_model.after(crate::hall::stage::stand_party),
            )
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
    stage::plugin(app);
}

fn forget_page(
    mut page: ResMut<SheetPage>,
    mut slot: ResMut<SheetSlot>,
    mut keep: ResMut<SheetKeepUpgrades>,
    mut state: ResMut<SheetState>,
) {
    *page = SheetPage::default();
    *slot = SheetSlot::default();
    *keep = SheetKeepUpgrades::default();
    state.asked = None;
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

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_sheet(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    mut secondary: MessageReader<SecondaryPressed>,
    buttons: Query<&SheetButton, Without<Disabled>>,
    rows: Query<(), With<SheetTabs>>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut hero: ResMut<SheetHero>,
    mut page: ResMut<SheetPage>,
    mut slot: ResMut<SheetSlot>,
    mut keep: ResMut<SheetKeepUpgrades>,
    mut state: ResMut<SheetState>,
    mut intents: MessageWriter<Intent>,
) {
    // A right-click on an inventory item sells that one item, after asking (issue #33 D5 (a)).
    for SecondaryPressed(entity) in secondary.read().copied() {
        let Ok(SheetButton::Equip(item) | SheetButton::Held(item)) = buttons.get(entity) else {
            continue;
        };
        let view = session.view();
        let spec = sell_one_ask(view.inventory.items.iter().find(|i| i.id == *item));
        let id = ask(&mut commands, &fonts, spec);
        state.asked = Some((id, Asked::Sell(vec![*item])));
    }
    for event in events.read() {
        if let UiEvent::Answered { modal, confirmed } = *event {
            let Some((asked, items)) = state.asked.take() else {
                continue;
            };
            if asked != modal {
                state.asked = Some((asked, items));
                continue;
            }
            if confirmed {
                match items {
                    // spec 08 §3.8: one `SellItem` per item.
                    Asked::Sell(items) => {
                        for item in items {
                            intents.write(Intent::Issue(Command::SellItem { item }));
                        }
                    }
                    // spec 08 §3.8 `[PROG-073]`.
                    Asked::Book {
                        hero,
                        ability,
                        item,
                    } => {
                        intents.write(Intent::Issue(Command::ApplyBook {
                            hero,
                            ability,
                            item,
                        }));
                    }
                }
            }
            continue;
        }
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
        if *pressed == SheetButton::KeepUpgrades {
            keep.0 = !keep.0;
            continue;
        }
        if *pressed == SheetButton::SellAllHeroes {
            let view = session.view();
            let items = sale_on_all_heroes(&view.inventory, keep.0);
            let everyone = held_by_anyone(&view.inventory);
            let kept = if keep.0 {
                SALE_QUALITIES
                    .into_iter()
                    .map(|q| bulk_kept(&everyone, q))
                    .sum()
            } else {
                0
            };
            let spec = sell_all_ask(
                &everyone,
                &items,
                "",
                kept,
                " It sells from every hero's bags.",
            );
            let id = ask(&mut commands, &fonts, spec);
            state.asked = Some((id, Asked::Sell(items)));
            continue;
        }
        let Some(shown) = hero.0 else {
            continue;
        };
        match pressed {
            SheetButton::Hero(_)
            | SheetButton::Slot(_)
            | SheetButton::Held(_)
            | SheetButton::KeepUpgrades
            | SheetButton::Ability(_)
            | SheetButton::SellAllHeroes => {}
            SheetButton::SellAll(quality) => {
                let view = session.view();
                let mine = held_by(&view.inventory, shown);
                let items = bulk_sale(&mine, *quality, keep.0);
                let kept = if keep.0 {
                    bulk_kept(&mine, *quality)
                } else {
                    0
                };
                let name = view
                    .roster
                    .iter()
                    .find(|h| h.id == shown)
                    .map_or_else(|| "the hero".to_owned(), |h| h.name.clone());
                let spec = sell_all_ask(
                    &mine,
                    &items,
                    theme::quality_label(*quality),
                    kept,
                    &format!(" It sells from {name}'s bags only."),
                );
                let id = ask(&mut commands, &fonts, spec);
                state.asked = Some((id, Asked::Sell(items)));
            }
            SheetButton::ApplyBook(ability) => {
                let view = session.view();
                let Some(asking) = book_ask(&content.0, view, shown, ability) else {
                    continue;
                };
                let (spec, asked) = asking;
                let id = ask(&mut commands, &fonts, spec);
                state.asked = Some((id, asked));
            }
            SheetButton::Unequip(slot) => {
                intents.write(Intent::Issue(Command::Unequip {
                    hero: shown,
                    slot: *slot,
                }));
            }
            // spec 08 §3.8 `[PROG-078]`: every copy in the bags goes in, no confirm (D2 (a)).
            SheetButton::Merge(slot) => {
                intents.write(Intent::Issue(Command::MergeItem {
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

/// The *Apply book* confirm (issue #68, `[PRES-139]`): it names the ability and the quality it rises
/// to, and its yes spends the bank's first book on it. `None` if the hero, the ability or a book is
/// gone, or the ability is Epic.
fn book_ask(
    db: &ContentDb,
    view: &Snapshot,
    hero: HeroId,
    ability: &str,
) -> Option<(ModalSpec, Asked)> {
    let shown = view.roster.iter().find(|h| h.id == hero)?;
    let learned = shown.abilities.iter().find(|a| a.ability == ability)?;
    let next = next_quality(learned.quality)?;
    let books = bank_books(&view.inventory);
    let book = books.first()?;
    let id = AbilityId::new(ability).ok()?;
    let name = db
        .by_id(&id)
        .map_or_else(|| ability.to_owned(), |d| d.name.clone());
    let book_name = book.name.clone().unwrap_or_else(|| book.item.clone());
    let left = book_count(&books) - 1;
    let spec = ModalSpec {
        title: "Apply book".to_owned(),
        body: format!(
            "Use a {book_name} on {}'s {name}? It becomes {}. {left} {} left after this.",
            shown.name,
            theme::rarity_label(next),
            if left == 1 { "book" } else { "books" },
        ),
        confirm: "Apply".to_owned(),
        cancel: Some("Cancel".to_owned()),
    };
    Some((
        spec,
        Asked::Book {
            hero,
            ability: id,
            item: book.id,
        },
    ))
}

fn ask(commands: &mut Commands, fonts: &UiFonts, spec: ModalSpec) -> Entity {
    commands
        .spawn((DespawnOnExit(AppState::Hub), modal(fonts, spec)))
        .id()
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_sheet(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    tab: Res<HubTab>,
    page: Res<SheetPage>,
    keep: Res<SheetKeepUpgrades>,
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
    let key = (builds, hero.0, *page, slot.0, keep.0);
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
        keep.0,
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

/// A scrolling body in `parent`, taking the room left, keeping its place under `key` across a
/// rebuild (`[PRES-138]`).
fn scrolling(commands: &mut Commands, parent: Entity, key: ScrollKey) -> Entity {
    commands
        .spawn((ChildOf(parent), scroll_body(), KeepScroll(key)))
        .id()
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

/// The tab: the Heroes window, the hero's window with its tabs under it, and "Inventory"
/// (`[PRES-125]`, issue #33).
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
    keep: bool,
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
    let rows = scrolling(commands, heroes, ScrollKey::one("sheet.heroes"));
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
    let (_, bank) = column(commands, root, fonts, "Inventory", None);
    let Some(hero) = hero else {
        return built;
    };
    let names = Roster {
        heroes: &snapshot.roster,
    };
    // Away on a mission: a line over the page, "On a mission: <name>, N min left", which
    // `missions::show_busy` keeps to the game clock (`[PRES-135]`).
    if hero.busy.is_some() {
        commands.spawn((
            ChildOf(frame),
            BusyText(hero.id),
            small(fonts, String::new(), theme::DOWNSIDE),
            TextLayout::new_with_no_wrap(),
        ));
    }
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
        SheetPage::Spellbook => {
            spellbook_page(commands, frame, fonts, db, snapshot, hero, &mut built);
        }
    }
    let header = Header {
        picked,
        merge_open: model::merge_open(snapshot.phase),
    };
    bank_header(commands, bank, fonts, hero, &names, header, &mut built);
    let shelf = Shelf {
        picked,
        side: sides.bank,
    };
    bank_grid(
        commands, bank, fonts, db, snapshot, hero, &names, shelf, &mut built,
    );
    inventory_foot(commands, bank, fonts, snapshot, hero, keep, &mut built);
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

/// The Inventory window header's picked slot, and whether `MergeItem` is valid now.
#[derive(Clone, Copy, Debug)]
struct Header {
    picked: Option<Slot>,
    merge_open: bool,
}

/// The paper doll's picked slot and its slots' side.
#[derive(Clone, Copy, Debug)]
struct Doll<'a> {
    picked: Option<Slot>,
    side: f32,
    /// The slots the hero's inventory holds an upgrade for.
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
            doll_slot(commands, column, fonts, hero, names, *slot, doll, built);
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
    let about = scrolling(
        commands,
        holder,
        ScrollKey {
            list: "sheet.stats",
            of: hero.id.0,
        },
    );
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
    // [PRES-136] a stat above the hero's base is green, its parts on hover (issue #60).
    for stat in stat_rows(db, hero) {
        let at = row(commands, about, (!stat.tip.is_empty()).then_some(stat.tip));
        label(commands, at, fonts, &stat.label);
        let colour = if stat.raised {
            theme::UPSIDE
        } else {
            theme::TEXT
        };
        commands.spawn((ChildOf(at), body_text(fonts, stat.value, colour)));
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
#[allow(clippy::too_many_arguments, reason = "what the slot shows, and where")]
fn doll_slot(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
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
    if worn.is_some_and(|e| e.item.copies_ready > 0) {
        // `[PRES-143]` Copies ready to merge: a purple dot in the top-left corner (the gold upgrade dot
        // has the top-right).
        commands.spawn((
            ChildOf(at),
            SlotMergeDot,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: px(theme::TALENT_DOT),
                height: px(theme::TALENT_DOT),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme::MERGE_DOT),
            ZIndex(4),
            Pickable::IGNORE,
        ));
    }
    if let Some(words) = worn.and_then(|e| model::rank_badge(&e.item)) {
        // `[PRES-142]` The worn item's rank in its bottom-right corner, in its quality's colour.
        let colour = theme::quality_colour(
            worn.and_then(|e| e.item.quality)
                .unwrap_or(idle_content::progression::Quality::Common),
        );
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
            small(fonts, words, colour),
        ));
    }
    if doll.picked == Some(slot) {
        commands.entity(at).insert(UiButton::picked());
    }
    built.push((meaning, at));
}

/// The bank window's header while a slot is picked: the slot and what is worn there in its quality's
/// colour, with Unequip (`[PRES-111]`); an empty slot says so. Under it, a worn item's rank bar and,
/// with copies in the bags, *Merge N copies*, off outside the phases `MergeItem` is valid in
/// (issue #71, `[PRES-143]`).
fn bank_header(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    hero: &HeroView,
    names: &Roster,
    header: Header,
    built: &mut Built,
) {
    let Some(slot) = header.picked else {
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
        merge_row(
            commands,
            frame,
            fonts,
            slot,
            &worn.item,
            header.merge_open,
            built,
        );
    }
}

/// The worn item's rank bar, "12 / 40 copies to +3", and *Merge N copies* beside it when the hero's
/// bags hold copies (issue #71 D2 (a), `[PRES-143]`). Nothing when ranks are off or the item is
/// quarantined.
fn merge_row(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    slot: Slot,
    item: &ItemView,
    open: bool,
    built: &mut Built,
) {
    let (into, needed) = item.rank_progress;
    if needed == 0 || item.quarantined {
        return;
    }
    let at = row(commands, frame, None);
    let fraction = into as f32 / needed as f32;
    let next = u32::from(item.rank).saturating_add(1);
    commands.spawn((
        ChildOf(at),
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            ..default()
        },
        children![(
            rank_up::MergeBar(item.id),
            crate::ui::bar(
                fonts,
                crate::ui::BarKind::Xp,
                fraction,
                Some(format!("{into} / {needed} copies to +{next}")),
            ),
        )],
    ));
    if item.copies_ready == 0 {
        return;
    }
    let copies = if item.copies_ready == 1 {
        "1 copy".to_owned()
    } else {
        format!("{} copies", item.copies_ready)
    };
    let tip = vec![
        TipLine::new(format!("Merge {copies}"), TipTone::Title(theme::TEXT_TITLE)),
        TipLine::new(
            format!(
                "Pours every copy of {} in the bags into the worn one, toward +{next}",
                item.name.clone().unwrap_or_else(|| "this item".to_owned())
            ),
            TipTone::Body,
        ),
        TipLine::new(
            if open {
                "Each copy counts once; the copies are used up"
            } else {
                "Only between runs, in the guild hall"
            },
            TipTone::Dim,
        ),
    ];
    let button = sheet_button(
        commands,
        at,
        fonts,
        format!("Merge {copies}"),
        SheetButton::Merge(slot),
        false,
        Some(tip),
        built,
    );
    if !open {
        commands.entity(button).insert(Disabled);
    }
}

/// "Inventory" as the client's bank (issue #26, `[PRES-125]`; issue #33): a grid of item icons, seven to
/// a row, of every item the hero holds, what they can wear first, upgrades first and arrowed, what they
/// cannot wear yet dimmed after; narrowed to the picked slot by the sim's slot rule (D6, D7). Each icon
/// has the item's tooltip and, beside it, what they wear in the slots it goes into (`[PRES-115]`); a
/// press equips one they can wear where the sim puts it (D5), a right-click sells it after asking
/// (issue #33 D5 (a)). The last row is filled to seven with the bank's empty slot.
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
    let items = held(&snapshot.inventory, hero.id, class, shelf.picked);
    if items.is_empty() {
        let words = match filter {
            Some((slot, _)) => format!("Nothing in their bags for {}", slot_label(slot)),
            None => "Nothing in their bags".to_owned(),
        };
        commands.spawn((ChildOf(frame), small(fonts, words, theme::TEXT_DIM)));
        return;
    }
    let area = commands
        .spawn((
            ChildOf(frame),
            BankArea,
            scroll_body(),
            KeepScroll(ScrollKey {
                list: "sheet.inventory",
                of: hero.id.0,
            }),
        ))
        .id();
    let grid = commands
        .spawn((ChildOf(area), bank_frame(theme::BANK_COLUMNS as u16)))
        .id();
    for item in &items {
        let upgrade = upgrade_mark(item, hero.id);
        let can = wearable_now(item, hero.id);
        let meaning = if can {
            SheetButton::Equip(item.id)
        } else {
            SheetButton::Held(item.id)
        };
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
            (!can).then_some(theme::HELD_UNWEARABLE_TINT),
        );
        commands.entity(at).insert((BankCell, meaning.clone()));
        if !can {
            commands.entity(at).insert(CannotWearYet);
        }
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
/// icon on the bag's socket `side` square, drawn in `tint` if any (issue #33: dimmed), its quality edge, the upgrade arrow if `upgrade`, its stack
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
    tint: Option<Color>,
) -> Entity {
    let mut tip = item_tooltip(item, names);
    if tint.is_some() {
        tip.push(TipLine::new("They cannot wear it yet", TipTone::Dim));
    }
    let at = commands
        .spawn((
            ChildOf(grid),
            tinted_bank_slot(
                item_icon(item).map(PortraitSource::Icon),
                item.quality,
                side,
                upgrade,
                tint,
            ),
            Tooltip(tip),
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
    if let Some(words) = model::stack_label(item) {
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
            small(fonts, words, theme::TEXT),
        ));
    }
    at
}

/// The Inventory window's foot (issue #33, `[PRES-125]`): the guild's purse in the client's coins and
/// the hero's item count; *Sell all*, one square per quality counting only the shown hero's items;
/// *Keep upgrades*; and *Sell all on all heroes*, off when it would sell nothing. Each sale asks first.
fn inventory_foot(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    snapshot: &Snapshot,
    hero: &HeroView,
    keep: bool,
    built: &mut Built,
) {
    let mine: InventoryView = held_by(&snapshot.inventory, hero.id);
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
    let purse = commands
        .spawn((
            ChildOf(foot),
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    let count = mine.items.len();
    commands.spawn((
        ChildOf(purse),
        small(
            fonts,
            format!("{count} {}", if count == 1 { "item" } else { "items" }),
            theme::TEXT_DIM,
        ),
    ));
    let gold = snapshot.guild.as_ref().map_or(0, |g| g.gold_copper);
    commands.spawn((
        ChildOf(purse),
        coins(fonts, &money_coins(gold), theme::FONT_BODY),
        Tooltip(vec![TipLine::new(
            format!("{} in the guild's purse, shared by every hero", money(gold)),
            TipTone::Body,
        )]),
    ));
    commands.spawn((ChildOf(foot), body_text(fonts, "Sell all", theme::TEXT_DIM)));
    let squares = commands.spawn((ChildOf(foot), wrap_row())).id();
    for quality in SALE_QUALITIES {
        sale_square(
            commands,
            squares,
            fonts,
            &mine,
            quality,
            keep,
            SheetButton::SellAll(quality),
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
            SheetButton::KeepUpgrades,
            Tooltip(vec![TipLine::new(
                "Sell all leaves the items that are an upgrade for the hero holding them, and copies of items they wear",
                TipTone::Body,
            )]),
        ))
        .id();
    built.push((SheetButton::KeepUpgrades, tick));
    commands.spawn((ChildOf(boxed), small(fonts, "Keep upgrades", theme::TEXT)));
    let everyone = held_by_anyone(&snapshot.inventory);
    let all = sale_on_all_heroes(&snapshot.inventory, keep);
    let n = all.len();
    let tip = vec![
        TipLine::new("Sell all on all heroes", TipTone::Title(theme::TEXT_TITLE)),
        TipLine::new(
            format!(
                "Sells {n} {} from every hero's bags, every quality, for {}{}",
                if n == 1 { "item" } else { "items" },
                money(bulk_value(&everyone, &all)),
                if keep { ", upgrades kept" } else { "" }
            ),
            TipTone::Body,
        ),
        TipLine::new("Asks first", TipTone::Dim),
    ];
    let at = sheet_button(
        commands,
        foot,
        fonts,
        "Sell all on all heroes",
        SheetButton::SellAllHeroes,
        false,
        Some(tip),
        built,
    );
    if n == 0 {
        commands.entity(at).insert(Disabled);
    }
}

/// The Talents page (D8 (a)): the tiers and a pick for each waiting one, as the old Talents column had
/// them (the talents redesign is a later issue). The abilities listed under them moved to the
/// Spellbook (issue #68).
fn talents_page(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    hero: &HeroView,
    built: &mut Built,
) {
    let talents = scrolling(
        commands,
        frame,
        ScrollKey {
            list: "sheet.talents",
            of: hero.id.0,
        },
    );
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
}

/// The Spellbook page (issue #68, `[PRES-139]`): the hero's ability slots in learn order, each learned
/// ability as its icon edged in its quality's colour, its name in that colour, its quality, and its
/// tooltip with the quality's power; a slot not learned yet says the level that learns it. Then the
/// guild bank's ability books with their count; with a book there, every learned ability below Epic
/// has *Apply book*, off on an Epic one and outside the phases `ApplyBook` is valid in. The list keeps
/// its scroll (`[PRES-138]`).
fn spellbook_page(
    commands: &mut Commands,
    frame: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    hero: &HeroView,
    built: &mut Built,
) {
    let book = scrolling(
        commands,
        frame,
        ScrollKey {
            list: "sheet.spellbook",
            of: hero.id.0,
        },
    );
    let books = bank_books(&snapshot.inventory);
    let count = book_count(&books);
    let open = valid_phases(CommandKind::ApplyBook).contains(&snapshot.phase);
    commands.spawn((ChildOf(book), heading(fonts, "Abilities")));
    for slot in spell_slots(db, hero) {
        let at = row(commands, book, None);
        match slot {
            SpellSlot::Learned { ability, quality } => {
                let def = AbilityId::new(&ability).ok().and_then(|id| db.by_id(&id));
                let name = def.map_or_else(|| ability.clone(), |d| d.name.clone());
                let tip = def.map_or_else(
                    || vec![TipLine::new(ability.clone(), TipTone::Dim)],
                    |d| ability_tooltip(db, d, Some(quality)),
                );
                let icon = def.map(|d| IconRef(d.icon.clone()));
                let meaning = SheetButton::Ability(ability.clone());
                let mut square = commands.spawn((
                    ChildOf(at),
                    ability_slot(
                        PortraitSource::Icon(icon.clone().unwrap_or(IconRef(String::new()))),
                        theme::rarity_quality(quality),
                        theme::ITEM_SLOT,
                    ),
                    meaning.clone(),
                    Tooltip(tip.clone()),
                ));
                if let Some(icon) = icon {
                    square.insert(TipIcon(icon));
                }
                built.push((meaning, square.id()));
                let words = commands
                    .spawn((
                        ChildOf(at),
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            ..default()
                        },
                    ))
                    .id();
                commands.spawn((
                    ChildOf(words),
                    body_text(fonts, name.clone(), theme::rarity_colour(quality)),
                ));
                commands.spawn((
                    ChildOf(words),
                    small(fonts, theme::rarity_label(quality), theme::TEXT_DIM),
                ));
                if count == 0 {
                    continue;
                }
                let next = next_quality(quality);
                let tip = vec![
                    TipLine::new("Apply book", TipTone::Title(theme::TEXT_TITLE)),
                    TipLine::new(
                        match next {
                            Some(next) => {
                                format!("Raises {name} to {}", theme::rarity_label(next))
                            }
                            None => format!("{name} is Epic, the highest quality"),
                        },
                        TipTone::Body,
                    ),
                    TipLine::new(
                        if open {
                            "Uses one ability book from the guild bank. Asks first"
                        } else {
                            "Only between runs, in the guild hall"
                        },
                        TipTone::Dim,
                    ),
                ];
                let button = sheet_button(
                    commands,
                    at,
                    fonts,
                    "Apply book",
                    SheetButton::ApplyBook(ability),
                    false,
                    Some(tip),
                    built,
                );
                if next.is_none() || !open {
                    commands.entity(button).insert(Disabled);
                }
            }
            SpellSlot::Locked { level } => {
                commands.spawn((
                    ChildOf(at),
                    item_slot(None, None, None, theme::ITEM_SLOT, false),
                    Tooltip(vec![TipLine::new(
                        format!("A new ability, learned at random at level {level}"),
                        TipTone::Body,
                    )]),
                ));
                commands.spawn((
                    ChildOf(at),
                    body_text(
                        fonts,
                        format!("Learned at level {level}"),
                        theme::TEXT_DISABLED,
                    ),
                ));
            }
            SpellSlot::Never => {
                commands.spawn((
                    ChildOf(at),
                    item_slot(None, None, None, theme::ITEM_SLOT, false),
                ));
            }
        }
    }
    commands.spawn((ChildOf(book), heading(fonts, "Ability books")));
    if books.is_empty() {
        commands.spawn((
            ChildOf(book),
            body_text(
                fonts,
                "No ability books in the guild bank. Bosses drop them, rarely.",
                theme::TEXT_DISABLED,
            ),
        ));
        return;
    }
    commands.spawn((
        ChildOf(book),
        body_text(
            fonts,
            format!(
                "{count} {} in the guild bank",
                if count == 1 { "book" } else { "books" }
            ),
            theme::TEXT,
        ),
    ));
    let names = Roster {
        heroes: &snapshot.roster,
    };
    let grid = commands
        .spawn((ChildOf(book), bank_frame(theme::BANK_COLUMNS as u16)))
        .id();
    for item in books {
        bank_cell(
            commands,
            grid,
            fonts,
            item,
            &names,
            theme::ITEM_SLOT,
            false,
            None,
            None,
        );
    }
}
