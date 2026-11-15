//! The boss loot pop-up in the Native theme (issue #37 D1 (a), issue #39, spec 10 §3.7 "Boss loot",
//! `[PRES-129]`): each held item is the client's group loot frame (`LootFrame.xml`'s
//! `GroupLootFrameTemplate`), stacked down the middle of the screen, with no outer dialog.
//!
//! Each item is a column ([`NativeLootItem`]): the frame ([`NativeLootStrip`]) on top, the stock 243 by
//! 84, holding only what the client's holds: the gold border and fill, the gold dragon and corner
//! (every item binds on pickup, issue #33, so it is always the gold form `GroupLootFrame_OnShow` sets),
//! the icon in `UI-EmptySlot`, the name in its quality colour on the `UI-Merchant-LabelSlots` plate,
//! and Need and Greed at the template's places, with Pass where the template puts its close button.
//! The stock frame's roll timer is left out (the player answers in their own time). Our extras sit
//! small *below* the frame, outside its border (issue #39): quality and slot in words (`[PRES-061]`),
//! the upgrade badges, who may roll and "None of your heroes can use this".
//!
//! Only the icon shows the item tooltip and its comparison, as the client's `IconFrame` `OnEnter`
//! does (issue #39 D2 (a), `[PRES-115]`); Need, Greed and Pass show the client's one-word button
//! tooltips (`GameTooltip:SetText(NEED)`, `GREED`, `PASS`). The buttons' rules are the Flat card's
//! (`pick_rules`), and each column is a [`LootItem`]: a press on Need, Greed or Pass locks that item
//! and hides its column in place, as the client's frame goes away (issue #39, D3 (a)); the last lock
//! confirms the batch. There is no "Roll!" and no "Pass all", in either look, so both answer the sim
//! alike (`[PRES-113]`, `[ARCH-040]`).
//!
//! Tags: PRES-129, PRES-113, PRES-115, PRES-061.

use bevy::prelude::*;
use idle_render::IconRef;
use idle_sim::events::LootRollChoice;
use idle_sim::state::ItemInstanceId;

use super::{
    LootCard, LootItem, LootPopup, NO_HERO_CAN_USE, PopIn, add_card_tooltip, face_of,
    first_enabled, pick_rules, spawn_roller_names, spawn_root,
};
use crate::ui::{
    Part, PortraitSource, Skin, TipLine, TipTone, Tooltip, UiFonts, native_roll_button, portrait,
    theme,
};

/// One item's group loot frame in the Native loot pop-up: the art, the icon, the name and the three
/// roll buttons, nothing else.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeLootStrip;

/// One held item in the Native loot pop-up: its frame ([`NativeLootStrip`]) and, below it, our extras.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeLootItem {
    pub item: ItemInstanceId,
}

/// The client's one-word tooltips on the roll buttons (`LootFrame.xml`'s `OnEnter`s).
fn button_tip(choice: LootRollChoice) -> &'static str {
    match choice {
        LootRollChoice::Need => "Need",
        LootRollChoice::Greed => "Greed",
        LootRollChoice::Pass => "Pass",
    }
}

/// Builds the Native pop-up over the whole screen; hands back the root and the first item's first
/// enabled button (Need where a guild hero may roll, else Pass), which takes the focus.
pub fn spawn_native_popup(
    commands: &mut Commands,
    fonts: &UiFonts,
    popup: &LootPopup,
) -> (Entity, Option<Entity>) {
    let root = spawn_root(commands);
    let column = commands
        .spawn((
            ChildOf(root),
            PopIn::default(),
            UiTransform::from_scale(Vec2::splat(theme::LOOT_POP_FROM)),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                max_width: percent(92),
                max_height: percent(100),
                row_gap: px(theme::SPACE_L),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(column),
        theme::text(
            fonts,
            popup.title.clone(),
            theme::FONT_TITLE,
            theme::TEXT_TITLE,
        ),
    ));
    // The strips stack as the client stacks its group loot frames, and wrap into a second column
    // rather than leave the screen.
    let stack = commands
        .spawn((
            ChildOf(column),
            Node {
                flex_direction: FlexDirection::Column,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                align_content: AlignContent::Center,
                justify_content: JustifyContent::Center,
                max_height: percent(80),
                row_gap: px(theme::NATIVE_LOOT_GAP),
                column_gap: px(theme::NATIVE_LOOT_GAP),
                ..default()
            },
        ))
        .id();
    let mut first = None;
    for card in &popup.cards {
        let focus = spawn_native_strip(commands, stack, fonts, card);
        first = first.or(Some(focus));
    }
    (root, first)
}

