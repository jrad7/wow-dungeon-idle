//! The UI toolkit (spec 10 §3.8, ADR-0002, D8): a thin layer over Bevy UI.
//!
//! Screens compose widgets, and a widget is a bundle a screen spawns, with its own marker added to
//! tell it apart: `parent.spawn((button(&fonts, "Start"), StartRun))`. **A widget never issues a
//! `Command`** and cannot, as nothing here can reach the sim (`tests/ui_fence.rs`). It writes a
//! [`UiEvent`], and the screen decides what that means.
//!
//! `Tooltip` shows lines a screen built, beside what is hovered or focused (`tooltip.rs`).
//!
//! Frames are flat theme colours, and wear the client's frame textures where a renderer reads the
//! client: a frame says which with a [`Skin`] (`skin.rs`). The hub's WoW pieces, the window, check
//! box, selectable row, big button, cancel box, gold edge, slot frame and edit button, are in
//! `pieces.rs`, and the item slot of the Heroes tab's paper doll and bank grid in `item_slot.rs`; client art content names by path comes through [`ArtImages`] (`art.rs`). Every
//! button has the press feel (`button.rs`, `[PRES-120]`).
//!
//! The theme the run's HUD is drawn in, Native or Flat, is [`ActiveTheme`] (`look.rs`, `[PRES-128]`).
//!
//! Tags: PRES-060, PRES-061, PRES-062, PRES-063, PRES-120, PRES-128.

mod art;
mod bar;
#[allow(
    clippy::type_complexity,
    reason = "a system's query, read where it is written"
)]
mod button;
mod containers;
mod floating;
mod fonts;
pub mod gallery;
mod hud_frame;
mod item_slot;
mod look;
mod modal;
mod nameplate;
mod pieces;
mod pop;
mod portrait;
mod roll_button;
mod skin;
mod text_field;
pub mod theme;
mod toast;
mod tooltip;

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

pub use art::ArtImages;
pub use bar::{
    Bar, BarFill, BarKind, SmoothBar, bar, client_bar, sized_bar, smooth_bar, tint_fill, tinted_bar,
};
pub use hud_frame::{hud_frame, hud_text};
pub use item_slot::{
    BankSocket, ItemSlot, ItemSlotEmpty, ItemSlotHover, ItemSlotPick, ItemSlotPicture,
    ItemSlotQuality, ItemSlotSide, UpgradeArrow, UpgradeArrowImage, ability_slot, arrow_pixels,
    bank_frame, bank_slot, item_slot, tinted_bank_slot, tinted_item_slot,
};
// A script presses through it, as a click does, so a modal's buttons answer it.
pub(crate) use button::Activated;
pub use button::{
    Disabled, FocusFromKeys, HoverHighlight, IconLabel, PressFlash, SecondaryPressed, UiButton,
    button, icon_button, icon_button_sized,
};
pub use containers::{
    BottomTab, CardSpec, ChatTab, Divider, FlatTab, KeepScroll, Panel, PanelClose, ScrollArea,
    ScrollKey, ScrollMemory, TabButton, TabUnderline, Tabs, bottom_tabs, card, card_footer,
    chat_tabs, divider, flat_tabs, grid, list, list_row, panel, panel_body, scroll_body, tabs,
    wrap_row,
};
pub use floating::{FloatingText, FloatingWords, floating_text};
pub use fonts::{ClientFont, UiFonts};
pub use look::{
    ActiveTheme, FlatColours, NativeClear, NativeShadow, NativeSkin, NativeSwap, Theme,
    active_theme, pick_theme,
};
pub use modal::ModalAnswer;
pub use modal::{Modal, ModalSpec, ModalStack, modal};
pub use nameplate::{NameplateGuild, NameplateName, NameplateText, nameplate_text};
pub use pieces::{
    BigButton, BigGlow, BigHighlight, CancelBox, CancelHighlight, CancelLabel, CancelMark,
    CheckBox, CheckHighlight, CheckMark, CoinIcon, EditButton, EditGlyph, EditLabel, FlatGlow,
    FlatLook, FlatMark, GoldEdge, ListRow, OpaqueFill, Outset, OwnFace, RowHighlight, SeeThrough,
    SlotFrame, SlotPicture, SlotRim, UiWindow, WindowCrest, WindowFill, WindowTitle,
    WindowTitleTail, big_button, cancel_box, cancel_box_sized, check_box, coins, edit_button,
    gold_dot, gold_edge, opaque_window, round_rim, rounded_row_frame, see_through_hole,
    selectable_row, selectable_row_frame, slot_frame, window,
};
pub use pop::{Pop, PopShape, pop_curve};
pub use portrait::{
    PortImages, Portrait, PortraitSource, PortraitTint, SeenImage, crop_to_pixels, empty_portrait,
    portrait,
};
pub use roll_button::{
    RollButton, RollHighlight, RollPicture, native_roll_button, roll_button, roll_button_captioned,
};
pub use skin::{Coin, Composed, Dressed, Part, Pixels, RollFace, Skin, UiSkin, compose_backdrop};
pub use text_field::{TextField, TextValue, text_field};
pub use toast::{ShowToast, Toast, ToastAction, ToastKind, ToastStack};
pub use tooltip::{
    TipCompare, TipIcon, TipLine, TipPanel, TipTone, Tooltip, TooltipColumn, TooltipPanel,
    spawn_tip_line, tip_text,
};

