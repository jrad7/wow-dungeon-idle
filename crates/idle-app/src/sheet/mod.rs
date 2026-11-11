//! The hero sheet, the hub's Heroes tab (spec 10 §3.7, spec 08 §3.3, §3.4): a row to pick the hero,
//! then the `StatBlock` table, traits and lifetime stats; the slot grid with Unequip; what the bank holds
//! that the hero can wear, upgrades marked, with Equip; the talent tiers with a pick for each waiting
//! one; the spec's abilities. Everything has a tooltip (`[PRES-063]`).
//!
//! Built from the snapshot alone (`[PRES-050]`), and rebuilt when it is or a pick moves, as the hall is.
//! The commands are `Equip`, `Unequip` and `PickTalent`; a refusal is a toast (`[PRES-111]`).

pub mod model;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::id::{TalentId, kind};
use idle_content::progression::Slot;
use idle_sim::Command;
use idle_sim::snapshot::{ItemView, Snapshot};
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::choice_ui::name_of;
use crate::hall::hero_line;
use crate::hub::{HubBody, HubTab, SheetHero};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::tooltips::{ability_tooltip, item_icon, item_tooltip, talent_tooltip, trait_tooltip};
use crate::ui::{
    Disabled, TipIcon, TipLine, Tooltip, UiButton, UiEvent, UiFonts, button, panel, scroll_body,
    theme, wrap_row,
};
use model::{
    Roster, SLOTS, TierRow, lifetime_rows, options, slot_label, stat_rows, tier_rows, upgrade_mark,
    wearable,
};

/// What a button on the sheet does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum SheetButton {
    Hero(HeroId),
    Unequip(Slot),
    Equip(ItemInstanceId),
    Talent(String),
}

/// The sheet's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct SheetRoot;

#[derive(Resource, Debug, Default)]
struct SheetState {
    built_from: Option<(u64, Option<HeroId>)>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SheetState>().add_systems(
        Update,
        (read_sheet, build_sheet)
            .chain()
            .run_if(in_state(AppState::Hub)),
    );
}

fn read_sheet(
    mut events: MessageReader<UiEvent>,
    buttons: Query<&SheetButton, Without<Disabled>>,
    mut hero: ResMut<SheetHero>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        let UiEvent::Pressed(entity) = *event else {
            continue;
        };
        let Ok(pressed) = buttons.get(entity) else {
            continue;
        };
        if let SheetButton::Hero(id) = pressed {
            hero.0 = Some(*id);
            continue;
        }
        let Some(shown) = hero.0 else {
            continue;
        };
        match pressed {
            SheetButton::Hero(_) => {}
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
    mut hero: ResMut<SheetHero>,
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
    }
    if state.built_from == Some((builds, hero.0)) {
        return;
    }
    state.built_from = Some((builds, hero.0));
    let snapshot = session.view().clone();
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    for root in &roots {
        commands.entity(root).despawn();
    }
    let built = spawn_sheet(&mut commands, body, &fonts, &content.0, &snapshot, hero.0);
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

/// A column: a panel taking `share` of the width, its body scrolling.
fn column(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    title: &str,
    share: f32,
) -> Entity {
    let holder = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: percent(share),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(holder), panel(fonts, title, false)))
        .id();
    commands.spawn((ChildOf(frame), scroll_body())).id()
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

#[allow(clippy::too_many_lines, reason = "one screen, top to bottom")]
fn spawn_sheet(
    commands: &mut Commands,
    body: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    shown: Option<HeroId>,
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
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();
    let picker = commands.spawn((ChildOf(root), wrap_row())).id();
    commands.entity(picker).insert(Node {
        flex_shrink: 0.0,
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(theme::SPACE_S),
        row_gap: px(theme::SPACE_S),
        ..default()
    });
    for hero in &snapshot.roster {
        let badge = if hero.pending_talent_tiers.is_empty() {
            String::new()
        } else {
            " (talent to pick)".to_owned()
        };
        sheet_button(
            commands,
            picker,
            fonts,
            format!("{}{badge}", hero.name),
            SheetButton::Hero(hero.id),
            Some(hero.id) == shown,
            None,
            &mut built,
        );
    }
    let Some(hero) = shown.and_then(|id| snapshot.roster.iter().find(|h| h.id == id)) else {
        return built;
    };
    let names = Roster {
        heroes: &snapshot.roster,
    };
    let columns = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::SPACE_L),
                ..default()
            },
        ))
        .id();

    // Who they are, their stats, traits and lifetime.
    let about = column(commands, columns, fonts, &hero.name, 26.0);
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

    // The slot grid.
    let gear = column(commands, columns, fonts, "Equipment", 26.0);
    for slot in SLOTS {
        let worn = hero.equipment.iter().find(|e| e.slot == slot);
        let at = row(commands, gear, worn.map(|e| item_tooltip(&e.item, &names)));
        label(commands, at, fonts, slot_label(slot));
        match worn {
            Some(worn) => {
                tip_icon(commands, at, &worn.item);
                let quality = worn
                    .item
                    .quality
                    .unwrap_or(idle_content::progression::Quality::Common);
                commands.spawn((
                    ChildOf(at),
                    Node {
                        flex_grow: 1.0,
                        ..default()
                    },
                    children![body_text(
                        fonts,
                        worn.item
                            .name
                            .clone()
                            .unwrap_or_else(|| "Unknown item".to_owned()),
                        theme::quality_colour(quality),
                    )],
                ));
                let off = sheet_button(
                    commands,
                    at,
                    fonts,
                    "Unequip",
                    SheetButton::Unequip(slot),
                    false,
                    Some(item_tooltip(&worn.item, &names)),
                    &mut built,
                );
                tip_icon(commands, off, &worn.item);
            }
            None => {
                commands.spawn((ChildOf(at), body_text(fonts, "Empty", theme::TEXT_DISABLED)));
            }
        }
    }

    // What the bank holds that they can wear.
    let bank = column(commands, columns, fonts, "From the bank", 24.0);
    let items = wearable(&snapshot.inventory, hero.id);
    if items.is_empty() {
        commands.spawn((
            ChildOf(bank),
            small(fonts, "Nothing in the bank they can wear", theme::TEXT_DIM),
        ));
    }
    for item in items {
        let tip = item_tooltip(item, &names);
        let at = row(commands, bank, Some(tip.clone()));
        tip_icon(commands, at, item);
        let quality = item
            .quality
            .unwrap_or(idle_content::progression::Quality::Common);
        let words = commands
            .spawn((
                ChildOf(at),
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(words),
            body_text(
                fonts,
                item.name.clone().unwrap_or_else(|| item.item.clone()),
                theme::quality_colour(quality),
            ),
        ));
        if let Some(mark) = upgrade_mark(item, hero.id) {
            commands.spawn((ChildOf(words), small(fonts, mark, theme::UPSIDE)));
        }
        let on = sheet_button(
            commands,
            at,
            fonts,
            "Equip",
            SheetButton::Equip(item.id),
            false,
            Some(tip),
            &mut built,
        );
        tip_icon(commands, on, item);
    }

    // Talents, then the spec's abilities.
    let talents = column(commands, columns, fonts, "Talents", 24.0);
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
                        &mut built,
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
    built
}
