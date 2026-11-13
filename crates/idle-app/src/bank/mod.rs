//! The guild bank, a hub tab (spec 10 §3.7, spec 08 §3.6, §3.8): the gold, filters by slot and class,
//! whose upgrades are marked, then a row per item with its quality colour and words, its upgrade
//! marker, and Equip (for the picked hero), Sell and Destroy. Selling and destroying ask first, and so
//! does *Sell all* by quality, which sends one `SellItem` per item, upgrades included, and its confirm
//! counts them; the *Keep upgrades* box holds upgrades back, and the buttons then say how many. Over
//! `bank_warn_count` it warns.
//!
//! Built from the snapshot alone (`[PRES-050]`) and rebuilt when it is or a filter moves, as the hall is.
//! A refusal is a toast (`[PRES-111]`).

pub mod model;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::progression::Quality;
use idle_sim::Command;
use idle_sim::snapshot::Snapshot;
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::hub::{HubBody, HubTab};
use crate::player::describe::money;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::sheet::model::Roster;
use crate::states::AppState;
use crate::tooltips::{item_icon, item_tooltip};
use crate::ui::{
    Disabled, ModalSpec, TipIcon, Tooltip, UiButton, UiEvent, UiFonts, button, modal, panel,
    scroll_body, theme, wrap_row,
};
use model::{
    Filters, SALE_QUALITIES, SlotGroup, bulk_kept, bulk_sale, bulk_upgrades, bulk_value, classes,
    crowded, item_line, item_name, shown, slot_groups, upgrade_line, wearable_by,
};

/// What a button in the bank does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum BankButton {
    /// `None` is every slot.
    Slot(Option<SlotGroup>),
    /// A class's content id; `None` is every class.
    Class(Option<String>),
    /// Whose upgrades are marked; `None` is everyone's.
    Hero(Option<HeroId>),
    Equip(ItemInstanceId),
    Sell(ItemInstanceId),
    Destroy(ItemInstanceId),
    /// Every item of this quality, whatever the filters show; upgrades too unless *Keep upgrades*.
    SellAll(Quality),
    /// The *Keep upgrades* box: on, *Sell all* holds back upgrades for a hero.
    KeepUpgrades,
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
    built_from: Option<(u64, Filters)>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<BankFilters>()
        .init_resource::<BankState>()
        .add_systems(OnEnter(AppState::HeroCreation), forget_filters)
        .add_systems(OnExit(AppState::Hub), forget_asked)
        .add_systems(
            Update,
            (read_bank, build_bank)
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
                    BankButton::Slot(slot) => filters.0.slot = *slot,
                    BankButton::Class(class) => filters.0.class.clone_from(class),
                    BankButton::Hero(hero) => filters.0.hero = *hero,
                    BankButton::KeepUpgrades => {
                        filters.0.keep_upgrades = !filters.0.keep_upgrades;
                    }
                    BankButton::Equip(item) => {
                        if let Some(hero) = filters.0.hero {
                            intents.write(Intent::Issue(Command::Equip { hero, item: *item }));
                        }
                    }
                    BankButton::Sell(item) => {
                        let view = session.view();
                        let (name, price) =
                            view.inventory.items.iter().find(|i| i.id == *item).map_or(
                                ("this item".to_owned(), 0),
                                |i| {
                                    (
                                        item_name(i),
                                        u64::from(i.sell_price_copper) * u64::from(i.count),
                                    )
                                },
                            );
                        let body = if price == 0 {
                            "It sells for nothing.".to_owned()
                        } else {
                            format!("The guild gets {}.", money(price))
                        };
                        let id = ask(
                            &mut commands,
                            &fonts,
                            ModalSpec {
                                title: format!("Sell {name}?"),
                                body,
                                confirm: "Sell it".to_owned(),
                                cancel: Some("Keep".to_owned()),
                            },
                        );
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
                        let items = bulk_sale(&view.inventory, *quality, keep);
                        let value = bulk_value(&view.inventory, &items);
                        let upgrades = match bulk_upgrades(&view.inventory, &items) {
                            0 => String::new(),
                            1 => " 1 of them is an upgrade for a hero.".to_owned(),
                            k => format!(" {k} of them are upgrades for a hero."),
                        };
                        let kept = match bulk_kept(&view.inventory, *quality) {
                            0 => String::new(),
                            _ if !keep => String::new(),
                            1 => " 1 upgrade is kept.".to_owned(),
                            k => format!(" {k} upgrades are kept."),
                        };
                        let id = ask(
                            &mut commands,
                            &fonts,
                            ModalSpec {
                                title: format!(
                                    "Sell {} {} {}?",
                                    items.len(),
                                    theme::quality_label(*quality),
                                    if items.len() == 1 { "item" } else { "items" }
                                ),
                                body: format!(
                                    "The guild gets {}.{upgrades}{kept} It sells from the whole bank, \
                                     whatever the filters show.",
                                    money(value)
                                ),
                                confirm: "Sell them".to_owned(),
                                cancel: Some("Keep".to_owned()),
                            },
                        );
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
    let bank = &session.view().inventory;
    if filters
        .0
        .picked
        .is_some_and(|id| !bank.items.iter().any(|i| i.id == id))
    {
        filters.0.picked = None;
    }
    let key = (builds, filters.0.clone());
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

#[allow(
    clippy::too_many_arguments,
    reason = "a button's label, meaning, look and whether it can be pressed"
)]
fn bank_button(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    text: impl Into<String>,
    pressed: BankButton,
    picked: bool,
    enabled: bool,
    built: &mut Built,
) -> Entity {
    let mut entity = commands.spawn((ChildOf(parent), button(fonts, text), pressed.clone()));
    if picked {
        entity.insert(UiButton::picked());
    }
    if !enabled {
        entity.insert(Disabled);
    }
    let id = entity.id();
    built.push((pressed, id));
    id
}