use crate::render::ActiveRenderer;

/// What a widget says happened. A screen reads these and issues whatever `Command` it means.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiEvent {
    /// A `Button` or `IconButton`, by click or by `Enter`. The screen knows it by entity or marker.
    Pressed(Entity),
    /// A row's selected tab changed, by click or hotkey.
    TabChosen { tabs: Entity, index: usize },
    /// A `Panel`'s close button.
    Closed(Entity),
    /// A `Modal` was answered, and has closed. `Esc` is `false`.
    Answered { modal: Entity, confirmed: bool },
    /// A `TextField`'s text changed; its `TextValue` holds it.
    Edited(Entity),
}

/// What a button's press means depends on what it is part of.
#[allow(
    clippy::too_many_arguments,
    reason = "a Bevy system takes what it reads"
)]
fn route(
    mut activated: MessageReader<Activated>,
    mut commands: Commands,
    mut focus: ResMut<InputFocus>,
    mut events: MessageWriter<UiEvent>,
    closes: Query<(), With<PanelClose>>,
    panels: Query<(), With<Panel>>,
    tab_buttons: Query<&TabButton>,
    mut rows: Query<&mut Tabs>,
    answers: Query<&ModalAnswer>,
    modals: Query<&Modal>,
    toasts: Query<(), With<Toast>>,
    parents: Query<&ChildOf>,
) {
    for Activated(entity) in activated.read().copied() {
        let mut ancestors = parents.iter_ancestors(entity);
        if closes.contains(entity) {
            if let Some(found) = ancestors.find(|at| panels.contains(*at)) {
                events.write(UiEvent::Closed(found));
            }
        } else if let Ok(tab) = tab_buttons.get(entity) {
            if let Some(row) = ancestors.next()
                && let Ok(mut row_state) = rows.get_mut(row)
                && row_state.selected != tab.0
            {
                row_state.selected = tab.0;
                events.write(UiEvent::TabChosen {
                    tabs: row,
                    index: tab.0,
                });
            }
        } else if let Ok(ModalAnswer(confirmed)) = answers.get(entity) {
            if let Some(found) = ancestors.find(|at| modals.contains(*at))
                && let Ok(state) = modals.get(found)
            {
                modal::answer(
                    found,
                    state,
                    *confirmed,
                    &mut commands,
                    &mut focus,
                    &mut events,
                );
            }
        } else if toasts.contains(entity) {
            commands.entity(entity).try_despawn();
        } else {
            events.write(UiEvent::Pressed(entity));
        }
    }
}