/// A node at `left`, `top` in the strip, `width` by `height`, that the pointer passes through.
fn placed(left: f32, top: f32, width: f32, height: f32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(left),
            top: px(top),
            width: px(width),
            height: px(height),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// One held item as the client's group loot frame, under `parent`; hands back its first enabled
/// button.
fn spawn_native_strip(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    card: &LootCard,
) -> Entity {
    let colour = card.quality.map_or(theme::TEXT, theme::quality_colour);
    let column = commands
        .spawn((
            ChildOf(parent),
            NativeLootItem { item: card.item },
            LootItem { item: card.item },
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::SPACE_XS),
                ..default()
            },
        ))
        .id();
    // The frame is the stock size and holds only the client's pieces, all placed absolutely.
    let strip = commands
        .spawn((
            ChildOf(column),
            NativeLootStrip,
            Node {
                width: px(theme::NATIVE_LOOT_WIDTH),
                height: px(theme::NATIVE_LOOT_HEIGHT),
                ..default()
            },
        ))
        .id();
    // The backdrop: the gold fill inside the template's insets, the gold border round it all.
    commands.spawn((
        ChildOf(strip),
        Node {
            position_type: PositionType::Absolute,
            left: px(theme::NATIVE_LOOT_INSET_LEFT),
            right: px(theme::NATIVE_LOOT_INSET_RIGHT),
            top: px(theme::NATIVE_LOOT_INSET_TOP),
            bottom: px(theme::NATIVE_LOOT_INSET_BOTTOM),
            ..default()
        },
        BackgroundColor(theme::PANEL),
        Skin::Art(Part::GoldBackground),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(strip),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            top: px(0),
            bottom: px(0),
            ..default()
        },
        Skin::Art(Part::LootBorder),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(strip),
        placed(
            theme::NATIVE_LOOT_SLOT_AT,
            theme::NATIVE_LOOT_SLOT_AT,
            theme::NATIVE_LOOT_SLOT,
            theme::NATIVE_LOOT_SLOT,
        ),
        Skin::Art(Part::LootSlot),
    ));
    commands.spawn((
        ChildOf(strip),
        placed(
            theme::NATIVE_LOOT_PLATE_LEFT,
            theme::NATIVE_LOOT_PLATE_TOP,
            theme::NATIVE_LOOT_PLATE_WIDTH,
            theme::NATIVE_LOOT_PLATE_HEIGHT,
        ),
        Skin::Art(Part::LootNamePlate),
    ));
    commands.spawn((
        ChildOf(strip),
        placed(
            theme::NATIVE_LOOT_DRAGON_LEFT,
            theme::NATIVE_LOOT_DRAGON_TOP,
            theme::NATIVE_LOOT_DRAGON,
            theme::NATIVE_LOOT_DRAGON,
        ),
        Skin::Art(Part::GoldDragon),
    ));
    commands.spawn((
        ChildOf(strip),
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::NATIVE_LOOT_CORNER_RIGHT),
            top: px(theme::NATIVE_LOOT_CORNER_TOP),
            width: px(theme::NATIVE_LOOT_CORNER),
            height: px(theme::NATIVE_LOOT_CORNER),
            ..default()
        },
        Skin::Art(Part::GoldCorner),
        Pickable::IGNORE,
    ));
    // Only the icon shows the item's tooltip and comparison (issue #39 D2 (a)).
    let icon = commands
        .spawn((
            ChildOf(strip),
            Node {
                position_type: PositionType::Absolute,
                left: px(theme::NATIVE_LOOT_ICON_AT),
                top: px(theme::NATIVE_LOOT_ICON_AT),
                ..default()
            },
        ))
        .id();
    let source = card.icon.clone().map_or_else(
        || PortraitSource::Icon(IconRef(String::new())),
        PortraitSource::Icon,
    );
    commands.spawn((ChildOf(icon), portrait(source, theme::NATIVE_LOOT_ICON)));
    let name = commands
        .spawn((
            ChildOf(strip),
            Node {
                position_type: PositionType::Absolute,
                left: px(theme::NATIVE_LOOT_NAME_LEFT),
                top: px(theme::NATIVE_LOOT_NAME_TOP),
                width: px(theme::NATIVE_LOOT_NAME_WIDTH),
                height: px(theme::NATIVE_LOOT_NAME_HEIGHT),
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(name),
        theme::text(
            fonts,
            card.name.clone(),
            theme::NATIVE_LOOT_NAME_FONT,
            colour,
        ),
    ));
    add_card_tooltip(commands, icon, card);
    // `[PRES-113]` Need and Greed where the template puts them, Pass on its close button's place.
    let mut focus = None;
    for (choice, right, top) in [
        (
            LootRollChoice::Need,
            theme::NATIVE_LOOT_NEED_RIGHT,
            theme::NATIVE_LOOT_NEED_TOP,
        ),
        (
            LootRollChoice::Greed,
            theme::NATIVE_LOOT_GREED_RIGHT,
            theme::NATIVE_LOOT_GREED_TOP,
        ),
        (
            LootRollChoice::Pass,
            theme::NATIVE_LOOT_PASS_RIGHT,
            theme::NATIVE_LOOT_PASS_TOP,
        ),
    ] {
        let pick = commands
            .spawn((ChildOf(strip), native_roll_button(face_of(choice))))
            .id();
        commands
            .entity(pick)
            .entry::<Node>()
            .and_modify(move |mut node| {
                node.position_type = PositionType::Absolute;
                node.right = px(right);
                node.top = px(top);
            });
        pick_rules(commands, pick, card, choice);
        if first_enabled(card, choice) {
            focus = Some(pick);
        }
        commands.entity(pick).insert(Tooltip(vec![TipLine::new(
            button_tip(choice),
            TipTone::Title(theme::TEXT),
        )]));
    }
    // Our extras, small, below the frame and no wider than it (issue #39).
    let extras = commands
        .spawn((
            ChildOf(column),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                max_width: px(theme::NATIVE_LOOT_WIDTH),
                row_gap: px(theme::SPACE_XS),
                ..default()
            },
        ))
        .id();
    if !card.kind_line.is_empty() {
        commands.spawn((
            ChildOf(extras),
            theme::text(
                fonts,
                card.kind_line.clone(),
                theme::FONT_SMALL,
                theme::TEXT_DIM,
            ),
        ));
    }
    for upgrade in &card.upgrades {
        commands.spawn((
            ChildOf(extras),
            theme::text(fonts, upgrade.clone(), theme::FONT_SMALL, theme::TEXT_TITLE),
        ));
    }
    spawn_roller_names(commands, extras, fonts, card, JustifyContent::Center);
    if !card.can_roll {
        commands.spawn((
            ChildOf(extras),
            theme::text(fonts, NO_HERO_CAN_USE, theme::FONT_SMALL, theme::TEXT_DIM),
        ));
    }
    focus.expect("Pass is always enabled")
}