/// A labelled row of filter buttons.
fn filter_row(commands: &mut Commands, parent: Entity, fonts: &UiFonts, label: &str) -> Entity {
    let row = commands.spawn((ChildOf(parent), wrap_row())).id();
    commands.entity(row).insert(Node {
        flex_shrink: 0.0,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(theme::SPACE_S),
        row_gap: px(theme::SPACE_S),
        ..default()
    });
    commands.spawn((
        ChildOf(row),
        Node {
            width: px(theme::SHEET_LABEL_WIDTH),
            flex_shrink: 0.0,
            ..default()
        },
        children![body_text(fonts, label, theme::TEXT_DIM)],
    ));
    row
}

#[allow(clippy::too_many_lines, reason = "one screen, top to bottom")]
fn spawn_bank(
    commands: &mut Commands,
    body: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    filters: &Filters,
) -> Built {
    let mut built = Built::new();
    let inventory = &snapshot.inventory;
    let root = commands
        .spawn((
            BankRoot,
            ChildOf(body),
            DespawnOnExit(AppState::Hub),
            TabGroup::default(),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();
    let gold = snapshot.guild.as_ref().map_or(0, |g| g.gold_copper);
    commands.spawn((
        ChildOf(root),
        body_text(
            fonts,
            format!(
                "{} in the guild's purse · {} items in the bank",
                money(gold),
                inventory.items.len()
            ),
            theme::TEXT,
        ),
    ));
    if let Some(warning) = crowded(db, inventory) {
        commands.spawn((ChildOf(root), body_text(fonts, warning, theme::DOWNSIDE)));
    }

    let slots = filter_row(commands, root, fonts, "Slot");
    bank_button(
        commands,
        slots,
        fonts,
        "All slots",
        BankButton::Slot(None),
        filters.slot.is_none(),
        true,
        &mut built,
    );
    let mut groups = slot_groups(inventory);
    // A picked group the bank no longer holds stays, so it can be put back.
    if let Some(picked) = filters.slot
        && !groups.contains(&picked)
    {
        groups.push(picked);
        groups.sort();
    }
    for group in groups {
        bank_button(
            commands,
            slots,
            fonts,
            group.label(),
            BankButton::Slot(Some(group)),
            filters.slot == Some(group),
            true,
            &mut built,
        );
    }
    let class_row = filter_row(commands, root, fonts, "Class");
    bank_button(
        commands,
        class_row,
        fonts,
        "All classes",
        BankButton::Class(None),
        filters.class.is_none(),
        true,
        &mut built,
    );
    for (id, name) in classes(db) {
        let picked = filters.class.as_deref() == Some(id.as_str());
        bank_button(
            commands,
            class_row,
            fonts,
            name,
            BankButton::Class(Some(id)),
            picked,
            true,
            &mut built,
        );
    }
    let heroes = filter_row(commands, root, fonts, "Upgrades for");
    bank_button(
        commands,
        heroes,
        fonts,
        "Everyone",
        BankButton::Hero(None),
        filters.hero.is_none(),
        true,
        &mut built,
    );
    for hero in &snapshot.roster {
        bank_button(
            commands,
            heroes,
            fonts,
            hero.name.clone(),
            BankButton::Hero(Some(hero.id)),
            filters.hero == Some(hero.id),
            true,
            &mut built,
        );
    }
    let actions = filter_row(commands, root, fonts, "Sell all");
    let keep = filters.keep_upgrades;
    for quality in SALE_QUALITIES {
        let sale = bulk_sale(inventory, quality, keep);
        let kept = if keep {
            bulk_kept(inventory, quality)
        } else {
            0
        };
        let count = if kept == 0 {
            format!("{}", sale.len())
        } else {
            format!("{}, {kept} kept", sale.len())
        };
        bank_button(
            commands,
            actions,
            fonts,
            format!("{} ({count})", theme::quality_label(quality)),
            BankButton::SellAll(quality),
            false,
            !sale.is_empty(),
            &mut built,
        );
    }
    // A checkbox: the box ticks and the button is picked while it is on.
    bank_button(
        commands,
        actions,
        fonts,
        if keep {
            "[x] Keep upgrades"
        } else {
            "[ ] Keep upgrades"
        },
        BankButton::KeepUpgrades,
        keep,
        true,
        &mut built,
    );

    let holder = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(holder), panel(fonts, "Guild bank", false)))
        .id();
    let list = commands.spawn((ChildOf(frame), scroll_body())).id();
    let items = shown(db, inventory, filters);
    if items.is_empty() {
        let empty = if inventory.items.is_empty() {
            "The bank is empty. Loot from runs lands here."
        } else {
            "Nothing in the bank fits these filters."
        };
        commands.spawn((ChildOf(list), small(fonts, empty, theme::TEXT_DIM)));
    }
    let names = Roster {
        heroes: &snapshot.roster,
    };
    for item in items {
        let row = commands
            .spawn((
                ChildOf(list),
                Tooltip(item_tooltip(item, &names)),
                Node {
                    column_gap: px(theme::SPACE_M),
                    align_items: AlignItems::Center,
                    min_height: px(theme::LIST_ROW),
                    ..default()
                },
            ))
            .id();
        if let Some(icon) = item_icon(item) {
            commands.entity(row).insert(TipIcon(icon));
        }
        let words = commands
            .spawn((
                ChildOf(row),
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
            ))
            .id();
        let colour = if item.quarantined {
            theme::quality_colour(Quality::Poor)
        } else {
            theme::quality_colour(item.quality.unwrap_or(Quality::Common))
        };
        commands.spawn((ChildOf(words), body_text(fonts, item_name(item), colour)));
        commands.spawn((
            ChildOf(words),
            small(fonts, item_line(item), theme::TEXT_DIM),
        ));
        if let Some(mark) = upgrade_line(item, &snapshot.roster, filters.hero) {
            commands.spawn((ChildOf(words), small(fonts, mark, theme::UPSIDE)));
        }
        if let Some(hero) = filters.hero {
            bank_button(
                commands,
                row,
                fonts,
                "Equip",
                BankButton::Equip(item.id),
                false,
                wearable_by(item, hero),
                &mut built,
            );
        }
        bank_button(
            commands,
            row,
            fonts,
            "Sell",
            BankButton::Sell(item.id),
            false,
            true,
            &mut built,
        );
        bank_button(
            commands,
            row,
            fonts,
            "Destroy",
            BankButton::Destroy(item.id),
            false,
            true,
            &mut built,
        );
    }
    built
}