/// The toolkit: messages, the font, and the systems that make widgets behave. Whatever the renderer,
/// and with no sim.
pub fn plugin(app: &mut App) {
    let body = fonts::bundled(&mut app.world_mut().resource_mut::<Assets<Font>>());
    app.insert_resource(UiFonts { body })
        .init_resource::<InputFocus>()
        .init_resource::<button::FocusFromKeys>()
        .init_resource::<ModalStack>()
        .init_resource::<ScrollMemory>()
        .add_observer(containers::save_scroll)
        .add_observer(containers::restore_scroll)
        .add_message::<UiEvent>()
        .add_message::<SecondaryPressed>()
        .add_message::<Activated>()
        .add_message::<ShowToast>()
        .add_systems(
            Startup,
            (toast::spawn_toast_stack, item_slot::make_upgrade_arrow),
        )
        .add_systems(
            Update,
            (
                (
                    fonts::adopt_client_font.run_if(resource_exists::<ClientFont>),
                    // Issue #37: Native's text shadow, once the theme is picked (`[PRES-129]`).
                    look::apply_text_shadow.after(look::pick_theme),
                ),
                modal::track_modals,
                modal::read_escape,
                containers::read_tab_keys,
                (
                    button::read_clicks,
                    button::read_focus_keys,
                    button::hold_with_enter,
                    button::flash_on_activation,
                    button::read_secondary_clicks,
                )
                    .chain(),
                text_field::type_into_fields,
                route,
                containers::mark_selected_tabs,
                button::style_buttons,
                (
                    containers::style_flat_tabs,
                    containers::style_chat_tabs,
                    containers::raise_bottom_tabs,
                ),
                (
                    skin::prepare_skin,
                    // Issue #37: before dressing, so a frame put on wears its art this frame.
                    look::apply_native_skins.after(look::pick_theme),
                    look::apply_native_swaps,
                    skin::dress_frames,
                    skin::style_dressed_buttons,
                )
                    .chain()
                    .run_if(resource_exists::<UiSkin>),
                roll_button::style_roll_buttons,
                (
                    pieces::style_check_boxes,
                    pieces::style_cancel_boxes,
                    pieces::style_edit_buttons,
                    containers::hide_close_labels,
                    pieces::show_gold_edges,
                    pieces::style_big_buttons,
                    pieces::style_list_rows,
                    item_slot::size_item_slots,
                    item_slot::style_item_slots,
                    item_slot::show_upgrade_arrows,
                    pieces::hide_coin_letters,
                    pieces::hide_flat_looks,
                    pieces::cut_see_through,
                    button::show_highlights,
                    button::press_feel,
                    button::fade_flashes,
                )
                    .chain(),
                button::show_focus,
                text_field::show_fields,
                containers::scroll_with_wheel,
                bar::tween_bars,
                toast::expire_toasts,
                toast::show_toasts,
                portrait::drive_portraits.run_if(resource_exists::<ActiveRenderer>),
            )
                .chain(),
        )
        // After every screen has tinted its bars this frame.
        .add_systems(
            PostUpdate,
            bar::follow_backdrops.before(bevy::ui::UiSystems::Layout),
        )
        // After layout, so an anchor's place is this frame's.
        .add_systems(
            PostUpdate,
            (
                tooltip::show_tooltips.after(bevy::ui::UiSystems::Layout),
                // Again, so that what was spawned since `Update`'s pass, a tooltip included, never
                // shows a flat frame first.
                (
                    look::apply_native_skins,
                    look::apply_native_swaps,
                    skin::dress_frames,
                )
                    .chain()
                    .after(tooltip::show_tooltips)
                    .run_if(resource_exists::<UiSkin>),
                // What was spawned since `Update`'s pass gets Native's shadow before it is drawn.
                look::apply_text_shadow.after(tooltip::show_tooltips),
            ),
        );
}
